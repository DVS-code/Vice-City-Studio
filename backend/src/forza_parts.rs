//! What a Forza car's zip holds beside the car as it is sold: the parts its upgrades change, and where a modified car
//! differs from the game's own (agents/UPGRADE-PARTS-CONVERSION.md).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Seek};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::forza::{Model, Scene, Shown};

/// A file of a zip, from its directory: nothing is unpacked for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Entry {
    pub size: u64,
    pub crc: u32,
}

pub trait Bytes: Read + Seek + Send {}
impl<T: Read + Seek + Send> Bytes for T {}
pub type Zip = zip::ZipArchive<Box<dyn Bytes>>;

fn is_scene(name: &str) -> bool {
    name.to_lowercase().ends_with(".carbin")
}

/// A car's zip. Mods come wrapped too: the zip in another one, as the only car in it.
pub fn open(path: &Path) -> Result<Zip> {
    let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    let mut zip: Zip = zip::ZipArchive::new(Box::new(std::io::BufReader::new(file)) as Box<dyn Bytes>).context("opening the zip")?;
    if !zip.file_names().any(is_scene) {
        let inner: Vec<String> = zip.file_names().filter(|n| n.to_lowercase().ends_with(".zip")).map(str::to_owned).collect();
        for name in inner {
            let f = zip.by_name(&name)?;
            ensure!(f.size() < 2 << 30, "{name} in it is too big");
            let mut b = Vec::new();
            f.take(2 << 30).read_to_end(&mut b)?;
            let Ok(x) = zip::ZipArchive::new(Box::new(std::io::Cursor::new(b)) as Box<dyn Bytes>) else { continue };
            if x.file_names().any(is_scene) {
                return Ok(x);
            }
        }
    }
    Ok(zip)
}

/// A car as its zip has it: the scene, and its files by their plain names (`scene/exterior/...`), whatever folder is on top.
pub struct Car {
    zip: Zip,
    names: HashMap<String, String>,
    /// what is in the zip, by the same names
    pub files: BTreeMap<String, Entry>,
    /// the scene's name without its ending: the car's own name, also when the zip was renamed
    pub name: String,
    pub scene: Scene,
}

impl Car {
    pub fn open(path: &Path) -> Result<Car> {
        let mut zip = open(path)?;
        let (full, scene) = scene(&mut zip).context("this zip isn't a Forza car")?;
        let full = plain(&full);
        let (top, name) = full.rsplit_once('/').map_or(("", full.as_str()), |x| x);
        let top = if top.is_empty() { String::new() } else { format!("{top}/") };
        let name = name.trim_end_matches(".carbin").to_owned();
        let own = |n: &str| plain(n).strip_prefix(&top).map(str::to_owned);
        let names = zip.file_names().filter_map(|n| Some((own(n)?, n.to_owned()))).collect();
        let files = files(&mut zip)?.into_iter().filter_map(|(n, e)| Some((own(&n)?, e))).collect();
        Ok(Car { zip, names, files, name, scene })
    }

    pub fn has(&self, name: &str) -> bool {
        self.names.contains_key(name)
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.names.keys()
    }

    pub fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        self.zip.by_name(self.names.get(name).with_context(|| format!("{name} is not in the zip"))?)?.read_to_end(&mut b)?;
        Ok(b)
    }
}

/// The file a model of the scene is in: `game:\\media\\cars\\x\\scene\\exterior\\hood_a.modelbin` as `scene/exterior/hood_a.modelbin`.
pub fn file_of(path: &str) -> Option<String> {
    let p = plain(path);
    p.find("/scene/").map(|i| p[i + 1..].to_owned())
}

/// A file's name without folders and ending.
pub fn short(path: &str) -> String {
    plain(path).rsplit('/').next().unwrap_or("").trim_end_matches(".modelbin").to_owned()
}

/// The zip's files by lower-case name with forward slashes.
pub fn files(zip: &mut Zip) -> Result<BTreeMap<String, Entry>> {
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i)?;
        if f.is_file() {
            out.insert(plain(f.name()), Entry { size: f.size(), crc: f.crc32() });
        }
    }
    Ok(out)
}

pub fn plain(name: &str) -> String {
    name.to_lowercase().replace('\\', "/")
}

/// The main scene of the car: the one with the shortest name, as `forza::car` picks it.
pub fn scene(zip: &mut Zip) -> Result<(String, Scene)> {
    let name = zip.file_names().filter(|n| n.to_lowercase().ends_with(".carbin")).min_by_key(|n| (n.len(), n.to_lowercase())).context("there is no .carbin in it")?.to_owned();
    let mut b = Vec::new();
    zip.by_name(&name)?.read_to_end(&mut b)?;
    Ok((name, Scene::read(&b).context("reading the car's scene")?))
}

/// Everything a car's zip says of its parts, for studying them.
pub fn inventory(path: &Path) -> Result<Value> {
    let mut zip = open(path)?;
    let files: BTreeMap<String, Value> = files(&mut zip)?.into_iter().map(|(n, e)| (n, json!([e.size, format!("{:08x}", e.crc)]))).collect();
    let (name, s) = match scene(&mut zip) {
        Ok(s) => s,
        Err(e) => return Ok(json!({ "file": path, "files": files, "problem": format!("{e:#}") })),
    };
    let mut scenes = HashMap::new();
    for n in zip.file_names().filter(|n| n.to_lowercase().ends_with(".carbin")) {
        *scenes.entry(plain(n)).or_insert(0) += 1;
    }
    Ok(json!({
        "file": path,
        "files": files,
        "scene": name,
        "scenes": scenes.keys().collect::<Vec<_>>(),
        "ordinal": s.ordinal,
        "parts": s.parts.iter().map(|(part, list)| json!({ "part": part, "upgrades": list.iter().map(|u| json!([u.id, u.level, u.stock, u.body])).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "models": s.models.iter().map(|m| json!({ "part": m.part, "ids": m.upgrades, "path": m.path, "detail": m.detail, "assembly": m.assembly, "bone": m.bone, "ao": m.ao.iter().map(|a| json!([a.path, a.part, a.id])).collect::<Vec<_>>(), "materials": m.materials, "matrix": m.matrix })).collect::<Vec<_>>(),
    }))
}

/// How a modified car's copy of a model differs from the game's, as far as it can be seen.
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Change {
    /// meshes of another shape, or that the other doesn't have
    pub shape: usize,
    /// the same mesh in another place
    pub moved: usize,
    /// taken off: no size, put metres away, or gone from the file
    pub hidden: usize,
    /// only its paint, pictures or material are others
    pub material: usize,
}

impl Change {
    /// It looks another on the car, whatever it is painted with.
    pub fn visible(&self) -> bool {
        self.shape + self.moved + self.hidden > 0
    }
}

/// Meshes as the tools save them again are up to half a millimetre off (bones rounded to three places, positions to
/// 16 bits), so a place is the same within this.
const NEAR: f32 = 0.002;

/// Compares two copies of a model, mesh by mesh: those that match in triangles, box and middle first, then by triangles
/// and box size for those that were only moved.
pub fn compare(now: &[u8], was: &[u8]) -> Result<Change> {
    let (now, was) = (crate::forza::pieces(now)?, crate::forza::pieces(was)?);
    let near = |a: &[f32; 3], b: &[f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < NEAR);
    let size = |p: &crate::forza::Piece| -> [f32; 3] { std::array::from_fn(|k| p.high[k] - p.low[k]) };
    let mut left: Vec<_> = now.iter().filter(|p| !p.hidden).collect();
    let mut out = Change::default();
    let mut other = Vec::new();
    for w in was.iter().filter(|p| !p.hidden) {
        let same = |n: &&crate::forza::Piece| n.triangles == w.triangles && near(&n.low, &w.low) && near(&n.high, &w.high) && near(&n.mean, &w.mean);
        // of several copies, the one with the same material
        match left.iter().position(|n| same(n) && n.material == w.material).or_else(|| left.iter().position(same)) {
            Some(i) => {
                let n = left.swap_remove(i);
                out.material += (n.material != w.material || n.made_of != w.made_of) as usize;
            }
            None => other.push(w),
        }
    }
    for w in other {
        match left.iter().position(|n| n.triangles == w.triangles && near(&size(n), &size(w))) {
            Some(i) => {
                left.swap_remove(i);
                out.moved += 1;
            }
            None => out.hidden += 1,
        }
    }
    // what is new in the file stands for as many of those that are gone from it
    out.shape = left.len();
    out.hidden = out.hidden.saturating_sub(out.shape);
    Ok(out)
}

// ---- which files are not the game's own ----

/// Size and checksum of every model and scene of the cars as the game has them, so that a modified file is told without the
/// game's zip (`forza-baseline` makes it): zlib over, for each car, its name (length, text), how many files, and for
/// each the CRC-32 of its name, its size and its CRC-32.
const BASELINE: &[u8] = include_bytes!("forza_stock.bin");

fn counts(name: &str) -> bool {
    name.ends_with(".modelbin") || name.ends_with(".carbin")
}

/// Makes the baseline out of the game's own zips.
pub fn baseline(zips: &[String]) -> Result<Vec<u8>> {
    use rayon::prelude::*;
    let one = |z: &String| -> Result<(String, Vec<(u32, Entry)>)> {
        let c = Car::open(Path::new(z)).with_context(|| z.clone())?;
        let files = c.files.iter().filter(|f| counts(f.0)).map(|(n, e)| (crc32fast::hash(n.as_bytes()), *e)).collect();
        Ok((c.name, files))
    };
    let cars: BTreeMap<String, Vec<(u32, Entry)>> = zips.par_iter().map(one).collect::<Result<_>>()?;
    let mut b = Vec::new();
    for (name, mut files) in cars {
        files.sort_by_key(|f| f.0);
        ensure!(files.windows(2).all(|w| w[0].0 != w[1].0), "{name}: two names with one checksum");
        b.push(u8::try_from(name.len())?);
        b.extend(name.as_bytes());
        b.extend(u32::try_from(files.len())?.to_le_bytes());
        for (n, e) in files {
            b.extend([n, u32::try_from(e.size)?, e.crc].into_iter().flat_map(u32::to_le_bytes));
        }
    }
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    std::io::Write::write_all(&mut z, &b)?;
    Ok(z.finish()?)
}

/// What the game has of the car `name`.
fn as_sold(name: &str) -> Result<Option<HashMap<u32, Entry>>> {
    let mut b = Vec::new();
    flate2::read::ZlibDecoder::new(BASELINE).read_to_end(&mut b).context("forza_stock.bin")?;
    let mut at = 0;
    let mut take = |n: usize| -> Result<Vec<u8>> {
        let x = b.get(at..at + n).context("forza_stock.bin")?.to_vec();
        at += n;
        Ok(x)
    };
    let u32_of = |x: &[u8]| u32::from_le_bytes(x.try_into().unwrap());
    while let Ok(n) = take(1) {
        let its = take(n[0] as usize)?;
        let count = u32_of(&take(4)?) as usize;
        let list = take(count * 12)?;
        if its == name.as_bytes() {
            return Ok(Some(list.chunks_exact(12).map(|x| (u32_of(&x[..4]), Entry { size: u32_of(&x[4..8]) as u64, crc: u32_of(&x[8..]) })).collect()));
        }
    }
    Ok(None)
}

/// What became of one model file of a modified car.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fate {
    /// the game has no file of that name
    Added,
    /// another shape, moved or hidden; or of another size, when there is nothing to compare it with
    Changed,
    /// the same shape in another paint or material
    Material,
    /// saved again by a tool, or another checksum with nothing to compare it with: it counts as the game's
    Touched,
}

impl Fate {
    fn name(self) -> &'static str {
        match self {
            Fate::Added => "added",
            Fate::Changed => "changed",
            Fate::Material => "material",
            Fate::Touched => "touched",
        }
    }
    /// It looks another than the game's.
    pub fn is_other(self) -> bool {
        matches!(self, Fate::Added | Fate::Changed)
    }
}

pub struct Found {
    /// the files that are not the game's
    pub files: BTreeMap<String, (Fate, Entry, Option<Entry>)>,
    /// what they were compared with
    pub by: &'static str,
}

/// Tells the modified files: by size and checksum, then by looking at those that differ, when the game's own zip is there.
pub fn detect(car: &mut Car, stock: Option<&mut Car>) -> Result<Found> {
    let sold = as_sold(&car.name)?;
    let own = |n: &str| sold.as_ref().and_then(|s| s.get(&crc32fast::hash(n.as_bytes())).copied());
    // the zip beside the game may be a mod itself: then it says nothing
    let stock = stock.filter(|s| s.name == car.name && (sold.is_none() || s.files.iter().filter(|f| counts(f.0)).all(|(n, e)| own(n) == Some(*e))));
    let by = if stock.is_some() { "the game's car" } else if sold.is_some() { "the list of sizes" } else { "" };
    let mut files = BTreeMap::new();
    let mut stock = stock;
    if by.is_empty() {
        return Ok(Found { files, by });
    }
    let mine: Vec<(String, Entry)> = car.files.iter().filter(|f| f.0.ends_with(".modelbin")).map(|(n, e)| (n.clone(), *e)).collect();
    for (n, e) in mine {
        let was = own(&n).or_else(|| stock.as_ref().and_then(|s| s.files.get(&n).copied()));
        let fate = match (was, stock.as_mut()) {
            (Some(w), _) if w == e => continue,
            (None, _) => Fate::Added,
            (Some(_), Some(s)) if s.has(&n) => match car.read(&n).and_then(|a| compare(&a, &s.read(&n)?)) {
                Ok(c) if c.visible() => Fate::Changed,
                Ok(c) if c.material > 0 => Fate::Material,
                Ok(_) => Fate::Touched,
                Err(_) => Fate::Changed,
            },
            (Some(w), _) => if w.size == e.size { Fate::Touched } else { Fate::Changed },
        };
        files.insert(n, (fate, e, was));
    }
    Ok(Found { files, by })
}

// ---- what one option of the game stands for ----

const NAMES: [(&str, &[&str]); 6] = [
    ("bonnet", &["hood", "bonnet"]),
    ("spoiler", &["wing", "spoiler", "aileron"]),
    ("bumper_f", &["bumperf", "bumper_f", "frontbumper", "bumper front", "front bumper"]),
    ("bumper_r", &["bumperr", "bumper_r", "rearbumper", "bumper rear", "rear bumper"]),
    ("skirts", &["skirt"]),
    ("rollcage", &["cage"]),
];

/// The part of the car a model belongs to: its group's, unless its name says one of the big ones, as modders put a hood into
/// the group of the roll cages. `None`: not one that is ever swapped (wheels, brakes, plates, the livery's copies).
pub fn kind_of(m: &Model) -> Option<&'static str> {
    let (name, assembly) = (short(&m.path), m.assembly.to_lowercase());
    if matches!(m.part, 4 | 8 | 10 | 11 | 38 | 39 | 43 | 44) || matches!(assembly.as_str(), "wheels" | "brakes" | "controlarm" | "interiorwindows" | "plate") || name.contains("livery") {
        return None;
    }
    let named = |whole: bool| NAMES.iter().find(|k| k.1.iter().any(|w| if whole { name.starts_with(w) } else { name.contains(w) })).map(|k| k.0);
    if m.upgrades.is_none() {
        return Some(if plain(&m.path).contains("/interior/") { "interior" } else if assembly.starts_with("engine") { "engine" } else { named(true).unwrap_or("body") });
    }
    // Forza takes the engine off with some hoods and bumpers; only a hood can bring one, with a blower through it
    if assembly.starts_with("engine") && !matches!(m.part, 2 | 36) {
        return Some("engine");
    }
    let own = match m.part {
        2 => return Some("body"),
        9 => "spoiler",
        34 => "bumper_f",
        35 => "bumper_r",
        36 => "bonnet",
        37 => "skirts",
        40 => return Some("seats"),
        41 => "rollcage",
        0 | 1 | 3 | 5 | 6 | 7 | 12..=33 | 45 => return Some("engine"),
        _ => return Some("other"),
    };
    Some(match named(false) {
        // "bumperfwing" is the bumper's
        Some("spoiler") if own != "rollcage" && named(true) != Some("spoiler") => own,
        Some(k) => k,
        None => own,
    })
}

fn is_engine(m: &Model) -> bool {
    m.assembly.to_lowercase().starts_with("engine")
}

/// Whether a model only goes with the part `kind` and isn't of it: the fenders that some cars have in the front bumper's group, the
/// body in the rear one's. Those must not fall off with it, or open with the hood.
pub fn is_loose(m: &Model, kind: &str) -> bool {
    let of: &[&str] = match kind {
        "bonnet" => &["hood"],
        "bumper_f" => &["bumperf", "primarylights"],
        "bumper_r" => &["bumperr", "plate", "plates", "secondarylights"],
        "spoiler" => &["trunk", "secondarylights", "windows", "interiorwindows"],
        _ => return false,
    };
    let name = short(&m.path);
    !of.contains(&m.assembly.to_lowercase().as_str()) && !NAMES.iter().any(|k| k.0 == kind && k.1.iter().any(|w| name.contains(w)))
}

/// A model in one of the two zips: the car's own, or the game's car it was made of.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Version {
    pub original: bool,
    pub shown: Shown,
}

/// One upgrade of one part of the car.
pub struct Upgrade {
    pub kind: &'static str,
    /// the game's option it is for; none: it can only be put on the car
    pub slot: Option<&'static str>,
    pub part: u32,
    pub id: i32,
    pub label: String,
    /// what it brings: with `hides`, all of the part that is another than the car's, else only what is put on top
    pub models: Vec<Version>,
    pub adds: Vec<Version>,
    /// what of the car goes for it
    pub replaces: Vec<Version>,
    /// the kinds of which the car's own part (`Upgrades::stock`) goes when it is put on: more than one for a body kit
    pub takes: Vec<&'static str>,
    /// the part as the game has it, of a car whose own was modified in place
    pub original: bool,
    pub modified: bool,
}

/// The parts with upgrades: what of the car as sold goes when one is chosen, by kind, and the upgrades.
#[derive(Default)]
pub struct Upgrades {
    pub stock: BTreeMap<&'static str, Vec<Version>>,
    pub list: Vec<Upgrade>,
}

/// Where the game has an option like it. What is only put on top can be a lip, canards, a diffuser or pipes.
fn slot_of(kind: &str, adds: &[String], only_more: bool, inside: bool) -> Option<&'static str> {
    let all = |words: &[&str]| only_more && !adds.is_empty() && adds.iter().all(|n| words.iter().any(|w| n.contains(w)));
    Some(match kind {
        "bumper_f" if all(&["splitter", "lip"]) => "splitter",
        "bumper_f" if all(&["canard"]) => "canards",
        "bumper_r" if all(&["diff"]) => "diffuser",
        "bumper_r" if all(&["exhaust", "muffler"]) => "exhaust",
        "bumper_f" => "bumper_f",
        "bumper_r" => "bumper_r",
        "bonnet" => "bonnet",
        "spoiler" => "spoiler",
        "skirts" => "skirt_splitter",
        // the group is the spare one of modders: parachutes, cameras and wheelie bars are no cages
        "rollcage" if inside || adds.iter().any(|n| n.contains("cage")) => "interior_rollcage",
        _ => return None,
    })
}

/// Finds the upgrades of a car. Its ids are taken as they are: any of them that its group lists and that shows something
/// else than the car as sold is an upgrade, in the order the scene has them; two that show the same are one.
pub fn upgrades(scene: &Scene, found: &Found, original: Option<&Scene>) -> Upgrades {
    let stock = scene.stock();
    let key = |s: &Scene, v: &Version| {
        let m = &s.models[v.shown.model];
        let file = file_of(&m.path).unwrap_or_else(|| plain(&m.path));
        let other = v.original && found.files.get(&file).is_some_and(|f| f.0.is_other());
        let at: Vec<i32> = m.matrix.iter().flatten().map(|x| (x * 500.0).round() as i32).collect();
        format!("{file}{at:?}{}{}", v.shown.level, if other { " as sold" } else { "" })
    };
    // what there is to see of each kind when the parts have these upgrades
    let state = |s: &Scene, ids: &HashMap<u32, i32>, orig: bool| -> BTreeMap<&'static str, BTreeMap<String, Version>> {
        let mut out: BTreeMap<_, BTreeMap<_, _>> = BTreeMap::new();
        for shown in s.shown(ids) {
            let v = Version { original: orig, shown };
            if let Some(k) = kind_of(&s.models[shown.model]) {
                out.entry(k).or_default().insert(key(s, &v), v);
            }
        }
        out
    };
    let nothing = BTreeMap::new();
    let base = state(scene, &stock, false);
    type Sets = BTreeMap<&'static str, BTreeMap<String, Version>>;
    struct One {
        kind: &'static str,
        part: u32,
        id: i32,
        its: Sets,
        original: bool,
    }
    let same = |a: &Sets, b: &Sets, kinds: &[&'static str]| kinds.iter().all(|k| a.get(k).unwrap_or(&nothing).keys().eq(b.get(k).unwrap_or(&nothing).keys()));
    // a lid or a bumper that only goes leaves a hole: the parts of a body kit that say so are the kit's, and others are for races.
    // A car without its wing is as it should be
    let whole = |kind: &str, its: &BTreeMap<String, Version>, b: &BTreeMap<String, Version>| {
        let named = |k: &String| NAMES.iter().any(|n| n.0 == kind && n.1.iter().any(|w| k.contains(w)));
        its.keys().any(|k| !b.contains_key(k)) || match kind {
            "spoiler" => b.keys().filter(|k| !its.contains_key(*k)).all(|k| named(k) || k.contains("light") || k.contains("glass") || k.contains("badge")),
            "rollcage" | "body" | "kit" => true,
            _ => its.keys().any(named),
        }
    };
    let mut all: Vec<One> = Vec::new();
    // the car's engine stays whatever hood is on it
    let engine: Vec<(String, Version)> = base.get("bonnet").into_iter().flatten().filter(|x| is_engine(&scene.models[x.1.shown.model])).map(|x| (x.0.clone(), *x.1)).collect();
    let sold = original;
    let mut add = |kind: &'static str, part: u32, id: i32, mut its: Sets, original: bool| {
        if let (true, Some(hood), Some(sold)) = (original, its.get_mut("bonnet"), sold) {
            hood.retain(|_, v| !is_engine(&sold.models[v.shown.model]));
        }
        if matches!(kind, "bonnet" | "kit") && !engine.is_empty() {
            its.entry("bonnet").or_default().extend(engine.iter().cloned());
        }
        let kinds: Vec<&'static str> = if kind == "kit" { base.keys().chain(its.keys()).copied().collect() } else { vec![kind] };
        if !same(&its, &base, &kinds) && !all.iter().any(|o| o.kind == kind && same(&o.its, &its, &kinds)) && kinds.iter().any(|k| whole(k, its.get(k).unwrap_or(&nothing), base.get(k).unwrap_or(&nothing))) {
            all.push(One { kind, part, id, its, original });
        }
    };
    let only = |mut all: Sets, kind: &'static str| -> Sets { [(kind, all.remove(kind).unwrap_or_default())].into() };
    if let Some(o) = original {
        let was = state(o, &o.stock(), true);
        for kind in base.keys().chain(was.keys()).copied().collect::<BTreeSet<_>>().into_iter().filter(|k| !matches!(*k, "interior" | "engine" | "seats" | "other" | "rollcage")) {
            add(kind, 0, 0, only(was.clone(), kind), true);
        }
    }
    // a body kit is an upgrade of the body with whatever else goes by its id
    for u in scene.parts.iter().filter(|p| p.0 == 2).flat_map(|p| &p.1).filter(|u| u.id != 0 && stock.get(&2) != Some(&u.id)) {
        let mut ids = stock.clone();
        ids.extend(scene.parts.iter().filter(|p| p.1.iter().any(|x| x.id == u.id)).map(|p| (p.0, u.id)));
        add("kit", 2, u.id, state(scene, &ids, false), false);
    }
    for (part, list) in scene.parts.iter().filter(|p| p.0 != 2) {
        let kinds: BTreeSet<&'static str> = scene.models.iter().filter(|m| m.part == *part && m.upgrades.is_some()).filter_map(kind_of).collect();
        // id 0 is where modders put what is not to be seen
        for u in list.iter().filter(|u| u.id != 0 && stock.get(part) != Some(&u.id)) {
            let mut ids = stock.clone();
            ids.insert(*part, u.id);
            let now = state(scene, &ids, false);
            for kind in &kinds {
                add(kind, *part, u.id, only(now.clone(), kind), false);
            }
        }
    }

    let mut out = Upgrades::default();
    // what stays whichever is chosen stays on the car
    let mut stays: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    let of = |o: &One| -> Vec<&'static str> { if o.kind == "kit" { base.keys().chain(o.its.keys()).copied().collect::<BTreeSet<_>>().into_iter().collect() } else { vec![o.kind] } };
    for o in &all {
        for kind in of(o) {
            let (b, its) = (base.get(kind).unwrap_or(&nothing), o.its.get(kind).unwrap_or(&nothing));
            if b.keys().any(|k| !its.contains_key(k)) {
                stays.entry(kind).or_insert_with(|| b.keys().cloned().collect()).retain(|k| its.contains_key(k));
            }
        }
    }
    for (kind, stays) in &stays {
        out.stock.insert(kind, base.get(kind).unwrap_or(&nothing).iter().filter(|x| !stays.contains(x.0)).map(|x| *x.1).collect());
    }
    for o in all {
        let model = |v: &Version| -> &Model { &if v.original { original.unwrap() } else { scene }.models[v.shown.model] };
        let (mut adds, mut replaces, mut models, mut takes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for kind in of(&o) {
            let (b, its) = (base.get(kind).unwrap_or(&nothing), o.its.get(kind).unwrap_or(&nothing));
            let goes: Vec<Version> = b.iter().filter(|x| !its.contains_key(x.0)).map(|x| *x.1).collect();
            let new = its.iter().filter(|x| !b.contains_key(x.0)).map(|x| *x.1);
            adds.extend(new.clone());
            if goes.is_empty() {
                models.extend(new);
            } else {
                models.extend(its.iter().filter(|x| !stays[kind].contains(x.0)).map(|x| *x.1));
                takes.push(kind);
            }
            replaces.extend(goes);
        }
        let mut names: Vec<String> = adds.iter().map(|v| short(&model(v).path)).collect();
        names.dedup();
        let inside = adds.iter().any(|v| plain(&model(v).path).contains("/interior/"));
        let modified = !o.original && adds.iter().any(|v| file_of(&model(v).path).and_then(|f| found.files.get(&f)).is_some_and(|f| f.0.is_other()));
        // the name of the biggest thing in it: the one of its own kind, else the shortest
        let own = |n: &&String| NAMES.iter().any(|k| k.0 == o.kind && k.1.iter().any(|w| n.contains(w)));
        let label = names.iter().filter(own).chain(names.iter()).find(|n| !n.ends_with("__slod")).or(names.first()).cloned().unwrap_or_default();
        out.list.push(Upgrade { kind: o.kind, slot: slot_of(o.kind, &names, replaces.is_empty(), inside), part: o.part, id: o.id, label, models, adds, replaces, takes, original: o.original, modified });
    }
    out
}

/// What is told of the car with it: its upgrades, and each modified file with what it replaces and the option it goes to.
pub fn report(car: &Car, original: Option<&Scene>, found: &Found, up: &Upgrades) -> Value {
    let scene = &car.scene;
    let model = |v: &Version| -> &Model { &if v.original { original.unwrap() } else { scene }.models[v.shown.model] };
    let tell = |m: &Model| json!({ "file": short(&m.path), "path": m.path, "ids": m.upgrades });
    let told = |list: &[Version]| list.iter().map(|v| tell(model(v))).collect::<Vec<_>>();
    let upgrades: Vec<Value> = up.list.iter().enumerate()
        .map(|(i, u)| json!({ "n": i, "kind": u.kind, "slot": u.slot, "part": u.part, "id": u.id, "label": u.label, "takes": u.takes, "original": u.original, "modified": u.modified, "adds": told(&u.adds), "replaces": told(&u.replaces) }))
        .collect();
    // a file the scene has more than once is told once, with all its ids
    let was = original.map(|o| o.models.iter().filter_map(|m| Some((file_of(&m.path)?, m))).collect::<HashMap<_, _>>()).unwrap_or_default();
    let modified: Vec<Value> = found.files.iter()
        .map(|(file, (fate, now, before))| {
            let its: Vec<&Model> = scene.models.iter().filter(|m| file_of(&m.path).as_deref() == Some(file)).collect();
            let ids: BTreeSet<i32> = its.iter().filter_map(|m| m.upgrades.as_ref()).flatten().copied().collect();
            let mine = |v: &&Version| !v.original && file_of(&model(v).path).as_deref() == Some(file);
            let of: Vec<&Upgrade> = up.list.iter().filter(|u| u.adds.iter().any(|v| mine(&v)) || u.original && u.replaces.iter().any(|v| mine(&v))).collect();
            let replaces: Vec<Value> = match (fate, was.get(file)) {
                (Fate::Added, _) => of.iter().flat_map(|u| if u.original { &u.adds } else { &u.replaces }).map(|v| tell(model(v))).fold(Vec::new(), |mut l, x| { if !l.contains(&x) { l.push(x) } l }),
                (_, Some(m)) => vec![tell(m)],
                _ => its.first().map(|m| tell(m)).into_iter().collect(),
            };
            json!({
                "file": file, "fate": fate.name(), "size": now.size, "was": before.map(|b| b.size),
                "inScene": !its.is_empty(), "part": its.first().map(|m| m.part), "ids": ids, "kind": its.first().and_then(|m| kind_of(m)),
                "replaces": replaces, "option": of.iter().find_map(|u| u.slot),
            })
        })
        .collect();
    // bodywork no option stands for was changed in place: what else was goes with it
    let panel = |f: &str| {
        let n = short(f);
        ["body", "fender", "quarter", "roof", "side", "platform", "rocker", "door", "trunk", "wide"].iter().any(|w| n.starts_with(w)) && !["handle", "jamb", "bay", "liner", "marker", "light", "glass", "badge", "hinge"].iter().any(|w| n.contains(w))
    };
    let worn = scene.shown(&scene.stock());
    let shell = worn.iter().map(|s| &scene.models[s.model]).any(|m| kind_of(m) == Some("body") && file_of(&m.path).is_some_and(|f| panel(&f) && found.files.get(&f).is_some_and(|x| x.0.is_other())));
    json!({ "car": car.name, "ordinal": scene.ordinal, "comparedWith": found.by, "shell": shell, "upgrades": upgrades, "modified": modified })
}

/// Compares every model that two zips both have and that differs in any way (`vehicle upgrade parts` survey): a line for
/// each with whether its size, its checksum and its looks differ.
pub fn survey(modified: &Path, stock: &Path) -> Result<Value> {
    let (mut a, mut b) = (open(modified)?, open(stock)?);
    let (x, y) = (files(&mut a)?, files(&mut b)?);
    // some are packed with a folder on top
    let top = if x.keys().any(|k| y.contains_key(k)) { String::new() } else { x.keys().next().and_then(|k| k.split_once('/')).map_or(String::new(), |t| format!("{}/", t.0)) };
    let mut rows = Vec::new();
    let mut same = 0;
    let names = |z: &Zip| -> HashMap<String, String> { z.file_names().map(|n| (plain(n), n.to_owned())).collect() };
    let (na, nb) = (names(&a), names(&b));
    for (full, e) in x.iter().filter(|e| e.0.ends_with(".modelbin")) {
        let name = full.strip_prefix(&top).unwrap_or(full);
        let Some(s) = y.get(name) else { continue };
        if e == s {
            same += 1;
            continue;
        }
        let read = |z: &mut Zip, n: &str| -> Result<Vec<u8>> {
            let mut v = Vec::new();
            z.by_name(n)?.read_to_end(&mut v)?;
            Ok(v)
        };
        let (m, t) = (read(&mut a, &na[full])?, read(&mut b, &nb[name])?);
        let c = compare(&m, &t);
        rows.push(match c {
            Ok(c) => json!([name, e.size != s.size, c.shape, c.moved, c.hidden, c.material]),
            Err(e) => json!([name, format!("{e:#}")]),
        });
    }
    Ok(json!({ "file": modified, "same": same, "changed": rows }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forza::Upgrade as Id;

    const CAR: &str = "game:\\media\\cars\\maz_rx7_92\\scene\\exterior\\";

    fn model(part: u32, ids: &[i32], file: &str) -> Model {
        let matrix = std::array::from_fn(|c| std::array::from_fn(|r| (c == r) as u8 as f32));
        let upgrades = (!ids.is_empty()).then(|| ids.to_vec());
        Model { part, upgrades, path: format!("{CAR}{file}.modelbin"), matrix, detail: 1, assembly: String::new(), bone: String::new(), ao: Vec::new(), materials: Vec::new() }
    }

    /// A car with two bonnets, a kit with a bumper and a bonnet of its own, canards on top of the bumper, a wing to take off
    /// and a hood a mod put among the roll cages; its ids are in no order.
    fn scene() -> Scene {
        let models = vec![
            model(2, &[1000, 1001], "body_a"),
            model(2, &[1100], "body_wide"),
            model(36, &[1000], "hood\\hood_a"),
            model(36, &[1007], "hood\\hood_b"),
            model(36, &[1003], "hood\\hood_b"),
            model(36, &[1100], "hood\\hood_kit"),
            model(34, &[1000, 1001], "bumper\\bumperf_a"),
            model(34, &[1001], "bumper\\canards_a"),
            model(34, &[1100], "bumper\\bumperf_kit"),
            model(9, &[1000], "wing\\wing_a"),
            model(41, &[1042], "cage\\hood_drag"),
            model(43, &[], "wheel_a"),
            model(0, &[], "mirror_a"),
        ];
        let ids = |part: u32, list: &[i32]| (part, list.iter().map(|&id| Id { id, level: 0, stock: id == 1000, body: -1 }).collect::<Vec<_>>());
        Scene { ordinal: 1, models, parts: vec![ids(2, &[1000, 1100]), ids(36, &[1000, 1007, 1003, 1100]), ids(34, &[1000, 1001, 1100]), ids(9, &[1000, 1005]), ids(41, &[1000, 1042])] }
    }

    #[test]
    fn a_cars_upgrades_are_found_by_their_ids() {
        let s = scene();
        let up = upgrades(&s, &Found { files: BTreeMap::new(), by: "" }, None);
        let of = |kind: &str| up.list.iter().filter(|u| u.kind == kind).collect::<Vec<_>>();
        let files = |l: &[Version]| l.iter().map(|v| short(&s.models[v.shown.model].path)).collect::<Vec<_>>();
        // the same bonnet under two ids is one, and the one of the roll cages' group is a bonnet
        let bonnets = of("bonnet");
        assert_eq!(bonnets.iter().map(|u| (u.part, u.id, u.label.as_str())).collect::<Vec<_>>(), [(36, 1007, "hood_b"), (36, 1100, "hood_kit"), (41, 1042, "hood_drag")]);
        assert_eq!((files(&bonnets[0].adds), files(&bonnets[0].replaces)), (vec!["hood_b".to_owned()], vec!["hood_a".to_owned()]));
        assert_eq!((bonnets[0].slot, &bonnets[0].takes[..]), (Some("bonnet"), &["bonnet"][..]));
        // put on top of the bumper, so nothing goes for it, and the game has canards
        let bumpers = of("bumper_f");
        assert_eq!((bumpers[0].id, bumpers[0].slot, bumpers[0].takes.len(), files(&bumpers[0].models)), (1001, Some("canards"), 0, vec!["canards_a".to_owned()]));
        assert_eq!((bumpers[1].id, bumpers[1].slot, files(&bumpers[1].replaces)), (1100, Some("bumper_f"), vec!["bumperf_a".to_owned()]));
        // a car without its wing
        let wing = of("spoiler");
        assert_eq!((wing.len(), wing[0].id, wing[0].adds.len(), files(&wing[0].replaces)), (1, 1005, 0, vec!["wing_a".to_owned()]));
        // the kit takes all that goes by its id
        let kit = of("kit");
        assert_eq!((kit.len(), kit[0].id, kit[0].slot), (1, 1100, None));
        let takes = |k: &str| kit[0].takes.contains(&k);
        assert!(takes("body") && takes("bonnet") && takes("bumper_f") && !takes("spoiler"), "{:?}", kit[0].takes);
        // what goes of the car, by kind
        assert_eq!(files(&up.stock["bonnet"]), ["hood_a"]);
        assert!(up.list.iter().all(|u| !u.modified && !u.original));
    }

    #[test]
    fn models_are_told_apart_by_group_and_name() {
        let kind = |part, ids: &[i32], file: &str| kind_of(&model(part, ids, file));
        assert_eq!(kind(34, &[1], "bumperfwing_a"), Some("bumper_f"));
        assert_eq!(kind(41, &[1], "wing_gt"), Some("spoiler"));
        assert_eq!(kind(41, &[1], "cage_a"), Some("rollcage"));
        assert_eq!(kind(35, &[1], "diffuser_a"), Some("bumper_r"));
        assert_eq!(kind(0, &[], "hood_a"), Some("bonnet"));
        assert_eq!(kind(0, &[], "roof_a"), Some("body"));
        assert_eq!(kind(43, &[1], "rim_a"), None);
        assert_eq!(kind(2, &[1], "livery_a"), None);
    }

    /// Forza takes the engine off with some hoods, and has fenders in the bumper's group: the engine stays on the car, and
    /// the fenders go with the bumper without being of it.
    #[test]
    fn a_hood_does_not_take_the_engine_along() {
        let of = |assembly: &str, m: Model| Model { assembly: assembly.into(), ..m };
        let mut s = scene();
        s.models.push(of("Engine", model(36, &[1000], "engine\\engine_a")));
        s.models.push(of("Engine", model(36, &[1007, 1003], "engine\\engine_sc")));
        let up = upgrades(&s, &Found { files: BTreeMap::new(), by: "" }, None);
        let files = |l: &[Version]| l.iter().map(|v| short(&s.models[v.shown.model].path)).collect::<Vec<_>>();
        assert_eq!(files(&up.stock["bonnet"]), ["hood_a"]);
        let hoods: Vec<&Upgrade> = up.list.iter().filter(|u| u.kind == "bonnet" && u.part == 36).collect();
        assert!(hoods.iter().all(|u| files(&u.replaces) == ["hood_a"] && !files(&u.models).contains(&"engine_a".to_owned())));
        // a blower that comes with the hood is the hood's
        assert!(files(&hoods[0].models).contains(&"engine_sc".to_owned()));

        assert_eq!(kind_of(&of("Engine", model(34, &[1], "enginebay_b"))), Some("engine"));
        let loose = |assembly: &str, file: &str, kind: &str| is_loose(&of(assembly, model(34, &[1], file)), kind);
        assert!(loose("Fenders", "fenders_a", "bumper_f") && loose("Platform", "body_a", "bumper_r") && loose("Roof", "roof_a", "bonnet"));
        assert!(!loose("BumperF", "grille_a", "bumper_f") && !loose("Platform", "hood_mine", "bonnet") && !loose("Platform", "body_b", "skirts"));
    }

    /// The list of sizes has every car of the game, and tells a file that isn't the game's from one that is.
    #[test]
    fn a_modified_file_is_told_by_the_list_of_sizes() {
        let sold = as_sold("maz_rx7_92").unwrap().expect("the car is in the list");
        assert!(as_sold("not_a_car").unwrap().is_none());
        let name = |f: &str| format!("scene/exterior/hood/{f}.modelbin");
        let own = sold[&crc32fast::hash(name("hood_a").as_bytes())];
        let mut empty = std::io::Cursor::new(Vec::new());
        zip::ZipWriter::new(&mut empty).finish().unwrap();
        let mut car = Car {
            zip: zip::ZipArchive::new(Box::new(empty) as Box<dyn Bytes>).unwrap(),
            names: HashMap::new(),
            files: [(name("hood_a"), own), (name("hood_mine"), own)].into(),
            name: "maz_rx7_92".into(),
            scene: scene(),
        };
        let mut fate = |size: u64, crc: u32| {
            car.files.insert(name("hood_a"), Entry { size, crc });
            let f = detect(&mut car, None).unwrap();
            assert_eq!(f.by, "the list of sizes");
            assert_eq!(f.files[&name("hood_mine")].0, Fate::Added);
            f.files.get(&name("hood_a")).map(|f| f.0)
        };
        assert_eq!(fate(own.size, own.crc), None);
        assert_eq!(fate(own.size + 1, own.crc), Some(Fate::Changed));
        assert_eq!(fate(own.size, own.crc ^ 1), Some(Fate::Touched));
        // of a car the game hasn't got nothing is said
        car.name = "not_a_car".into();
        let f = detect(&mut car, None).unwrap();
        assert!(f.by.is_empty() && f.files.is_empty());
    }
}
