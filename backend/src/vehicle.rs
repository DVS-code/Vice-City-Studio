//! Whole vehicles, for the app's Vehicle Browser.
//!
//! A vehicle's main model (`<vehicle>.zft`, `_mid` and `_hi`) holds its body, interior and glass; vicerpf's glTF of it
//! adds the rims and tyres of the vehicle's first recipe and that recipe's paint. Here are the list of the vehicles
//! with their entries (`list`), the paints of their recipes (`paints`), and `finish`, which makes vicerpf's glTF fit to
//! look at: another paint, the wiper sweep taken out (a patch over the windscreen whose shader has no parameter at
//! all), and rims and tyres told apart.
//!
//! The formats (recipes, shader names, which shader is the paint) are vicerpf's findings: third_party/vicerpf,
//! docs/FORMAT.md "A vehicle's colour and wheels" and src/vehicle.rs, src/model.rs (MIT, Copyright (c) 2026 Ethan
//! Aldrich).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use vicerpf_core::hash;

use crate::toc::Reader;

const FOLDER: &str = "levels/americas/vehicles/";
const METADATA: &str = "packs/base/data/vehicles/vehicle_metadata";
/// joaat("colour") and the member with the joaat of the recipe's vehicle.
const COLOUR: u32 = 0x5BDC_13E3;
const VEHICLE: u32 = 0xFB1F_80FF;
/// Magenta: a recipe without a paint of its own.
const UNSET: u32 = 0xFFFF_00FF;
/// Shaders by name hash: the body's paint, and the wiper sweep over the windscreen.
pub(crate) const PAINT: u32 = 0x4AA3_8282;
const WIPER: u32 = 0xBD71_BDBF;

/// What rims and tyres are shown with: the game's own colours for them are not known. Linear, as glTF's factors are.
const RIM: [f64; 4] = [0.36, 0.37, 0.39, 1.0];
const TYRE: [f64; 4] = [0.04, 0.04, 0.042, 1.0];
/// Plastic whose colour the preview can't tell.
const PLASTIC: [f64; 4] = [0.03, 0.03, 0.032, 1.0];

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Vehicle {
    pub name: String,
    /// The archive's kind: `cars_hyper`, `boats_speed`, `motorbikes`...
    pub class: String,
    /// Entry paths from the game folder, by detail; None when the vehicle has no such model.
    pub high: Option<String>,
    pub medium: Option<String>,
    pub low: Option<String>,
    /// Its add-on parts (bonnets, splitters, roof racks...): entry paths, the most detailed model of each.
    pub parts: Vec<String>,
    /// The same that are plain models (`.zdr`: an air filter, badges, a taxi's sign): another body goes without them.
    pub loose: Vec<String>,
}

/// Every vehicle that has a model: a folder each in the vehicle metadata, its models in the vehicle archives.
pub fn list(reader: &Reader, game: &Path) -> Result<Vec<Vehicle>> {
    let levels = reader.open(&game.join("levels.rpf"))?;
    let mut entries: Vec<(String, String, String)> = Vec::new(); // class, name, path
    let mut plain: Vec<(String, String)> = Vec::new(); // name, path
    for e in &levels.entries {
        let Some(name) = reader.name(e) else { continue };
        let Some(class) = name.strip_prefix(FOLDER).and_then(|n| n.strip_prefix("vehicles_")) else { continue };
        if class == "wheels" || class == "mods_common" || class.starts_with("interiors") || !levels.is_archive(e) {
            continue;
        }
        let archive = reader.nested(&levels, e)?;
        for m in &archive.entries {
            if reader.ext(m) == Some("zft") {
                if let Some(n) = reader.name(m) {
                    entries.push((class.to_owned(), n.to_owned(), format!("levels.rpf/{name}.rpf/{n}.zft")));
                }
            } else if let Some(n) = reader.name(m).filter(|_| reader.ext(m) == Some("zdr")) {
                plain.push((n.to_owned(), format!("levels.rpf/{name}.rpf/{n}.zdr")));
            }
        }
    }
    let present: HashSet<&str> = entries.iter().map(|e| e.1.as_str()).collect();
    let packs = reader.open(&game.join("packs.rpf"))?;
    let meta = packs.entries.iter().find(|e| e.name == hash::name64(METADATA)).context("packs.rpf has no vehicle metadata")?;
    let meta = reader.nested(&packs, meta)?;
    let names: BTreeSet<&str> = meta
        .entries
        .iter()
        .filter_map(|e| reader.name(e)?.strip_suffix("/vehicleinfo"))
        .filter(|n| present.contains(n) || present.contains(format!("{n}_hi").as_str()))
        .collect();

    let mut out: BTreeMap<&str, Vehicle> = BTreeMap::new();
    let mut parts: BTreeMap<(&str, &str), (u8, &str)> = BTreeMap::new();
    for (class, name, path) in &entries {
        let (stem, detail) = split_detail(name);
        if names.contains(stem) {
            let v = out.entry(stem).or_default();
            v.name = stem.to_owned();
            v.class = class.clone();
            let slot = match detail {
                2 => &mut v.high,
                1 => &mut v.medium,
                _ => &mut v.low,
            };
            *slot = Some(path.clone());
        } else if let Some(owner) = owner(stem, &names) {
            let best = parts.entry((owner, stem)).or_insert((detail, path));
            if detail >= best.0 {
                *best = (detail, path);
            }
        }
    }
    for ((owner, _), (_, path)) in parts {
        if let Some(v) = out.get_mut(owner) {
            v.parts.push(path.to_owned());
        }
    }
    for (name, path) in &plain {
        // one of each, by its least detailed
        if let Some(v) = owner(name, &names).filter(|_| split_detail(name).1 == 0).and_then(|o| out.get_mut(o)) {
            v.loose.push(path.to_owned());
        }
    }
    Ok(out.into_values().collect())
}

/// The models an add-on's one stands for: the same part at every distance, the most detailed first.
pub fn details(path: &str) -> [String; 3] {
    let (stem, ext) = path.strip_suffix(".zdr").map_or((path.strip_suffix(".zft").unwrap_or(path), "zft"), |s| (s, "zdr"));
    let stem = split_detail(stem).0;
    ["_hi", "_mid", ""].map(|d| format!("{stem}{d}.{ext}"))
}

fn split_detail(name: &str) -> (&str, u8) {
    if let Some(s) = name.strip_suffix("_hi") {
        (s, 2)
    } else if let Some(s) = name.strip_suffix("_mid") {
        (s, 1)
    } else {
        (name, 0)
    }
}

/// The vehicle a part is named after: the longest vehicle name that starts it (`bus2_dmg_door` is bus2_dmg's, not bus2's).
fn owner<'a>(part: &str, names: &BTreeSet<&'a str>) -> Option<&'a str> {
    part.match_indices('_').map(|(i, _)| &part[..i]).rev().find_map(|p| names.get(p).copied())
}

/// The vehicle's recipes, decoded (`<vehicle>/vehicleinfo.zmt`).
pub(crate) fn vehicle_info(reader: &Reader, game: &Path, vehicle: &str) -> Result<Vec<u8>> {
    let packs = reader.open(&game.join("packs.rpf"))?;
    let meta = packs.entries.iter().find(|e| e.name == hash::name64(METADATA)).context("packs.rpf has no vehicle metadata")?;
    let meta = reader.nested(&packs, meta)?;
    let info = hash::name64(&format!("{vehicle}/vehicleinfo"));
    let Some(e) = meta.entries.iter().find(|e| e.name == info) else { bail!("no vehicle {vehicle}") };
    reader.read(&meta, e)
}

/// The paints of the vehicle's recipes, each once, in the recipes' order, as `RRGGBB` of the four bytes the game holds
/// (linear values); and how many recipes it has. The first recipe's is the one vicerpf paints with.
pub fn paints(reader: &Reader, game: &Path, vehicle: &str) -> Result<Value> {
    let colours = recipe_colours(&vehicle_info(reader, game, vehicle)?, hash::joaat(vehicle))?;
    let mut seen = HashSet::new();
    let paints: Vec<String> = colours
        .iter()
        .filter(|&&c| c != UNSET && seen.insert(c & 0xFF_FFFF))
        .map(|c| {
            let b = c.to_le_bytes();
            format!("{:02X}{:02X}{:02X}", b[0], b[1], b[2])
        })
        .collect();
    Ok(json!({ "name": vehicle, "recipes": colours.len(), "paints": paints }))
}

/// Bytes of a resource whose pointers start at 0x50000000.
pub(crate) struct Res<'a>(pub(crate) &'a [u8], pub(crate) usize);

impl Res<'_> {
    pub(crate) fn u16(&self, o: usize) -> Option<usize> {
        Some(u16::from_le_bytes(self.0.get(o..o + 2)?.try_into().ok()?) as usize)
    }
    pub(crate) fn u32(&self, o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.0.get(o..o + 4)?.try_into().ok()?))
    }
    pub(crate) fn u64(&self, o: usize) -> Option<u64> {
        Some(u64::from_le_bytes(self.0.get(o..o + 8)?.try_into().ok()?))
    }
    pub(crate) fn ptr(&self, o: usize) -> Option<usize> {
        let p = self.u64(o)?;
        (0x5000_0000..0x5000_0000 + self.1 as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    }
}

/// Whether a geometry is at `g`: a vertex buffer with its vertices in the physical block and an index buffer.
fn geometry_like(r: &Res, g: usize) -> bool {
    let physical = |o: usize| r.u64(o).is_some_and(|p| (0x6000_0000..0x6000_0000 + (r.0.len() - r.1) as u64).contains(&p));
    (|| {
        let vertices = r.ptr(g + 8)?;
        let indices = r.ptr(r.ptr(g + 0x40)?)?;
        (physical(vertices + 0x18) && r.ptr(vertices + 0x40).is_some() && physical(indices + 0x18)).then_some(())
    })()
    .is_some()
}

/// The colour of every recipe of the vehicle whose name has the joaat `vehicle`, in the file's order.
fn recipe_colours(d: &[u8], vehicle: u32) -> Result<Vec<u32>> {
    ensure!(d.get(0x10..0x14) == Some(b"0DRP"), "not a PSO resource");
    let r = Res(d, d.len());
    (|| {
        // schemas, 32 bytes: { u64 name, 8 bytes, u64 members, u32 size, u16, u16 count }; members, 16: { u32 name,
        // u32 offset, u8 type, .. }
        let mut recipes = HashMap::new();
        let schemas = r.ptr(0x28)?;
        for s in (0..r.u16(0x48)?).map(|i| schemas + 32 * i) {
            let (members, size, n) = (r.ptr(s + 16)?, r.u32(s + 24)? as usize, r.u16(s + 30)?);
            let find = |name: u32, ty: u8| {
                (0..n).map(|k| members + 16 * k).find(|&m| r.u32(m) == Some(name) && d.get(m + 8) == Some(&ty)).and_then(|m| r.u32(m + 4))
            };
            if let (Some(c), Some(v), true) = (find(COLOUR, 21), find(VEHICLE, 74), size > 0) {
                recipes.insert(r.u32(s)?, (size, c as usize, v as usize));
            }
        }
        // regions, 16 bytes: { u32 kind, u32 bytes, u64 pointer }
        let mut out = Vec::new();
        let regions = r.ptr(0x38)?;
        for g in (0..r.u16(0x4C)?).map(|i| regions + 16 * i) {
            let Some(&(size, c, v)) = recipes.get(&r.u32(g)?) else { continue };
            let bytes = r.u32(g + 4)? as usize;
            if bytes < size {
                continue;
            }
            let at = r.ptr(g + 8)?;
            for o in (0..bytes / size).map(|j| at + j * size) {
                if r.u32(o + v)? == vehicle {
                    out.push(r.u32(o + c)?);
                }
            }
        }
        Some(out)
    })()
    .context("the vehicle's metadata is not laid out as expected")
}

/// Per drawable of a decoded model, the name hashes of its shaders, in the order vicerpf writes the drawables and names
/// their materials (`drawable<d>_shader<s>`): its src/model.rs, `shader_names`.
pub(crate) fn shader_names(d: &[u8], virt: usize) -> Vec<Vec<u32>> {
    let r = Res(d, virt.min(d.len()));
    // a list of models: { u64 pointer to pointers, u16 count }, each with its geometries
    let models = |l: usize| -> Option<()> {
        let (a, n) = (r.ptr(l)?, r.u16(l + 8)?);
        let model = |m: usize| -> Option<()> {
            let (g, k) = (r.ptr(m + 8)?, r.u16(m + 0x36)?);
            ((1..=1024).contains(&k) && (0..k).all(|i| r.ptr(g + 8 * i).is_some_and(|g| geometry_like(&r, g)))).then_some(())
        };
        ((1..=64).contains(&n) && (0..n).all(|i| r.ptr(a + 8 * i).and_then(model).is_some())).then_some(())
    };
    let mut out: Vec<Vec<u32>> = Vec::new();
    for o in (0..r.1.saturating_sub(0x60)).step_by(16) {
        if r.ptr(o + 0x50).and_then(models).is_none() {
            continue;
        }
        let names = match r.ptr(o + 0x10) {
            Some(sg) => match (r.ptr(sg + 0x10), r.u16(sg + 0x18)) {
                (Some(a), Some(n)) => (0..n).map(|i| r.ptr(a + 8 * i).and_then(|s| r.u32(s)).unwrap_or(0)).collect(),
                _ => Vec::new(),
            },
            None if r.u64(o + 0x10) == Some(0) => out.first().cloned().unwrap_or_default(),
            None => continue,
        };
        out.push(names);
    }
    out
}

/// The textures of a glTF binary (its document, and what follows its JSON chunk) that are a few pixels, all `like` this.
fn flat_textures(doc: &Value, rest: &[u8], like: fn([u8; 3]) -> bool) -> HashSet<u64> {
    let flat = |t: &Value| -> Option<()> {
        let image = &doc["images"][t["source"].as_u64()? as usize];
        let view = &doc["bufferViews"][image["bufferView"].as_u64()? as usize];
        let (at, len) = (8 + view["byteOffset"].as_u64().unwrap_or(0) as usize, view["byteLength"].as_u64()? as usize);
        let png = rest.get(at..at.checked_add(len)?)?;
        // IHDR: width and height, big endian; only a small image is worth decoding
        let side = |o: usize| Some(u32::from_be_bytes(png.get(o..o + 4)?.try_into().ok()?));
        if !png.starts_with(b"\x89PNG") || side(16)? > 16 || side(20)? > 16 {
            return None;
        }
        let pixels = image::load_from_memory(png).ok()?.to_rgb8();
        pixels.pixels().all(|p| like(p.0)).then_some(())
    };
    doc["textures"].as_array().into_iter().flatten().enumerate().filter(|(_, t)| flat(t).is_some()).map(|(i, _)| i as u64).collect()
}

/// The glTF binary with a mod's pictures in place of the game's: vicerpf names a picture by its texture, and a mod has
/// its own as `<texture>.png` somewhere in its folder (a converted car's livery).
pub fn with_pictures(glb: Vec<u8>, folder: &Path) -> Result<Vec<u8>> {
    ensure!(glb.len() >= 20 && glb.starts_with(b"glTF"), "not a glTF binary");
    let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
    let mut doc: Value = serde_json::from_slice(glb.get(20..20 + n).context("glTF: JSON chunk cut short")?)?;
    let mut bin = glb.get(28 + n..).unwrap_or_default().to_vec();
    let mut pictures: HashMap<String, std::path::PathBuf> = HashMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(f) = folders.pop() {
        for e in std::fs::read_dir(&f).with_context(|| format!("reading {}", f.display()))? {
            let path = e?.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("png")) {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    pictures.insert(stem.to_ascii_lowercase(), path);
                }
            }
        }
    }
    let mut changed = false;
    for i in 0..doc["images"].as_array().map_or(0, Vec::len) {
        let Some(path) = doc["images"][i]["name"].as_str().and_then(|s| pictures.get(&s.to_ascii_lowercase())) else { continue };
        let png = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        bin.resize(bin.len().next_multiple_of(4), 0);
        let views = doc["bufferViews"].as_array_mut().context("glTF without buffers")?;
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": png.len() }));
        let view = views.len() - 1;
        doc["images"][i]["bufferView"] = json!(view);
        doc["images"][i]["mimeType"] = json!("image/png");
        bin.extend(png);
        changed = true;
    }
    if !changed {
        return Ok(glb);
    }
    bin.resize(bin.len().next_multiple_of(4), 0);
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    let mut text = serde_json::to_vec(&doc)?;
    text.resize(text.len().next_multiple_of(4), b' ');
    let mut out = b"glTF\x02\0\0\0".to_vec();
    out.extend(((28 + text.len() + bin.len()) as u32).to_le_bytes());
    out.extend((text.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(text);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(bin);
    Ok(out)
}

/// The paint of rims the user changed: their three colours (linear; none: the metal's), and which of them each of the 256
/// pieces a rim can have takes (-1: none).
#[derive(serde::Deserialize)]
pub struct Rims {
    pub colours: Vec<Option<[f64; 4]>>,
    pub layers: Vec<i32>,
}

/// vicerpf's glTF binary `glb` of the vehicle model `entry` (decoded, virtual block `virt` bytes), made fit to look at;
/// `paint`: linear red, green and blue instead of the first recipe's; `rims`: how wheels that were changed are painted.
pub fn finish(glb: &[u8], entry: &[u8], virt: usize, paint: Option<[u8; 3]>, rims: Option<&Rims>) -> Result<(Vec<u8>, Value)> {
    ensure!(glb.len() >= 20 && glb.starts_with(b"glTF"), "not a glTF binary");
    let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
    let mut doc: Value = serde_json::from_slice(glb.get(20..20 + n).context("glTF: JSON chunk cut short")?)?;
    let names = shader_names(entry, virt);
    let shader = |m: &Value| -> Option<(usize, u32)> {
        let (d, s) = m["name"].as_str()?.strip_prefix("drawable")?.split_once("_shader")?;
        let (d, s) = (d.parse::<usize>().ok()?, s.parse::<usize>().ok()?);
        Some((d, names.get(d).and_then(|n| n.get(s)).copied().unwrap_or(0)))
    };
    let materials: Vec<Option<(usize, u32)>> = doc["materials"].as_array().map(|a| a.iter().map(shader).collect()).unwrap_or_default();

    // The paint: the materials of the paint shader; where a vehicle has none without a texture, the ones vicerpf painted.
    let plain = |m: &Value| m["pbrMetallicRoughness"]["baseColorTexture"].is_null();
    // What that shader names as its picture is no colour: where it isn't plain, it is a stripe pattern that eight unlike cars share, the
    // dominator9's stripes, or bumps, dirt and holes packed in its channels. In the game such a body has the recipe's paint all over.
    // The one of the body's plastic is told below.
    let none = flat_textures(&doc, &glb[20 + n..], |p| p[0] <= 4 && p[1] >= 250 && p[2].abs_diff(127) <= 4);
    for i in (0..materials.len()).filter(|&i| materials[i].is_some_and(|m| m.1 == PAINT)) {
        let pbr = &mut doc["materials"][i]["pbrMetallicRoughness"];
        if pbr["baseColorTexture"]["index"].as_u64().is_some_and(|t| !none.contains(&t)) {
            pbr.as_object_mut().unwrap().remove("baseColorTexture");
        }
    }
    let mut painted: Vec<usize> = (0..materials.len()).filter(|&i| materials[i].is_some_and(|m| m.1 == PAINT) && plain(&doc["materials"][i])).collect();
    if painted.is_empty() {
        painted = (0..materials.len()).filter(|&i| plain(&doc["materials"][i]) && !doc["materials"][i]["pbrMetallicRoughness"]["baseColorFactor"].is_null()).collect();
    }
    let colour = match paint {
        Some(c) => Some(json!([c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0, 1.0])),
        None => painted.iter().map(|&i| &doc["materials"][i]["pbrMetallicRoughness"]["baseColorFactor"]).find(|f| !f.is_null()).cloned(),
    };
    if let Some(c) = &colour {
        for &i in &painted {
            doc["materials"][i]["pbrMetallicRoughness"]["baseColorFactor"] = c.clone();
        }
    }

    // Rims and tyres: the drawables past the entry's own, hung in pairs on the wheel bones; of two about the same
    // centre the taller is the tyre.
    let own = names.len().max(1);
    let mut boxes: BTreeMap<usize, ([f64; 3], [f64; 3])> = BTreeMap::new();
    for mesh in doc["meshes"].as_array().into_iter().flatten() {
        for p in mesh["primitives"].as_array().into_iter().flatten() {
            let Some(d) = p["material"].as_u64().and_then(|m| materials.get(m as usize).copied().flatten()).map(|m| m.0).filter(|&d| d >= own) else { continue };
            let a = &doc["accessors"][p["attributes"]["POSITION"].as_u64().unwrap_or(u64::MAX) as usize];
            let axis = |v: &Value, k: usize, or: f64| v[k].as_f64().unwrap_or(or);
            let b = boxes.entry(d).or_insert(([f64::MAX; 3], [f64::MIN; 3]));
            for k in 0..3 {
                b.0[k] = b.0[k].min(axis(&a["min"], k, f64::MAX));
                b.1[k] = b.1[k].max(axis(&a["max"], k, f64::MIN));
            }
        }
    }
    let size = |b: &([f64; 3], [f64; 3])| b.1[1] - b.0[1];
    let near = |a: &([f64; 3], [f64; 3]), b: &([f64; 3], [f64; 3])| (0..3).all(|k| ((a.0[k] + a.1[k]) - (b.0[k] + b.1[k])).abs() < 0.5);
    let mut wheels = 0;
    for (d, b) in &boxes {
        let tyre = !boxes.iter().any(|(e, o)| e != d && near(b, o) && size(o) > size(b) * 1.001);
        wheels += tyre as usize;
        let its: Vec<usize> = (0..materials.len()).filter(|&i| materials[i].is_some_and(|m| m.0 == *d) && plain(&doc["materials"][i])).collect();
        for i in its {
            // a changed rim's materials are named after the number of their piece (vicerpf --with-vehicle)
            let piece = || doc["materials"][i]["name"].as_str()?.split_once("_shader")?.1.parse::<usize>().ok();
            let own = rims.filter(|_| !tyre).and_then(|r| r.colours.get(usize::try_from(*r.layers.get(piece()?)?).ok()?).copied().flatten());
            doc["materials"][i]["pbrMetallicRoughness"]["baseColorFactor"] = json!(if tyre { TYRE } else { own.unwrap_or(RIM) });
        }
    }

    // The plastic of a body names a few pixels of (0, 255, 127): what its shader reads there is no colour, and the car
    // would be bright green under its bumpers and around its windows.
    for m in doc["materials"].as_array_mut().into_iter().flatten() {
        let pbr = &mut m["pbrMetallicRoughness"];
        if pbr["baseColorTexture"]["index"].as_u64().is_some_and(|t| none.contains(&t)) {
            pbr.as_object_mut().unwrap().remove("baseColorTexture");
            pbr["baseColorFactor"] = json!(PLASTIC);
        }
    }

    // The wiper sweep: its primitives go, and a mesh left without any leaves its node.
    let wiper: HashSet<u64> = (0..materials.len()).filter(|&i| materials[i].is_some_and(|m| m.1 == WIPER)).map(|i| i as u64).collect();
    let mut removed = 0;
    if !wiper.is_empty() {
        let mut empty = HashSet::new();
        for (mi, mesh) in doc["meshes"].as_array_mut().into_iter().flatten().enumerate() {
            let Some(ps) = mesh["primitives"].as_array_mut() else { continue };
            if ps.iter().all(|p| p["material"].as_u64().is_some_and(|m| wiper.contains(&m))) {
                empty.insert(mi as u64); // a mesh must keep a primitive: its node lets go of it instead
                removed += ps.len();
                continue;
            }
            let before = ps.len();
            ps.retain(|p| !p["material"].as_u64().is_some_and(|m| wiper.contains(&m)));
            removed += before - ps.len();
        }
        for node in doc["nodes"].as_array_mut().into_iter().flatten() {
            if node["mesh"].as_u64().is_some_and(|m| empty.contains(&m)) {
                let node = node.as_object_mut().unwrap();
                node.remove("mesh");
                node.remove("skin");
            }
        }
    }

    let mut js = serde_json::to_vec(&doc)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let bin = &glb[20 + n..];
    let total = 20 + js.len() + bin.len();
    ensure!(total <= u32::MAX as usize, "the model is over 4 GiB");
    let out = [b"glTF", &2u32.to_le_bytes()[..], &(total as u32).to_le_bytes(), &(js.len() as u32).to_le_bytes(), b"JSON", &js, bin].concat();
    Ok((out, json!({ "painted": painted.len(), "wheels": wheels, "wiperPieces": removed })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_belongs_to_the_longest_vehicle_name() {
        let names: BTreeSet<&str> = ["bus2", "bus2_dmg", "thrax"].into_iter().collect();
        assert_eq!(owner("bus2_dmg_door", &names), Some("bus2_dmg"));
        assert_eq!(owner("bus2_door", &names), Some("bus2"));
        assert_eq!(owner("thraxx_door", &names), None);
        assert_eq!(split_detail("thrax_bonnet_01_mid"), ("thrax_bonnet_01", 1));
    }
}
