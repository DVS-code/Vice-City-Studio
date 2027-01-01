//! What the Map Editor changes of where people walk (navmesh.rs) and of what things bump into (collision.rs). Both are
//! always made again from the game's own files and the list of changes, so saving twice is saving once, and a change that
//! is undone leaves nothing behind.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, bail, ensure};
use openvi_formats as ovf;
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use sixng_core::resource::Resource;

use crate::collision::{self, Collision};
use crate::navmesh::{self, Tile, Triangle};
use crate::toc;

const LEVELS: &str = "levels.rpf";
const WALKING: &str = "navmeshes.rpf";
/// The tiles people walk on; beside them are those for vehicles, and swaps for when the story changes a place.
const TILES: &str = "/navmeshes/navmeshes";
/// Rough shapes of the ground and of whole blocks of houses, which lie over the real ones.
const ROUGH: &str = "low_poly_collisions";
/// A file and its `hi@` twin have the same things; surfaces of the two this near along a ray are one wall, metres.
const SAME_WALL: f64 = 0.3;
/// How what is blocked or taken out is drawn.
const TAKEN: u32 = 0xFF20_20E6;

/// Something of the map that is new, moved or gone.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Thing {
    #[serde(default)]
    name: String,
    /// the number its model goes by in the world's archive...
    key: Option<u64>,
    /// ...or the user's own model
    glb: Option<String>,
    /// what of that is solid (`map::Solid`): none, box or boxes
    #[serde(default)]
    solid: Option<String>,
    /// where it stands, as the view has it: rows, Y up
    matrix: [f64; 16],
    /// it isn't there any more
    #[serde(default)]
    gone: bool,
}

/// Surfaces taken out of a part of a collision file, as runs: the first, and how many.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    file: String,
    part: usize,
    runs: Vec<[usize; 2]>,
    place: [f64; 3],
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct Edits {
    things: Vec<Thing>,
    blocked: Vec<[f64; 3]>,
    collision: Vec<Taken>,
}

impl Edits {
    /// Whether they change where people walk.
    pub fn walks(&self) -> bool {
        !self.things.is_empty() || !self.blocked.is_empty()
    }
}

pub struct Layers<'a> {
    pub game: &'a Path,
    pub work: &'a Path,
    pub names: Option<PathBuf>,
}

/// By where its first stream starts, the path of each of an archive's files of a type.
type Paths = Arc<HashMap<u64, String>>;

struct Walked {
    stock: Tile,
    /// with the things around it, before any place is blocked
    fitted: Tile,
    blocked: Vec<[f64; 3]>,
    notes: Vec<String>,
}

fn runs(all: &BTreeSet<usize>) -> Vec<[usize; 2]> {
    let mut out: Vec<[usize; 2]> = Vec::new();
    for &i in all {
        match out.last_mut() {
            Some(r) if r[0] + r[1] == i => r[1] += 1,
            _ => out.push([i, 1]),
        }
    }
    out
}

/// The tile of a path: `.../navmesh[225][286].znv`.
fn tile_of(path: &str) -> Option<(i32, i32)> {
    let name = path.contains(TILES).then(|| path.rsplit('/').next()).flatten()?;
    let (x, y) = name.strip_prefix("navmesh[")?.strip_suffix("].znv")?.split_once("][")?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn inner(path: &str) -> Result<(&str, &str)> {
    path.split_once('/').context("a path without its archive")
}

/// A place of the view, carried by rows.
fn carried(m: &[f64; 16], c: &[f64; 3]) -> [f64; 3] {
    std::array::from_fn(|k| c[0] * m[k] + c[1] * m[4 + k] + c[2] * m[8 + k] + m[12 + k])
}

/// The game's space for a place of the view.
fn up(p: &[f64; 3]) -> [f64; 3] {
    [p[0], -p[2], p[1]]
}

/// Points all over a triangle, at most `step` apart.
fn spread(t: &Triangle, step: f64) -> Vec<[f64; 3]> {
    let long = |a: usize, b: usize| (0..3).map(|k| (t[a][k] - t[b][k]).powi(2)).sum::<f64>().sqrt();
    let n = (long(0, 1).max(long(1, 2)).max(long(2, 0)) / step).ceil().clamp(1.0, 400.0) as usize;
    let mut out = Vec::with_capacity((n + 1) * (n + 2) / 2);
    for i in 0..=n {
        for j in 0..=n - i {
            let (a, b) = (i as f64 / n as f64, j as f64 / n as f64);
            out.push(std::array::from_fn(|k| t[0][k] * (1.0 - a - b) + t[1][k] * a + t[2][k] * b));
        }
    }
    out
}

/// The triangles of some models, by the cells of a quarter of a metre they come near.
struct Near {
    all: Vec<Triangle>,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

impl Near {
    const CELL: f64 = 0.25;
    /// The farthest that is asked for.
    const REACH: f64 = 0.1;

    fn cell(p: &[f64; 3]) -> [i32; 3] {
        p.map(|v| (v / Self::CELL).floor() as i32)
    }

    /// `only`: the cells of those alone are filled, the rest isn't asked for.
    fn of(models: &[Vec<Triangle>], only: Option<&Near>) -> Near {
        let mut near = Near { all: Vec::new(), cells: HashMap::new() };
        for t in models.iter().flatten() {
            let (lo, hi) = around(std::slice::from_ref(t));
            let (lo, hi) = (Self::cell(&lo.map(|v| v - Self::REACH)), Self::cell(&hi.map(|v| v + Self::REACH)));
            let place = near.all.len() as u32;
            let mut put = |c: [i32; 3]| near.cells.entry(c).or_default().push(place);
            let many: i64 = (0..3).map(|k| i64::from(hi[k] - lo[k] + 1)).product();
            match only {
                // a wall goes through more cells than there are to fill
                Some(o) if many > o.cells.len() as i64 => o.cells.keys().filter(|c| (0..3).all(|k| lo[k] <= c[k] && c[k] <= hi[k])).for_each(|c| put(*c)),
                _ => (lo[0]..=hi[0]).for_each(|x| (lo[1]..=hi[1]).for_each(|y| (lo[2]..=hi[2]).filter(|z| only.is_none_or(|o| o.cells.contains_key(&[x, y, *z]))).for_each(|z| put([x, y, z])))),
            }
            near.all.push(*t);
        }
        near
    }

    /// Whether something is within `reach` of it.
    fn has(&self, p: &[f64; 3], reach: f64) -> bool {
        self.cells.get(&Self::cell(p)).is_some_and(|list| list.iter().any(|i| from_triangle(p, &self.all[*i as usize]) < reach * reach))
    }
}

/// How far a point is from a triangle, squared.
fn from_triangle(p: &[f64; 3], t: &Triangle) -> f64 {
    let sub = |a: &[f64; 3], b: &[f64; 3]| -> [f64; 3] { std::array::from_fn(|k| a[k] - b[k]) };
    let dot = |a: &[f64; 3], b: &[f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (ab, ac, ap) = (sub(&t[1], &t[0]), sub(&t[2], &t[0]), sub(p, &t[0]));
    let (d00, d01, d11, d20, d21) = (dot(&ab, &ab), dot(&ab, &ac), dot(&ac, &ac), dot(&ap, &ab), dot(&ap, &ac));
    let whole = d00 * d11 - d01 * d01;
    let edge = |a: &[f64; 3], b: &[f64; 3]| {
        let (along, to) = (sub(b, a), sub(p, a));
        let k = (dot(&to, &along) / dot(&along, &along).max(1e-18)).clamp(0.0, 1.0);
        let off: [f64; 3] = std::array::from_fn(|i| to[i] - along[i] * k);
        dot(&off, &off)
    };
    if whole > 1e-14 {
        let (v, w) = ((d11 * d20 - d01 * d21) / whole, (d00 * d21 - d01 * d20) / whole);
        if v >= 0.0 && w >= 0.0 && v + w <= 1.0 {
            let off: [f64; 3] = std::array::from_fn(|i| ap[i] - ab[i] * v - ac[i] * w);
            return dot(&off, &off);
        }
    }
    edge(&t[0], &t[1]).min(edge(&t[1], &t[2])).min(edge(&t[2], &t[0]))
}

fn around(of: &[Triangle]) -> ([f64; 3], [f64; 3]) {
    of.iter().flatten().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), c| (std::array::from_fn(|k| l[k].min(c[k])), std::array::from_fn(|k| h[k].max(c[k]))))
}

impl Layers<'_> {
    fn reader(&self) -> Result<&'static toc::Reader> {
        static MEMORY: OnceLock<toc::Reader> = OnceLock::new();
        if MEMORY.get().is_none() {
            let _ = MEMORY.set(toc::Reader::new(self.game, self.names.clone())?);
        }
        MEMORY.get().context("no reader")
    }

    /// A file of the game, whole. The last few are kept: they are asked for again and again while something is edited.
    fn file(&self, path: &str) -> Result<Arc<Vec<u8>>> {
        static MEMORY: Mutex<Vec<(String, Arc<Vec<u8>>)>> = Mutex::new(Vec::new());
        let held = || MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, known)) = held().iter().find(|(p, _)| p == path) {
            return Ok(Arc::clone(known));
        }
        let (archive, entry) = inner(path)?;
        let bytes = Arc::new(toc::read(self.reader()?, &self.game.join(archive), entry)?);
        let mut held = held();
        held.push((path.to_string(), Arc::clone(&bytes)));
        while held.len() > 1 && held.iter().map(|h| h.1.len()).sum::<usize>() > 256 << 20 {
            held.remove(0);
        }
        Ok(bytes)
    }

    /// Read from the archive's table of contents, once for each state of it.
    fn paths(&self, archive: &str, ext: &str) -> Result<Paths> {
        static MEMORY: Mutex<Option<HashMap<String, Paths>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        let held = held.get_or_insert_default();
        if let Some(known) = held.get(archive) {
            return Ok(Arc::clone(known));
        }
        let scan = ovf::index_cache::load(&self.work.join("index"), archive)?;
        let keep = self.work.join("index").join(format!("paths2.{archive}.{ext}.{}_{}.txt", scan.size, scan.mtime));
        let text = match std::fs::read_to_string(&keep) {
            Ok(text) => text,
            Err(_) => {
                let text: String = toc::list(self.reader()?, &self.game.join(archive), archive)?
                    .into_iter()
                    .filter(|(entry, _)| entry.ext.as_deref() == Some(ext))
                    .filter_map(|(entry, stream)| Some(format!("{:x}\t{}\n", stream?, entry.path)))
                    .collect();
                crate::write_whole(&keep, text.as_bytes())?;
                text
            }
        };
        let all: HashMap<u64, String> = text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(at, path)| Some((u64::from_str_radix(at, 16).ok()?, path.to_string()))).collect();
        held.insert(archive.to_string(), Arc::new(all));
        Ok(Arc::clone(&held[archive]))
    }

    fn tiles(&self) -> Result<Arc<HashMap<(i32, i32), String>>> {
        static MEMORY: OnceLock<Arc<HashMap<(i32, i32), String>>> = OnceLock::new();
        if let Some(known) = MEMORY.get() {
            return Ok(Arc::clone(known));
        }
        let all = self.paths(WALKING, "znv")?.values().filter_map(|p| Some((tile_of(p)?, p.clone()))).collect();
        Ok(Arc::clone(MEMORY.get_or_init(|| Arc::new(all))))
    }

    /// A thing's corners in its own space, three to a triangle, and whether it has collision of its own.
    fn model(&self, thing: &Thing) -> Result<Arc<(bool, Vec<[f64; 3]>)>> {
        type Known = HashMap<String, Arc<(bool, Vec<[f64; 3]>)>>;
        static MEMORY: Mutex<Option<Known>> = Mutex::new(None);
        let held = || MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        let name = match (&thing.glb, thing.key) {
            (Some(glb), _) => format!("{glb}|{}|{:?}", thing.solid.as_deref().unwrap_or("box"), std::fs::metadata(glb).and_then(|m| m.modified()).ok()),
            (None, Some(key)) => key.to_string(),
            _ => bail!("a thing without a model"),
        };
        if let Some(known) = held().get_or_insert_default().get(&name) {
            return Ok(Arc::clone(known));
        }
        let made = if let Some(glb) = &thing.glb {
            let solid = crate::map::Solid::named(thing.solid.as_deref())?;
            let boxes: Vec<([f64; 3], [f64; 3])> = match crate::map::solid_boxes(Path::new(glb), solid)? {
                Some(some) => some.iter().map(|(lo, hi)| (lo.map(f64::from), hi.map(f64::from))).collect(),
                None => {
                    let corners = ovf::live::corners(&ovf::live::model(self.game, self.work, Path::new(glb), false)?.unwrap_or_default()).unwrap_or_default();
                    let around = corners.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(l, h), c| (std::array::from_fn(|k| l[k].min(c[k])), std::array::from_fn(|k| h[k].max(c[k]))));
                    if corners.is_empty() { Vec::new() } else { vec![around] }
                }
            };
            (solid != crate::map::Solid::None, boxes.iter().flat_map(|b| box_sides(*b)).collect())
        } else {
            let key = thing.key.unwrap();
            let answer = ovf::area::live_models(self.game, self.work, &[key], &[false])?;
            let size = |at: usize| answer.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
            let from = (16 + size(8)).next_multiple_of(4);
            (self.solid(key)?, answer.get(from..from + size(12)).and_then(ovf::live::corners).unwrap_or_default())
        };
        let made = Arc::new(made);
        held().get_or_insert_default().insert(name, Arc::clone(&made));
        Ok(made)
    }

    /// Does a model of the game carry collision? One that stands alone in its file says so at +0xC8 (`map::fit_collision`
    /// writes it there); others are taken to.
    fn solid(&self, key: u64) -> Result<bool> {
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let entry = scan.entries.iter().find(|e| e.off == key & 0xFF_FFFF_FFFF).context("its model isn't in the game any more")?;
        if key >> 40 != 0 || entry.rtype.as_deref() != Some("dr") {
            return Ok(true);
        }
        let resource = Resource::load_sys(&self.game.join(LEVELS), entry)?;
        Ok(resource.u64(0xC8) != 0)
    }

    /// A thing's triangles where it stands; None when it changes nothing: it has no collision of its own. Collision that
    /// the world has for it stays when it is deleted, so where people walk only changes when that was taken out too.
    fn stands(&self, thing: &Thing, edits: &Edits) -> Result<Option<Vec<Triangle>>> {
        let m = &thing.matrix;
        let place = |c: &[f64; 3]| -> [f64; 3] {
            let p: [f64; 3] = std::array::from_fn(|k| c[0] * m[k] + c[1] * m[4 + k] + c[2] * m[8 + k] + m[12 + k]);
            [p[0], -p[2], p[1]]
        };
        let model = self.model(thing)?;
        let all: Vec<Triangle> = model.1.chunks_exact(3).map(|t| [place(&t[0]), place(&t[1]), place(&t[2])]).collect();
        let (lo, hi) = around(&all);
        let cleared = || thing.gone && edits.collision.iter().any(|t| (0..3).all(|k| lo[k] - 0.5 <= t.place[k] && t.place[k] <= hi[k] + 0.5));
        Ok((model.0 || cleared()).then_some(all))
    }

    /// The tiles the changes touch, each with what it becomes. `only` one of them.
    fn walked(&self, edits: &Edits, only: Option<(i32, i32)>) -> Result<BTreeMap<(i32, i32), Walked>> {
        let tiles = self.tiles()?;
        let mut on: BTreeMap<(i32, i32), (Vec<(&Thing, Arc<Vec<Triangle>>)>, Vec<[f64; 3]>, Vec<String>)> = BTreeMap::new();
        // what is taken away goes first: something else may stand there now
        let mut things: Vec<&Thing> = edits.things.iter().collect();
        things.sort_by_key(|t| !t.gone);
        for thing in things {
            // one whose model can't be read any more (the game was updated) doesn't take the others with it: `save` says so
            let Ok(solid) = self.stands(thing, edits) else { continue };
            let Some(solid) = solid.filter(|s| !s.is_empty()) else { continue };
            let (lo, hi) = around(&solid);
            let solid = Arc::new(solid);
            let (a, b) = (navmesh::tile_at(lo[0] - 1.0, lo[1] - 1.0), navmesh::tile_at(hi[0] + 1.0, hi[1] + 1.0));
            for x in a.0..=b.0 {
                for y in a.1..=b.1 {
                    if only.is_none_or(|o| o == (x, y)) && tiles.contains_key(&(x, y)) {
                        on.entry((x, y)).or_default().0.push((thing, Arc::clone(&solid)));
                    }
                }
            }
        }
        for place in &edits.blocked {
            let t = navmesh::tile_at(place[0], place[1]);
            if only.is_none_or(|o| o == t) && tiles.contains_key(&t) {
                on.entry(t).or_default().1.push(*place);
            }
        }
        if let Some(t) = only.filter(|t| tiles.contains_key(t)) {
            on.entry(t).or_default();
        }
        on.into_par_iter()
            .map(|(t, (things, blocked, mut notes))| {
                let stock = Tile::read(self.file(&tiles[&t])?.to_vec()).with_context(|| tiles[&t].clone())?;
                let mut fitted = stock.clone();
                for (thing, solid) in things {
                    let done = if thing.gone { fitted.remove(&solid) } else { fitted.add(&solid) };
                    if let Err(e) = done {
                        notes.push(format!("{}: {e:#}", thing.name));
                    }
                }
                Ok((t, Walked { stock, fitted, blocked, notes }))
            })
            .collect()
    }

    /// The surfaces of an interior's collision that stand for `gone` alone: they lie on it, and on nothing that `stays`. Taking a thing of a
    /// building out leaves them, since they are in a file of their own; people run into what isn't there any more (seen in the game by
    /// the owner's Iron Man mod). `placed`, `back`: from the interior's own space to the view's, and back (rows, Y up).
    pub fn leftover(&self, interior: u32, gone: &[Thing], stays: &[Thing], placed: &[f64; 16], back: &[f64; 16]) -> Result<Value> {
        // all models at once, as the view asks for them
        let mut keys: Vec<u64> = gone.iter().chain(stays).filter_map(|t| t.key).collect();
        keys.sort_unstable();
        keys.dedup();
        let answer = ovf::area::live_models(self.game, self.work, &keys, &vec![false; keys.len()])?;
        let size = |at: usize| answer.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
        let mut models: HashMap<u64, Vec<[f64; 3]>> = HashMap::new();
        let mut at = 0;
        for key in keys {
            let from = (at + 16 + size(at + 8)).next_multiple_of(4);
            let end = from + size(at + 12);
            models.insert(key, answer.get(from..end).and_then(ovf::live::corners).unwrap_or_default());
            at = end;
        }
        let corners = |things: &[Thing]| -> Vec<Vec<Triangle>> {
            let of = |t: &Thing| models.get(&t.key?).map(|c| c.chunks_exact(3).map(|c| [0, 1, 2].map(|k| carried(&t.matrix, &c[k]))).collect::<Vec<Triangle>>());
            things.par_iter().filter_map(of).filter(|t| !t.is_empty()).collect()
        };
        let (gone, stays) = (corners(gone), corners(stays));
        let paths = self.paths(LEVELS, "zbn")?;
        // `<interior>.zbn`, and `hi@<interior>.zbn` for up close
        let named = |p: &str| p.rsplit('/').next().and_then(|f| f.strip_suffix(".zbn")).is_some_and(|f| sixng_core::meta7a::joaat(f.trim_start_matches("hi@")) == interior);
        let files: Vec<&String> = paths.values().filter(|p| named(p)).collect();
        ensure!(!files.is_empty(), "This interior has no collision file of its own.");
        let own = |of: &[Vec<Triangle>]| -> Vec<Vec<Triangle>> { of.par_iter().map(|one| one.iter().map(|t| t.map(|c| up(&carried(back, &c)))).collect()).collect() };
        let (gone, stays) = (own(&gone), own(&stays));
        let boxes: Vec<([f64; 3], [f64; 3])> = gone.iter().map(|one| around(one)).collect();
        let touches = |lo: &[f64; 3], hi: &[f64; 3]| boxes.iter().any(|(l, h)| (0..3).all(|k| l[k] - 0.1 <= hi[k] && lo[k] <= h[k] + 0.1));
        let stays: Vec<Vec<Triangle>> = stays
            .into_par_iter()
            .filter(|one| {
                let (lo, hi) = around(one);
                touches(&lo, &hi)
            })
            .collect();
        let theirs = Near::of(&gone, None);
        let kept = Near::of(&stays, Some(&theirs));
        let mut cuts: Vec<Value> = Vec::new();
        let mut surfaces = 0;
        for path in files {
            let c = Collision::read(self.file(path)?.to_vec()).with_context(|| path.clone())?;
            for part in 0..c.parts() {
                let these: BTreeSet<usize> = (0..c.surfaces(part))
                    .into_par_iter()
                    .filter(|i| {
                        let all = c.triangles(part, *i);
                        let (lo, hi) = around(&all);
                        if all.is_empty() || !touches(&lo, &hi) {
                            return false;
                        }
                        let points: Vec<[f64; 3]> = all.iter().flat_map(|t| spread(t, 0.12)).collect();
                        let share = |near: &Near, reach: f64| points.iter().filter(|p| near.has(p, reach)).count() as f64 / points.len() as f64;
                        share(&theirs, 0.1) > 0.7 && share(&kept, 0.05) < 0.25
                    })
                    .collect();
                let Some(first) = these.first() else { continue };
                let one = c.triangles(part, *first)[0];
                let middle: [f64; 3] = std::array::from_fn(|k| one.iter().map(|p| p[k]).sum::<f64>() / 3.0);
                surfaces += these.len();
                cuts.push(json!({ "file": path, "part": part, "runs": runs(&these), "place": up(&carried(placed, &[middle[0], middle[2], -middle[1]])) }));
            }
        }
        Ok(json!({ "cuts": cuts, "surfaces": surfaces }))
    }

    fn taken(&self, edits: &Edits, file: &str) -> BTreeMap<usize, BTreeSet<usize>> {
        let mut out: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for t in edits.collision.iter().filter(|t| t.file == file) {
            out.entry(t.part).or_default().extend(t.runs.iter().flat_map(|r| r[0]..r[0] + r[1]));
        }
        out
    }

    /// A piece as the changes make it: corners (3 f32 and a colour), three to a triangle; what is blocked or taken out is
    /// red. None when nothing of it is changed.
    pub fn shape(&self, walking: bool, offset: u64, edits: &Edits, of: impl Fn(u32) -> u32) -> Result<Option<Vec<u8>>> {
        let mut out = Vec::new();
        let mut put = |t: &Triangle, colour: u32| {
            for c in t {
                c.iter().for_each(|v| out.extend_from_slice(&(*v as f32).to_le_bytes()));
                out.extend_from_slice(&colour.to_le_bytes());
            }
        };
        if walking {
            let Some(t) = self.paths(WALKING, "znv")?.get(&offset).and_then(|p| tile_of(p)) else { return Ok(None) };
            let Some(w) = self.walked(edits, Some(t))?.remove(&t) else { return Ok(None) };
            let blocked: BTreeSet<usize> = w.blocked.iter().filter_map(|p| w.fitted.find(*p)).collect();
            for (p, t, flags) in w.fitted.triangles() {
                put(&t, if blocked.contains(&p) { TAKEN } else if flags & navmesh::ROAD != 0 { 0xFF60_5858 } else { of(flags) });
            }
        } else {
            let paths = self.paths(LEVELS, "zbn")?;
            let Some(path) = paths.get(&offset) else { return Ok(None) };
            let taken = self.taken(edits, path);
            if taken.is_empty() {
                return Ok(None);
            }
            let c = Collision::read(self.file(path)?.to_vec())?;
            for part in 0..c.parts() {
                for i in 0..c.surfaces(part) {
                    let colour = if taken.get(&part).is_some_and(|t| t.contains(&i)) { TAKEN } else { of(u32::from(c.material(part, i)) + 1) };
                    c.triangles(part, i).iter().for_each(|t| put(t, colour));
                }
            }
        }
        Ok(Some(out))
    }

    /// What a ray meets first of some pieces, and what there is to say about it.
    pub fn hit(&self, walking: bool, offsets: &[u64], from: [f64; 3], along: [f64; 3], edits: &Edits) -> Result<Value> {
        const FAR: f64 = 2000.0;
        if walking {
            let paths = self.paths(WALKING, "znv")?;
            let tiles: BTreeSet<(i32, i32)> = offsets.iter().filter_map(|o| tile_of(paths.get(o)?)).collect();
            let met: Vec<(f64, usize, (i32, i32), Walked)> = tiles
                .into_par_iter()
                .filter_map(|t| {
                    let w = self.walked(edits, Some(t)).ok()?.remove(&t)?;
                    let (away, p) = w.fitted.triangles().iter().filter_map(|(p, t, _)| Some((collision::meets(t, from, along)?, *p))).filter(|a| a.0 < FAR).min_by(|a, b| a.0.total_cmp(&b.0))?;
                    Some((away, p, t, w))
                })
                .collect();
            let Some((away, p, t, w)) = met.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)) else { return Ok(Value::Null) };
            let mut told = w.fitted.describe(p);
            told["away"] = json!(away);
            told["tile"] = json!([t.0, t.1]);
            // which of the blocked places it is, so that it can be allowed again
            told["blocked"] = json!(w.blocked.iter().find(|b| w.fitted.find(**b) == Some(p)));
            return Ok(told);
        }
        let paths = self.paths(LEVELS, "zbn")?;
        let read: Vec<(&String, Collision, Vec<collision::Found>)> = offsets
            .par_iter()
            .filter_map(|o| {
                let path = paths.get(o).filter(|p| !p.contains(ROUGH))?;
                let c = Collision::read(self.file(path).ok()?.to_vec()).ok()?;
                let met = c.hits(from, along, FAR);
                (!met.is_empty()).then_some((path, c, met))
            })
            .collect();
        let mut met: Vec<(&String, &Collision, &collision::Found)> = read.iter().flat_map(|(p, c, met)| met.iter().map(move |f| (*p, c, f))).collect();
        met.sort_by(|a, b| a.2.away.total_cmp(&b.2.away));
        let twin = |p: &str| p.rsplit('/').next().unwrap_or(p).replacen("hi@", "", 1);
        let Some((nearest, name)) = met.first().map(|m| (m.2.away, twin(m.0))) else { return Ok(Value::Null) };
        let layers: Vec<Value> = met
            .into_iter()
            .filter(|m| m.2.away < nearest + SAME_WALL && twin(m.0) == name)
            .map(|(path, c, f)| {
                let some = |level: bool| {
                    let all = c.together(f.part, f.surface, level);
                    let triangles: Vec<Triangle> = all.iter().flat_map(|i| c.triangles(f.part, *i)).collect();
                    let (lo, hi) = around(&triangles);
                    json!({ "runs": runs(&all), "surfaces": all.len(), "min": lo, "max": hi, "corners": triangles.iter().flatten().flatten().map(|v| *v as f32).collect::<Vec<f32>>() })
                };
                json!({
                    "away": f.away, "file": path, "part": f.part, "surface": f.surface, "place": std::array::from_fn::<f64, 3, _>(|k| from[k] + along[k] * f.away),
                    "kind": c.kind(f.part, f.surface), "material": format!("{:04x}", c.material(f.part, f.surface)),
                    "taken": self.taken(edits, path).get(&f.part).is_some_and(|t| t.contains(&f.surface)),
                    "level": some(true), "whole": some(false),
                })
            })
            .collect();
        Ok(json!({ "away": nearest, "layers": layers }))
    }

    /// Writes what the changes touch into a folder, a mod's. `known`: the files there that were written here before; any
    /// other is the user's own and stays.
    pub fn save(&self, edits: &Edits, out: &Path, known: &[String]) -> Result<Value> {
        // a change to collision alone needs nothing of where people walk, which takes minutes to find the first time
        let walking = edits.walks();
        let tiles = if walking { self.tiles()? } else { Arc::default() };
        let mut notes: Vec<String> = Vec::new();
        let mut files: Vec<(String, Vec<u8>)> = Vec::new();
        for thing in &edits.things {
            let stands = match self.stands(thing, edits) {
                Ok(s) => s,
                Err(e) => {
                    notes.push(format!("{} is left out of where people walk: {e:#}.", thing.name));
                    continue;
                }
            };
            if stands.is_none() {
                notes.push(if thing.gone {
                    format!("{}: the world's own collision is still where it stood. Take that out too, in the Collision layer, and people walk there.", thing.name)
                } else {
                    format!("{} has no collision of its own: people walk through it.", thing.name)
                });
            }
        }
        let mut changed = 0.0;
        for (t, w) in if walking { self.walked(edits, None)? } else { BTreeMap::new() } {
            let mut now = w.fitted;
            for place in &w.blocked {
                if now.block(*place).is_none() {
                    notes.push(format!("Nobody walks at {:.1}, {:.1}, {:.1} any more: there was nothing left to block.", place[0], place[1], place[2]));
                }
            }
            notes.extend(w.notes);
            changed += now.ground() - w.stock.ground();
            let (before, bytes) = (w.stock.write()?, now.write().with_context(|| tiles[&t].clone())?);
            if bytes != before {
                files.push((tiles[&t].clone(), bytes));
            }
        }
        let paths: BTreeSet<&String> = edits.collision.iter().map(|t| &t.file).collect();
        for path in paths {
            let mut c = Collision::read(self.file(path).with_context(|| path.clone())?.to_vec()).with_context(|| path.clone())?;
            for (part, these) in self.taken(edits, path) {
                if !c.remove(part, &these).with_context(|| path.clone())? {
                    let name = path.rsplit('/').next().unwrap_or(path);
                    notes.push(format!("{name}: so much collision is taken out there that the game would crash. A part of it stays as it was: take out less."));
                }
            }
            files.push((path.clone(), c.write()));
        }
        let mut written = Vec::new();
        for (path, bytes) in files {
            let at = out.join(path.split('/').collect::<PathBuf>());
            if at.exists() && !known.contains(&path) {
                notes.push(format!("The mod has its own {}: it is left as it is.", path.rsplit('/').next().unwrap_or(&path)));
                continue;
            }
            std::fs::create_dir_all(at.parent().context("no folder")?)?;
            std::fs::write(&at, bytes).with_context(|| at.display().to_string())?;
            written.push(path);
        }
        notes.sort();
        notes.dedup();
        Ok(json!({ "files": written, "notes": notes, "walkable": changed }))
    }
}

/// The sides of a box, three corners to a triangle.
fn box_sides((lo, hi): ([f64; 3], [f64; 3])) -> impl Iterator<Item = [f64; 3]> {
    const SIDES: [[usize; 4]; 6] = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
    SIDES.into_iter().flat_map(|s| [s[0], s[1], s[2], s[0], s[2], s[3]]).map(move |i| std::array::from_fn(|k| if i >> k & 1 > 0 { hi[k] } else { lo[k] }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_runs() {
        assert_eq!(tile_of("navmeshes.rpf/levels/americas/navmeshes/navmeshes4.rpf/navmesh[225][286].znv"), Some((225, 286)));
        assert_eq!(tile_of("navmeshes.rpf/levels/americas/navmeshes_swaps/a.rpf/navmesh[225][286].znv"), None);
        assert_eq!(runs(&BTreeSet::from([1, 2, 3, 7, 9, 10])), [[1, 3], [7, 1], [9, 2]]);
        let edits: Edits = serde_json::from_value(json!({ "collision": [{ "file": "a", "part": 2, "runs": [[4, 2], [9, 1]], "place": [1, 2, 3] }] })).unwrap();
        let game = Path::new("");
        assert_eq!(Layers { game, work: game, names: None }.taken(&edits, "a"), BTreeMap::from([(2, BTreeSet::from([4, 5, 9]))]));
    }

    /// Every tile of the game: VCS_GAME, VCS_WORK and VCS_NAMES; VCS_STEP takes each so manieth.
    #[test]
    #[ignore]
    fn all_tiles() {
        let of = |k: &str| std::env::var(k).map(PathBuf::from).unwrap();
        let (game, work) = (of("VCS_GAME"), of("VCS_WORK"));
        let layers = Layers { game: &game, work: &work, names: Some(of("VCS_NAMES")) };
        let step: usize = std::env::var("VCS_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
        let tiles = layers.tiles().unwrap();
        let mut all: Vec<&String> = tiles.values().collect();
        all.sort();
        let reader = layers.reader().unwrap();
        let archive = game.join(WALKING);
        let told: Vec<String> = all
            .par_iter()
            .step_by(step)
            .flat_map(|path| {
                let one = || -> Result<Vec<String>> {
                    let raw = toc::read(reader, &archive, inner(path)?.1)?;
                    let stock = Tile::read(raw.clone())?;
                    stock.check()?;
                    anyhow::ensure!(stock.clone().write()? == raw, "isn't the same");
                    let t = stock.triangles();
                    let Some((_, c, _)) = t.get(t.len() / 2) else { return Ok(vec!["nobody walks".to_string()]) };
                    let m: [f64; 3] = std::array::from_fn(|k| c.iter().map(|c| c[k]).sum::<f64>() / 3.0);
                    let at = |x: f64, y: f64, z: f64| [m[0] + x, m[1] + y, m[2] + z];
                    let wall: Vec<Triangle> = [[-1.0, -0.4], [1.0, -0.4], [1.0, 0.4], [-1.0, 0.4]].windows(2).flat_map(|w| [[at(w[0][0], w[0][1], 0.0), at(w[1][0], w[1][1], 0.0), at(w[1][0], w[1][1], 2.0)], [at(w[0][0], w[0][1], 0.0), at(w[1][0], w[1][1], 2.0), at(w[0][0], w[0][1], 2.0)]]).collect();
                    let mut now = stock.clone();
                    let done = now.add(&wall)?;
                    let back = Tile::read(now.write()?)?;
                    back.check()?;
                    anyhow::ensure!(done.polygons > 0 && (stock.ground() - back.ground() - done.area).abs() < 0.1, "cut {done:?} of {}", stock.ground() - back.ground());
                    let (was, is) = (stock.odd(), back.odd());
                    anyhow::ensure!(is.0 <= was.0 && is.1 <= was.1 && (is.2 == 0 || was.2 > 0), "{was:?} odd links, {is:?} now");
                    Ok(vec![if was == (0, 0, 0) { "cut" } else { "cut, odd ones too" }.to_string()])
                };
                one().unwrap_or_else(|e| vec![format!("{path}: {e:#}")])
            })
            .collect();
        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
        told.iter().for_each(|t| *n.entry(if t.len() < 20 { t } else { "wrong" }).or_default() += 1);
        told.iter().filter(|t| t.len() >= 20).take(20).for_each(|t| println!("{t}"));
        println!("{} tiles: {n:?}", told.len());
        assert!(!n.contains_key("wrong"));
    }
}
