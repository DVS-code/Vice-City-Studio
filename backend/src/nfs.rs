//! Need for Speed Unbound cars, from the packs of exported models people share: one `.fbx` a part, made into a glTF
//! the Car Converter takes.
//!
//! The parts are named `car_<make>_<model>_<year>[_<part>_set<X>[_alt<Y>]]_mesh.fbx`. The one without a part is the
//! car's shell; set A without an alt is the part the car is sold with, the rest is the game's tuning shop. Each file has
//! its levels of detail as `..._lod0` to `_lod5`; a mesh is named after its material (`M_CarPaint_Max`), and there are
//! no materials. Metres, y up, the front at +z, in the car's place; only what turns on an axle or a hinge of its own
//! (wheels, pop-up lamps, spoilers that come out) lies around the origin, and where it belongs isn't in the files.
//!
//! In the shell every vertex hangs on one bone, `PART_n`: the body, then the fixed windows, the cabin, the steering
//! wheel, and each door with its window. After every window comes the smashed one.
//!
//! Read off `references/Models/NFS Unbound.zip`, whose cars are in a `.zip` of their own inside it.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use crate::car_convert::{Group, bbox, smooth_normals, to_game, write_glb};
use crate::motion::{Record, records};

type V3 = [f32; 3];
type Box3 = (V3, V3);

// ---- the pack ----

/// A stored file inside another, read where it is.
struct Window {
    file: std::fs::File,
    start: u64,
    len: u64,
    at: u64,
}

impl Read for Window {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (buf.len() as u64).min(self.len.saturating_sub(self.at)) as usize;
        self.file.seek(SeekFrom::Start(self.start + self.at))?;
        let n = self.file.read(&mut buf[..n])?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Window {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to {
            SeekFrom::Start(v) => Some(v),
            SeekFrom::End(v) => self.len.checked_add_signed(v),
            SeekFrom::Current(v) => self.at.checked_add_signed(v),
        };
        self.at = at.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

trait Source: Read + Seek {}
impl<T: Read + Seek> Source for T {}

type Zip = zip::ZipArchive<std::io::BufReader<Box<dyn Source>>>;

enum Store {
    Zip(Box<Zip>),
    Folder,
}

/// A packed zip inside the pack is unpacked in memory to look into it: up to this size.
const IN_MEMORY: u64 = 1 << 30;

fn open_zip(from: Box<dyn Source>) -> Result<Zip> {
    Ok(zip::ZipArchive::new(std::io::BufReader::new(from))?)
}

impl Store {
    fn read(&mut self, name: &str) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        match self {
            Store::Zip(z) => z.by_name(name)?.take(IN_MEMORY).read_to_end(&mut out)?,
            Store::Folder => return Ok(std::fs::read(name)?),
        };
        Ok(out)
    }
}

/// A car's files: by part (`""` the shell, `hood_seta`), their names in the store.
type Files = BTreeMap<String, String>;

/// `car_bmw_m3e46_2003_hood_seta_mesh.fbx`: the car and the part.
fn part_of(file: &str) -> Option<(String, String)> {
    let name = file.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let name = name.strip_prefix("car_")?.strip_suffix("_mesh.fbx")?;
    let words: Vec<&str> = name.split('_').collect();
    let year = words.iter().position(|w| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit()))?;
    (year >= 2).then(|| (words[..=year].join("_"), words[year + 1..].join("_")))
}

fn sort_out(names: impl Iterator<Item = String>) -> BTreeMap<String, Files> {
    let mut cars: BTreeMap<String, Files> = BTreeMap::new();
    for n in names {
        if let Some((car, part)) = part_of(&n) {
            cars.entry(car).or_default().insert(part, n);
        }
    }
    cars
}

/// The stores of a pack that have cars, until `enough` says to look no further. `path`: the pack, a `.zip` of cars, or
/// an unpacked `.fbx`, which stands for the folder it is in.
fn stores(path: &Path, enough: impl Fn(&BTreeMap<String, Files>) -> bool) -> Result<Vec<(Store, BTreeMap<String, Files>)>> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fbx")) {
        let folder = path.parent().unwrap_or(Path::new(""));
        let files = std::fs::read_dir(folder).with_context(|| format!("reading {}", folder.display()))?;
        return Ok(vec![(Store::Folder, sort_out(files.flatten().map(|f| f.path().to_string_lossy().into_owned())))]);
    }
    let open = || std::fs::File::open(path).with_context(|| format!("opening {}", path.display()));
    let mut outer = open_zip(Box::new(open()?)).context("opening the zip")?;
    let mut inner = Vec::new();
    for i in 0..outer.len() {
        let f = outer.by_index_raw(i)?;
        if f.name().to_ascii_lowercase().ends_with(".zip") {
            inner.push((f.compression() != zip::CompressionMethod::Stored, f.size(), f.data_start(), i));
        }
    }
    let mut out = Vec::new();
    let own = sort_out(outer.file_names().map(str::to_owned));
    if !own.is_empty() {
        let done = enough(&own);
        out.push((Store::Zip(Box::new(open_zip(Box::new(open()?))?)), own));
        if done {
            return Ok(out);
        }
    }
    // the stored ones first: they cost nothing to look into
    inner.sort();
    for (packed, len, start, i) in inner {
        let zip = if !packed {
            open_zip(Box::new(Window { file: open()?, start, len, at: 0 }))
        } else if len <= IN_MEMORY {
            let mut all = Vec::new();
            outer.by_index(i)?.take(IN_MEMORY).read_to_end(&mut all)?;
            open_zip(Box::new(std::io::Cursor::new(all)))
        } else {
            continue;
        };
        let Ok(zip) = zip else { continue };
        let cars = sort_out(zip.file_names().map(str::to_owned));
        if !cars.is_empty() {
            let done = enough(&cars);
            out.push((Store::Zip(Box::new(zip)), cars));
            if done {
                break;
            }
        }
    }
    Ok(out)
}

/// Whether the files are a whole car: one with parts of its own, or one of the traffic, which is a single mesh. Open
/// and special versions are a shell only, for parts of the car they are made from.
fn whole(name: &str, f: &Files) -> bool {
    let has = |slot: &str| f.keys().any(|k| k.starts_with(slot));
    f.contains_key("") && (has("hood_set") && (has("fendersr_set") || has("bumperf_set")) || has("parked_") || has("newtraffic") || name.starts_with("generic_"))
}

/// `bmw_m3e46_2003`: "BMW M3e46 (2003)".
fn title(name: &str) -> String {
    let words: Vec<&str> = name.split('_').filter(|w| !w.is_empty()).collect();
    let capital = |w: &str| w.chars().take(1).flat_map(char::to_uppercase).chain(w.chars().skip(1)).collect::<String>();
    let Some((year, rest)) = words.split_last() else { return String::new() };
    let named: Vec<String> = rest
        .iter()
        .enumerate()
        .map(|(i, w)| match *w {
            "alfaromeo" => "Alfa Romeo".into(),
            "astonmartin" => "Aston Martin".into(),
            "landrover" => "Land Rover".into(),
            "rangerover" => "Range Rover".into(),
            "mercedesbenz" => "Mercedes-Benz".into(),
            "mclaren" => "McLaren".into(),
            "bmw" | "dmc" | "gmc" | "srt" if i == 0 => w.to_uppercase(),
            w => capital(w),
        })
        .collect();
    format!("{} ({year})", named.join(" "))
}

/// The whole cars of a pack.
pub fn cars(path: &Path) -> Result<Value> {
    let mut out: BTreeMap<String, Value> = BTreeMap::new();
    let (mut shells, mut any) = (0usize, false);
    for (_, cars) in stores(path, |_| false)? {
        for (name, files) in cars {
            any = true;
            if whole(&name, &files) {
                out.insert(name.clone(), json!({ "name": name, "title": title(&name), "files": files.len() }));
            } else {
                shells += 1;
            }
        }
    }
    ensure!(any, "there is no Need for Speed car in it (files named car_<make>_<model>_<year>_..._mesh.fbx)");
    Ok(json!({ "cars": out.into_values().collect::<Vec<_>>(), "shells": shells }))
}

// ---- the parts ----

#[derive(Clone, Default)]
struct Mesh {
    /// its material, `CarPaint_Trim_CarbonA`
    made_of: String,
    bone: usize,
    pos: Vec<V3>,
    nrm: Vec<V3>,
    idx: Vec<u32>,
}

impl Mesh {
    fn bounds(&self) -> Option<Box3> {
        bbox(self.idx.iter().map(|&i| &self.pos[i as usize]))
    }
    /// Its triangles `keep` says yes to, with the vertices they use.
    fn only(&self, mut keep: impl FnMut(&[u32]) -> bool) -> Mesh {
        let mut to: HashMap<u32, u32> = HashMap::new();
        let mut m = Mesh { made_of: self.made_of.clone(), bone: self.bone, ..Default::default() };
        for t in self.idx.chunks_exact(3).filter(|t| keep(t)) {
            for &i in t {
                let n = *to.entry(i).or_insert_with(|| {
                    m.pos.push(self.pos[i as usize]);
                    m.nrm.push(self.nrm[i as usize]);
                    m.pos.len() as u32 - 1
                });
                m.idx.push(n);
            }
        }
        m
    }
}

/// `M_CarPaint_Trim_CarbonA_Max`: its middle.
fn material_of(label: &str) -> String {
    let l = label.strip_prefix("M_").unwrap_or(label);
    ["_Max", "_Mid", "_Low"].iter().find_map(|e| l.strip_suffix(e)).unwrap_or(l).to_owned()
}

/// The meshes of the finest level in an `.fbx`, one for each bone they hang on.
fn meshes(b: &[u8]) -> Result<Vec<Mesh>> {
    let top = records(b, true)?;
    let part = |n: &str| top.iter().find(|r| r.name == n);
    let objects = part("Objects").context("the FBX file has no objects")?;
    let by: HashMap<i64, &Record> = objects.children.iter().map(|r| (r.id(), r)).collect();
    let mut above: HashMap<i64, Vec<&Record>> = HashMap::new();
    let mut below: HashMap<i64, Vec<&Record>> = HashMap::new();
    for c in part("Connections").into_iter().flat_map(|c| &c.children) {
        let end = |i: usize| c.props.get(i).and_then(|p| p.int()).and_then(|i| by.get(&i).copied());
        if let (Some(child), Some(parent)) = (end(1), end(2)) {
            above.entry(child.id()).or_default().push(parent);
            below.entry(parent.id()).or_default().push(child);
        }
    }
    let under = |r: &Record, kind: &'static str| below.get(&r.id()).into_iter().flatten().copied().filter(move |c| c.name == kind).collect::<Vec<_>>();
    let coarse = |r: &Record| r.label().to_ascii_lowercase().rsplit_once("_lod").is_some_and(|(_, n)| n != "0" && !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    let first = |r: Option<&Record>| r.and_then(|r| r.props.first()).map_or(String::new(), |p| p.text().to_owned());
    let mut out = Vec::new();
    for model in objects.children.iter().filter(|r| r.name == "Model") {
        if above.get(&model.id()).into_iter().flatten().any(|p| coarse(p)) {
            continue;
        }
        for g in under(model, "Geometry") {
            let (Some(v), Some(corners)) = (g.child("Vertices").and_then(|r| r.numbers()), g.child("PolygonVertexIndex").and_then(|r| r.whole())) else { continue };
            let pos: Vec<V3> = v.chunks_exact(3).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
            ensure!(pos.iter().flatten().all(|x| x.is_finite()), "a part has a corner nowhere");
            let mut idx: Vec<u32> = Vec::with_capacity(corners.len());
            let mut face: Vec<u32> = Vec::new();
            for &c in corners {
                // a polygon's last corner is written as its complement
                let i = if c < 0 { !c } else { c };
                ensure!((i as usize) < pos.len(), "a part asks for a corner that isn't there");
                face.push(i as u32);
                if c < 0 {
                    for k in 2..face.len() {
                        idx.extend([face[0], face[k - 1], face[k]]);
                    }
                    face.clear();
                }
            }
            let nrm = g
                .child("LayerElementNormal")
                .filter(|l| matches!(first(l.child("MappingInformationType")).as_str(), "ByVertice" | "ByVertex") && first(l.child("ReferenceInformationType")) == "Direct")
                .and_then(|l| l.child("Normals")?.numbers())
                .filter(|n| n.len() == v.len())
                .map(|n| n.chunks_exact(3).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect())
                .unwrap_or_else(|| smooth_normals(&pos, &idx));
            let mut bone = vec![0usize; pos.len()];
            for cluster in under(g, "Deformer").into_iter().flat_map(|skin| under(skin, "Deformer")) {
                let Some(n) = under(cluster, "Model").first().and_then(|l| l.label().strip_prefix("PART_")?.parse::<usize>().ok()) else { continue };
                for &i in cluster.child("Indexes").and_then(|r| r.whole()).into_iter().flatten() {
                    if let Some(b) = usize::try_from(i).ok().and_then(|i| bone.get_mut(i)) {
                        *b = n;
                    }
                }
            }
            let mut m = Mesh { made_of: material_of(&model.label()), bone: 0, pos, nrm, idx };
            face_out(&mut m);
            for n in m.idx.iter().step_by(3).map(|&i| bone[i as usize]).collect::<BTreeSet<_>>() {
                let mut one = m.only(|t| bone[t[0] as usize] == n);
                one.bone = n;
                out.push(one);
            }
        }
    }
    Ok(out)
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn minus(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Turns the triangles round where most of them face away from their normals.
fn face_out(m: &mut Mesh) {
    let facing: f32 = m
        .idx
        .chunks_exact(3)
        .map(|t| {
            let [a, b, c] = [0, 1, 2].map(|k| m.pos[t[k] as usize]);
            dot(cross(minus(b, a), minus(c, a)), m.nrm[t[0] as usize])
        })
        .sum();
    if facing < 0.0 {
        m.idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    }
}

fn bounds<'a>(m: impl IntoIterator<Item = &'a Mesh>) -> Option<Box3> {
    m.into_iter().filter_map(Mesh::bounds).reduce(|a, b| (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k]))))
}
fn middle(b: &Box3) -> V3 {
    std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0)
}

/// Whether a part lies around the origin, which is the middle of the car's floor, and so isn't in its place.
fn at_origin(b: &Box3) -> bool {
    let m = middle(b);
    m[0].abs() < 0.35 && m[2].abs() < 0.5 && b.0[1] < 0.02 && m[1] < 0.2 && b.1[2] - b.0[2] < 1.2
}

const CORNERS: [&str; 4] = ["LF", "RF", "LR", "RR"];

/// The shell by what its meshes move with. Smashed windows and a wheel at the origin are left out; the radius of the
/// latter is given. `boot`: where the boot lid is.
fn shell(all: Vec<Mesh>, boot: Option<Box3>) -> (Vec<(String, Mesh)>, Option<f32>) {
    let mut bones: BTreeMap<usize, Vec<Mesh>> = BTreeMap::new();
    for m in all {
        bones.entry(m.bone).or_default().push(m);
    }
    let mut wheel = None;
    let mut last: Option<Box3> = None;
    let mut kept: Vec<(Box3, bool, Vec<Mesh>)> = Vec::new();
    for list in bones.into_values() {
        let Some(b) = bounds(&list) else { continue };
        let has = |w: &str| list.iter().any(|m| m.made_of.contains(w));
        // the body has a lamp's or a window's rim of glass too
        let window = has("Glass_Window") && !has("Interior") && !has("Chassis") && !has("Engine");
        if at_origin(&b) {
            let (high, long) = (b.1[1] - b.0[1], b.1[2] - b.0[2]);
            if (high - long).abs() < high * 0.05 && high > 0.5 {
                wheel = Some(high / 2.0);
            }
            continue;
        }
        if window && last.is_some_and(|l| (0..3).all(|k| b.0[k] > l.0[k] - 0.04 && b.1[k] < l.1[k] + 0.04)) {
            last = None;
            continue;
        }
        last = window.then_some(b);
        kept.push((b, window, list));
    }
    // a cabin stored far behind its windscreen (the 2017 M5's): its front and its roof go to where the glass has them
    let cabin = |k: &(Box3, bool, Vec<Mesh>)| !k.1 && k.0.0[0] < 0.6 && k.0.1[0] > -0.6 && k.2.iter().any(|m| m.made_of.contains("Interior")) && !k.2.iter().any(|m| m.made_of.contains("Chassis"));
    let all_of = |which: &dyn Fn(&(Box3, bool, Vec<Mesh>)) -> bool| bounds(kept.iter().filter(|k| which(k)).flat_map(|k| &k.2));
    let moved = match (all_of(&cabin), all_of(&|k| k.1)) {
        (Some(c), Some(g)) if c.1[2] < g.1[2] - 1.0 => Some([0.0, g.1[1] - c.1[1], g.1[2] - 0.04 - c.1[2]]),
        _ => None,
    };
    if let Some(by) = moved {
        for k in kept.iter_mut().filter(|k| cabin(k)) {
            k.2.iter_mut().flat_map(|m| m.pos.iter_mut()).for_each(|p| *p = std::array::from_fn(|i| p[i] + by[i]));
            k.0 = (std::array::from_fn(|i| k.0.0[i] + by[i]), std::array::from_fn(|i| k.0.1[i] + by[i]));
        }
    }
    // the doors: the pieces on one side that are more than a window, the front one first
    let side = |b: &Box3| {
        if b.0[0] > 0.2 {
            Some(0)
        } else if b.1[0] < -0.2 {
            Some(1)
        } else {
            None
        }
    };
    let mut doors: Vec<(usize, Box3)> = kept.iter().filter(|(b, window, _)| !window && b.1[1] - b.0[1] > 0.35 && b.1[2] - b.0[2] > 0.5).filter_map(|(b, ..)| Some((side(b)?, *b))).collect();
    doors.sort_by(|a, b| b.1.1[2].total_cmp(&a.1.1[2]));
    let door = |b: &Box3| {
        let (s, z) = (side(b)?, middle(b)[2]);
        let k = doors.iter().filter(|d| d.0 == s).position(|d| z > d.1.0[2] && z < d.1.1[2])?;
        Some(format!("Door{}", CORNERS[s + 2 * k.min(1)]))
    };
    let mut out = Vec::new();
    for (b, window, list) in kept {
        let z = middle(&b)[2];
        let part = match door(&b) {
            Some(d) => d,
            None if window && z < 0.0 && boot.is_some_and(|l| z > l.0[2] && z < l.1[2]) => "Trunk".into(),
            None => "Body".into(),
        };
        out.extend(list.into_iter().map(|m| (part.clone(), m)));
    }
    (out, wheel)
}

/// What a mesh looks like, from its material's name; None for what is a picture on a flat patch, or the donor's own.
fn look(made_of: &str, slot: &str, front: bool) -> Option<&'static str> {
    let n = made_of.to_ascii_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["badge", "licenseplate", "trafficdriver"]) {
        return None;
    }
    if has(&["glassopaque_mirror"]) {
        return Some("Metal");
    }
    if has(&["windowsurround"]) {
        return Some("Plastic"); // the black rim printed on a window
    }
    if has(&["lglass", "lightglass", "lbucket", "lightbucket"]) || n == "light" || n.starts_with("light_") {
        let on = |slots: &[&str]| slots.iter().any(|s| slot.starts_with(s));
        let front = on(&["headlights", "bumperf"]) || front && !on(&["taillights", "boot", "bumperr"]);
        return Some(if front { "Headlight" } else { "Taillight" });
    }
    if has(&["glass"]) {
        return Some("Glass");
    }
    if has(&["carpaint"]) && !has(&["_trim"]) {
        return Some("Paint");
    }
    Some(if has(&["carpet"]) {
        "Carpet"
    } else if has(&["leather"]) {
        "Leather"
    } else if has(&["fabric", "alcantara", "suede", "cloth"]) {
        "Fabric"
    } else if has(&["interior"]) {
        "Interior"
    } else if has(&["carbon"]) {
        "Carbon"
    } else if has(&["rubber"]) {
        "Rubber"
    } else if has(&["chrome"]) && !has(&["black", "dark"]) {
        "Chrome"
    } else if has(&["nickel", "aluminum", "steel", "metal"]) && !has(&["black", "dark", "plastic"]) {
        "Metal"
    } else {
        "Plastic"
    })
}

/// A material's name in the converter's list: its look and the game's name for it.
fn named(part: &str, look: &str, made_of: &str, number: usize) -> String {
    // "grille" says where on the car something is, to the converter
    let words = made_of.to_ascii_lowercase().replace("carpaint_", "").replace("opaque_", "").replace("grille", "mesh");
    crate::fivem::material(part, look, &words, number)
}

// ---- the wheels ----

/// A wheel arch seen from the side: its circle, and how far out its edge is.
#[derive(Clone, Copy, Debug)]
struct Arch {
    z: f32,
    y: f32,
    r: f32,
    x: f32,
    /// how much of its edge is on the circle, 0 to 1
    round: f32,
}

const COLUMN: f32 = 0.005;

/// The front and the rear arch, from the lower edge of the bodywork on the left: of all of it, or of the paint alone
/// where a sill or a lip runs on below the arch; the rounder one.
fn arches(body: &[&Mesh]) -> Option<[Arch; 2]> {
    let paint: Vec<&Mesh> = body.iter().copied().filter(|m| look(&m.made_of, "", true) == Some("Paint")).collect();
    let found: Vec<[Option<Arch>; 2]> = [body, &paint].into_iter().flat_map(|of| [0.2, 0.28, 0.36, 0.1].map(|up| arches_of(of, up))).collect();
    let best = |k: usize| found.iter().filter_map(|f| f[k]).reduce(|a, b| if b.round > a.round + 0.1 { b } else { a });
    let mut two = [best(0)?, best(1)?];
    for k in 0..2 {
        if two[k].round < 0.3 && two[1 - k].round > 0.5 {
            (two[k].x, two[k].r) = (two[1 - k].x, two[1 - k].r);
        }
    }
    Some(two)
}

/// The arches as the runs where the lower edge is more than `up` above the sill.
fn arches_of(body: &[&Mesh], up: f32) -> [Option<Arch>; 2] {
    let none = [None; 2];
    let Some(all) = bounds(body.iter().copied()) else { return none };
    let (from, far) = (all.0[2], all.1[0] * 0.6);
    let n = ((all.1[2] - from) / COLUMN) as usize + 1;
    if n > 10_000 {
        return none;
    }
    let z_of = |i: usize| from + i as f32 * COLUMN;
    let mut low = vec![f32::MAX; n];
    for m in body {
        for t in m.idx.chunks_exact(3) {
            let p = [0, 1, 2].map(|k| m.pos[t[k] as usize]);
            if p.iter().any(|p| p[0] < far) {
                continue;
            }
            for (a, b) in [(p[0], p[1]), (p[1], p[2]), (p[2], p[0])] {
                let (a, b) = if a[2] <= b[2] { (a, b) } else { (b, a) };
                let (i, j) = (((a[2] - from) / COLUMN).ceil() as usize, ((b[2] - from) / COLUMN) as usize);
                for c in i..(j + 1).min(n) {
                    let f = ((z_of(c) - a[2]) / (b[2] - a[2]).max(1e-6)).clamp(0.0, 1.0);
                    low[c] = low[c].min(a[1] + (b[1] - a[1]) * f);
                }
            }
        }
    }
    let mut floor: Vec<f32> = low.iter().copied().filter(|l| *l < f32::MAX).collect();
    floor.sort_by(f32::total_cmp);
    let Some(sill) = floor.get(floor.len() / 4).map(|f| f + up) else { return none };
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for i in 0..=n {
        match (low.get(i).is_some_and(|l| *l > sill), start) {
            (true, None) => start = Some(i),
            (false, Some(a)) => {
                runs.push((a, i));
                start = None;
            }
            _ => {}
        }
    }
    runs.retain(|r| r.0 > 0 && r.1 < n && (0.4..1.5).contains(&((r.1 - r.0) as f32 * COLUMN)));
    let half = (all.0[2] + all.1[2]) / 2.0;
    [true, false].map(|front| {
        let run = runs.iter().filter(|r| (z_of((r.0 + r.1) / 2) > half) == front).max_by_key(|r| r.1 - r.0)?;
        let (z, y, r, round) = circle((run.0..run.1).filter(|&i| low[i] < f32::MAX).map(|i| [z_of(i), low[i]]).collect())?;
        let between = z > z_of(run.0) && z < z_of(run.1);
        // not round at all: the middle of the opening
        let (z, round) = if between && (0.25..0.7).contains(&r) { (z, round) } else { (z_of((run.0 + run.1) / 2), 0.0) };
        let on_edge = |p: &&V3| p[0] > far && (p[2] - z).abs() < 0.3 && (low[(((p[2] - from) / COLUMN) as usize).min(n - 1)] - p[1]).abs() < 0.05;
        let mut out: Vec<f32> = body.iter().flat_map(|m| m.pos.iter()).filter(on_edge).map(|p| p[0]).collect();
        out.sort_by(f32::total_cmp);
        Some(Arch { z, y, r, x: *out.get(out.len() * 9 / 10)?, round })
    })
}

/// The circle through most of the points, by least squares; those off it are left out in turn. Its middle, its radius
/// and the share of the points on it.
fn circle(mut pts: Vec<[f32; 2]>) -> Option<(f32, f32, f32, f32)> {
    let given = pts.clone();
    let mut best = None;
    for off in [0.04, 0.02, 0.012, 0.0] {
        if pts.len() < 12 {
            return best;
        }
        // x² + y² = a x + b y + c, around their middle
        let n = pts.len() as f64;
        let mean: [f64; 2] = std::array::from_fn(|k| pts.iter().map(|p| p[k] as f64).sum::<f64>() / n);
        let mut m = [[0f64; 4]; 3];
        for p in &pts {
            let row = [p[0] as f64 - mean[0], p[1] as f64 - mean[1], 1.0];
            let sq = row[0] * row[0] + row[1] * row[1];
            for i in 0..3 {
                for j in 0..3 {
                    m[i][j] += row[i] * row[j];
                }
                m[i][3] += row[i] * sq;
            }
        }
        for i in 0..3 {
            let top = (i..3).max_by(|&a, &b| m[a][i].abs().total_cmp(&m[b][i].abs())).unwrap();
            m.swap(i, top);
            if m[i][i].abs() < 1e-9 {
                return best;
            }
            let pivot = m[i];
            for (j, row) in m.iter_mut().enumerate().filter(|(j, _)| *j != i) {
                let f = row[i] / pivot[i];
                debug_assert!(j < 3);
                row.iter_mut().zip(pivot).for_each(|(v, p)| *v -= f * p);
            }
        }
        let [a, b, c] = [0, 1, 2].map(|i| m[i][3] / m[i][i]);
        let r = (c + a * a / 4.0 + b * b / 4.0).max(0.0).sqrt();
        let (x, y) = (a / 2.0 + mean[0], b / 2.0 + mean[1]);
        let by = |p: &[f32; 2]| (((p[0] as f64 - x).powi(2) + (p[1] as f64 - y).powi(2)).sqrt() - r).abs();
        best = Some((x as f32, y as f32, r as f32, given.iter().filter(|p| by(p) < 0.012).count() as f32 / given.len() as f32));
        let kept: Vec<[f32; 2]> = pts.iter().copied().filter(|p| by(p) < off).collect();
        if kept.len() * 2 > pts.len() {
            pts = kept;
        }
    }
    best
}

/// The tyre's radius: the wheel's that comes with the car, or the rim's with a tyre as high as the arch leaves room for.
fn tyre_radius(own: Option<f32>, rim: Option<f32>, arches: &[Arch; 2]) -> f32 {
    let room = (arches[0].r.min(arches[1].r) * 0.92).clamp(0.25, 0.6);
    match (own, rim) {
        (Some(w), _) => w,
        (None, Some(r)) => room.clamp(r + 0.05, (r * 1.45).max(r + 0.05)),
        _ => room,
    }
}

/// How high the axles are: the middle of the arches, where these are round and close around the tyre. Otherwise the
/// other axle's, or what most of the cars have: they stand 0.2 m below the origin.
fn axles(arches: &[Arch; 2], tyre: f32) -> [f32; 2] {
    let good = arches.map(|a| (a.round > 0.5 && a.r < tyre * 1.3).then(|| a.y.clamp(tyre - 0.32, tyre - 0.08)));
    [0, 1].map(|k| good[k].or(good[1 - k]).unwrap_or(tyre - 0.2))
}

// ---- the car ----

/// Slots that aren't taken: the wheels and what is behind them are the donor's, a wing mirror on the fender is the
/// tuning shop's, and the struts of a spoiler that comes out lie around the origin.
const NOT: [&str; 6] = ["wheel", "caliper", "suspension", "fendermirror", "spoilerpart", "bomb"];

/// The car's own part for each slot: set A, or its first one for the bodywork that would leave a hole.
fn stock(files: &Files) -> BTreeMap<&str, &String> {
    let mut sets: BTreeMap<&str, BTreeMap<&str, &String>> = BTreeMap::new();
    for (part, file) in files {
        if let Some((slot, set)) = part.split_once("_set").filter(|(_, set)| !set.contains('_')) {
            sets.entry(slot).or_default().insert(set, file);
        }
    }
    let glass = files.iter().filter(|(part, _)| part.ends_with("_glass")).map(|(part, file)| (part.as_str(), file));
    let needed = |slot: &str| matches!(slot, "bumperf" | "bumperr" | "hood" | "boot" | "fenderfl" | "fenderfr" | "fendersr" | "headlights" | "taillights" | "wheelfl" | "wheelrl");
    sets.into_iter().filter_map(|(slot, of)| Some((slot, *of.get("a").or_else(|| of.values().next().filter(|_| needed(slot)))?))).chain(glass).collect()
}

/// Takes the aerials out of `m`: thin, upright and reaching above `top`. The car's height would be theirs.
fn without_aerials(m: &Mesh, top: f32) -> Mesh {
    if m.bounds().is_none_or(|b| b.1[1] <= top) {
        return m.clone();
    }
    fn root(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    // pieces: what shares a corner, or has one in the same place
    let mut to: Vec<usize> = (0..m.pos.len()).collect();
    let mut join = |a: usize, b: usize| {
        let (a, b) = (root(&mut to, a), root(&mut to, b));
        to[b] = a;
    };
    let mut same: HashMap<[u32; 3], usize> = HashMap::new();
    for (i, p) in m.pos.iter().enumerate() {
        join(*same.entry(p.map(f32::to_bits)).or_insert(i), i);
    }
    for t in m.idx.chunks_exact(3) {
        join(t[0] as usize, t[1] as usize);
        join(t[0] as usize, t[2] as usize);
    }
    let mut pieces: HashMap<usize, Vec<V3>> = HashMap::new();
    for i in 0..m.pos.len() {
        pieces.entry(root(&mut to, i)).or_default().push(m.pos[i]);
    }
    let off = |q: &V3, lo: V3, up: V3| {
        let c = cross(minus(*q, lo), up);
        (dot(c, c) / dot(up, up)).sqrt()
    };
    // the foot and the tip of a mast: above its foot it is thin
    let mast = |p: &[V3]| {
        let by = |a: &&V3, b: &&V3| a[1].total_cmp(&b[1]);
        let (lo, hi) = (*p.iter().min_by(by)?, *p.iter().max_by(by)?);
        let up = minus(hi, lo);
        let thin = |q: &V3| off(q, lo, up) < if q[1] > lo[1] + up[1] * 0.4 { 0.03 } else { 0.15 };
        (hi[1] > top && up[1] > 0.12 && p.iter().all(thin)).then_some((lo, up))
    };
    let masts: Vec<(V3, V3)> = pieces.values().filter_map(|p| mast(p)).collect();
    let on_one = |p: &[V3]| masts.iter().any(|(lo, up)| p.iter().all(|q| off(q, *lo, *up) < 0.03));
    let thin: BTreeSet<usize> = pieces.iter().filter(|(_, p)| mast(p).is_some() || on_one(p)).map(|(i, _)| *i).collect();
    m.only(|t| !thin.contains(&root(&mut to, t[0] as usize)))
}

/// Reads the car `name` of the pack and writes it to `out` (.glb).
pub fn car(path: &Path, name: &str, out: &Path) -> Result<Value> {
    let all = stores(path, |cars| cars.contains_key(name))?;
    let (mut store, files) = all.into_iter().find_map(|(s, mut c)| Some((s, c.remove(name)?))).with_context(|| format!("there is no {name} in it"))?;
    let mut skipped: Vec<String> = Vec::new();
    let mut read: BTreeMap<&str, Vec<Mesh>> = BTreeMap::new();
    for (slot, file) in &stock(&files) {
        let wheel = matches!(*slot, "wheelfl" | "wheelrl");
        if !wheel && NOT.iter().any(|n| slot.starts_with(n)) {
            continue;
        }
        match store.read(file).and_then(|b| meshes(&b)) {
            // a single triangle holds the place of a part the car doesn't have
            Ok(m) if bounds(&m).is_none_or(|b| (0..3).all(|k| b.1[k] - b.0[k] < 0.03)) => {}
            Ok(m) if wheel || !slot.starts_with("animated") && !bounds(&m).is_some_and(|b| at_origin(&b) || b.0[1] < -0.35) => {
                read.insert(slot, m);
            }
            Ok(_) => skipped.push(format!("{slot}: it moves in the game, and where it belongs isn't in the files")),
            Err(e) => skipped.push(format!("{slot}: {e:#}")),
        }
    }
    let main = files.get("").context("its shell isn't in the pack")?;
    let main = store.read(main).and_then(|b| meshes(&b)).context("the car's shell")?;
    if main.iter().any(|m| m.made_of.starts_with("Traffic")) {
        read.clear(); // the traffic's is the whole car, and the parts would lie on top of it
    }
    let boot = read.get("boot").and_then(bounds);
    let (mut pieces, own_wheel) = shell(main, boot);
    // some of the traffic has its paint in the one picture it is all drawn with
    if !pieces.iter().any(|p| look(&p.1.made_of, "", true) == Some("Paint")) {
        pieces.iter_mut().filter(|p| p.1.made_of.contains("TrafficTexture")).for_each(|p| p.1.made_of = "TrafficCarpaint".into());
    }

    let rims: Vec<Mesh> = read.remove("wheelfl").unwrap_or_default();
    let rear_rims: Vec<Mesh> = read.remove("wheelrl").unwrap_or_else(|| rims.clone());
    let doors: [Option<Box3>; 2] = std::array::from_fn(|k| {
        let on = format!("Door{}", CORNERS[k]);
        bounds(pieces.iter().filter(|p| p.0 == on).map(|p| &p.1)).or_else(|| read.get(["doorl", "doorr"][k]).and_then(bounds))
    });
    for (slot, list) in &read {
        let Some(b) = bounds(list) else { continue };
        let z = middle(&b)[2];
        // the mirrors sit on the doors, a spoiler mostly on the boot
        let mirror = |k: usize| if doors[k].is_some_and(|d| z > d.0[2] && z < d.1[2] + 0.1) { format!("Door{}", CORNERS[k]) } else { "Body".into() };
        let part = match *slot {
            "mirrorl" | "mirrorbasel" => mirror(0),
            "mirrorr" | "mirrorbaser" => mirror(1),
            "spoiler" if boot.is_some_and(|l| z > l.0[2] - 0.1 && z < l.1[2]) => "Trunk".into(),
            s if s.starts_with("doorrl") => "DoorLR".into(),
            s if s.starts_with("doorrr") => "DoorRR".into(),
            s if s.starts_with("doorl") => "DoorLF".into(),
            s if s.starts_with("doorr") => "DoorRF".into(),
            s if s.starts_with("hood") => "Hood".into(),
            s if s.starts_with("boot") => "Trunk".into(),
            _ => String::from("Body"),
        };
        pieces.extend(list.iter().map(|m| (format!("{part}/{slot}"), m.clone())));
    }

    // an aerial is judged by the roof: the highest window, or the highest paint where that isn't the aerial's
    let count = |p: &[(String, Mesh)]| p.iter().map(|p| p.1.idx.len() / 3).sum::<usize>();
    let before = count(&pieces);
    if let Some(glass) = bounds(pieces.iter().map(|p| &p.1).filter(|m| m.made_of.contains("Glass_"))) {
        pieces.iter_mut().for_each(|(_, m)| *m = without_aerials(m, glass.1[1] + 0.1));
    }
    let aerials = before - count(&pieces);

    // the body from the outside, without the wheel wells
    let inside = |m: &Mesh| ["Chassis", "Engine", "Interior"].iter().any(|w| m.made_of.contains(w));
    let outside: Vec<&Mesh> = pieces.iter().filter(|(p, m)| !inside(m) && !p.ends_with("/exhausts")).map(|p| &p.1).collect();
    let arches = arches(&outside);

    let mut groups: BTreeMap<(String, String), Group> = BTreeMap::new();
    let mut numbers: BTreeMap<String, usize> = BTreeMap::new();
    let (mut left_out, mut painted) = (aerials, 0usize);
    for (at, m) in &pieces {
        let (part, slot) = at.split_once('/').unwrap_or((at, ""));
        let Some(b) = m.bounds() else { continue };
        let Some(look) = look(&m.made_of, slot, middle(&b)[2] > 0.0) else {
            left_out += m.idx.len() / 3;
            continue;
        };
        if look == "Paint" {
            painted += m.idx.len() / 3;
        }
        let next = numbers.len() + 1;
        let number = *numbers.entry(m.made_of.to_ascii_lowercase()).or_insert(next);
        let part = if look == "Interior" && part == "Body" { "Cabin" } else { part };
        let name = named(part, look, &m.made_of, number);
        let g = groups.entry((part.into(), name.clone())).or_insert_with(|| Group::new(part.into(), Some(name), crate::forza::colour(look)));
        add(g, m, |v| v, |v| v);
    }
    ensure!(painted > 0, "there is no painted bodywork in it");

    // the wheels: the car's rims in the middle of the arches, with a tyre around them
    let mut size = None;
    let rim = |m: &[Mesh]| bounds(m).map(|b| (b.1[1] - b.0[1]) / 2.0);
    if let Some(arches) = arches {
        let radius = tyre_radius(own_wheel, rim(&rims), &arches);
        let up = axles(&arches, radius);
        size = Some((radius, up));
        for (k, corner) in CORNERS.iter().enumerate() {
            let (a, right, rims) = (arches[k / 2], k % 2 == 1, if k < 2 { &rims } else { &rear_rims });
            let b = bounds(rims).unwrap_or(([-0.1; 3], [0.12; 3]));
            let wide = (b.1[0] - b.0[0]).clamp(0.18, 0.4);
            // just inside the arch; on the right turned round the up axis
            let x = a.x - 0.02;
            let y = up[k / 2];
            let place = |v: V3| if right { [-(v[0] + x), v[1] + y, a.z - v[2]] } else { [v[0] + x, v[1] + y, a.z + v[2]] };
            let turn = |v: V3| if right { [-v[0], v[1], -v[2]] } else { v };
            let part = format!("Wheel{corner}");
            let hole = rim(rims).filter(|r| *r < radius * 0.95).unwrap_or(radius * 0.72);
            let (pos, nrm, idx) = crate::forza::tyre(radius, hole, wide);
            let mut tyre = Mesh { pos, nrm, idx, ..Default::default() };
            face_out(&mut tyre);
            for (look, m, outer) in rims.iter().map(|m| ("Rim", m, b.1[0])).chain([("Tyre", &tyre, wide)]) {
                let g = groups.entry((part.clone(), look.into())).or_insert_with(|| Group::new(part.clone(), Some(look.into()), crate::forza::colour(look)));
                add(g, m, |v| place([v[0] - outer, v[1], v[2]]), turn);
            }
        }
    } else {
        skipped.push("the wheels: the arches couldn't be made out".into());
    }
    let groups: Vec<Group> = groups.into_values().collect();
    write_glb(out, &groups, "Vice City Studio (a Need for Speed car)")?;
    Ok(json!({
        "file": out,
        "name": name,
        "title": title(name),
        "taken": read.keys().collect::<Vec<_>>(),
        "triangles": groups.iter().map(|g| g.idx.len() / 3).sum::<usize>(),
        "leftOut": left_out,
        "aerials": aerials,
        "wheelRadius": size.map(|s| s.0),
        "axles": size.map(|s| s.1),
        "rimRadius": rim(&rims),
        "arches": arches.map(|a| a.map(|a| json!({ "along": a.z, "up": a.y, "radius": a.r, "out": a.x, "round": a.round }))),
        "skipped": skipped,
        "parts": groups.iter().map(|g| json!({ "part": g.name, "look": g.material, "triangles": g.idx.len() / 3 })).collect::<Vec<_>>(),
    }))
}

/// Adds a mesh to a group, moved by `place` and turned by `turn`.
fn add(g: &mut Group, m: &Mesh, place: impl Fn(V3) -> V3, turn: impl Fn(V3) -> V3) {
    let base = g.pos.len() as u32;
    g.pos.extend(m.pos.iter().map(|p| to_game(place(*p))));
    g.nrm.extend(m.nrm.iter().map(|n| to_game(turn(*n))));
    g.idx.extend(m.idx.iter().map(|i| i + base));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::motion::tests::{Rec, array, file, int, text};

    // ---- a small car ----

    /// A mesh of a test part: its material, its bone, its corners and its faces.
    type Piece = (&'static str, usize, Vec<V3>, Vec<Vec<i32>>);

    fn block(material: &'static str, bone: usize, lo: V3, hi: V3) -> Piece {
        let pos = (0..8).map(|i| std::array::from_fn(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] })).collect();
        let faces = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        (material, bone, pos, faces.map(|f| f.to_vec()).to_vec())
    }

    /// An `.fbx` as the packs have them: each mesh under `<name>_lod0`, and a coarse one under `_lod1`.
    fn fbx(pieces: &[Piece]) -> Vec<u8> {
        let model = |id: i64, name: &str, kind: &str| Rec("Model", vec![int(id), text(&format!("{name}\0\x01Model")), text(kind)], vec![]);
        let tie = |a: i64, b: i64| Rec("C", vec![text("OO"), int(a), int(b)], vec![]);
        let mut objects = vec![model(1, "car_lod0", "Null"), model(2, "car_lod1", "Null")];
        let mut ties = vec![tie(1, 0), tie(2, 0)];
        let coarse = block("Coarse", 0, [0.0; 3], [9.0; 3]);
        for (k, (material, bone, pos, faces)) in pieces.iter().chain([&coarse]).enumerate() {
            let id = 100 * (k as i64 + 1);
            let corners: Vec<i32> = faces.iter().flat_map(|f| f.iter().enumerate().map(|(i, &c)| if i + 1 == f.len() { !c } else { c })).collect();
            let doubles: Vec<u8> = pos.iter().flatten().flat_map(|v| (*v as f64).to_le_bytes()).collect();
            let ints = |v: &[i32]| array(b'i', v.len(), v.iter().flat_map(|v| v.to_le_bytes()).collect(), true);
            objects.push(model(id, &format!("M_{material}_Max"), "Mesh"));
            objects.push(Rec("Geometry", vec![int(id + 1), text("\0\x01Geometry"), text("Mesh")], vec![Rec("Vertices", vec![array(b'd', pos.len() * 3, doubles, true)], vec![]), Rec("PolygonVertexIndex", vec![ints(&corners)], vec![])]));
            objects.push(Rec("Deformer", vec![int(id + 2), text("\0\x01Deformer"), text("Skin")], vec![]));
            objects.push(Rec("Deformer", vec![int(id + 3), text("\0\x01SubDeformer"), text("Cluster")], vec![Rec("Indexes", vec![ints(&(0..pos.len() as i32).collect::<Vec<_>>())], vec![])]));
            objects.push(model(id + 4, &format!("PART_{bone}"), "LimbNode"));
            ties.extend([tie(id, if *material == "Coarse" { 2 } else { 1 }), tie(id + 1, id), tie(id + 2, id + 1), tie(id + 3, id + 2), tie(id + 4, id + 3)]);
        }
        file(7500, &[Rec("Objects", vec![], objects), Rec("Connections", vec![], ties)])
    }

    /// The left or right side of a car: a plate with two round arches, at z 1.3 and -1.3, 0.1 up and 0.35 in radius.
    fn flank(bone: usize, x: f32) -> Piece {
        let low = |z: f32| [1.3f32, -1.3].iter().map(|c| 0.35f32.powi(2) - (z - c).powi(2)).find(|d| *d > 0.0).map_or(0.0, |d| 0.1 + d.sqrt());
        let n = 800;
        let pos = (0..=n).flat_map(|i| {
            let z = -2.0 + 4.0 * i as f32 / n as f32;
            [[x, low(z), z], [x, 0.8, z]]
        });
        ("CarPaint", bone, pos.collect(), (0..n).map(|i| vec![2 * i, 2 * i + 2, 2 * i + 3, 2 * i + 1]).collect())
    }

    fn small_car() -> Vec<(&'static str, Vec<u8>)> {
        let shell = [
            flank(0, 0.9),
            flank(0, -0.9),
            block("Badge", 0, [-0.1, 0.5, 2.0], [0.1, 0.6, 2.01]),
            block("Chassis", 0, [-0.8, 0.0, -1.9], [0.8, 0.1, 1.9]),
            block("Glass_WindowFront", 1, [-0.6, 0.8, 0.2], [0.6, 1.2, 0.8]),
            block("Glass_WindowFront", 2, [-0.6, 0.8, 0.2], [0.6, 1.2, 0.8]),
            block("Interior", 3, [-0.6, 0.2, -1.0], [0.6, 0.7, 0.5]),
            block("CarPaint", 4, [0.8, 0.2, -0.5], [0.92, 0.8, 0.6]),
            block("Glass_WindowLeft", 5, [0.7, 0.8, -0.4], [0.75, 1.1, 0.5]),
            block("Glass_WindowLeft", 6, [0.7, 0.79, -0.4], [0.75, 1.1, 0.5]),
        ];
        vec![
            ("car_test_small_2001_mesh.fbx", fbx(&shell)),
            ("car_test_small_2001_hood_seta_mesh.fbx", fbx(&[block("CarPaint", 0, [-0.7, 0.75, 0.8], [0.7, 0.8, 1.9])])),
            ("car_test_small_2001_hood_setb_mesh.fbx", fbx(&[block("CarPaint", 0, [-0.7, 0.75, 0.8], [0.7, 2.8, 1.9])])),
            ("car_test_small_2001_bumperf_setc_mesh.fbx", fbx(&[block("CarPaint", 0, [-0.8, 0.3, 1.95], [0.8, 0.6, 2.1])])),
            ("car_test_small_2001_animatedlight_seta_mesh.fbx", fbx(&[block("LightGlass", 0, [-0.1, 0.0, -0.1], [0.1, 0.1, 0.1])])),
            ("car_test_small_2001_wheelfl_seta_mesh.fbx", fbx(&[block("Opaque_AluminumRough", 0, [-0.1, -0.22, -0.22], [0.12, 0.22, 0.22])])),
            ("car_test_open_2001_mesh.fbx", fbx(&shell[..1])),
        ]
    }

    fn zip_of(files: &[(&str, Vec<u8>)], how: zip::CompressionMethod) -> Vec<u8> {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, data) in files {
            z.start_file(*name, zip::write::SimpleFileOptions::default().compression_method(how)).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// A folder of a test's own, gone when it ends.
    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let at = std::env::temp_dir().join(format!("vcs-nfs-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&at).unwrap();
            Folder(at)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_say_the_car_and_the_part() {
        let of = |n: &str| part_of(n).map(|(a, b)| format!("{a}|{b}"));
        assert_eq!(of("CARS/Car_BMW_M3E46_2003_hood_setA_mesh.fbx").as_deref(), Some("bmw_m3e46_2003|hood_seta"));
        assert_eq!(of("car_generic_limousine_2010_mesh.fbx").as_deref(), Some("generic_limousine_2010|"));
        assert!(of("car_bmw_m3e46_hood_seta_mesh.fbx").is_none() && of("wheel_bbs_2003_mesh.fbx").is_none() && of("car_bmw_m3_2003.fbx").is_none());
        assert_eq!(title("mercedesbenz_amggt_2015"), "Mercedes-Benz Amggt (2015)");
        assert_eq!(title("bmw_m1_1981"), "BMW M1 (1981)");
    }

    #[test]
    fn the_parts_it_is_sold_with_are_taken() {
        let files: Files = ["", "hood_seta", "hood_seta_alta", "hood_setb", "bumperf_setc", "bumperf_setd", "spoiler_setb", "doorl_glass"].iter().map(|s| (s.to_string(), format!("f {s}"))).collect();
        let got: Vec<(&str, &str)> = stock(&files).into_iter().map(|(a, b)| (a, b.as_str())).collect();
        // no spoiler: the first one for sale isn't the car's
        assert_eq!(got, [("bumperf", "f bumperf_setc"), ("doorl_glass", "f doorl_glass"), ("hood", "f hood_seta")]);
    }

    #[test]
    fn the_finest_level_is_read_by_its_bones() {
        let m = meshes(&fbx(&[block("CarPaint", 0, [0.0; 3], [1.0; 3]), block("Glass_WindowRear", 7, [0.0; 3], [2.0; 3])])).unwrap();
        let got: Vec<(&str, usize, usize)> = m.iter().map(|m| (m.made_of.as_str(), m.bone, m.idx.len() / 3)).collect();
        assert_eq!(got, [("CarPaint", 0, 12), ("Glass_WindowRear", 7, 12)]);
        assert_eq!(m[1].bounds().unwrap().1, [2.0; 3]);
    }

    #[test]
    fn broken_parts_are_refused() {
        let whole = fbx(&[block("CarPaint", 0, [0.0; 3], [1.0; 3])]);
        for n in (0..whole.len()).step_by(11) {
            let _ = meshes(&whole[..n]);
        }
        for i in (27..whole.len()).step_by(3) {
            let mut b = whole.clone();
            b[i] ^= 0xff;
            let _ = meshes(&b);
        }
        assert!(meshes(&whole[..whole.len() / 2]).is_err());
        let mut far = block("CarPaint", 0, [0.0; 3], [1.0; 3]);
        far.3.push(vec![0, 1, 99]);
        assert!(meshes(&fbx(&[far])).err().unwrap().to_string().contains("isn't there"));
    }

    #[test]
    fn a_circle_is_found_among_other_points() {
        let mut pts: Vec<[f32; 2]> = (0..60).map(|i| (i as f32 * 3.0).to_radians()).map(|a| [1.3 + 0.35 * a.cos(), 0.1 + 0.35 * a.sin()]).collect();
        pts.extend((0..6).map(|i| [1.6 + i as f32 * 0.01, 0.3]));
        let (z, y, r, round) = circle(pts).unwrap();
        assert!((z - 1.3).abs() < 0.01 && (y - 0.1).abs() < 0.01 && (r - 0.35).abs() < 0.01 && round > 0.85, "{z} {y} {r} {round}");
        assert!(circle(vec![[0.0, 0.0]; 5]).is_none());
        // a straight line has none: no panic, and nothing that passes for round
        assert!(circle((0..50).map(|i| [i as f32 * 0.01, 0.0]).collect()).is_none_or(|c| c.2 > 1.0 || !c.2.is_finite()));
    }

    #[test]
    fn the_tyre_and_the_axles_follow_the_arches() {
        let a = |r: f32, y: f32, round: f32| Arch { z: 0.0, y, r, x: 0.8, round };
        let two = [a(0.36, 0.12, 0.9), a(0.36, 0.1, 0.9)];
        assert_eq!(tyre_radius(Some(0.31), Some(0.25), &two), 0.31);
        assert!((tyre_radius(None, Some(0.25), &two) - 0.36 * 0.92).abs() < 1e-5);
        // a small rim: no balloon
        assert!((tyre_radius(None, Some(0.18), &two) - 0.18 * 1.45).abs() < 1e-5);
        assert_eq!(axles(&two, 0.33), [0.12, 0.1]);
        // an arch that isn't round has the other's height, and 0.2 m where neither is
        assert_eq!(axles(&[a(0.36, 0.12, 0.9), a(0.36, 0.4, 0.1)], 0.33), [0.12, 0.12]);
        assert!(axles(&[a(0.36, 0.5, 0.1), a(0.36, 0.4, 0.1)], 0.33).iter().all(|y| (y - 0.13).abs() < 1e-5));
    }

    #[test]
    fn aerials_go_and_spoilers_stay() {
        let one = |p: Piece| meshes(&fbx(&[p])).unwrap().remove(0);
        let left = |p: Piece| without_aerials(&one(p), 1.2).idx.len() / 3;
        assert_eq!(left(block("Plastic", 0, [0.0, 1.0, 0.0], [0.01, 1.7, 0.01])), 0);
        assert_eq!(left(block("Plastic", 0, [-0.7, 1.0, -2.0], [0.7, 1.5, -1.8])), 12);
        // not above the roof
        assert_eq!(left(block("Plastic", 0, [0.0, 0.5, 0.0], [0.01, 1.1, 0.01])), 12);
    }

    #[test]
    fn a_cabin_left_behind_goes_under_its_glass() {
        let all = [block("CarPaint", 0, [-0.9, 0.0, -2.0], [0.9, 0.8, 2.0]), block("Glass_WindowFront", 1, [-0.6, 0.8, -1.0], [0.6, 1.2, 1.0]), block("Interior", 3, [-0.8, 0.0, -3.5], [0.8, 1.0, -0.5])];
        let (pieces, _) = shell(meshes(&fbx(&all)).unwrap(), None);
        let b = bounds(pieces.iter().map(|p| &p.1).filter(|m| m.made_of == "Interior")).unwrap();
        assert!((b.1[2] - 0.96).abs() < 1e-4 && (b.1[1] - 1.2).abs() < 1e-4 && (b.0[2] + 2.04).abs() < 1e-4, "{b:?}");
    }

    fn check(pack: &Path, out: &Path) {
        let list = cars(pack).unwrap();
        assert_eq!((list["cars"].as_array().unwrap().len(), list["shells"].as_u64()), (1, Some(1)));
        assert_eq!((list["cars"][0]["name"].as_str(), list["cars"][0]["title"].as_str()), (Some("test_small_2001"), Some("Test Small (2001)")));
        let v = car(pack, "test_small_2001", out).unwrap();
        let has = |part: &str, look: &str| v["parts"].as_array().unwrap().iter().filter(|p| p["part"] == part && p["look"].as_str().unwrap().starts_with(look)).map(|p| p["triangles"].as_u64().unwrap()).sum::<u64>();
        // the body's flanks and the bumper; one windscreen, not the smashed one too; the door with one window; hood A
        assert_eq!((has("Body", "Paint"), has("Body", "Glass"), has("DoorLF", "Paint"), has("DoorLF", "Glass"), has("Hood", "Paint")), (2 * 1600 + 12, 12, 12, 12, 12), "{v}");
        assert_eq!((has("Cabin", "Interior"), v["leftOut"].as_u64()), (12, Some(12)));
        assert!(v["skipped"].as_array().unwrap().len() == 1 && v["skipped"][0].as_str().unwrap().starts_with("animatedlight"), "{}", v["skipped"]);
        for (k, z) in [(0, 1.3), (1, -1.3)] {
            let a = |n: &str| v["arches"][k][n].as_f64().unwrap();
            assert!((a("along") - z).abs() < 0.01 && (a("up") - 0.1).abs() < 0.01 && (a("radius") - 0.35).abs() < 0.01 && a("round") > 0.9, "{}", v["arches"]);
        }
        // in the file: four wheels where the arches are, the right ones on the right, and the hood in front
        let (doc, data, _) = gltf::import(out).unwrap();
        let place = |name: &str| {
            let all = doc.nodes().filter(|n| n.name() == Some(name)).flat_map(|n| n.mesh()).flat_map(|m| m.primitives().collect::<Vec<_>>());
            let pos: Vec<V3> = all.flat_map(|p| p.reader(|b| Some(&data[b.index()])).read_positions().unwrap().collect::<Vec<_>>()).collect();
            middle(&bbox(pos.iter()).unwrap_or_else(|| panic!("no {name}")))
        };
        for (name, x, z) in [("WheelLF", 1.0, 1.3), ("WheelRF", -1.0, 1.3), ("WheelLR", 1.0, -1.3), ("WheelRR", -1.0, -1.3)] {
            let p = place(name);
            assert!(p[0] * x > 0.6 && (p[1] - 0.1).abs() < 0.01 && (p[2] - z).abs() < 0.01, "{name} {p:?}");
        }
        assert!(place("Hood")[2] > 1.0);
    }

    #[test]
    fn a_car_comes_out_of_a_folder_and_of_zips() {
        use zip::CompressionMethod::{Deflated, Stored};
        let dir = Folder::new("car");
        let files = small_car();
        for (name, data) in &files {
            std::fs::write(dir.0.join(name), data).unwrap();
        }
        let out = dir.0.join("out.glb");
        check(&dir.0.join(files[1].0), &out);
        let one = zip_of(&files, Deflated);
        let plain = dir.0.join("cars.zip");
        std::fs::write(&plain, &one).unwrap();
        check(&plain, &out);
        // in a zip of the zip, stored or packed
        for how in [Stored, Deflated] {
            std::fs::write(&plain, zip_of(&[("Pack/readme.txt", b"hello".to_vec()), ("Pack/CARS.zip", one.clone())], how)).unwrap();
            check(&plain, &out);
        }
        assert!(car(&plain, "test_other_2001", &out).err().unwrap().to_string().contains("test_other_2001"));
        std::fs::write(&plain, zip_of(&[("model.glb", vec![1, 2, 3])], Stored)).unwrap();
        assert!(cars(&plain).err().unwrap().to_string().contains("no Need for Speed car"));
    }
}
