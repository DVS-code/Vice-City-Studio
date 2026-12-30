//! Models with all of their materials, for a ray-traced view (VCS addition): colour, bumps, metal and roughness, glow
//! and glass, two layers where a wall or floor has them, and a tree of boxes over the triangles, all laid out as the
//! graphics card reads them. Baked once from the GLB into `<work>/world/studio…`, as [`crate::bake`] does for the map.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde_json::Value;
use sixng_core::texture::Fmt;
use sixng_core::ttpf;

use crate::bake::{EMBEDDED, Glb, beside, hash, unit};
use crate::blocks::{self, Block};
use crate::live;

/// Sides of the textures: each has its own shelf on the graphics card.
pub const SIDES: [u32; 6] = [16, 128, 256, 512, 1024, 2048];

/// Version of what is baked: a change here bakes everything anew.
const VERSION: &str = "studio1";

/// The folder of the models in it; those before had one picture for the ground.
const MODELS: &str = "models2";
const OLD_MODELS: &str = "models";

/// What a file starts with.
const MAGIC: u32 = 0x3153_4356; // "VCS1"

/// Bytes of a material, a vertex, and a triangle in a file.
pub const MATERIAL_BYTES: usize = 128;
pub const VERTEX_BYTES: usize = 40;
pub const TRIANGLE_BYTES: usize = 16;
pub const NODE_BYTES: usize = 32;

/// How light goes through a material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u32)]
pub enum Kind {
    Opaque = 0,
    /// There where the alpha of its texture is enough.
    Cut = 1,
    Glass = 2,
    /// Laid over what is behind it, by its alpha (a decal, a curtain).
    Blend = 3,
}

/// Bits of a material's flags.
pub(crate) mod flag {
    /// Seen from both sides.
    pub const BOTH: u32 = 1;
    /// Metal and roughness as glTF has them (roughness green, metal blue); without it as the game does (red, green).
    pub const GLTF: u32 = 2;
    /// The bumps' green points up the picture, as in glTF; without it down, as in the game.
    pub const GREEN_UP: u32 = 4;
    /// A second layer, by the alpha of the corners' colours.
    pub const LAYERS: u32 = 8;
    /// The first layer shows where that alpha is full, not the second.
    pub const TURNED: u32 = 16;
    /// What glows is the colour texture.
    pub const GLOW_BASE: u32 = 32;
    /// One layer of the ground, not a material of its own: colour, bumps, data (roughness green, tint mask alpha); its base is how often it
    /// repeats and the like, glow and roughness how it is tinted (`live::Look`).
    pub const LAYER: u32 = 1 << 11;
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Material {
    /// Colour, bumps, metal and roughness, glow; then colour, bumps, metal and roughness of the second layer.
    pub(crate) textures: [u64; 7],
    pub(crate) base: [f32; 4],
    pub(crate) glow: [f32; 3],
    pub(crate) roughness: f32,
    pub(crate) metal: f32,
    pub(crate) bumps: f32,
    pub(crate) kind: Kind,
    pub(crate) flags: u32,
    /// Hash of the shader's name.
    pub(crate) shader: u32,
    /// The material's place in the GLB.
    pub(crate) place: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    uv2: [f32; 2],
    /// Colour as sRGB, and how much of the second layer (of the ground: of the vertices' tint).
    colour: [u8; 4],
    /// Of the ground's layers.
    weights: [u8; 4],
}

/// What a texture is for: where it isn't a colour, its blocks may be the same but not its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Role {
    Colour,
    /// Colour whose alpha counts.
    Alpha,
    Data,
}

pub fn folder(work_dir: &Path) -> PathBuf {
    work_dir.join("world").join(VERSION)
}

/// Takes away the models baked by earlier versions; the textures are the same.
pub(crate) fn prune(work_dir: &Path) {
    let _ = std::fs::remove_dir_all(folder(work_dir).join(OLD_MODELS));
}

fn texture_file(work_dir: &Path, key: u64) -> PathBuf {
    folder(work_dir).join("textures").join(format!("{key:016x}.blocks"))
}

/// A texture: a byte of format ([`Block`]), one of its side (its place in [`SIDES`]), two spare, then its blocks.
pub fn texture(work_dir: &Path, key: u64) -> Result<Vec<u8>> {
    std::fs::read(texture_file(work_dir, key)).with_context(|| format!("no studio texture {key:016x}"))
}

/// The model in the GLB at `glb`; `None` when it has nothing to draw. `most`: the largest side of its textures.
///
/// `VCS1`, the box (min, max: 6 f32), the numbers of materials, corners, triangles and boxes (u32 each), then those:
/// - a material, 128 bytes: 7 texture keys (u64; colour, bumps, metal and roughness, glow, and the second layer's colour,
///   bumps, metal and roughness), colour (4 f32, linear), glow (3 f32), roughness, metal, bumps, kind, flags, shader,
///   place in the GLB, 4 spare. Of the ground ([`live::GROUND`]): the pictures of its weights and tint at the second layer's colour and
///   bumps, and in the upper half of its flags the number of the first of its four layers ([`flag::LAYER`])
/// - a corner, 40 bytes: position (3 f32), normal (i16 × 2, octahedral), texture coordinates (2 f32, twice), colour
///   (4 u8), weights of the ground's layers (4 u8)
/// - a triangle, 16 bytes: its corners and its material
/// - a box of the tree, 32 bytes: min (3 f32), first (u32), max (3 f32), count (u32; 0: the boxes at `first` and after)
pub fn model(game_root: &Path, work_dir: &Path, glb: &Path, most: u32) -> Result<Option<Vec<u8>>> {
    let modified = std::fs::metadata(glb)?.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let key = hash(format!("{}|{modified}|{most}", glb.display()).as_bytes());
    let file = folder(work_dir).join(MODELS).join(format!("{key:016x}.mesh"));
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok((!bytes.is_empty()).then_some(bytes));
    }
    let bytes = std::fs::read(glb)?;
    let open = Glb::read(&bytes)?;
    let place = |image: &str, role: Role| {
        if let Some(image) = image.strip_prefix(EMBEDDED).and_then(|at| at.parse::<usize>().ok()) {
            return embedded(work_dir, &open, image, role, most).unwrap_or_default();
        }
        bake(game_root, work_dir, &beside(glb, image), role, most).unwrap_or_default()
    };
    let (materials, vertices, triangles) = gather(&open, glb, true, place)?;
    let baked = if triangles.is_empty() { Vec::new() } else { pack(&materials, &vertices, triangles) };
    keep(&file, &baked)?;
    Ok((!baked.is_empty()).then_some(baked))
}

/// A picture of a model that was taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picture {
    File(PathBuf),
    /// The picture of this number inside the GLB.
    Inside(usize),
}

/// A material of a model that was taken apart, as [`Material`] has it.
#[derive(Debug, Clone)]
pub struct TakenMaterial {
    /// Colour, bumps, metal and roughness, glow; then colour, bumps, metal and roughness of the second layer.
    pub pictures: [Option<Picture>; 7],
    pub base: [f32; 4],
    pub glow: [f32; 3],
    pub roughness: f32,
    pub metal: f32,
    pub bumps: f32,
    pub kind: Kind,
    pub both: bool,
    /// Its place in the GLB.
    pub place: usize,
    /// Metal and roughness, and the bumps' green, as glTF has them and not as the game does.
    pub gltf: bool,
}

/// A corner of a model that was taken apart (Y up).
#[derive(Debug, Clone, Copy)]
pub struct TakenCorner {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
    /// sRGB.
    pub colour: [u8; 3],
    /// How much of the second layer shows, 0 to 1.
    pub second: f32,
}

/// A model with everything the view shows of it, for one who writes it another way.
pub struct Taken {
    pub materials: Vec<TakenMaterial>,
    pub corners: Vec<TakenCorner>,
    /// Three corners and the material of each triangle.
    pub triangles: Vec<[u32; 4]>,
}

/// Takes a GLB apart.
pub fn take(glb: &Path) -> Result<Taken> {
    let bytes = std::fs::read(glb).with_context(|| format!("reading {}", glb.display()))?;
    let open = Glb::read(&bytes)?;
    let names: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let place = |image: &str, _: Role| {
        let mut names = names.lock().unwrap();
        let at = names.iter().position(|name| name == image).unwrap_or_else(|| {
            names.push(image.to_owned());
            names.len() - 1
        });
        at as u64 + 1
    };
    let (materials, vertices, triangles) = gather(&open, glb, false, place)?;
    let names = names.into_inner().unwrap();
    let picture = |key: u64| {
        let name = names.get((key as usize).checked_sub(1)?)?;
        Some(match name.strip_prefix(EMBEDDED).and_then(|at| at.parse().ok()) {
            Some(at) => Picture::Inside(at),
            None => Picture::File(beside(glb, name)),
        })
    };
    let mut layers = vec![0_u32; vertices.len()];
    for [a, b, c, material] in &triangles {
        for corner in [a, b, c] {
            layers[*corner as usize] = materials[*material as usize].flags;
        }
    }
    Ok(Taken {
        corners: vertices
            .iter()
            .zip(layers)
            .map(|(one, flags)| {
                let much = f32::from(one.colour[3]) / 255.0;
                TakenCorner {
                    position: one.position,
                    normal: one.normal,
                    uv: one.uv,
                    uv2: one.uv2,
                    colour: [one.colour[0], one.colour[1], one.colour[2]],
                    second: if flags & flag::LAYERS == 0 { 0.0 } else if flags & flag::TURNED != 0 { 1.0 - much } else { much },
                }
            })
            .collect(),
        materials: materials
            .iter()
            .map(|one| TakenMaterial {
                pictures: one.textures.map(picture),
                base: one.base,
                glow: one.glow,
                roughness: one.roughness,
                metal: one.metal,
                bumps: one.bumps,
                kind: one.kind,
                both: one.flags & flag::BOTH != 0,
                place: one.place as usize,
                gltf: one.flags & flag::GLTF != 0,
            })
            .collect(),
        triangles,
    })
}

/// Writes a file whole: aside first, since another thread may write the same one, and one cut short would stay.
pub(crate) fn keep(file: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::create_dir_all(file.parent().context("no folder")?)?;
    let aside = file.with_extension(format!("{}.{:?}.tmp", std::process::id(), std::thread::current().id()).replace(['(', ')'], ""));
    std::fs::write(&aside, bytes)?;
    if std::fs::rename(&aside, file).is_err() {
        let _ = std::fs::remove_file(&aside);
    }
    ensure!(file.is_file(), "the file could not be written");
    Ok(())
}

/// The materials, corners and triangles of a GLB; `layered`: the ground with its four layers, not as a plain material.
#[allow(clippy::type_complexity)]
fn gather(glb: &Glb, path: &Path, layered: bool, place: impl Fn(&str, Role) -> u64 + Sync) -> Result<(Vec<Material>, Vec<Vertex>, Vec<[u32; 4]>)> {
    let list = glb.json["materials"].as_array().cloned().unwrap_or_default();
    let used: Vec<usize> = {
        let mut used: Vec<usize> = glb
            .meshes()
            .iter()
            .flat_map(|(mesh, _)| glb.json["meshes"][*mesh]["primitives"].as_array().into_iter().flatten())
            .map(|primitive| primitive["material"].as_u64().map_or(usize::MAX, |at| at as usize))
            .collect();
        used.sort_unstable();
        used.dedup();
        used
    };
    // reading and squeezing pictures is most of the work
    let made: Vec<(usize, Option<Material>, Option<live::Look>)> = used
        .par_iter()
        .map(|at| {
            let told = list.get(*at).unwrap_or(&Value::Null);
            // the mask in the alpha of the data has to stay
            let of_ground = |image: &str, slot: usize| {
                place(image, if slot == 13 || slot < 12 && slot % 3 == 0 { Role::Colour } else if slot < 12 && slot % 3 == 2 { Role::Alpha } else { Role::Data })
            };
            (*at, material(glb, path, told, *at, &place), if layered { live::ground(glb, told, of_ground) } else { None })
        })
        .collect();
    let mut materials = Vec::new();
    let mut numbers: HashMap<usize, u32> = HashMap::new();
    let mut grounds = Vec::new();
    for (at, material, ground) in made {
        if let Some(material) = material {
            numbers.insert(at, materials.len() as u32);
            if let Some(ground) = ground {
                grounds.push((materials.len(), ground));
            }
            materials.push(material);
        }
    }
    // the layers after all else: no triangle has them
    for (at, ground) in grounds {
        let first = materials.len() as u32;
        if first > 0xFFFF {
            break;
        }
        let one = &mut materials[at];
        one.textures = [one.textures[0], 0, 0, 0, ground.pictures[12], ground.pictures[13], 0];
        one.flags = one.flags & flag::BOTH | ground.flags | first << 16;
        (one.kind, one.metal, one.roughness, one.glow) = (Kind::Opaque, 0.0, 1.0, [0.0; 3]);
        let shader = one.shader;
        materials.extend((0..4).map(|layer| {
            let [mask, much, corners, picture] = ground.tint[layer];
            let [colour, bumps, data] = [0, 1, 2].map(|of| ground.pictures[layer * 3 + of]);
            Material {
                textures: [colour, bumps, data, 0, 0, 0, 0],
                base: ground.repeat[layer],
                glow: [mask, much, corners],
                roughness: picture,
                metal: 0.0,
                bumps: 1.0,
                kind: Kind::Opaque,
                flags: flag::LAYER,
                shader,
                place: u32::MAX,
            }
        }));
    }
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut triangles: Vec<[u32; 4]> = Vec::new();
    for (mesh, matrix) in glb.meshes() {
        for primitive in glb.json["meshes"][mesh]["primitives"].as_array().into_iter().flatten() {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let at = primitive["material"].as_u64().map_or(usize::MAX, |at| at as usize);
            let Some(&number) = numbers.get(&at) else { continue };
            let attributes = &primitive["attributes"];
            let Some((positions, 3)) = glb.floats(&attributes["POSITION"]) else { continue };
            let count = positions.len() / 3;
            let indices = glb.indices(&primitive["indices"]).unwrap_or_else(|| (0..count as u32).collect());
            if indices.is_empty() || indices.iter().any(|index| *index as usize >= count) {
                continue;
            }
            let wide = |name: &str, least: usize| glb.floats(&attributes[name]).filter(|(_, width)| *width >= least);
            let (normals, uvs, uvs2) = (wide("NORMAL", 3), wide("TEXCOORD_0", 2), wide("TEXCOORD_1", 2));
            let (colours, raw) = (wide("COLOR_0", 3), wide("_COLOR0", 4));
            let ground = materials[number as usize].flags & live::GROUND != 0;
            let weights = wide("_COLOR1", 4).filter(|_| ground);
            // the raw colours of a model are bytes, written as such
            let whole = |values: &Option<(Vec<f32>, usize)>| ground && values.as_ref().is_some_and(|(values, _)| values.iter().any(|value| *value > 1.0));
            let (raw_bytes, weight_bytes) = (whole(&raw), whole(&weights));
            let byte = |value: f32, bytes: bool| (if bytes { value } else { value * 255.0 }).clamp(0.0, 255.0).round() as u8;
            let get = |values: &Option<(Vec<f32>, usize)>, at: usize, part: usize, rest: f32| {
                values.as_ref().filter(|(_, width)| part < *width).and_then(|(values, width)| values.get(at * width + part).copied()).unwrap_or(rest)
            };
            let first = vertices.len() as u32;
            for at in 0..count {
                let [x, y, z] = [0, 1, 2].map(|axis| positions[at * 3 + axis]);
                let [nx, ny, nz] = [0, 1, 2].map(|axis| get(&normals, at, axis, 0.0));
                let position = [0, 1, 2].map(|row| matrix[row] * x + matrix[4 + row] * y + matrix[8 + row] * z + matrix[12 + row]);
                if position.iter().any(|value| !value.is_finite()) {
                    bail!("positions that are not numbers");
                }
                let shade = |value: f32| (value.max(0.0).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8;
                let uv = [get(&uvs, at, 0, 0.0), get(&uvs, at, 1, 0.0)];
                let layer = get(&raw, at, 3, 0.0);
                let layer = if layer > 1.0 { layer / 255.0 } else { layer };
                vertices.push(Vertex {
                    position,
                    normal: unit([0, 1, 2].map(|row| matrix[row] * nx + matrix[4 + row] * ny + matrix[8 + row] * nz)),
                    uv,
                    uv2: [get(&uvs2, at, 0, uv[0]), get(&uvs2, at, 1, uv[1])],
                    colour: if ground {
                        std::array::from_fn(|channel| if raw.is_some() { byte(get(&raw, at, channel, 0.0), raw_bytes) } else { [255, 255, 255, 0][channel] })
                    } else {
                        [shade(get(&colours, at, 0, 1.0)), shade(get(&colours, at, 1, 1.0)), shade(get(&colours, at, 2, 1.0)), (layer.clamp(0.0, 1.0) * 255.0).round() as u8]
                    },
                    weights: std::array::from_fn(|channel| byte(get(&weights, at, channel, 0.0), weight_bytes)),
                });
            }
            let whole: Vec<[u32; 3]> = indices.as_chunks::<3>().0.iter().map(|three| three.map(|index| first + index)).collect();
            if normals.is_none() {
                faces(&mut vertices, first as usize, &whole);
            }
            triangles.extend(whole.iter().filter(|[a, b, c]| a != b && b != c && a != c).map(|[a, b, c]| [*a, *b, *c, number]));
        }
    }
    Ok((materials, vertices, triangles))
}

/// Gives the corners from `first` the normals of their faces.
fn faces(vertices: &mut [Vertex], first: usize, triangles: &[[u32; 3]]) {
    let mut sums = vec![[0.0_f32; 3]; vertices.len() - first];
    for triangle in triangles {
        let [a, b, c] = triangle.map(|index| vertices[index as usize].position);
        let [u, v] = [b, c].map(|point| [point[0] - a[0], point[1] - a[1], point[2] - a[2]]);
        let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for index in triangle {
            for axis in 0..3 {
                sums[*index as usize - first][axis] += normal[axis];
            }
        }
    }
    for (vertex, sum) in vertices[first..].iter_mut().zip(sums) {
        vertex.normal = unit(sum);
    }
}

fn numbers<const N: usize>(value: &Value, rest: [f32; N]) -> [f32; N] {
    std::array::from_fn(|at| value[at].as_f64().map_or(rest[at], |number| number as f32))
}

/// One material of a GLB: the game's own from what its export tells of its shader (`extras`), another by glTF's rules.
/// `None` when nothing is seen of it.
pub(crate) fn material(glb: &Glb, _path: &Path, material: &Value, at: usize, place: &(impl Fn(&str, Role) -> u64 + Sync)) -> Option<Material> {
    let extras = &material["extras"];
    let class = extras["classification"]["class"].as_str().unwrap_or("");
    let look = &material["pbrMetallicRoughness"];
    let extensions = &material["extensions"];
    let base = numbers(&look["baseColorFactor"], [1.0; 4]);
    let kind = match material["alphaMode"].as_str() {
        _ if extensions["KHR_materials_transmission"]["transmissionFactor"].as_f64().unwrap_or(0.0) > 0.3 => Kind::Glass,
        Some("MASK") => Kind::Cut,
        Some("BLEND") if matches!(class, "glass" | "window" | "water") => Kind::Glass,
        // a plain see-through material of somebody's own model
        Some("BLEND") if class.is_empty() && look["baseColorTexture"].is_null() => Kind::Glass,
        Some("BLEND") => Kind::Blend,
        _ => Kind::Opaque,
    };
    if (kind != Kind::Opaque && base[3] <= 0.004) || extras["classification"]["stand_in"] == "hidden" {
        return None;
    }
    let image = |slot: &Value| -> Option<String> {
        let source = glb.json["textures"][slot["index"].as_u64()? as usize]["source"].as_u64()?;
        let image = &glb.json["images"][source as usize];
        image["uri"].as_str().map(str::to_owned).or_else(|| image["bufferView"].as_u64().map(|_| format!("{EMBEDDED}{source}")))
    };
    let key = |slot: &Value, role: Role| image(slot).map_or(0, |image| place(&image, role));
    // a texture the export names in `extras`, by the hash of its slot, or by its place in the shader's list
    let entries = extras["textures"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let named = |wanted: &str| entries.iter().find(|entry| entry["param_hash"] == wanted).and_then(|entry| entry["png"].as_str());
    let picture = |png: &str| sibling(glb, png);
    let role = if kind == Kind::Opaque { Role::Colour } else { Role::Alpha };
    let of = |slot: &Value, role: Role| slot["png"].as_str().map_or(0, |png| place(&picture(png), role));

    let mut made = Material {
        textures: [key(&look["baseColorTexture"], role), key(&material["normalTexture"], Role::Data), 0, 0, 0, 0, 0],
        base,
        glow: [0.0; 3],
        roughness: look["roughnessFactor"].as_f64().unwrap_or(1.0) as f32,
        metal: look["metallicFactor"].as_f64().unwrap_or(1.0) as f32,
        bumps: material["normalTexture"]["scale"].as_f64().unwrap_or(1.0) as f32,
        kind,
        flags: 0,
        shader: extras["shader_name_hash"].as_str().and_then(|hash| u32::from_str_radix(hash, 16).ok()).unwrap_or(0),
        place: at as u32,
    };
    if material["doubleSided"].as_bool().unwrap_or(false) {
        made.flags |= flag::BOTH;
    }
    let game = !extras["shader_name_hash"].is_null();
    let values = &extras["values"];
    if game {
        made.bumps = values["bumpiness"].as_f64().map_or(1.0, |much| much as f32).clamp(0.0, 4.0);
        if let Some(png) = named("c6f46e79") {
            made.textures[2] = place(&picture(png), Role::Data);
        }
        if made.textures[2] != 0 {
            (made.metal, made.roughness) = (1.0, 1.0);
        } else if look["metallicFactor"].as_f64() == Some(0.0) && look["roughnessFactor"].as_f64() == Some(0.8) {
            // what that texture holds most often, where it is not in the install
            made.roughness = 0.59;
        }
        let layers = extras["multilayer"]["layers"].as_array().map(Vec::as_slice).unwrap_or(&[]);
        if let [first, second] = layers {
            for (at, slot, role) in [(0, &first["colour"], role), (1, &first["normal"], Role::Data), (2, &first["two_channel"], Role::Data), (4, &second["colour"], role), (5, &second["normal"], Role::Data), (6, &second["two_channel"], Role::Data)] {
                made.textures[at] = of(slot, role);
            }
            if made.textures[4] != 0 {
                made.flags |= flag::LAYERS;
                if first["weight"] == "COLOR0.a" {
                    made.flags |= flag::TURNED;
                }
            }
            if made.textures[2] != 0 {
                (made.metal, made.roughness) = (1.0, 1.0);
            }
        }
    } else {
        made.flags |= flag::GLTF | flag::GREEN_UP;
        made.textures[2] = key(&look["metallicRoughnessTexture"], Role::Data);
    }
    let mut glow = numbers(&material["emissiveFactor"], [0.0; 3]);
    // the export says that a shader shines when it knows its name; its strength says so of every one
    let unnamed = game && glow == [0.0; 3] && values["emissivemultiplier"].as_f64().is_some_and(|much| much > 0.0);
    if unnamed {
        glow = [1.0; 3];
        made.textures[3] = named("8e0d63ee").map_or(made.textures[0], |png| place(&picture(png), Role::Colour));
    }
    if glow.iter().any(|part| *part > 0.0) {
        let texture = &material["emissiveTexture"];
        made.textures[3] = if unnamed { made.textures[3] } else if texture["index"] == look["baseColorTexture"]["index"] { made.textures[0] } else { key(texture, Role::Colour) };
        if made.textures[3] == made.textures[0] {
            made.flags |= flag::GLOW_BASE;
        }
        let much = if game {
            values["emissivemultiplier"].as_f64().unwrap_or(50.0)
        } else {
            // the strength Blender writes is a brightness of its own; in the game a lamp looks like it with this much more
            480.0 * extensions["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64().unwrap_or(1.0)
        } as f32;
        let tint = numbers(&values["7ab0fd74"], [1.0; 3]);
        made.glow = std::array::from_fn(|part| glow[part] * tint[part] * much);
    }
    if kind == Kind::Glass && game {
        // what a few millimetres of it take away of each colour, and what its texture tints
        let eats = numbers(&values["1c250a16"], [0.0; 3]);
        let through: [f32; 3] = std::array::from_fn(|part| (-eats[part].max(0.0) * 0.02).exp());
        made.base = [base[0] * through[0], base[1] * through[1], base[2] * through[2], base[3]];
        if made.textures[2] == 0 {
            made.roughness = 0.03;
        }
        made.metal = 0.0;
    }
    Some(made)
}

/// A texture an export names (`textures/ttpf/….png`, from the export's root) as the GLB's own links do.
pub(crate) fn sibling(glb: &Glb, png: &str) -> String {
    static NONE: &str = "";
    let up = glb.json["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|image| image["uri"].as_str())
        .find_map(|uri| uri.find("textures/").map(|at| &uri[..at]))
        .unwrap_or(NONE);
    match png.find("textures/") {
        Some(at) => format!("{up}{}", &png[at..]),
        None => format!("{up}{png}"),
    }
}

/// Bakes the picture at `png`, at most `most` pixels a side; its key. One of a store is taken from there in its own
/// blocks when it fits; the others are squeezed here.
fn bake(game_root: &Path, work_dir: &Path, png: &Path, role: Role, most: u32) -> Result<u64> {
    let stored = png.file_stem().and_then(|name| name.to_str()).filter(|name| name.len() == 16).and_then(|name| u64::from_str_radix(name, 16).ok());
    // one of a store is the same whichever model names it
    let key = match stored {
        Some(stored) => hash(format!("{stored:016x}|{role:?}|{most}").as_bytes()),
        None => hash(format!("{}|{role:?}|{most}", png.display()).as_bytes()),
    } | 1;
    let file = texture_file(work_dir, key);
    if file.is_file() {
        return Ok(key);
    }
    let bytes = match stored.and_then(|stored| from_store(game_root, stored, most)) {
        Some(bytes) => bytes,
        None => {
            if !png.is_file()
                && let (Some((store, texture)), Some(dir)) = (stored.and_then(|stored| ttpf::global(game_root).get(stored)), png.parent())
            {
                ttpf::write_png(store, texture, dir, false)?;
            }
            let picture = image::open(png).with_context(|| format!("reading {}", png.display()))?.to_rgba8();
            squeeze(&picture, role, most)
        }
    };
    keep(&file, &bytes)?;
    Ok(key)
}

/// A picture inside the GLB, baked; `seed` tells it from others.
fn embedded(work_dir: &Path, glb: &Glb, image: usize, role: Role, most: u32) -> Result<u64> {
    let view = glb.json["images"][image]["bufferView"].as_u64().context("the picture has no buffer view")?;
    let data = glb.view(view as usize).context("the picture is outside the GLB")?;
    // by what it shows: a GLB written again with one material changed keeps the rest of its pictures
    let key = hash(format!("{:016x}|{}|{role:?}|{most}", hash(data), data.len()).as_bytes()) | 1;
    let file = texture_file(work_dir, key);
    if file.is_file() {
        return Ok(key);
    }
    let picture = image::load_from_memory(data).context("reading a picture inside the GLB")?.to_rgba8();
    keep(&file, &squeeze(&picture, role, most))?;
    Ok(key)
}

fn header(block: Block, side: u32) -> Vec<u8> {
    vec![block as u8, SIDES.iter().position(|known| *known == side).unwrap_or(0) as u8, 0, 0]
}

/// A square texture of the store in its own blocks: only its largest picture of at most `most` a side.
fn from_store(game_root: &Path, stored: u64, most: u32) -> Option<Vec<u8>> {
    let (store, texture) = ttpf::global(game_root).get(stored)?;
    let block = match Fmt::from_dxgi(texture.dxgi_format) {
        Fmt::Bc1 => Block::Bc1,
        Fmt::Bc3 => Block::Bc3,
        Fmt::Bc7 => Block::Bc7,
        _ => return None,
    };
    if texture.width != texture.height || texture.slices() != 1 || !texture.width.is_power_of_two() {
        return None;
    }
    let side = *SIDES.iter().rev().find(|side| **side <= most.min(texture.width))?;
    let mip = (texture.width / side).ilog2();
    let layout = texture.layout()?;
    if layout.mips.len() <= mip as usize || store.best_mip(texture)? > mip {
        return None;
    }
    let data = store.data(texture).ok()?;
    let level = layout.untile(&data, mip as usize);
    let mut bytes = header(block, side);
    bytes.extend_from_slice(level.get(..block.bytes(side))?);
    Some(bytes)
}

/// A square RGBA picture of `side` pixels as BC1 blocks, without a header.
pub fn bc1(rgba: &[u8], side: u32) -> Vec<u8> {
    blocks::compress(rgba, side, Block::Bc1)
}

/// A picture as square blocks, of the side nearest its own that is no more than `most`.
fn squeeze(picture: &image::RgbaImage, role: Role, most: u32) -> Vec<u8> {
    let largest = picture.width().max(picture.height());
    let side = *SIDES.iter().find(|side| **side >= largest.min(most)).unwrap_or(&SIDES[SIDES.len() - 1]);
    let side = side.min(*SIDES.iter().rev().find(|side| **side <= most).unwrap_or(&SIDES[0]));
    let block = if role == Role::Alpha && picture.pixels().any(|pixel| pixel[3] < 250) { Block::Bc3 } else { Block::Bc1 };
    let mut bytes = header(block, side);
    if (picture.width(), picture.height()) == (side, side) {
        bytes.extend(blocks::compress(picture.as_raw(), side, block));
    } else {
        let level = image::imageops::resize(picture, side, side, image::imageops::FilterType::Triangle);
        bytes.extend(blocks::compress(level.as_raw(), side, block));
    }
    bytes
}

/// A box of the tree.
#[derive(Debug, Clone, Copy)]
struct Node {
    min: [f32; 3],
    /// The first of its triangles, or the first of its two boxes.
    first: u32,
    max: [f32; 3],
    /// How many triangles; 0 for a box of boxes.
    count: u32,
}

const EMPTY: ([f32; 3], [f32; 3]) = ([f32::MAX; 3], [f32::MIN; 3]);

fn grow(of: &mut ([f32; 3], [f32; 3]), min: [f32; 3], max: [f32; 3]) {
    for axis in 0..3 {
        of.0[axis] = of.0[axis].min(min[axis]);
        of.1[axis] = of.1[axis].max(max[axis]);
    }
}

fn area((min, max): ([f32; 3], [f32; 3])) -> f32 {
    let [x, y, z] = [0, 1, 2].map(|axis| (max[axis] - min[axis]).max(0.0));
    x * y + y * z + z * x
}

/// The most boxes one inside another: what the card's list of boxes still to look at has room for.
const DEEPEST: u32 = 40;

/// Orders `triangles` and puts boxes over them: split where the areas of the two halves cost a ray the least.
fn tree(vertices: &[Vertex], triangles: &mut Vec<[u32; 4]>) -> Vec<Node> {
    const BINS: usize = 16;
    struct One {
        min: [f32; 3],
        max: [f32; 3],
        middle: [f32; 3],
        triangle: [u32; 4],
    }
    let mut all: Vec<One> = triangles
        .iter()
        .map(|triangle| {
            let mut within = EMPTY;
            for corner in &triangle[..3] {
                let at = vertices[*corner as usize].position;
                grow(&mut within, at, at);
            }
            One { min: within.0, max: within.1, middle: std::array::from_fn(|axis| (within.0[axis] + within.1[axis]) / 2.0), triangle: *triangle }
        })
        .collect();
    let mut nodes = vec![Node { min: [0.0; 3], first: 0, max: [0.0; 3], count: 0 }];
    let mut left = vec![(0_usize, 0_usize, all.len(), 0_u32)];
    while let Some((node, from, to, deep)) = left.pop() {
        let (mut within, mut middles) = (EMPTY, EMPTY);
        for one in &all[from..to] {
            grow(&mut within, one.min, one.max);
            grow(&mut middles, one.middle, one.middle);
        }
        let count = to - from;
        (nodes[node].min, nodes[node].max) = within;
        let leaf = |nodes: &mut Vec<Node>| (nodes[node].first, nodes[node].count) = (from as u32, count as u32);
        if count <= 2 || deep >= DEEPEST {
            leaf(&mut nodes);
            continue;
        }
        let mut best: Option<(f32, usize, usize)> = None;
        for axis in 0..3 {
            let wide = middles.1[axis] - middles.0[axis];
            if wide <= 1e-9 {
                continue;
            }
            let mut bins = [(EMPTY, 0_usize); BINS];
            for one in &all[from..to] {
                let bin = (((one.middle[axis] - middles.0[axis]) / wide * BINS as f32) as usize).min(BINS - 1);
                grow(&mut bins[bin].0, one.min, one.max);
                bins[bin].1 += 1;
            }
            let mut after = [(0.0_f32, 0_usize); BINS];
            let (mut seen, mut many) = (EMPTY, 0);
            for bin in (1..BINS).rev() {
                grow(&mut seen, bins[bin].0.0, bins[bin].0.1);
                many += bins[bin].1;
                after[bin] = (area(seen), many);
            }
            (seen, many) = (EMPTY, 0);
            for bin in 0..BINS - 1 {
                grow(&mut seen, bins[bin].0.0, bins[bin].0.1);
                many += bins[bin].1;
                let (rest, others) = after[bin + 1];
                if many == 0 || others == 0 {
                    continue;
                }
                let cost = area(seen) * many as f32 + rest * others as f32;
                if best.is_none_or(|(least, _, _)| cost < least) {
                    best = Some((cost, axis, bin));
                }
            }
        }
        let whole = area(within) * count as f32;
        let middle = match best {
            Some((cost, axis, bin)) if cost + area(within) < whole || count > 8 => {
                let wide = middles.1[axis] - middles.0[axis];
                let side = |one: &One| (((one.middle[axis] - middles.0[axis]) / wide * BINS as f32) as usize).min(BINS - 1) <= bin;
                let (mut low, mut high) = (from, to);
                while low < high {
                    if side(&all[low]) {
                        low += 1;
                    } else {
                        high -= 1;
                        all.swap(low, high);
                    }
                }
                low
            }
            // all of them in one place
            None if count > 8 => from + count / 2,
            _ => {
                leaf(&mut nodes);
                continue;
            }
        };
        let first = nodes.len();
        nodes[node].first = first as u32;
        nodes[node].count = 0;
        nodes.extend([Node { min: [0.0; 3], first: 0, max: [0.0; 3], count: 0 }; 2]);
        left.push((first, from, middle, deep + 1));
        left.push((first + 1, middle, to, deep + 1));
    }
    *triangles = all.into_iter().map(|one| one.triangle).collect();
    nodes
}

/// A direction as two i16: the sphere unfolded onto a square.
pub(crate) fn octahedral([x, y, z]: [f32; 3]) -> [i16; 2] {
    let sum = (x.abs() + y.abs() + z.abs()).max(1e-9);
    let (mut u, mut v) = (x / sum, y / sum);
    if z < 0.0 {
        let sign = |value: f32| if value < 0.0 { -1.0 } else { 1.0 };
        (u, v) = ((1.0 - v.abs()) * sign(u), (1.0 - u.abs()) * sign(v));
    }
    [u, v].map(|value| (value.clamp(-1.0, 1.0) * 32767.0).round() as i16)
}

fn pack(materials: &[Material], vertices: &[Vertex], mut triangles: Vec<[u32; 4]>) -> Vec<u8> {
    let nodes = tree(vertices, &mut triangles);
    let mut out = Vec::with_capacity(44 + materials.len() * MATERIAL_BYTES + vertices.len() * VERTEX_BYTES + triangles.len() * TRIANGLE_BYTES + nodes.len() * NODE_BYTES);
    let word = |out: &mut Vec<u8>, value: u32| out.extend_from_slice(&value.to_le_bytes());
    let real = |out: &mut Vec<u8>, value: f32| out.extend_from_slice(&value.to_le_bytes());
    word(&mut out, MAGIC);
    nodes[0].min.iter().chain(&nodes[0].max).for_each(|value| real(&mut out, *value));
    for many in [materials.len(), vertices.len(), triangles.len(), nodes.len()] {
        word(&mut out, many as u32);
    }
    for one in materials {
        let start = out.len();
        one.textures.iter().for_each(|key| out.extend_from_slice(&key.to_le_bytes()));
        one.base.iter().chain(&one.glow).chain(&[one.roughness, one.metal, one.bumps]).for_each(|value| real(&mut out, *value));
        for value in [one.kind as u32, one.flags, one.shader, one.place] {
            word(&mut out, value);
        }
        out.resize(start + MATERIAL_BYTES, 0);
    }
    for one in vertices {
        one.position.iter().for_each(|value| real(&mut out, *value));
        octahedral(one.normal).iter().for_each(|value| out.extend_from_slice(&value.to_le_bytes()));
        one.uv.iter().chain(&one.uv2).for_each(|value| real(&mut out, *value));
        out.extend_from_slice(&one.colour);
        out.extend_from_slice(&one.weights);
    }
    for triangle in &triangles {
        triangle.iter().for_each(|value| word(&mut out, *value));
    }
    for node in &nodes {
        node.min.iter().for_each(|value| real(&mut out, *value));
        word(&mut out, node.first);
        node.max.iter().for_each(|value| real(&mut out, *value));
        word(&mut out, node.count);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f32, y: f32, z: f32) -> Vertex {
        Vertex { position: [x, y, z], normal: [0.0, 1.0, 0.0], uv: [0.0; 2], uv2: [0.0; 2], colour: [255, 255, 255, 0], weights: [0; 4] }
    }

    #[test]
    fn every_triangle_is_in_one_leaf_inside_its_boxes() {
        let mut vertices = Vec::new();
        let mut triangles = Vec::new();
        for at in 0..500_u32 {
            // a scatter, and a heap of them in one place
            let (x, y, z) = if at % 5 == 0 { (1.0, 1.0, 1.0) } else { ((at * 37 % 101) as f32, (at * 53 % 97) as f32, (at * 71 % 89) as f32) };
            vertices.extend([corner(x, y, z), corner(x + 1.0, y, z), corner(x, y, z + 1.0)]);
            triangles.push([at * 3, at * 3 + 1, at * 3 + 2, at]);
        }
        let nodes = tree(&vertices, &mut triangles);
        let mut seen = vec![0; 500];
        let mut left = vec![(0_usize, 0)];
        while let Some((at, deep)) = left.pop() {
            assert!(deep <= DEEPEST);
            let node = nodes[at];
            if node.count == 0 {
                for child in [node.first, node.first + 1] {
                    let inner = nodes[child as usize];
                    assert!((0..3).all(|axis| inner.min[axis] >= node.min[axis] && inner.max[axis] <= node.max[axis]));
                    left.push((child as usize, deep + 1));
                }
                continue;
            }
            for triangle in &triangles[node.first as usize..(node.first + node.count) as usize] {
                seen[triangle[3] as usize] += 1;
                for corner in &triangle[..3] {
                    let place = vertices[*corner as usize].position;
                    assert!((0..3).all(|axis| place[axis] >= node.min[axis] && place[axis] <= node.max[axis]));
                }
            }
        }
        assert!(seen.iter().all(|times| *times == 1));
    }

    #[test]
    fn directions_come_back() {
        for direction in [[0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [0.6, -0.48, -0.64], [-0.36, 0.48, 0.8]] {
            let [u, v] = octahedral(direction).map(|value| f32::from(value) / 32767.0);
            let mut back = [u, v, 1.0 - u.abs() - v.abs()];
            let under = (-back[2]).max(0.0);
            back[0] += if back[0] >= 0.0 { -under } else { under };
            back[1] += if back[1] >= 0.0 { -under } else { under };
            let back = unit(back);
            assert!((0..3).all(|axis| (back[axis] - direction[axis]).abs() < 0.001), "{direction:?} {back:?}");
        }
    }

    #[test]
    fn materials_of_ones_own_and_of_the_game() {
        let glb = |material: Value| {
            let json = serde_json::to_vec(&serde_json::json!({ "materials": [material], "images": [{"uri": "../../textures/ttpf/00000000000000aa.png"}], "textures": [{"source": 0}] })).unwrap();
            let mut bytes = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
            bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
            bytes.extend_from_slice(b"JSON");
            bytes.extend_from_slice(&json);
            bytes.extend_from_slice(&[0; 8]);
            bytes
        };
        let place = |image: &str, _: Role| if image == "../../textures/ttpf/00000000000000aa.png" { 1 } else if image.ends_with("bb.png") && image.starts_with("../../textures/ttpf/") { 2 } else { 9 };
        let read = |material_json: Value| {
            let bytes = glb(material_json);
            let open = Glb::read(&bytes).unwrap();
            material(&open, Path::new(""), &open.json["materials"][0], 0, &place)
        };
        let own = read(serde_json::json!({ "pbrMetallicRoughness": { "metallicFactor": 0.5, "roughnessFactor": 0.2 }, "emissiveFactor": [1, 0, 0] })).unwrap();
        assert_eq!((own.metal, own.roughness, own.flags & flag::GLTF, own.glow), (0.5, 0.2, flag::GLTF, [480.0, 0.0, 0.0]));
        let game = read(serde_json::json!({
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 }, "metallicFactor": 0.0, "roughnessFactor": 0.8 }, "emissiveFactor": [1, 1, 1], "emissiveTexture": { "index": 0 },
            "extras": { "shader_name_hash": "4035d47e", "classification": { "class": "opaque" }, "values": { "emissivemultiplier": 150.0, "7ab0fd74": [1.0, 0.5, 0.0], "bumpiness": 0.25 },
                "textures": [{ "param_hash": "c6f46e79", "png": "textures/ttpf/00000000000000bb.png" }] }
        }))
        .unwrap();
        assert_eq!(game.textures[..4], [1, 0, 2, 1]);
        assert_eq!((game.metal, game.roughness, game.bumps, game.glow, game.shader), (1.0, 1.0, 0.25, [150.0, 75.0, 0.0], 0x4035_d47e));
        assert_eq!(game.flags, flag::GLOW_BASE);
        assert!(read(serde_json::json!({ "alphaMode": "MASK", "extras": { "classification": { "stand_in": "hidden" } } })).is_none());
    }

    #[test]
    fn the_ground_is_traced_with_its_layers_but_exported_plain() {
        let glb = live::tests::triangle(&live::tests::ground());
        let open = Glb::read(&glb).unwrap();
        let place = |image: &str, role: Role| image.len() as u64 * 10 + role as u64;
        let (materials, vertices, triangles) = gather(&open, Path::new("a.glb"), true, place).unwrap();
        assert_eq!((materials.len(), triangles.as_slice()), (5, [[0, 1, 2, 0]].as_slice()));
        let name = |name: &str| (name.len() + "../textures/".len()) as u64 * 10;
        assert_eq!((materials[0].flags, materials[0].textures[4..6].to_vec()), (live::GROUND | live::LOOKUP | 1 << 16, vec![name("lookup") + Role::Data as u64, 0]));
        assert_eq!([1, 2, 3, 4].map(|at| materials[at].textures[0]), ["a", "bb", "ccc", "dddd"].map(name));
        assert_eq!((materials[1].flags, materials[1].base, materials[1].glow, materials[1].roughness), (flag::LAYER, [128.0, 128.0, 0.0, 1.3], [0.5, 0.9, 1.5], -2.0));
        assert_eq!((vertices[0].colour, vertices[0].weights), ([200, 100, 50, 10], [255, 0, 0, 255]));
        let bytes = pack(&materials, &vertices, triangles);
        assert_eq!(bytes[44 + 5 * MATERIAL_BYTES + 32..44 + 5 * MATERIAL_BYTES + 40], [200, 100, 50, 10, 255, 0, 0, 255]);
        // for one who writes the model another way it is one material
        let (plain, corners, _) = gather(&open, Path::new("a.glb"), false, place).unwrap();
        assert_eq!((plain.len(), plain[0].flags & live::GROUND, corners[0].weights), (1, 0, [0; 4]));
    }
}
