//! Models of the world for the live view, with all of their materials (VCS addition): colour, bumps, metal and roughness,
//! glow, a second layer, and the ground's four layers with the way they blend. The vertices and indices go to the graphics
//! card as they are. Baked once from the GLB into `<work>/world/live…`; pictures of the game's stores are not copied there but
//! read from the store when they are asked for, only as large as they are seen.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde_json::Value;
use sixng_core::texture::Fmt;
use sixng_core::ttpf;

use crate::bake::{EMBEDDED, Glb, beside, hash, unit};
use crate::blocks::{self, Block};
use crate::studio::{self, Kind, Role, flag, keep, octahedral};

/// Version of what is baked: a change here bakes everything anew.
const VERSION: &str = "live1";

/// What was baked for the view before, in the same folder.
const OLD: [&str; 1] = ["bake1"];

/// The largest side of a picture kept or handed out.
pub const MOST: u32 = 1024;

/// Pictures of a material.
pub const PICTURES: usize = 16;

/// Bytes of what is told of a part before its vertices.
pub const PART_BYTES: usize = 16 + PICTURES * 8 + 176;

/// Bytes of a vertex: position (3 f32), normal (2 i16, octahedral), texture coordinates (2 f32), colour (4 u8, sRGB); one of a
/// model with layers then has a second pair of texture coordinates (2 f32) and the weights of the ground's layers (4 u8).
pub const NARROW: usize = 28;
pub const WIDE: usize = 40;

/// More of a part's flags, above those of [`flag`].
pub const GROUND: u32 = 1 << 8;
/// The ground's weights are in a picture where the vertices don't have them.
pub const LOOKUP: u32 = 1 << 9;
pub const TINT: u32 = 1 << 10;

pub fn folder(work_dir: &Path) -> PathBuf {
    work_dir.join("world").join(VERSION)
}

/// Takes away what earlier versions baked: nothing reads it any more, and it can be gigabytes.
pub fn prune(work_dir: &Path) {
    for old in OLD {
        let _ = std::fs::remove_dir_all(work_dir.join("world").join(old));
    }
    studio::prune(work_dir);
}

fn texture_file(work_dir: &Path, key: u64) -> PathBuf {
    folder(work_dir).join("textures").join(format!("{key:016x}.blocks"))
}

/// What the view needs to know of a part besides its triangles.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look {
    kind: Kind,
    pub(crate) flags: u32,
    /// Colour, bumps, data, glow, then colour, bumps, data of the second layer. Of the ground: colour, bumps, data of each layer, then the
    /// picture of the weights and the one that tints it.
    pub(crate) pictures: [u64; PICTURES],
    base: [f32; 4],
    glow: [f32; 3],
    roughness: f32,
    metal: f32,
    bumps: f32,
    /// Of each layer of the ground: how often it repeats (2), of which texture coordinates (0, 1), and its bumps.
    pub(crate) repeat: [[f32; 4]; 4],
    /// Of each: how much of its tint mask counts (below 0: of what the mask leaves), how much of the picture's tint is laid over (below 0:
    /// not by the mask), and how strong the vertices' tint and the picture's are (0: none; below 0: by brightness).
    pub(crate) tint: [[f32; 4]; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
    uv: [f32; 2],
    colour: [u8; 4],
    uv2: [f32; 2],
    weights: [u8; 4],
}

struct Part {
    look: Look,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

/// The model in the GLB at `glb`; `None` when it has nothing to draw. `far`: its colours only.
pub fn model(game_root: &Path, work_dir: &Path, glb: &Path, far: bool) -> Result<Option<Vec<u8>>> {
    let modified = std::fs::metadata(glb)?.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
    let key = hash(format!("{}|{modified}|{far}", glb.display()).as_bytes());
    let file = folder(work_dir).join("models").join(format!("{key:016x}.mesh"));
    if let Ok(bytes) = std::fs::read(&file) {
        return Ok((!bytes.is_empty()).then_some(bytes));
    }
    let bytes = std::fs::read(glb)?;
    let open = Glb::read(&bytes)?;
    let place = |image: &str, role: Role| {
        // one that can't be read is left out: the part is drawn in its plain colour
        if let Some(image) = image.strip_prefix(EMBEDDED).and_then(|at| at.parse::<usize>().ok()) {
            return embedded(work_dir, &open, image, role).unwrap_or_default();
        }
        picture(game_root, work_dir, &beside(glb, image), role).unwrap_or_default()
    };
    let parts = parts(&open, glb, far, place)?;
    let baked = if parts.is_empty() { Vec::new() } else { pack(&parts) };
    keep(&file, &baked)?;
    Ok((!baked.is_empty()).then_some(baked))
}

/// The corners of a baked model, three to a triangle.
pub fn corners(baked: &[u8]) -> Option<Vec<[f64; 3]>> {
    let word = |at: usize| Some(u32::from_le_bytes(baked.get(at..at + 4)?.try_into().ok()?));
    let (parts, stride) = (word(16)?, word(20)? as usize);
    let mut out = Vec::new();
    let mut at = 24;
    for _ in 0..parts {
        let (vertices, indices) = (word(at + 8)? as usize, word(at + 12)? as usize);
        let first = at + PART_BYTES;
        let list = first + stride * vertices;
        for index in 0..indices {
            let corner = first + stride * word(list + 4 * index)? as usize;
            out.push([f64::from(f32::from_bits(word(corner)?)), f64::from(f32::from_bits(word(corner + 4)?)), f64::from(f32::from_bits(word(corner + 8)?))]);
        }
        at = list + 4 * indices;
    }
    Some(out)
}

/// The sphere around the parts (centre, radius), how many they are, the bytes of a vertex; then each part: its kind, flags, numbers of
/// vertices and indices (u32 each), its pictures' keys (16 u64), how it looks (44 f32), its vertices and its indices.
fn pack(parts: &[Part]) -> Vec<u8> {
    let all = || parts.iter().flat_map(|part| &part.vertices);
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for vertex in all() {
        for axis in 0..3 {
            min[axis] = min[axis].min(vertex.position[axis]);
            max[axis] = max[axis].max(vertex.position[axis]);
        }
    }
    let centre: [f32; 3] = std::array::from_fn(|axis| (min[axis] + max[axis]) / 2.0);
    let radius = all().map(|vertex| (0..3).map(|axis| (vertex.position[axis] - centre[axis]).powi(2)).sum::<f32>()).fold(0.0, f32::max).sqrt();
    let wide = parts.iter().any(|part| part.look.flags & (GROUND | flag::LAYERS) != 0);
    let mut bytes = Vec::new();
    let reals = |bytes: &mut Vec<u8>, values: &[f32]| values.iter().for_each(|value| bytes.extend_from_slice(&value.to_le_bytes()));
    let word = |bytes: &mut Vec<u8>, value: usize| bytes.extend_from_slice(&(value as u32).to_le_bytes());
    reals(&mut bytes, &centre);
    reals(&mut bytes, &[radius]);
    word(&mut bytes, parts.len());
    word(&mut bytes, if wide { WIDE } else { NARROW });
    for Part { look, vertices, indices } in parts {
        word(&mut bytes, look.kind as usize);
        word(&mut bytes, look.flags as usize);
        word(&mut bytes, vertices.len());
        word(&mut bytes, indices.len());
        for key in look.pictures {
            bytes.extend_from_slice(&key.to_le_bytes());
        }
        reals(&mut bytes, &look.base);
        reals(&mut bytes, &look.glow);
        reals(&mut bytes, &[look.roughness, look.metal, look.bumps, 0.0, 0.0]);
        reals(&mut bytes, look.repeat.as_flattened());
        reals(&mut bytes, look.tint.as_flattened());
        for vertex in vertices {
            reals(&mut bytes, &vertex.position);
            for value in octahedral(vertex.normal) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            reals(&mut bytes, &vertex.uv);
            bytes.extend_from_slice(&vertex.colour);
            if wide {
                reals(&mut bytes, &vertex.uv2);
                bytes.extend_from_slice(&vertex.weights);
            }
        }
        for index in indices {
            bytes.extend_from_slice(&index.to_le_bytes());
        }
    }
    bytes
}

/// The parts of a GLB: its triangles by how they look.
fn parts(glb: &Glb, path: &Path, far: bool, place: impl Fn(&str, Role) -> u64 + Sync) -> Result<Vec<Part>> {
    let list = glb.json["materials"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut looks: HashMap<usize, Option<Look>> = HashMap::new();
    let mut parts: Vec<Part> = Vec::new();
    for (mesh, matrix) in glb.meshes() {
        for primitive in glb.json["meshes"][mesh]["primitives"].as_array().into_iter().flatten() {
            if primitive["mode"].as_u64().unwrap_or(4) != 4 {
                continue;
            }
            let at = primitive["material"].as_u64().map_or(usize::MAX, |at| at as usize);
            let look = looks.entry(at).or_insert_with(|| look(glb, path, list.get(at).unwrap_or(&Value::Null), at, far, &place));
            let Some(look) = look.clone() else { continue };
            let attributes = &primitive["attributes"];
            let Some((positions, 3)) = glb.floats(&attributes["POSITION"]) else { continue };
            let count = positions.len() / 3;
            let indices = glb.indices(&primitive["indices"]).unwrap_or_else(|| (0..count as u32).collect());
            if indices.is_empty() || indices.iter().any(|index| *index as usize >= count) {
                continue;
            }
            let wide = |name: &str, least: usize| glb.floats(&attributes[name]).filter(|(_, width)| *width >= least);
            let (normals, uvs, uvs2) = (wide("NORMAL", 3), wide("TEXCOORD_0", 2), wide("TEXCOORD_1", 2));
            let (colours, raw, weights) = (wide("COLOR_0", 3), wide("_COLOR0", 4), wide("_COLOR1", 4));
            let get = |values: &Option<(Vec<f32>, usize)>, at: usize, part: usize, rest: f32| {
                values.as_ref().filter(|(_, width)| part < *width).and_then(|(values, width)| values.get(at * width + part).copied()).unwrap_or(rest)
            };
            // the raw colours of a model are bytes, written as such
            let whole = |values: &Option<(Vec<f32>, usize)>| values.as_ref().is_some_and(|(values, _)| values.iter().any(|value| *value > 1.0));
            let (raw_bytes, weight_bytes) = (whole(&raw), whole(&weights));
            let byte = |value: f32, bytes: bool| (if bytes { value } else { value * 255.0 }).clamp(0.0, 255.0).round() as u8;
            let (ground, layers) = (look.flags & GROUND != 0, look.flags & flag::LAYERS != 0);
            let slot = match parts.iter().position(|part| part.look == look) {
                Some(slot) => slot,
                None => {
                    parts.push(Part { look, vertices: Vec::new(), indices: Vec::new() });
                    parts.len() - 1
                }
            };
            let part = &mut parts[slot];
            let first = part.vertices.len() as u32;
            for at in 0..count {
                let [x, y, z] = [0, 1, 2].map(|axis| positions[at * 3 + axis]);
                let [nx, ny, nz] = [0, 1, 2].map(|axis| get(&normals, at, axis, 0.0));
                let position = [0, 1, 2].map(|row| matrix[row] * x + matrix[4 + row] * y + matrix[8 + row] * z + matrix[12 + row]);
                if position.iter().any(|value| !value.is_finite()) {
                    bail!("positions that are not numbers");
                }
                let shade = |value: f32| (value.max(0.0).powf(1.0 / 2.2).clamp(0.0, 1.0) * 255.0).round() as u8;
                let uv = [get(&uvs, at, 0, 0.0), get(&uvs, at, 1, 0.0)];
                let colour = if ground {
                    // the tint of the ground, sRGB as it is, and how much it comes back over the picture's
                    std::array::from_fn(|channel| if raw.is_some() { byte(get(&raw, at, channel, 0.0), raw_bytes) } else { [255, 255, 255, 0][channel] })
                } else {
                    let alpha = if layers { byte(get(&raw, at, 3, 0.0), raw_bytes) } else { byte(get(&colours, at, 3, 1.0), false) };
                    [shade(get(&colours, at, 0, 1.0)), shade(get(&colours, at, 1, 1.0)), shade(get(&colours, at, 2, 1.0)), alpha]
                };
                part.vertices.push(Vertex {
                    position,
                    normal: unit([0, 1, 2].map(|row| matrix[row] * nx + matrix[4 + row] * ny + matrix[8 + row] * nz)),
                    uv,
                    colour,
                    uv2: [get(&uvs2, at, 0, uv[0]), get(&uvs2, at, 1, uv[1])],
                    weights: std::array::from_fn(|channel| byte(get(&weights, at, channel, 0.0), weight_bytes)),
                });
            }
            if normals.is_none() {
                faces(&mut part.vertices[first as usize..], &indices);
            }
            part.indices.extend(indices.iter().map(|index| first + index));
        }
    }
    parts.sort_by_key(|part| (part.look.kind as u32, part.look.flags, part.look.pictures[0]));
    Ok(parts)
}

/// Gives corners the normals of their faces.
fn faces(vertices: &mut [Vertex], indices: &[u32]) {
    let mut sums = vec![[0.0_f32; 3]; vertices.len()];
    for triangle in indices.as_chunks::<3>().0 {
        let [a, b, c] = triangle.map(|index| vertices[index as usize].position);
        let [u, v] = [b, c].map(|point| [point[0] - a[0], point[1] - a[1], point[2] - a[2]]);
        let normal = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for index in triangle {
            for axis in 0..3 {
                sums[*index as usize][axis] += normal[axis];
            }
        }
    }
    for (vertex, sum) in vertices.iter_mut().zip(sums) {
        vertex.normal = unit(sum);
    }
}

/// How a material looks; `None` when nothing is seen of it.
fn look(glb: &Glb, path: &Path, material: &Value, at: usize, far: bool, place: &(impl Fn(&str, Role) -> u64 + Sync)) -> Option<Look> {
    // of the ground's pictures the first of each layer and the last are colours
    let of_ground = |image: &str, slot: usize| place(image, if slot == 13 || slot < 12 && slot % 3 == 0 { Role::Colour } else { Role::Data });
    if !far && let Some(ground) = ground(glb, material, of_ground) {
        return Some(ground);
    }
    // from afar only colours count: nothing else is looked up
    let only = |image: &str, role: Role| if far && role == Role::Data { 0 } else { place(image, role) };
    let made = studio::material(glb, path, material, at, &only)?;
    let mut pictures = [0; PICTURES];
    pictures[..4].copy_from_slice(&made.textures[..4]);
    pictures[4..7].copy_from_slice(&made.textures[4..7]);
    let mut look = Look {
        kind: made.kind,
        flags: made.flags,
        pictures,
        base: made.base,
        glow: made.glow,
        roughness: made.roughness,
        metal: made.metal,
        bumps: made.bumps,
        repeat: [[0.0; 4]; 4],
        tint: [[0.0; 4]; 4],
    };
    if far {
        // without its picture metal would be metal all over
        if made.metal > 0.99 && made.roughness > 0.99 {
            (look.metal, look.roughness) = (0.0, 0.7);
        }
        look.flags &= !(flag::LAYERS | flag::TURNED);
        look.pictures[4..].fill(0);
    }
    Some(look)
}

/// The ground: four layers of material, blended by the vertices or a picture, tinted by both. `place`: the key of a picture for one of
/// [`Look::pictures`].
pub(crate) fn ground(glb: &Glb, material: &Value, place: impl Fn(&str, usize) -> u64) -> Option<Look> {
    let told = &material["extras"]["multilayer"];
    let layers = told["layers"].as_array().filter(|layers| told["family"] == "four_layer" && layers.len() == 4)?;
    let of = |slot: &Value, at: usize| slot["png"].as_str().map_or(0, |png| place(&studio::sibling(glb, png), at));
    let number = |value: &Value, rest: f32| value.as_f64().map_or(rest, |number| number as f32);
    let mut look = Look {
        kind: Kind::Opaque,
        flags: GROUND,
        pictures: [0; PICTURES],
        base: [1.0; 4],
        glow: [0.0; 3],
        roughness: 1.0,
        metal: 0.0,
        bumps: 1.0,
        repeat: [[1.0, 1.0, 0.0, 1.0]; 4],
        tint: [[0.0; 4]; 4],
    };
    for (at, layer) in layers.iter().enumerate() {
        look.pictures[at * 3] = of(&layer["colour"], at * 3);
        look.pictures[at * 3 + 1] = of(&layer["normal"], at * 3 + 1);
        look.pictures[at * 3 + 2] = of(&layer["data"], at * 3 + 2);
        let scale = &layer["uv_scale"];
        let all = number(scale, 1.0);
        let second = layer["uv_set"] == "TEXCOORD_1";
        let bumps = &told["params"]["per_layer"][at];
        let bumps = bumps.as_object().into_iter().flatten().find(|(name, _)| name.starts_with("bumpiness")).map_or(1.0, |(_, much)| number(much, 1.0));
        look.repeat[at] = [number(&scale[0], all), number(&scale[1], all), f32::from(u8::from(second)), bumps.clamp(0.0, 4.0)];
        let tint = &told["tint_formula"]["per_layer"][at];
        let strength = |mode: &Value, much: &Value| match mode.as_str() {
            Some("multiply") => number(much, 1.0).max(1e-3),
            Some("luminance") => -number(much, 1.0).max(1e-3),
            _ => 0.0,
        };
        let mask = number(&tint["mask_scale"], 1.0).max(1e-3);
        // "saturate(a x 0.9)": by the mask; "saturate(0.9)": not
        let amount = tint["texture_tint_amount"].as_str().unwrap_or("");
        let much = amount.trim_end_matches(')').rsplit(['x', '(', ' ']).next().and_then(|much| much.parse::<f32>().ok()).unwrap_or(0.0);
        look.tint[at] = [
            if tint["mask"] == "1 - a" { -mask } else { mask },
            if amount.contains("a x") { much } else { -much },
            strength(&tint["vertex_tint"], &tint["vertex_tint_intensity"]),
            strength(&tint["texture_tint"], &tint["texture_tint_intensity"]),
        ];
    }
    // without one of its colours it is drawn as a plain one, by the picture its export gave it
    if (0..4).all(|at| look.pictures[at * 3] == 0) {
        return None;
    }
    look.pictures[12] = of(&told["weights"]["texture"], 12);
    look.pictures[13] = of(&told["macro"]["tint"], 13);
    if look.pictures[12] != 0 {
        look.flags |= LOOKUP;
    }
    if look.pictures[13] != 0 {
        look.flags |= TINT;
    }
    Some(look)
}

/// The key of the picture at `png`: a store's own hash when it can be handed out from there as it is, else of its blocks, which are made now.
fn picture(game_root: &Path, work_dir: &Path, png: &Path, role: Role) -> Result<u64> {
    let stored = png.file_stem().and_then(|name| name.to_str()).filter(|name| name.len() == 16).and_then(|name| u64::from_str_radix(name, 16).ok());
    if let Some(stored) = stored
        && direct(game_root, stored, MOST).is_some_and(|(_, _, format, ..)| role == Role::Data || !matches!(format, 80 | 83))
    {
        return Ok(stored);
    }
    let key = match stored {
        Some(stored) => hash(format!("{stored:016x}|{role:?}").as_bytes()),
        None => {
            // the user's own pictures change under their name
            let modified = std::fs::metadata(png).and_then(|data| data.modified()).ok().and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |since| since.as_nanos());
            hash(format!("{}|{modified}|{role:?}", png.display()).as_bytes())
        }
    };
    let file = texture_file(work_dir, key);
    if file.is_file() {
        return Ok(key);
    }
    if !png.is_file()
        && let (Some((store, texture)), Some(dir)) = (stored.and_then(|stored| ttpf::global(game_root).get(stored)), png.parent())
    {
        ttpf::write_png(store, texture, dir, false)?;
    }
    let picture = image::open(png).with_context(|| format!("reading {}", png.display()))?.to_rgba8();
    keep(&file, &squeeze(&picture, role))?;
    Ok(key)
}

/// A picture inside the GLB, its blocks made now.
fn embedded(work_dir: &Path, glb: &Glb, image: usize, role: Role) -> Result<u64> {
    let view = glb.json["images"][image]["bufferView"].as_u64().context("the picture has no buffer view")?;
    let data = glb.view(view as usize).context("the picture is outside the GLB")?;
    let key = hash(format!("{:016x}|{}|{role:?}", hash(data), data.len()).as_bytes());
    let file = texture_file(work_dir, key);
    if !file.is_file() {
        let picture = image::load_from_memory(data).context("reading a picture inside the GLB")?.to_rgba8();
        keep(&file, &squeeze(&picture, role))?;
    }
    Ok(key)
}

/// A store's texture, its layout, its format (DXGI's number, linear), and the first and the last (not included) of its pictures for a side
/// of at most `most`: when the graphics card can read it and none of those is in a part of the store that can't be read.
#[allow(clippy::type_complexity)]
fn direct(game_root: &Path, stored: u64, most: u32) -> Option<(&'static ttpf::Ttpf, &'static ttpf::TtpfTex, u32, usize, usize)> {
    let (store, texture) = ttpf::global(game_root).get(stored)?;
    let format = match Fmt::from_dxgi(texture.dxgi_format) {
        Fmt::Bc1 => 71,
        Fmt::Bc3 => 77,
        Fmt::Bc4 => 80,
        Fmt::Bc5 => 83,
        Fmt::Bc7 => 98,
        _ => return None,
    };
    if texture.slices() != 1 {
        return None;
    }
    let best = store.best_mip(texture)? as usize;
    let count = texture.layout()?.mips.len();
    let side = |mip: usize| (texture.width >> mip, texture.height >> mip);
    let whole = |mip: usize| side(mip).0 > 0 && side(mip).1 > 0 && side(mip).0 % 4 == 0 && side(mip).1 % 4 == 0;
    let first = (best..count).find(|mip| whole(*mip) && side(*mip).0.max(side(*mip).1) <= most)?;
    // the smallest are packed together in a way of their own; four blocks across are enough
    let last = (first..count).take_while(|mip| *mip == first || (whole(*mip) && side(*mip).0.min(side(*mip).1) >= 16)).last()? + 1;
    Some((store, texture, format, first, last))
}

fn header(format: u32, width: u32, height: u32, mips: u32) -> Vec<u8> {
    [format, width, height, mips].iter().flat_map(|value| value.to_le_bytes()).collect()
}

fn block_bytes(format: u32) -> usize {
    if matches!(format, 71 | 80) { 8 } else { 16 }
}

/// A picture by its key, at most `most` a side: its format (DXGI's number, linear), width, height and how many sizes (u32 each), then the
/// blocks of each size, the largest first.
pub fn texture(game_root: &Path, work_dir: &Path, key: u64, most: u32) -> Result<Vec<u8>> {
    if let Some((store, texture, format, first, last)) = direct(game_root, key, most.min(MOST)) {
        let layout = texture.layout().context("no layout")?;
        // only what is wanted of it is read: the whole of it would be many times that
        let mut tiled = vec![0; texture.size.min(64 << 20) as usize];
        let spans = (first..last).map(|mip| layout.mip_span(mip));
        let (from, to) = spans.fold((u64::MAX, 0), |(from, to), (a, b)| (from.min(a), to.max(b)));
        let to = to.min(tiled.len() as u64);
        if from < to {
            tiled[from as usize..to as usize].copy_from_slice(&store.read(texture.virt + from, to - from)?);
        }
        let mut bytes = header(format, texture.width >> first, texture.height >> first, (last - first) as u32);
        for mip in first..last {
            let wanted = ((texture.width >> mip) / 4 * ((texture.height >> mip) / 4)) as usize * block_bytes(format);
            bytes.extend_from_slice(layout.untile(&tiled, mip).get(..wanted).context("a picture cut short")?);
        }
        return Ok(bytes);
    }
    let bytes = std::fs::read(texture_file(work_dir, key)).with_context(|| format!("no picture {key:016x}"))?;
    Ok(smaller(&bytes, most).unwrap_or(bytes))
}

/// A picture without its sizes above `most`.
fn smaller(bytes: &[u8], most: u32) -> Option<Vec<u8>> {
    let word = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (format, mut width, mut height, mut mips, mut at) = (word(0)?, word(4)?, word(8)?, word(12)?, 16);
    while mips > 1 && width.max(height) > most {
        at += (width / 4 * (height / 4)) as usize * block_bytes(format);
        (width, height, mips) = (width / 2, height / 2, mips - 1);
    }
    let mut out = header(format, width, height, mips);
    out.extend_from_slice(bytes.get(at..)?);
    Some(out)
}

/// A picture as blocks, of the power of two nearest each side, with its smaller sizes.
fn squeeze(picture: &image::RgbaImage, role: Role) -> Vec<u8> {
    let near = |side: u32| 1_u32 << (side.clamp(16, MOST) as f32).log2().round() as u32;
    let (width, height) = (near(picture.width()), near(picture.height()));
    let alpha = role == Role::Alpha && picture.pixels().any(|pixel| pixel[3] < 250);
    let block = if alpha { Block::Bc3 } else { Block::Bc1 };
    let mips = width.min(height).ilog2() - 3;
    let mut bytes = header(if alpha { 77 } else { 71 }, width, height, mips);
    let mut level = if (width, height) == picture.dimensions() { picture.clone() } else { image::imageops::resize(picture, width, height, image::imageops::FilterType::Triangle) };
    for mip in 0..mips {
        if mip > 0 {
            level = image::imageops::resize(&level, width >> mip, height >> mip, image::imageops::FilterType::Triangle);
        }
        bytes.extend(blocks::compress_oblong(level.as_raw(), width >> mip, height >> mip, block));
    }
    bytes
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A GLB of one triangle with these materials' first, its corners coloured.
    pub(crate) fn triangle(material: &Value) -> Vec<u8> {
        let mut binary = Vec::new();
        for value in [0.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, -1.0] {
            binary.extend_from_slice(&value.to_le_bytes());
        }
        // the ground's tint and weights, bytes as the export writes them
        for _ in 0..3 {
            binary.extend_from_slice(&[200, 100, 50, 10]);
        }
        for _ in 0..3 {
            binary.extend_from_slice(&[255, 0, 0, 255]);
        }
        for index in [0_u16, 1, 2, 0] {
            binary.extend_from_slice(&index.to_le_bytes());
        }
        let json = serde_json::json!({
            "scene": 0, "scenes": [{ "nodes": [0] }],
            "nodes": [{ "translation": [0, 10, 0], "children": [1] }, { "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "_COLOR0": 1, "_COLOR1": 2 }, "indices": 3, "material": 0 }] }],
            "materials": [material],
            "textures": [{ "source": 0 }], "images": [{ "uri": "../textures/a.png" }],
            "accessors": [
                { "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" },
                { "bufferView": 1, "componentType": 5121, "count": 3, "type": "VEC4" },
                { "bufferView": 2, "componentType": 5121, "count": 3, "type": "VEC4" },
                { "bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR" },
            ],
            "bufferViews": [{ "byteLength": 36 }, { "byteOffset": 36, "byteLength": 12 }, { "byteOffset": 48, "byteLength": 12 }, { "byteOffset": 60, "byteLength": 6 }],
        });
        let json = serde_json::to_vec(&json).unwrap();
        let mut glb = b"glTF".to_vec();
        glb.extend_from_slice(&[0; 8]);
        glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"JSON");
        glb.extend_from_slice(&json);
        glb.extend_from_slice(&(binary.len() as u32).to_le_bytes());
        glb.extend_from_slice(b"BIN\0");
        glb.extend_from_slice(&binary);
        glb
    }

    fn read(material: &Value, far: bool) -> Vec<Part> {
        let glb = triangle(material);
        // each picture's key: how long its name is
        parts(&Glb::read(&glb).unwrap(), Path::new("a.glb"), far, |image, _| image.len() as u64).unwrap()
    }

    #[test]
    fn a_plain_model_is_placed_and_packed() {
        let found = read(&serde_json::json!({ "pbrMetallicRoughness": { "baseColorFactor": [1, 0.5, 0, 1], "roughnessFactor": 0.3, "metallicFactor": 0, "baseColorTexture": { "index": 0 } } }), false);
        assert_eq!(found.len(), 1);
        let look = &found[0].look;
        assert_eq!((look.kind, look.pictures[0], look.roughness, look.base), (Kind::Opaque, 17, 0.3, [1.0, 0.5, 0.0, 1.0]));
        // no normals in the file: the face's own
        assert_eq!((found[0].vertices[1].position, found[0].vertices[0].normal), ([1.0, 10.0, 0.0], [0.0, 1.0, 0.0]));
        let bytes = pack(&found);
        assert_eq!(bytes.len(), 24 + PART_BYTES + 3 * NARROW + 3 * 4);
        assert_eq!(corners(&bytes).unwrap(), [[0.0, 10.0, 0.0], [1.0, 10.0, 0.0], [0.0, 10.0, -1.0]]);
        assert!(corners(&bytes[..bytes.len() - 4]).is_none());
    }

    pub(crate) fn ground() -> Value {
        let layer = |name: &str, scale: Value, set: &str| serde_json::json!({ "colour": { "png": format!("textures/{name}") }, "normal": { "png": null }, "data": { "png": null }, "uv_scale": scale, "uv_set": set });
        let tint = |mask: &str, amount: &str, vertex: &str, picture: &str| serde_json::json!({ "mask": mask, "mask_scale": 0.5, "texture_tint": picture, "texture_tint_amount": amount, "texture_tint_intensity": 2.0, "vertex_tint": vertex, "vertex_tint_intensity": 1.5 });
        serde_json::json!({
            "extras": { "shader_name_hash": "360e396b", "multilayer": {
                "family": "four_layer",
                "layers": [layer("a", 128.0.into(), "TEXCOORD_0"), layer("bb", serde_json::json!([3.0, 20.0]), "TEXCOORD_0"), layer("ccc", 1.0.into(), "TEXCOORD_1"), layer("dddd", 1.0.into(), "TEXCOORD_1")],
                "params": { "per_layer": [{ "bumpiness (f6712b81)": 1.3 }, {}, {}, {}] },
                "tint_formula": { "per_layer": [tint("a", "saturate(a x 0.9)", "multiply", "luminance"), tint("1 - a", "saturate(0.25)", "off", "off")] },
                "weights": { "texture": { "png": "textures/lookup" } }, "macro": { "tint": { "png": null } },
            } },
            "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 }, "metallicFactor": 0, "roughnessFactor": 0.8 },
        })
    }

    #[test]
    fn the_ground_keeps_its_four_layers() {
        let found = read(&ground(), false);
        let look = &found[0].look;
        assert_eq!(look.flags, GROUND | LOOKUP);
        assert_eq!([look.pictures[0], look.pictures[3], look.pictures[6], look.pictures[9], look.pictures[12]], ["../textures/a", "../textures/bb", "../textures/ccc", "../textures/dddd", "../textures/lookup"].map(|name| name.len() as u64));
        assert_eq!(look.repeat, [[128.0, 128.0, 0.0, 1.3], [3.0, 20.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 1.0]]);
        assert_eq!(look.tint[..2], [[0.5, 0.9, 1.5, -2.0], [-0.5, -0.25, 0.0, 0.0]]);
        assert_eq!((found[0].vertices[0].colour, found[0].vertices[0].weights), ([200, 100, 50, 10], [255, 0, 0, 255]));
        assert_eq!(pack(&found).len(), 24 + PART_BYTES + 3 * WIDE + 3 * 4);
    }

    #[test]
    fn from_afar_only_colours_are_kept() {
        let found = read(&ground(), true);
        assert_eq!((found[0].look.flags & GROUND, found[0].look.pictures[0], found[0].look.pictures[1]), (0, 17, 0));
        assert_eq!(pack(&found).len(), 24 + PART_BYTES + 3 * NARROW + 3 * 4);
    }

    #[test]
    fn what_is_not_seen_is_left_out() {
        assert!(read(&serde_json::json!({ "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorFactor": [1, 1, 1, 0] } }), false).is_empty());
    }

    #[test]
    fn pictures_come_as_small_as_they_are_asked_for() {
        let bytes = squeeze(&image::RgbaImage::from_pixel(300, 128, image::Rgba([200, 10, 10, 255])), Role::Colour);
        let head = |bytes: &[u8]| -> [u32; 4] { std::array::from_fn(|at| u32::from_le_bytes(bytes[at * 4..at * 4 + 4].try_into().unwrap())) };
        // 256 by 128, 128 by 64, 64 by 32, 32 by 16
        assert_eq!((head(&bytes), bytes.len()), ([71, 256, 128, 4], 16 + (64 * 32 + 32 * 16 + 16 * 8 + 8 * 4) * 8));
        let small = smaller(&bytes, 64).unwrap();
        assert_eq!((head(&small), small.len()), ([71, 64, 32, 2], 16 + (16 * 8 + 8 * 4) * 8));
        assert_eq!(smaller(&bytes, 1024).unwrap(), bytes);
    }
}
