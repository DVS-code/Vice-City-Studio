//! The map asset editor: any model of the map as a `.glb` that stands by itself, in glTF's own terms (so that Blender
//! and the editor both read it whole), and changes to the materials of such a file.

use std::collections::{BTreeMap, HashMap};
use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use openvi_formats::studio::{self, Kind, Picture, TakenMaterial};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use sixng_core::ttpf;

use super::look::STRENGTH;
use super::pack_glb;

/// A `.glb` opened to be changed.
struct File {
    json: Value,
    bin: Vec<u8>,
}

impl File {
    fn read(path: &Path) -> Result<File> {
        let b = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let word = |o: usize| b.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).context("a .glb cut short");
        ensure!(b.starts_with(b"glTF"), "{} is not a .glb", path.display());
        let n = word(12)?;
        let json = serde_json::from_slice(b.get(20..20 + n).context("a .glb cut short")?)?;
        let bin = match word(20 + n) {
            Ok(m) => b.get(28 + n..28 + n + m).context("a .glb cut short")?.to_vec(),
            Err(_) => Vec::new(),
        };
        Ok(File { json, bin })
    }

    fn list(&mut self, name: &str) -> &mut Vec<Value> {
        let root = self.json.as_object_mut().expect("a .glb's json is an object");
        let list = root.entry(name).or_insert_with(|| json!([]));
        if !list.is_array() {
            *list = json!([]);
        }
        list.as_array_mut().unwrap()
    }

    fn view(&mut self, bytes: &[u8]) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let at = self.bin.len();
        self.bin.extend_from_slice(bytes);
        self.list("bufferViews").push(json!({ "buffer": 0, "byteOffset": at, "byteLength": bytes.len() }));
        self.list("bufferViews").len() - 1
    }

    /// A picture put in, as a texture.
    fn texture(&mut self, bytes: &[u8], name: &str) -> usize {
        let view = self.view(bytes);
        let mime = if bytes.starts_with(&[0xFF, 0xD8]) { "image/jpeg" } else { "image/png" };
        self.list("images").push(json!({ "bufferView": view, "mimeType": mime, "name": name }));
        let source = self.list("images").len() - 1;
        self.list("textures").push(json!({ "source": source }));
        self.list("textures").len() - 1
    }

    fn view_bytes(&self, view: usize) -> Option<&[u8]> {
        let v = &self.json["bufferViews"][view];
        let from = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        self.bin.get(from..from + v["byteLength"].as_u64()? as usize)
    }

    /// The picture a texture slot shows, as it lies in the file or (`beside`) next to it.
    fn picture(&self, slot: &Value, beside: &Path) -> Option<Vec<u8>> {
        let source = self.json["textures"][slot["index"].as_u64()? as usize]["source"].as_u64()?;
        let image = &self.json["images"][source as usize];
        match image["bufferView"].as_u64() {
            Some(v) => self.view_bytes(v as usize).map(<[u8]>::to_vec),
            None => std::fs::read(crate::gltf_files::beside(beside, image["uri"].as_str()?)?).ok(),
        }
    }

    /// Writes it with what nothing uses any more left out.
    fn write(mut self, out: &Path) -> Result<()> {
        // the textures the materials name, the images those name, the views those and the accessors name
        fn slots<'a>(v: &'a mut Value, found: &mut Vec<&'a mut Value>) {
            match v {
                Value::Object(m) => {
                    for (k, v) in m {
                        if k.ends_with("Texture") && v["index"].is_u64() {
                            found.push(&mut v["index"]);
                        } else {
                            slots(v, found);
                        }
                    }
                }
                Value::Array(a) => a.iter_mut().for_each(|v| slots(v, found)),
                _ => {}
            }
        }
        /// Keeps of `old` what the numbers at `at` name, and makes them name it there.
        fn keep(old: Vec<Value>, at: Vec<&mut Value>) -> Vec<Value> {
            let mut to: BTreeMap<u64, usize> = BTreeMap::new();
            let mut kept = Vec::new();
            for n in at {
                let Some(was) = n.as_u64() else { continue };
                let now = *to.entry(was).or_insert_with(|| {
                    kept.push(old.get(was as usize).cloned().unwrap_or(Value::Null));
                    kept.len() - 1
                });
                *n = json!(now);
            }
            kept
        }
        let mut materials = std::mem::take(self.list("materials"));
        let mut found = Vec::new();
        materials.iter_mut().for_each(|m| slots(m, &mut found));
        let mut textures = keep(std::mem::take(self.list("textures")), found);
        let mut images = keep(std::mem::take(self.list("images")), textures.iter_mut().filter_map(|t| t.get_mut("source")).collect());
        let mut accessors = std::mem::take(self.list("accessors"));
        let views = {
            let old = std::mem::take(self.list("bufferViews"));
            let of = images.iter_mut().chain(accessors.iter_mut()).filter_map(|x| x.get_mut("bufferView")).collect();
            keep(old, of)
        };
        let mut bin = Vec::new();
        let views: Vec<Value> = views
            .into_iter()
            .map(|mut v| {
                let from = v["byteOffset"].as_u64().unwrap_or(0) as usize;
                let n = v["byteLength"].as_u64().unwrap_or(0) as usize;
                bin.resize(bin.len().next_multiple_of(4), 0);
                v["byteOffset"] = json!(bin.len());
                bin.extend_from_slice(self.bin.get(from..from + n).context("a .glb cut short")?);
                Ok(v)
            })
            .collect::<Result<_>>()?;
        for (name, list) in [("materials", materials), ("textures", textures), ("images", images), ("accessors", accessors), ("bufferViews", views)] {
            // an empty list isn't allowed
            if list.is_empty() {
                self.json.as_object_mut().unwrap().remove(name);
            } else {
                self.json[name] = json!(list);
            }
        }
        self.json["buffers"] = json!([{ "byteLength": bin.len() }]);
        std::fs::create_dir_all(out.parent().context("no folder")?)?;
        crate::write_whole(out, &pack_glb(&self.json, &bin)?)
    }
}

/// How a picture of the game is turned into glTF's.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Turn {
    AsIs,
    /// The bumps' green up, not down.
    GreenUp,
    /// Metal (red) and roughness (green) to blue and green.
    Shine,
}

fn png(img: &image::RgbaImage) -> Result<Vec<u8>> {
    use image::ImageEncoder;
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    let mut out = Cursor::new(Vec::new());
    let e = PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive);
    if img.pixels().all(|p| p[3] == 255) {
        let rgb: Vec<u8> = img.pixels().flat_map(|p| [p[0], p[1], p[2]]).collect();
        e.write_image(&rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8)?;
    } else {
        e.write_image(img.as_raw(), img.width(), img.height(), image::ExtendedColorType::Rgba8)?;
    }
    Ok(out.into_inner())
}

/// A picture of the game by its file, written from its store where it isn't there yet.
fn stored(game: &Path, file: &Path) -> Result<image::RgbaImage> {
    if !file.is_file()
        && let Some(hash) = file.file_stem().and_then(|n| n.to_str()).and_then(|n| u64::from_str_radix(n, 16).ok())
        && let (Some((store, texture)), Some(dir)) = (ttpf::global(game).get(hash), file.parent())
    {
        std::fs::create_dir_all(dir)?;
        ttpf::write_png(store, texture, dir, false)?;
    }
    Ok(image::open(file).with_context(|| format!("reading {}", file.display()))?.to_rgba8())
}

fn linear(v: u8) -> f32 {
    super::linear(f32::from(v) / 255.0)
}

/// Writes the exported model `glb` as one that stands by itself: its meshes in place, each material in glTF's terms with its
/// pictures in the file. A wall of two layers is cut in two materials, each triangle of the layer that shows most on it.
pub fn standard(game: &Path, glb: &Path, out: &Path) -> Result<Value> {
    let taken = studio::take(glb)?;
    ensure!(!taken.triangles.is_empty(), "the model has nothing to draw");
    let names: Vec<String> = File::read(glb)?.json["materials"].as_array().into_iter().flatten().map(|m| m["name"].as_str().unwrap_or("").to_owned()).collect();
    // the triangles by material and layer
    let mut groups: BTreeMap<(u32, bool), Vec<[u32; 3]>> = BTreeMap::new();
    for [a, b, c, m] in &taken.triangles {
        let much: f32 = [a, b, c].iter().map(|&&i| taken.corners[i as usize].second).sum();
        groups.entry((*m, much > 1.5 && taken.materials[*m as usize].pictures[4].is_some())).or_default().push([*a, *b, *c]);
    }
    let mut file = File { json: json!({ "asset": { "version": "2.0", "generator": "Vice City Studio" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }] }), bin: Vec::new() };
    let mut pictures: HashMap<(PathBuf, Turn), Option<usize>> = HashMap::new();
    let mut missing = 0;
    let mut show = |file: &mut File, picture: &Option<Picture>, turn: Turn| -> Option<usize> {
        let Some(Picture::File(path)) = picture else { return None };
        *pictures.entry((path.clone(), turn)).or_insert_with(|| {
            let made = stored(game, path).and_then(|mut img| {
                match turn {
                    Turn::AsIs => {}
                    // the game keeps two of the three directions in some; glTF wants the third
                    Turn::GreenUp => img.pixels_mut().for_each(|p| {
                        let (x, y) = (f32::from(p[0]) / 127.5 - 1.0, f32::from(p[1]) / 127.5 - 1.0);
                        *p = image::Rgba([p[0], 255 - p[1], ((1.0 - x * x - y * y).max(0.0).sqrt() * 127.5 + 127.5).round() as u8, 255]);
                    }),
                    Turn::Shine => img.pixels_mut().for_each(|p| *p = image::Rgba([255, p[1], p[0], 255])),
                }
                png(&img)
            });
            match made {
                Ok(bytes) => Some(file.texture(&bytes, &path.file_stem().unwrap_or_default().to_string_lossy())),
                Err(_) => {
                    missing += 1;
                    None
                }
            }
        })
    };
    let (mut primitives, mut materials) = (Vec::new(), Vec::new());
    for ((m, second), triangles) in &groups {
        let of: &TakenMaterial = &taken.materials[*m as usize];
        let from = if *second { 4 } else { 0 };
        // its own corners, each once
        let mut to: HashMap<u32, u32> = HashMap::new();
        let mut corners = Vec::new();
        let indices: Vec<u8> = triangles
            .iter()
            .flatten()
            .flat_map(|&i| {
                to.entry(i)
                    .or_insert_with(|| {
                        corners.push(taken.corners[i as usize]);
                        corners.len() as u32 - 1
                    })
                    .to_le_bytes()
            })
            .collect();
        // the game tints by the corners' colours, glTF's materials (and own models in the game) by one colour
        let mut tint = [0.0_f64; 3];
        corners.iter().for_each(|c| (0..3).for_each(|k| tint[k] += f64::from(linear(c.colour[k]))));
        let tint = tint.map(|v| (v / corners.len() as f64) as f32);
        let base = [of.base[0] * tint[0], of.base[1] * tint[1], of.base[2] * tint[2], if of.kind == Kind::Opaque { 1.0 } else { of.base[3] }];
        let mut look = json!({ "baseColorFactor": base, "metallicFactor": of.metal, "roughnessFactor": of.roughness });
        if let Some(t) = show(&mut file, &of.pictures[from], Turn::AsIs) {
            look["baseColorTexture"] = json!({ "index": t });
        }
        if let Some(t) = show(&mut file, &of.pictures[from + 2], if of.gltf { Turn::AsIs } else { Turn::Shine }) {
            look["metallicRoughnessTexture"] = json!({ "index": t });
        }
        let name = names.get(of.place).filter(|n| !n.is_empty()).cloned().unwrap_or_else(|| format!("material{}", of.place));
        let mut made = json!({ "name": if *second { format!("{name}_layer2") } else { name }, "doubleSided": of.both, "pbrMetallicRoughness": look });
        if let Some(t) = show(&mut file, &of.pictures[from + 1], if of.gltf { Turn::AsIs } else { Turn::GreenUp }) {
            made["normalTexture"] = json!({ "index": t, "scale": of.bumps });
        }
        let most = of.glow.iter().copied().fold(0.0, f32::max);
        if most > 0.0 {
            made["emissiveFactor"] = json!(of.glow.map(|v| v / most));
            made["extensions"]["KHR_materials_emissive_strength"] = json!({ "emissiveStrength": most / STRENGTH });
            if let Some(t) = show(&mut file, &of.pictures[3], Turn::AsIs) {
                made["emissiveTexture"] = json!({ "index": t });
            }
        }
        match of.kind {
            Kind::Opaque => {}
            Kind::Cut => made["alphaMode"] = json!("MASK"),
            Kind::Blend => made["alphaMode"] = json!("BLEND"),
            Kind::Glass => {
                made["alphaMode"] = json!("BLEND");
                made["extensions"]["KHR_materials_transmission"] = json!({ "transmissionFactor": 1.0 });
            }
        }
        materials.push(made);
        let mut list = |bytes: Vec<u8>, count: usize, kind: &str, number: u32| {
            let view = file.view(&bytes);
            file.list("accessors").push(json!({ "bufferView": view, "componentType": number, "count": count, "type": kind }));
            file.list("accessors").len() - 1
        };
        let floats = |v: &mut dyn Iterator<Item = f32>| v.flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
        let n = corners.len();
        let position = list(floats(&mut corners.iter().flat_map(|c| c.position)), n, "VEC3", 5126);
        let normal = list(floats(&mut corners.iter().flat_map(|c| c.normal)), n, "VEC3", 5126);
        let uv = list(floats(&mut corners.iter().flat_map(|c| if *second { c.uv2 } else { c.uv })), n, "VEC2", 5126);
        let indices = list(indices, triangles.len() * 3, "SCALAR", 5125);
        let ends = corners.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), c| (std::array::from_fn(|k| lo[k].min(c.position[k])), std::array::from_fn(|k| hi[k].max(c.position[k]))));
        let accessor: &mut Value = &mut file.list("accessors")[position];
        (accessor["min"], accessor["max"]) = (json!(ends.0), json!(ends.1));
        primitives.push(json!({ "attributes": { "POSITION": position, "NORMAL": normal, "TEXCOORD_0": uv }, "indices": indices, "material": materials.len() - 1 }));
    }
    file.json["materials"] = json!(materials);
    file.json["meshes"] = json!([{ "name": out.file_stem().unwrap_or_default().to_string_lossy(), "primitives": primitives }]);
    extensions(&mut file.json);
    file.write(out)?;
    Ok(json!({ "materials": self::materials(out)?, "missing": missing }))
}

/// Says which extensions the materials use.
fn extensions(json: &mut Value) {
    let mut used: Vec<String> = json["extensionsUsed"].as_array().into_iter().flatten().filter_map(|e| e.as_str().map(str::to_owned)).collect();
    for m in json["materials"].as_array().into_iter().flatten() {
        used.extend(m["extensions"].as_object().into_iter().flatten().map(|(k, _)| k.clone()));
    }
    used.sort();
    used.dedup();
    if !used.is_empty() {
        json["extensionsUsed"] = json!(used);
    }
}

fn number(v: &Value, rest: f64) -> f64 {
    v.as_f64().unwrap_or(rest)
}

/// What the editor shows of the materials of a `.glb`.
pub fn materials(glb: &Path) -> Result<Value> {
    let file = File::read(glb)?;
    let mut triangles: HashMap<u64, u64> = HashMap::new();
    for p in file.json["meshes"].as_array().into_iter().flatten().flat_map(|m| m["primitives"].as_array().into_iter().flatten()) {
        let list = p["indices"].as_u64().or(p["attributes"]["POSITION"].as_u64()).unwrap_or(0);
        *triangles.entry(p["material"].as_u64().unwrap_or(u64::MAX)).or_default() += file.json["accessors"][list as usize]["count"].as_u64().unwrap_or(0) / 3;
    }
    Ok(json!(
        file.json["materials"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
            .map(|(i, m)| {
                let look = &m["pbrMetallicRoughness"];
                let has = |slot: &Value| slot["index"].is_u64();
                let colour: Vec<f64> = (0..4).map(|k| number(&look["baseColorFactor"][k], 1.0)).collect();
                let glow: Vec<f64> = (0..3).map(|k| number(&m["emissiveFactor"][k], 0.0)).collect();
                let glass = number(&m["extensions"]["KHR_materials_transmission"]["transmissionFactor"], 0.0) > 0.3 || m["alphaMode"] == "BLEND" && !has(&look["baseColorTexture"]);
                json!({
                    "at": i, "name": m["name"].as_str().unwrap_or(""), "triangles": triangles.get(&(i as u64)).copied().unwrap_or(0),
                    "colour": colour, "picture": has(&look["baseColorTexture"]), "bumps": has(&m["normalTexture"]), "bumpiness": number(&m["normalTexture"]["scale"], 1.0),
                    "shine": has(&look["metallicRoughnessTexture"]), "metal": number(&look["metallicFactor"], 1.0), "rough": number(&look["roughnessFactor"], 1.0),
                    "glow": glow, "strength": number(&m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"], 1.0), "glowPicture": has(&m["emissiveTexture"]),
                    "kind": if glass { "glass" } else { match m["alphaMode"].as_str() { Some("MASK") => "cut", Some("BLEND") => "blend", _ => "opaque" } },
                })
            })
            .collect::<Vec<_>>()
    ))
}

/// What is changed of a material; what isn't given stays. A picture is a file, "" takes it away.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct Change {
    colour: Option<[f32; 4]>,
    picture: Option<String>,
    bumps: Option<String>,
    bumpiness: Option<f32>,
    shine: Option<String>,
    metal: Option<f32>,
    rough: Option<f32>,
    glow: Option<[f32; 3]>,
    strength: Option<f32>,
    glow_picture: Option<String>,
    kind: Option<String>,
    /// How often the pictures repeat, against now.
    repeat: Option<f32>,
}

/// Writes `glb` with its materials changed (`changes`: by their number) to `out`, which may be the same file.
pub fn change(glb: &Path, changes: &Value, out: &Path) -> Result<Value> {
    let changes: HashMap<usize, Change> = changes.as_object().context("the changes are by material")?.iter().map(|(k, v)| Ok((k.parse()?, Change::deserialize(v)?))).collect::<Result<_>>()?;
    let mut file = File::read(glb)?;
    let mut put: HashMap<String, usize> = HashMap::new();
    let mut order: Vec<usize> = changes.keys().copied().collect();
    order.sort_unstable();
    for at in order {
        let c = &changes[&at];
        ensure!(at < file.list("materials").len(), "there is no material {at}");
        let mut m = file.list("materials")[at].take();
        if !m.is_object() {
            m = json!({});
        }
        let mut slot = |file: &mut File, given: &Option<String>, now: &mut Value| -> Result<()> {
            let Some(path) = given else { return Ok(()) };
            if path.is_empty() {
                *now = Value::Null;
                return Ok(());
            }
            let t = match put.get(path) {
                Some(&t) => t,
                None => {
                    let bytes = std::fs::read(path).with_context(|| format!("reading {path}"))?;
                    // glTF holds PNG and JPEG; another is made a PNG
                    let bytes = if bytes.starts_with(b"\x89PNG") || bytes.starts_with(&[0xFF, 0xD8]) { bytes } else { png(&image::load_from_memory(&bytes).or_else(|_| image::open(path)).with_context(|| format!("{path} is not a picture"))?.to_rgba8())? };
                    image::load_from_memory(&bytes).with_context(|| format!("{path} is not a picture"))?;
                    let t = file.texture(&bytes, &Path::new(path).file_stem().unwrap_or_default().to_string_lossy());
                    put.insert(path.clone(), t);
                    t
                }
            };
            if !now.is_object() {
                *now = json!({});
            }
            now["index"] = json!(t);
            Ok(())
        };
        let mut look = m["pbrMetallicRoughness"].take();
        if !look.is_object() {
            look = json!({});
        }
        slot(&mut file, &c.picture, &mut look["baseColorTexture"])?;
        slot(&mut file, &c.shine, &mut look["metallicRoughnessTexture"])?;
        slot(&mut file, &c.bumps, &mut m["normalTexture"])?;
        slot(&mut file, &c.glow_picture, &mut m["emissiveTexture"])?;
        if let Some(v) = c.colour {
            look["baseColorFactor"] = json!(v);
        }
        if let Some(v) = c.metal {
            look["metallicFactor"] = json!(v.clamp(0.0, 1.0));
        }
        if let Some(v) = c.rough {
            look["roughnessFactor"] = json!(v.clamp(0.0, 1.0));
        }
        if let (Some(v), true) = (c.bumpiness, m["normalTexture"].is_object()) {
            m["normalTexture"]["scale"] = json!(v.clamp(0.0, 4.0));
        }
        if let Some(v) = c.glow {
            m["emissiveFactor"] = json!(v.map(|v| v.clamp(0.0, 1.0)));
        }
        if let Some(v) = c.strength {
            m["extensions"]["KHR_materials_emissive_strength"] = json!({ "emissiveStrength": v.max(0.0) });
        }
        if let Some(kind) = &c.kind {
            let through = kind == "glass";
            m["alphaMode"] = json!(match kind.as_str() {
                "opaque" => "OPAQUE",
                "cut" => "MASK",
                "glass" | "blend" => "BLEND",
                other => anyhow::bail!("a material is opaque, cut, blend or glass, not {other}"),
            });
            m["extensions"]["KHR_materials_transmission"] = if through { json!({ "transmissionFactor": 1.0 }) } else { Value::Null };
        }
        m["pbrMetallicRoughness"] = look;
        if let Some(by) = c.repeat.filter(|v| *v > 0.0 && *v != 1.0) {
            repeat(&mut file, at, by)?;
        }
        tidy(&mut m);
        file.list("materials")[at] = m;
    }
    extensions(&mut file.json);
    file.write(out)?;
    materials(out)
}

/// Takes the nulls out of a material, and what is empty for it.
pub(super) fn tidy(v: &mut Value) {
    if let Value::Object(m) = v {
        let old: Map<String, Value> = std::mem::take(m);
        for (k, mut v) in old {
            tidy(&mut v);
            if !(v.is_null() || k == "extensions" && v.as_object().is_some_and(Map::is_empty)) {
                m.insert(k, v);
            }
        }
    }
}

/// Makes the pictures of a material repeat `by` times as often: its corners' picture coordinates, for its meshes alone.
fn repeat(file: &mut File, material: usize, by: f32) -> Result<()> {
    let at: Vec<(usize, usize, usize)> = file.json["meshes"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .flat_map(|(i, m)| m["primitives"].as_array().into_iter().flatten().enumerate().map(move |(k, p)| (i, k, p)))
        .filter(|(_, _, p)| p["material"].as_u64() == Some(material as u64))
        .filter_map(|(i, k, p)| Some((i, k, p["attributes"]["TEXCOORD_0"].as_u64()? as usize)))
        .collect();
    for (mesh, primitive, accessor) in at {
        let a = file.json["accessors"][accessor].clone();
        ensure!(a["componentType"] == 5126, "this model's picture coordinates can't be changed here");
        let view = a["bufferView"].as_u64().context("a list without its numbers")? as usize;
        let stride = file.json["bufferViews"][view]["byteStride"].as_u64().unwrap_or(8) as usize;
        let bytes = file.view_bytes(view).context("a .glb cut short")?;
        let start = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let mut made = Vec::with_capacity(count * 8);
        for i in 0..count {
            for part in bytes.get(start + i * stride..start + i * stride + 8).context("a .glb cut short")?.chunks_exact(4) {
                made.extend_from_slice(&(f32::from_le_bytes(part.try_into().unwrap()) * by).to_le_bytes());
            }
        }
        let view = file.view(&made);
        file.list("accessors").push(json!({ "bufferView": view, "componentType": 5126, "count": count, "type": "VEC2" }));
        let now = file.list("accessors").len() - 1;
        file.json["meshes"][mesh]["primitives"][primitive]["attributes"]["TEXCOORD_0"] = json!(now);
    }
    Ok(())
}

/// Writes one of a material's pictures (`what`: picture, bumps, shine or glow) out as a file, to be painted elsewhere.
pub fn picture(glb: &Path, material: usize, what: &str, out: &Path) -> Result<Value> {
    let file = File::read(glb)?;
    let m = &file.json["materials"][material];
    let slot = match what {
        "picture" => &m["pbrMetallicRoughness"]["baseColorTexture"],
        "bumps" => &m["normalTexture"],
        "shine" => &m["pbrMetallicRoughness"]["metallicRoughnessTexture"],
        "glow" => &m["emissiveTexture"],
        other => anyhow::bail!("a material has no {other}"),
    };
    let bytes = file.picture(slot, glb.parent().unwrap_or(Path::new(""))).context("this material has no such picture")?;
    let img = image::load_from_memory(&bytes)?;
    std::fs::create_dir_all(out.parent().context("no folder")?)?;
    img.save(out).with_context(|| format!("writing {}", out.display()))?;
    Ok(json!({ "out": out, "width": img.width(), "height": img.height() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(dir: &Path) -> PathBuf {
        let mut f = File { json: json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }] }), bin: Vec::new() };
        let floats = |v: &[f32]| v.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        let at = [floats(&[0., 0., 0., 1., 0., 0., 1., 1., 0., 0., 1., 0.]), floats(&[0., 0., 1., 0., 1., 1., 0., 1.]), [0u32, 1, 2, 0, 2, 3].iter().flat_map(|v| v.to_le_bytes()).collect()].map(|b| f.view(&b));
        for (view, number, count, kind) in [(at[0], 5126, 4, "VEC3"), (at[1], 5126, 4, "VEC2"), (at[2], 5125, 6, "SCALAR")] {
            f.list("accessors").push(json!({ "bufferView": view, "componentType": number, "count": count, "type": kind }));
        }
        (f.list("accessors")[0]["min"], f.list("accessors")[0]["max"]) = (json!([0.0, 0.0, 0.0]), json!([1.0, 1.0, 0.0]));
        let red = png(&image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 0, 0, 255]))).unwrap();
        let unused = png(&image::RgbaImage::from_pixel(64, 64, image::Rgba([1, 2, 3, 255]))).unwrap();
        f.texture(&unused, "unused");
        let t = f.texture(&red, "red");
        f.json["materials"] = json!([{ "name": "a", "pbrMetallicRoughness": { "baseColorTexture": { "index": t } } }]);
        f.json["meshes"] = json!([{ "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1 }, "indices": 2, "material": 0 }] }]);
        let out = dir.join("square.glb");
        f.write(&out).unwrap();
        out
    }

    #[test]
    fn a_material_is_changed_and_nothing_unused_is_kept() {
        let dir = std::env::temp_dir().join(format!("vcs-asset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let glb = square(&dir);
        assert_eq!(File::read(&glb).unwrap().json["images"].as_array().unwrap().len(), 1, "the unused picture stays");
        let bumps = dir.join("bumps.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([128, 128, 255, 255])).save(&bumps).unwrap();
        let out = dir.join("out.glb");
        let told = change(&glb, &json!({ "0": { "bumps": bumps, "bumpiness": 0.5, "rough": 0.2, "glow": [1.0, 0.5, 0.0], "strength": 3.0, "kind": "glass", "repeat": 4.0 } }), &out).unwrap();
        assert_eq!((told[0]["rough"].as_f64().unwrap() * 10.0).round(), 2.0);
        assert_eq!((told[0]["kind"].as_str(), told[0]["bumps"].as_bool(), told[0]["bumpiness"].as_f64(), told[0]["strength"].as_f64()), (Some("glass"), Some(true), Some(0.5), Some(3.0)));
        // the picture there before is there still, and the pictures repeat four times
        assert_eq!(told[0]["picture"], true);
        let img = dir.join("back.png");
        picture(&out, 0, "picture", &img).unwrap();
        assert_eq!(image::open(&img).unwrap().to_rgba8().get_pixel(0, 0)[0], 200);
        let taken = studio::take(&out).unwrap();
        assert!(taken.corners.iter().any(|c| c.uv == [4.0, 4.0]));
        assert_eq!(taken.materials[0].kind, Kind::Glass);
        // and it can be taken away again
        let told = change(&out, &json!({ "0": { "picture": "", "kind": "opaque" } }), &out).unwrap();
        assert_eq!((told[0]["picture"].as_bool(), told[0]["kind"].as_str()), (Some(false), Some("opaque")));
        assert_eq!(File::read(&out).unwrap().json["images"].as_array().unwrap().len(), 1);
        // the reader own models are built with takes it too
        gltf::import(&out).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
