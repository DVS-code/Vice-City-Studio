//! The parts of a vehicle: told apart for the app's Part Workshop, moved, taken off, and replaced by parts of other
//! vehicles or by models from outside the game.
//!
//! A vehicle's body is one model skinned to a bone a piece (`bonnet`, `bumper_f`, `exhaust_pipe_lr`...), so a piece is
//! the triangles that follow its bone. Its add-on parts (other bumpers, exhausts, spoilers...) are models of their own,
//! given in the space of the bone they hang on; the vehicle's recipe names that bone beside the model: in the PSO
//! struct 0x77F2B89E, the model's name64 at member 0x8605BF0E and the joaat of the bone's name at 0x079BABA7 (read
//! here; all 45 parts of the Vitello are in its own recipes).
//!
//! The finish of a surface (paint, plastic, rubber, metals...) is a number in the last byte of a vertex's colour
//! (stream 24), the same numbers in every vehicle. A new part takes the number, the shader and every stream that is not
//! its shape from a piece of the vehicle: the one it replaces, unless told another.
//!
//! Matrices here are the app's: 16 floats with the translation in 12 to 14, in glTF's axes (y up), in the space of the
//! model they edit.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vicerpf_core::hash;

use crate::car_convert::{self as cc, Mat4};
use crate::geometry_edit as ge;
use crate::mesh_store::{self as ms, Mesh};
use crate::toc::{self, Reader};
use crate::vehicle::{self, Res};

const PART: u32 = 0x77F2_B89E;
const PART_MODEL: u32 = 0x8605_BF0E;
const PART_BONE: u32 = 0x079B_ABA7;

// ---- reading ----

pub(crate) struct Bone {
    pub name: String,
    hash: u32,
    parent: Option<usize>,
    /// its place in the model (game axes)
    pub world: Mat4,
}

/// The bones of the first drawable with a skeleton (docs/FORMAT.md of vicerpf, "Skeleton").
fn skeleton(d: &[u8], virt: usize, l: &ge::Layout) -> Vec<Bone> {
    let r = Res(d, virt);
    let one = |o: usize| -> Option<Vec<Bone>> {
        let s = r.ptr(o + 0x18)?;
        let (at, n) = (r.ptr(s + 0x28)?, r.u16(s + 0x6C)?);
        let f = |o: usize| r.u32(o).map(f32::from_bits);
        let mut out: Vec<Bone> = Vec::new();
        for i in 0..n {
            let b = at + 0x50 * i;
            let name = r.ptr(b + 0x30).map(|n| String::from_utf8_lossy(d[n..virt].split(|&c| c == 0).next().unwrap_or_default()).into_owned()).unwrap_or_default();
            let (x, y, z, w) = (f(b)?, f(b + 4)?, f(b + 8)?, f(b + 12)?);
            let s = [f(b + 0x20)?, f(b + 0x24)?, f(b + 0x28)?];
            let rot = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
                [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
                [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
            ];
            let local: Mat4 = std::array::from_fn(|c| {
                if c < 3 { [rot[c][0] * s[c], rot[c][1] * s[c], rot[c][2] * s[c], 0.0] } else { [f(b + 0x10).unwrap_or(0.0), f(b + 0x14).unwrap_or(0.0), f(b + 0x18).unwrap_or(0.0), 1.0] }
            });
            let parent = usize::try_from(r.u16(b + 0x46)? as u16 as i16).ok().filter(|&p| p < i);
            let world = parent.map_or(local, |p| cc::mul(&out[p].world, &local));
            out.push(Bone { name, hash: r.u32(b + 0x1C)?, parent, world });
        }
        (!out.is_empty()).then_some(out)
    };
    l.drawables.iter().find_map(|&o| one(o)).unwrap_or_default()
}

/// A matrix of the game's axes as the app's, and the other way: C M C^-1 with C the turn between the axes.
fn to_app(m: &Mat4) -> Mat4 {
    turn(m, cc::to_gltf, cc::to_game)
}
fn to_model(m: &Mat4) -> Mat4 {
    turn(m, cc::to_game, cc::to_gltf)
}
fn turn(m: &Mat4, out: fn([f32; 3]) -> [f32; 3], back: fn([f32; 3]) -> [f32; 3]) -> Mat4 {
    let zero = out(cc::apply(m, back([0.0; 3])));
    std::array::from_fn(|c| {
        if c == 3 {
            return [zero[0], zero[1], zero[2], 1.0];
        }
        let mut e = [0.0; 3];
        e[c] = 1.0;
        let p = out(cc::apply(m, back(e)));
        [p[0] - zero[0], p[1] - zero[1], p[2] - zero[2], 0.0]
    })
}
fn matrix(v: &Option<Vec<f32>>) -> Result<Mat4> {
    let Some(v) = v else { return Ok(cc::IDENTITY) };
    ensure!(v.len() == 16 && v.iter().all(|x| x.is_finite()), "a matrix is 16 numbers");
    Ok(std::array::from_fn(|c| std::array::from_fn(|r| v[4 * c + r])))
}
fn flat(m: &Mat4) -> Vec<f32> {
    m.iter().flatten().copied().collect()
}

/// A decoded model, its layout and bones.
pub(crate) struct Model {
    pub d: Vec<u8>,
    pub virt: usize,
    pub l: ge::Layout,
    pub bones: Vec<Bone>,
    /// per drawable, its shaders' name hashes
    pub shaders: Vec<Vec<u32>>,
}

impl Model {
    pub(crate) fn new(d: Vec<u8>, virt: usize) -> Result<Self> {
        let l = ge::layout(&d, virt)?;
        ensure!(!l.buffers.is_empty(), "the model has no mesh that can be edited");
        let bones = skeleton(&d, virt, &l);
        let shaders = vehicle::shader_names(&d, virt);
        Ok(Model { d, virt, l, bones, shaders })
    }
    pub(crate) fn open(reader: &Reader, game: &Path, entry: &str) -> Result<Self> {
        let (id, inner) = split_entry(entry)?;
        let (d, virt) = toc::read_resource(reader, &game.join(id), &inner).with_context(|| entry.to_owned())?;
        Self::new(d, virt).with_context(|| entry.to_owned())
    }
    /// The geometries of detail list `level`, each with the hash of its shader.
    pub(crate) fn level(&self, level: usize) -> Vec<(usize, u32)> {
        let mut seen = HashSet::new();
        self.l
            .models
            .iter()
            .filter(|(lv, m)| *lv == level && m.drawable == 0)
            .flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders).map(|(&g, &s)| (g, self.shaders.get(m.drawable).and_then(|v| v.get(s)).copied().unwrap_or(0))))
            .filter(|x| seen.insert(x.0))
            .collect()
    }
    pub(crate) fn mesh(&self, bi: usize) -> Result<Mesh> {
        ms::read(&self.d, self.virt, self.l.buffers[bi].g)
    }
    pub(crate) fn bone_name(&self, b: Option<u16>) -> String {
        match b.and_then(|b| self.bones.get(b as usize)) {
            Some(b) if !b.name.is_empty() => b.name.clone(),
            Some(b) => format!("{:08x}", b.hash),
            None => "body".into(),
        }
    }
    /// The nearest bone from `bone` up that is a piece of its own.
    fn piece_above(&self, bone: usize, is_piece: impl Fn(&str) -> bool) -> Option<String> {
        std::iter::successors(Some(bone), |&b| self.bones[b].parent).take(self.bones.len()).map(|b| self.bone_name(Some(b as u16))).find(|n| is_piece(n))
    }
    /// The numbers of the bones with these names; none named: every bone.
    fn numbers(&self, names: &[String]) -> HashSet<u16> {
        (0..self.bones.len() as u16).filter(|&i| names.is_empty() || names.iter().any(|n| n.eq_ignore_ascii_case(&self.bone_name(Some(i))))).collect()
    }
}

fn split_entry(entry: &str) -> Result<(String, String)> {
    let e = entry.replace('\\', "/");
    let (id, inner) = e.split_once('/').with_context(|| format!("{entry}: <archive>/<entry path>"))?;
    Ok((id.to_owned(), inner.to_owned()))
}

/// An entry's path starts with one of the game's archives; a file's with a drive or a folder.
fn is_entry(source: &str) -> bool {
    split_entry(source).is_ok_and(|(id, _)| id.to_ascii_lowercase().ends_with(".rpf"))
}

// ---- the scene: a vehicle in pieces ----

#[derive(Default)]
struct ScenePiece {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    textured: bool,
}

/// vicerpf's glTF of `entry` (as `vehicle-finish` leaves it) with a node a piece, named by the piece's bone; the rims
/// and tyres stay nodes `wheel <n>`. The report lists the pieces, and the add-on parts with the place each hangs at.
pub fn scene(reader: &Reader, game: &Path, entry: &str, glb: &[u8], vehicle_name: Option<&str>) -> Result<(Vec<u8>, Value)> {
    let m = Model::open(reader, game, entry)?;
    let g = gltf::Gltf::from_slice(glb).context("reading the glTF")?;
    let blob = g.blob.clone().unwrap_or_default();
    let doc = &g.document;
    let old: Value = {
        let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
        serde_json::from_slice(&glb[20..20 + n])?
    };
    let own = m.shaders.len().max(1);
    // the stock geometries without bone numbers, to tell which bone a primitive without joints follows
    let loose: Vec<(usize, [f32; 3], Option<u16>)> = m
        .level(0)
        .iter()
        .filter_map(|&(b, _)| m.mesh(b).ok())
        .filter(|x| x.stream(20).is_none() && !x.pos.is_empty())
        .map(|x| (x.pos.len(), x.pos[0], x.follows))
        .collect();

    let mut pieces: BTreeMap<String, BTreeMap<usize, ScenePiece>> = BTreeMap::new();
    for node in doc.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let joints: Vec<String> = node.skin().map(|s| s.joints().map(|j| j.name().unwrap_or("").to_owned()).collect()).unwrap_or_default();
        for p in mesh.primitives() {
            let r = p.reader(|_| Some(&blob));
            let Some(pos) = r.read_positions().map(|p| p.collect::<Vec<_>>()) else { continue };
            let idx: Vec<u32> = match r.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..pos.len() as u32).collect(),
            };
            let nrm: Option<Vec<_>> = r.read_normals().map(|n| n.collect());
            let uv: Option<Vec<_>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
            let drawable = p.material().name().and_then(|n| n.strip_prefix("drawable")?.split_once('_')?.0.parse::<usize>().ok()).unwrap_or(0);
            let js: Option<Vec<[u16; 4]>> = r.read_joints(0).map(|j| j.into_u16().collect());
            let ws: Option<Vec<[f32; 4]>> = r.read_weights(0).map(|w| w.into_f32().collect());
            let vertex_piece = |v: usize| -> String {
                if drawable >= own {
                    return format!("wheel {}", drawable - own + 1);
                }
                match (&js, &ws) {
                    (Some(j), Some(w)) if !joints.is_empty() => {
                        let k = (0..4).max_by(|&a, &b| w[v][a].total_cmp(&w[v][b]).then(b.cmp(&a))).unwrap();
                        joints.get(j[v][k] as usize).cloned().unwrap_or_else(|| "body".into())
                    }
                    _ => {
                        let p0 = cc::to_game(pos[0]);
                        let hit = loose.iter().find(|(n, q, _)| *n == pos.len() && (0..3).all(|k| (q[k] - p0[k]).abs() < 1e-3));
                        m.bone_name(hit.and_then(|h| h.2))
                    }
                }
            };
            // a primitive without joints is one piece: asked once
            let whole = (js.is_none() || drawable >= own).then(|| vertex_piece(0));
            let mut to: HashMap<(String, u32), u32> = HashMap::new();
            for t in idx.chunks_exact(3) {
                let name = whole.clone().unwrap_or_else(|| vertex_piece(t[0] as usize));
                let piece = pieces.entry(name.clone()).or_default().entry(p.material().index().unwrap_or(usize::MAX)).or_default();
                piece.textured |= uv.is_some();
                for &v in t {
                    let id = *to.entry((name.clone(), v)).or_insert_with(|| {
                        piece.pos.push(pos[v as usize]);
                        piece.nrm.push(nrm.as_ref().map_or([0.0, 1.0, 0.0], |n| n[v as usize]));
                        piece.uv.push(uv.as_ref().map_or([0.0; 2], |t| t[v as usize]));
                        (piece.pos.len() - 1) as u32
                    });
                    piece.idx.push(id);
                }
            }
        }
    }

    let mut out = Glb::default();
    for k in ["materials", "textures", "samplers"] {
        if !old[k].is_null() {
            out.doc[k] = old[k].clone();
        }
    }
    let mut images = old["images"].as_array().cloned().unwrap_or_default();
    for i in images.iter_mut() {
        let Some(v) = i["bufferView"].as_u64() else { continue };
        let v = &old["bufferViews"][v as usize];
        let at = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = v["byteLength"].as_u64().unwrap_or(0) as usize;
        i["bufferView"] = json!(out.view(blob.get(at..at + len).context("an image past the glTF's end")?, None));
    }
    if !images.is_empty() {
        out.doc["images"] = json!(images);
    }
    let mut list = Vec::new();
    for (name, by_material) in &pieces {
        let mut prims = Vec::new();
        let (mut verts, mut tris) = (0, 0);
        for (mat, p) in by_material {
            verts += p.pos.len();
            tris += p.idx.len() / 3;
            prims.push(out.primitive(&p.pos, &p.nrm, p.textured.then_some(&p.uv), &p.idx, (*mat != usize::MAX).then_some(*mat)));
        }
        out.mesh(name, prims);
        let b = cc::bbox(by_material.values().flat_map(|p| p.pos.iter())).unwrap();
        let bone = m.bones.iter().find(|b| &b.name == name);
        list.push(json!({
            "name": name,
            "wheel": name.starts_with("wheel "),
            "vertices": verts,
            "triangles": tris,
            "min": b.0,
            "max": b.1,
            "origin": bone.map(|b| cc::to_gltf([b.world[3][0], b.world[3][1], b.world[3][2]])),
            "parent": bone.and_then(|b| b.parent).map(|p| m.bones[p].name.clone()),
            "on": bone.and_then(|b| b.parent).and_then(|p| m.piece_above(p, |n| pieces.contains_key(n))),
        }));
    }
    let kit: Vec<Value> = match vehicle_name {
        Some(v) => attachments(&vehicle::vehicle_info(reader, game, v)?)
            .into_iter()
            .map(|(model, bone)| {
                let b = m.bones.iter().find(|b| b.hash == bone);
                json!({ "model": format!("{model:016x}"), "bone": b.map(|b| b.name.clone()), "place": flat(&to_app(&b.map_or(cc::IDENTITY, |b| b.world))) })
            })
            .collect(),
        None => Vec::new(),
    };
    // the finishes there are, by how many vertices have them
    let mut surfaces: BTreeMap<u8, usize> = BTreeMap::new();
    for (b, _) in m.level(0) {
        let x = m.mesh(b)?;
        for v in 0..x.pos.len() {
            if let Some(c) = colours_of(&x, v) {
                *surfaces.entry(c[3]).or_default() += 1;
            }
        }
    }
    let surfaces: BTreeMap<String, usize> = surfaces.into_iter().map(|(id, n)| (format!("{id:02x}"), n)).collect();
    Ok((out.finish("Vice City Studio (a vehicle in pieces)")?, json!({ "pieces": list, "attach": kit, "surfaces": surfaces, "bones": m.bones.len() })))
}

/// The models a recipe names with the bone each hangs on: (the model's name64, joaat of the bone).
fn attachments(d: &[u8]) -> Vec<(u64, u32)> {
    let r = Res(d, d.len());
    (|| {
        let schemas = r.ptr(0x28)?;
        let mut found = None;
        for s in (0..r.u16(0x48)?).map(|i| schemas + 32 * i) {
            if r.u32(s)? != PART {
                continue;
            }
            let (members, size, n) = (r.ptr(s + 16)?, r.u32(s + 24)? as usize, r.u16(s + 30)?);
            let find = |name: u32| (0..n).map(|k| members + 16 * k).find(|&m| r.u32(m) == Some(name)).and_then(|m| r.u32(m + 4));
            found = Some((size, find(PART_MODEL)? as usize, find(PART_BONE)? as usize));
        }
        let (size, model, bone) = found.filter(|f| f.0 > 0)?;
        let regions = r.ptr(0x38)?;
        let mut out: Vec<(u64, u32)> = Vec::new();
        for g in (0..r.u16(0x4C)?).map(|i| regions + 16 * i).filter(|&g| r.u32(g) == Some(PART)) {
            let (bytes, Some(at)) = (r.u32(g + 4)? as usize, r.ptr(g + 8)) else { continue };
            for o in (0..bytes / size).map(|j| at + j * size) {
                let x = (r.u64(o + model)?, r.u32(o + bone)?);
                if x.0 != 0 && !out.iter().any(|y| y.0 == x.0) {
                    out.push(x);
                }
            }
        }
        Some(out)
    })()
    .unwrap_or_default()
}

/// name64 of `name`, as the app looks its parts up in a scene's `attach`.
pub fn name_hash(name: &str) -> String {
    format!("{:016x}", hash::name64(name))
}

// ---- whole cars ----

/// Splits a car model into parts for the donor `entry`: car_convert::split, told the donor's pieces and size.
pub fn split_car(reader: &Reader, game: &Path, model: &Path, entry: &str, donor_glb: &Path, opt: &cc::Options, out: &Path) -> Result<Value> {
    let m = Model::open(reader, game, entry)?;
    let mut boxes: HashMap<String, Vec<[f32; 3]>> = HashMap::new();
    for (b, _) in m.level(0) {
        let x = m.mesh(b)?;
        for t in x.idx.chunks_exact(3) {
            boxes.entry(m.bone_name(x.triangle_bone(t))).or_default().extend(t.iter().map(|&i| x.pos[i as usize]));
        }
    }
    let pieces = boxes.into_iter().filter_map(|(n, ps)| cc::bbox(ps.iter()).map(|b| (n, std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0)))).collect();
    cc::split(model, donor_glb, ge::drawable_box(&m.d, &m.l, 0), &pieces, opt, out)
}

/// The cars a model can go onto, the ones shaped most like it first.
pub fn donors(reader: &Reader, game: &Path, model: &Path) -> Result<Value> {
    let want = cc::Measures::of_model(model)?;
    let mut out: Vec<(f32, Value)> = Vec::new();
    for v in vehicle::list(reader, game)? {
        let (Some(_), Some(_), Some(low)) = (&v.high, &v.medium, &v.low) else { continue };
        if !(v.class.starts_with("cars_") || matches!(v.class.as_str(), "vans" | "police" | "security" | "bus" | "trucks")) {
            continue;
        }
        let Ok(m) = Model::open(reader, game, low) else { continue };
        let at = |n: &str| m.bones.iter().find(|b| b.name == n).map(|b| [b.world[3][0], b.world[3][1], b.world[3][2]]);
        let (Some(a), Some(b), Some(c), Some(d)) = (at("wheel_lf"), at("wheel_rf"), at("wheel_lr"), at("wheel_rr")) else { continue };
        let x = cc::Measures::of([a, b, c, d], ge::drawable_box(&m.d, &m.l, 0));
        if x.wheelbase > 0.5 && x.track > 0.5 {
            out.push((x.off(&want), json!({ "name": v.name, "off": x.off(&want), "wheelbase": x.wheelbase, "track": x.track, "length": x.length })));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(json!(out.into_iter().map(|x| x.1).collect::<Vec<_>>()))
}

// ---- a part from somewhere else ----

/// A mesh to put on a vehicle, in the game's axes. From a vehicle: one a geometry, with its shader and colours.
struct Piece {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Option<Vec<[f32; 2]>>,
    idx: Vec<u32>,
    shader: Option<u32>,
    /// the colour streams (24, 25) of each vertex
    colours: Option<Vec<[u8; 8]>>,
    name: String,
    /// a livery part's picture
    picture: Option<cc::Picture>,
}

/// Reads a part: a model file (.glb, .gltf, .obj), or the pieces named `bones` (all, when none) of a game entry.
fn source(reader: &Reader, game: &Path, from: &str, bones: &[String]) -> Result<Vec<Piece>> {
    if !is_entry(from) {
        let path = Path::new(from);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let parts = match ext.as_str() {
            "glb" | "gltf" => cc::read_gltf(path, &mut Vec::new())?,
            "obj" => cc::read_obj(path)?,
            "fbx" | "blend" | "stl" | "dae" | "max" | "3ds" => bail!("a .{ext} file can't be read: export it as .glb or .obj first (Blender: File > Export > glTF 2.0)"),
            _ => bail!("{}: a .glb, .gltf or .obj file is needed", path.display()),
        };
        let v: Vec<Piece> = parts.into_iter().filter(|p| !p.idx.is_empty()).map(|p| Piece { name: p.name, pos: p.pos, nrm: p.nrm, uv: p.uv, idx: p.idx, shader: None, colours: None, picture: p.picture }).collect();
        ensure!(!v.is_empty(), "{from} has no triangles");
        return Ok(v);
    }
    let m = Model::open(reader, game, from)?;
    let want = m.numbers(bones);
    let mut out = Vec::new();
    for (bi, shader) in m.level(0) {
        let mut x = m.mesh(bi)?;
        x.idx = x
            .idx
            .chunks_exact(3)
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .filter(|t| m.bones.is_empty() || bones.is_empty() || x.triangle_bone(t).is_some_and(|b| want.contains(&b)))
            .flatten()
            .copied()
            .collect();
        if x.idx.is_empty() {
            continue;
        }
        x.compact();
        let n = x.pos.len();
        let nrm = (0..n).map(|v| x.normal(v)).collect::<Option<Vec<_>>>().unwrap_or_else(|| cc::smooth_normals(&x.pos, &x.idx));
        let colours = match (x.stream(24), x.stream(25)) {
            (Some(a), Some(b)) if a.size == 4 && b.size == 4 => {
                Some((0..n).map(|v| std::array::from_fn(|k| if k < 4 { a.data[4 * v + k] } else { b.data[4 * v + k - 4] })).collect())
            }
            _ => None,
        };
        out.push(Piece { name: format!("geometry {bi}"), uv: x.uvs(), nrm, colours, shader: Some(shader), idx: x.idx, pos: x.pos, picture: None });
    }
    ensure!(!out.is_empty(), "{from} has no piece {}", bones.join(", "));
    Ok(out)
}

/// A part as a glTF to look at, where it stands in its file; the report says how large it is.
pub fn source_glb(reader: &Reader, game: &Path, from: &str, bones: &[String]) -> Result<(Vec<u8>, Value)> {
    let parts = source(reader, game, from, bones)?;
    let mut out = Glb::default();
    out.doc["materials"] = json!([{ "name": "part", "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [0.55, 0.56, 0.58, 1.0], "metallicFactor": 0.6, "roughnessFactor": 0.4 } }]);
    let mut prims = Vec::new();
    for p in &parts {
        let pos: Vec<_> = p.pos.iter().map(|&v| cc::to_gltf(v)).collect();
        let nrm: Vec<_> = p.nrm.iter().map(|&v| cc::to_gltf(v)).collect();
        prims.push(out.primitive(&pos, &nrm, p.uv.as_ref(), &p.idx, Some(0)));
    }
    out.mesh("part", prims);
    let b = cc::bbox(parts.iter().flat_map(|p| p.pos.iter())).unwrap();
    let (a, c) = (cc::to_gltf(b.0), cc::to_gltf(b.1));
    let report = json!({
        "min": (0..3).map(|k| a[k].min(c[k])).collect::<Vec<_>>(),
        "max": (0..3).map(|k| a[k].max(c[k])).collect::<Vec<_>>(),
        "vertices": parts.iter().map(|p| p.pos.len()).sum::<usize>(),
        "triangles": parts.iter().map(|p| p.idx.len() / 3).sum::<usize>(),
        "names": parts.iter().map(|p| &p.name).collect::<Vec<_>>(),
    });
    Ok((out.finish("Vice City Studio (a part)")?, report))
}

// ---- the edits ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub models: Vec<ModelPlan>,
    /// models with nothing left in them, at every distance: the add-ons of a vehicle that has a whole new body
    #[serde(default)]
    pub empty: Vec<String>,
    /// where the picture of parts with the look `livery` goes: they are printed with it (a converted car's livery)
    #[serde(default)]
    pub livery: Option<LiveryTexture>,
}

/// A store texture that nothing in the world shows, which a converted car's livery picture takes the place of.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveryTexture {
    /// its hash (16 hex digits)
    pub texture: String,
    #[serde(default = "texture_size")]
    pub size: u32,
    /// the picture's file in the mod
    pub texture_out: PathBuf,
}

fn texture_size() -> u32 {
    1024
}

/// The look of a part printed with its own picture, the car's livery: drawn by the stickers' shader (livery.rs).
const LIVERY: &str = "livery";

/// The edits of one model, made in each of its detail models.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPlan {
    /// its entries, the most detailed first (`.../vitello_hi.zft`, `..._mid.zft`, `....zft`)
    pub entries: Vec<String>,
    pub edits: Vec<Edit>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    /// the pieces it is about, by bone; none: the whole model
    #[serde(default)]
    pub bones: Vec<String>,
    /// moves them
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// takes them off
    #[serde(default)]
    pub remove: bool,
    /// puts these on
    #[serde(default)]
    pub add: Vec<Add>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Add {
    /// a model file or a game entry, and the pieces of that entry
    pub from: String,
    #[serde(default)]
    pub from_bones: Vec<String>,
    /// from the source's own place to this model
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// the bone it goes on (none: the first of the edit's)
    #[serde(default)]
    pub bone: Option<String>,
    /// the piece whose finish it takes, or `#` and a surface's number in hex, or `livery` (its own picture, by its
    /// UVs: the plan's `livery`) (none: the piece it replaces)
    #[serde(default)]
    pub look: Option<String>,
    /// keeps the finish it has on its own vehicle (parts of game vehicles)
    #[serde(default)]
    pub own_look: bool,
    /// part of a whole new body: in the farther models as much of it is left as of the vehicle, not of its bone's piece
    #[serde(default)]
    pub whole: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntryDone {
    entry: String,
    out: PathBuf,
    moved: usize,
    removed: usize,
    added: usize,
    bytes: usize,
    grown: usize,
    notes: Vec<String>,
    /// the triangles printed with the livery picture
    livery: usize,
}

/// Where a new part's streams come from: a geometry and the vertex of it to copy.
#[derive(Clone, Copy)]
struct Look {
    geometry: usize,
    vertex: usize,
}

/// The shaders of a vehicle's body, up close and from far away. Their UV sets 30 and 31 lie on the store's dirt and
/// mud masks; paint without wear is at (0, 1) in all of the game's cars.
pub(crate) const BODY: [u32; 2] = [0x4aa3_8282, 0x476a_c73a];

type Sources = HashMap<(String, Vec<String>), Vec<Piece>>;

/// Where UV sets 30 and 31 lie on paint without wear.
const NO_PATTERN: [f32; 2] = [0.0, 1.0];

/// The stock surfaces of one detail level by shader, with UV sets 30 and 31. They lie on the shared wear masks of
/// the vehicle texture store: dirt and mud splashes for paint (8c2357fdd6632efa on bogan), rain spots and the two
/// wiper sweeps for glass (59e37243cf3994bc).
struct Wear(HashMap<u32, Surface>);

/// One shader's stock triangles, in a grid of the cells each one passes through, to find the nearest quickly.
#[derive(Default)]
struct Surface {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[[f32; 2]; 2]>,
    tris: Vec<[u32; 3]>,
    grid: HashMap<[i32; 3], Vec<u32>>,
}

/// How far from a stock surface a new part still takes its wear, in metres; it is the grid's cell too.
const REACH: f32 = 0.25;
const CELL: f32 = REACH;

fn cell(p: [f32; 3]) -> [i32; 3] {
    p.map(|c| (c / CELL).floor() as i32)
}

impl Wear {
    fn of(geoms: &[(usize, u32)], meshes: &HashMap<usize, Mesh>) -> Self {
        let mut all: HashMap<u32, Surface> = HashMap::new();
        for &(g, shader) in geoms {
            let m = &meshes[&g];
            // a geometry that follows one bone has its points where that bone is, not where they are on the car
            if m.follows.is_some() || m.stream(30).is_none() || m.stream(31).is_none() {
                continue;
            }
            let s = all.entry(shader).or_default();
            let mut index: HashMap<u32, u32> = HashMap::new();
            for t in m.idx.chunks_exact(3) {
                let tri: [u32; 3] = std::array::from_fn(|k| {
                    *index.entry(t[k]).or_insert_with(|| {
                        let v = t[k] as usize;
                        s.pos.push(m.pos[v]);
                        s.nrm.push(m.normal(v).unwrap_or([0.0; 3]));
                        s.uv.push([m.uv_at(v, 30).unwrap_or(NO_PATTERN), m.uv_at(v, 31).unwrap_or(NO_PATTERN)]);
                        (s.pos.len() - 1) as u32
                    })
                });
                s.tris.push(tri);
            }
        }
        for s in all.values_mut() {
            s.index();
        }
        all.retain(|_, s| s.uv.iter().any(|u| u.iter().any(|&x| x != NO_PATTERN)));
        Wear(all)
    }
}

impl Surface {
    /// Puts each triangle in the cells its box passes through.
    fn index(&mut self) {
        self.grid.clear();
        for (i, t) in self.tris.iter().enumerate() {
            let (lo, hi) = t.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), &k| {
                let p = self.pos[k as usize];
                (std::array::from_fn(|j| lo[j].min(p[j])), std::array::from_fn(|j| hi[j].max(p[j])))
            });
            let (a, b) = (cell(lo), cell(hi));
            // a sliver across the whole car would fill the grid: such a triangle is left out
            if (0..3).any(|j| b[j] - a[j] > 64) {
                continue;
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        self.grid.entry([x, y, z]).or_default().push(i as u32);
                    }
                }
            }
        }
    }

    /// The wear UVs at `p` (normal `n`): of the nearest stock triangle facing the same way, within reach.
    fn at(&self, p: [f32; 3], n: [f32; 3]) -> Option<[[f32; 2]; 2]> {
        let c = cell(p);
        let mut best: Option<(f32, [f32; 3], u32)> = None;
        let mut seen = HashSet::new();
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &t in self.grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]).into_iter().flatten() {
                        if !seen.insert(t) {
                            continue;
                        }
                        let tri = self.tris[t as usize];
                        let (d, w) = closest(p, tri.map(|k| self.pos[k as usize]));
                        let facing: [f32; 3] = std::array::from_fn(|j| tri.iter().map(|&k| self.nrm[k as usize][j]).sum());
                        // a panel's inside and outside are close together: the side facing the same way wins
                        let score = d + if ms::dot(n, ms::unit(facing)) < 0.2 { REACH } else { 0.0 };
                        if d <= REACH && best.is_none_or(|b| score < b.0) {
                            best = Some((score, w, t));
                        }
                    }
                }
            }
        }
        let (_, w, t) = best?;
        let tri = self.tris[t as usize];
        let corner = tri[(0..3).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap()];
        Some(std::array::from_fn(|set| {
            let uvs = tri.map(|k| self.uv[k as usize][set]);
            // across the edge of the worn part the corners don't belong together: the nearest corner's
            if uvs.contains(&NO_PATTERN) {
                return self.uv[corner as usize][set];
            }
            std::array::from_fn(|k| w[0] * uvs[0][k] + w[1] * uvs[1][k] + w[2] * uvs[2][k])
        }))
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

/// How far `p` is from triangle `t`, and the weights of its corners at the nearest point (Ericson, Real-Time
/// Collision Detection, 5.1.5).
fn closest(p: [f32; 3], t: [[f32; 3]; 3]) -> (f32, [f32; 3]) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (ms::dot(ab, ap), ms::dot(ac, ap));
    let w = 'w: {
        if d1 <= 0.0 && d2 <= 0.0 {
            break 'w [1.0, 0.0, 0.0];
        }
        let bp = sub(p, b);
        let (d3, d4) = (ms::dot(ab, bp), ms::dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 {
            break 'w [0.0, 1.0, 0.0];
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            break 'w [1.0 - v, v, 0.0];
        }
        let cp = sub(p, c);
        let (d5, d6) = (ms::dot(ab, cp), ms::dot(ac, cp));
        if d6 >= 0.0 && d5 <= d6 {
            break 'w [0.0, 0.0, 1.0];
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let w = d2 / (d2 - d6);
            break 'w [1.0 - w, 0.0, w];
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            break 'w [0.0, 1.0 - w, w];
        }
        let den = va + vb + vc;
        if den.abs() < 1e-20 {
            break 'w [1.0, 0.0, 0.0];
        }
        let (v, w) = (vb / den, vc / den);
        [1.0 - v - w, v, w]
    };
    let q: [f32; 3] = std::array::from_fn(|k| w[0] * a[k] + w[1] * b[k] + w[2] * c[k]);
    let e = sub(p, q);
    (ms::dot(e, e).sqrt(), w)
}

/// Makes the plan's edits and writes every model it changes to `out`, at the model's entry path.
pub fn build(reader: &Reader, game: &Path, plan: &Plan, out: &Path) -> Result<Value> {
    let mut done = Vec::new();
    let mut sources: Sources = HashMap::new();
    for a in plan.models.iter().flat_map(|m| &m.edits).flat_map(|e| &e.add) {
        let key = (a.from.clone(), a.from_bones.clone());
        if !sources.contains_key(&key) {
            let s = source(reader, game, &a.from, &a.from_bones)?;
            sources.insert(key, s);
        }
    }
    // the livery's picture, once for every model: at the texture's size, with a clear spot the stock stickers of its
    // shader are moved onto (they are not drawn)
    let livery_parts: Vec<&Piece> = plan.models.iter().flat_map(|m| &m.edits).flat_map(|e| &e.add).filter(|a| a.look.as_deref() == Some(LIVERY)).flat_map(|a| &sources[&(a.from.clone(), a.from_bones.clone())]).collect();
    let mut livery: Option<(u64, [f32; 2])> = None;
    let mut livery_notes = Vec::new();
    if !livery_parts.is_empty() {
        let t = plan.livery.as_ref().context("parts printed with a livery picture need a texture for it (the plan's livery)")?;
        let hash = u64::from_str_radix(&t.texture, 16).context("the livery texture is 16 hex digits")?;
        let mut pictures = livery_parts.iter().filter_map(|p| p.picture.as_ref());
        let first = pictures.next().context("a livery part has no picture")?;
        ensure!(pictures.all(|p| p == first), "a car's livery is one picture: its parts have more than one");
        let picture = image::load_from_memory(first).context("reading the livery picture")?.to_rgba8();
        let mut picture = image::imageops::resize(&picture, t.size, t.size, image::imageops::FilterType::Lanczos3);
        let spot = clear_spot(&mut picture, &mut livery_notes);
        if let Some(p) = t.texture_out.parent() {
            std::fs::create_dir_all(p)?;
        }
        picture.save(&t.texture_out).with_context(|| format!("writing {}", t.texture_out.display()))?;
        livery = Some((hash, spot));
    }
    let mut empty = Vec::new();
    for path in &plan.empty {
        let there: Vec<String> = crate::vehicle::details(path).into_iter().filter(|e| toc::has(reader, game, e)).collect();
        ensure!(!there.is_empty(), "no entry {path}");
        empty.push(ModelPlan { entries: there, edits: vec![Edit { remove: true, ..Default::default() }] });
    }
    for m in plan.models.iter().chain(&empty) {
        // how many triangles the pieces an edit is about have in the most detailed model: the farther models' share of
        // them is the share a new part gets there
        let mut near: Vec<usize> = Vec::new();
        let mut near_all = 1;
        let mut near_used: HashSet<String> = HashSet::new();
        for (ei, entry) in m.entries.iter().enumerate() {
            let mut x = Model::open(reader, game, entry)?;
            let before = x.d.len();
            let mut r = EntryDone { entry: entry.clone(), ..Default::default() };
            let mut meshes: HashMap<usize, Mesh> = HashMap::new();
            let mut changed: HashSet<usize> = HashSet::new();
            let mut stickers: HashMap<usize, (usize, usize)> = HashMap::new();
            for level in 0..4 {
                let geoms = x.level(level);
                for &(b, _) in &geoms {
                    if let std::collections::hash_map::Entry::Vacant(e) = meshes.entry(b) {
                        e.insert(x.mesh(b)?);
                    }
                }
                let all: usize = geoms.iter().map(|g| meshes[&g.0].idx.len() / 3).sum();
                if ei == 0 && level == 0 {
                    near_all = all.max(1);
                }
                let used: HashSet<String> = geoms.iter().flat_map(|g| meshes[&g.0].idx.chunks_exact(3).map(|t| meshes[&g.0].triangle_bone(t))).collect::<HashSet<_>>().into_iter().map(|b| x.bone_name(b)).collect();
                if ei == 0 && level == 0 {
                    near_used = used.clone();
                }
                let wear = Wear::of(&geoms, &meshes);
                let mut work = Level { idle: near_used.difference(&used).cloned().collect(), only: used.difference(&near_used).cloned().collect(), left: (all as f32 / near_all as f32).min(1.0), x: &x, geoms: &geoms, meshes: &mut meshes, changed: &mut changed, stickers: &mut stickers, level, nearest: ei == 0 && level == 0, wear: &wear };
                // the finishes and the pieces' sizes, read before any edit takes a piece away
                let known: Vec<(Vec<Option<Look>>, usize)> = m.edits.iter().map(|e| work.known(e)).collect();
                if ei == 0 && level == 0 {
                    near = known.iter().map(|k| k.1).collect();
                }
                for (k, (e, (looks, count))) in m.edits.iter().zip(known).enumerate() {
                    work.edit(e, looks, count, &sources, near.get(k).copied(), &mut r).with_context(|| entry.to_owned())?;
                }
            }
            if changed.is_empty() {
                continue;
            }
            // the livery's shaders: their stock stickers look at the picture's clear spot, as the livery takes them over
            let mut livery_shaders: Vec<usize> = Vec::new();
            if let Some((_, spot)) = livery.filter(|_| !stickers.is_empty()) {
                let index_of = |level: usize, g: usize| x.l.models.iter().filter(|(lv, m)| *lv == level && m.drawable == 0).find_map(|(_, m)| m.geoms.iter().position(|&gg| gg == g).map(|i| m.shaders[i]));
                livery_shaders = stickers.iter().filter_map(|(&g, &(level, _))| index_of(level, g)).collect();
                livery_shaders.sort_unstable();
                livery_shaders.dedup();
                for level in 0..4 {
                    for (g, _) in x.level(level).into_iter().filter(|g| g.1 == crate::livery::DECAL) {
                        if !index_of(level, g).is_some_and(|si| livery_shaders.contains(&si)) {
                            continue;
                        }
                        let m = meshes.get_mut(&g).unwrap();
                        let stock = stickers.get(&g).map_or(m.pos.len(), |s| s.1);
                        for v in 0..stock.min(m.pos.len()) {
                            m.set_uv(v, spot, 28..=29);
                        }
                        changed.insert(g);
                    }
                }
                r.notes.extend(livery_notes.iter().cloned());
            }
            let mut order: Vec<usize> = changed.into_iter().collect();
            order.sort_unstable();
            for b in order {
                let mesh = meshes.get_mut(&b).unwrap();
                if mesh.idx.is_empty() {
                    mesh.idx = vec![0, 0, 0];
                }
                mesh.compact();
                ms::write(&mut x.d, x.virt, x.l.buffers[b].g, mesh).with_context(|| format!("{entry}, geometry {b}"))?;
            }
            if let Some((hash, _)) = livery.filter(|_| !livery_shaders.is_empty()) {
                for &si in &livery_shaders {
                    crate::livery::point(&mut x.d, x.virt, si, hash).with_context(|| format!("{entry}: shader {si}"))?;
                }
            }
            let l = ge::layout(&x.d, x.virt)?;
            ge::grow_bounds(&mut x.d, &l);
            r.grown = x.d.len() - before;
            let mut bytes = ms::finish(x.d, x.virt, before);
            if let Some((hash, _)) = livery.filter(|_| !livery_shaders.is_empty()) {
                // the texture the model now uses, for the mod's install (as livery.rs)
                let (mut d, grown) = ms::open(bytes);
                d.extend_from_slice(b"VCSDEP\0\0");
                d.extend_from_slice(&hash.to_le_bytes());
                d.extend_from_slice(b"VCSVIRT\0");
                d.extend_from_slice(&(grown.unwrap_or(x.virt) as u64).to_le_bytes());
                bytes = d;
            }
            r.bytes = bytes.len();
            r.out = entry.split(['/', '\\']).fold(out.to_path_buf(), |p, s| p.join(s));
            std::fs::create_dir_all(r.out.parent().unwrap())?;
            std::fs::write(&r.out, bytes).with_context(|| format!("writing {}", r.out.display()))?;
            done.push(r);
        }
    }
    ensure!(!done.is_empty(), "nothing to change");
    Ok(json!({ "entries": done }))
}

/// One detail level of a model being edited.
struct Level<'a> {
    x: &'a Model,
    geoms: &'a [(usize, u32)],
    meshes: &'a mut HashMap<usize, Mesh>,
    changed: &'a mut HashSet<usize>,
    level: usize,
    /// the level drawn up close
    nearest: bool,
    /// how much of the nearest level's triangles the vehicle has here
    left: f32,
    /// the bones that carry something up close but nothing here: the game doesn't draw what is on them
    idle: HashSet<String>,
    /// the bones that carry something here but nothing up close
    only: HashSet<String>,
    /// the stock surfaces' wear UVs at this level, read before any edit
    wear: &'a Wear,
    /// the geometries a livery is printed into: their level and how many vertices they had before
    stickers: &'a mut HashMap<usize, (usize, usize)>,
}

impl Level<'_> {
    /// The numbers of an edit's bones. Up close the bonnet is on `bonnet_mesh`; in many vehicles' farthest model it is
    /// on `bonnet`, and so it is with the boot.
    fn pieces(&self, names: &[String]) -> HashSet<u16> {
        let far = |n: &String| n.strip_suffix("_mesh").and_then(|n| self.only.iter().find(|o| o.eq_ignore_ascii_case(n)).cloned());
        let all: Vec<String> = names.iter().cloned().chain(names.iter().filter_map(far)).collect();
        self.x.numbers(&all)
    }

    /// The finish each new part of an edit takes, and how many triangles the edit's pieces have here.
    fn known(&self, e: &Edit) -> (Vec<Option<Look>>, usize) {
        let x = self.x;
        let mine = self.pieces(&e.bones);
        let is_mine = |b: Option<u16>| x.bones.is_empty() || e.bones.is_empty() || b.map_or_else(|| e.bones.iter().any(|n| n == "body"), |b| mine.contains(&b));
        let mut count = 0;
        for (b, _) in self.geoms {
            let m = &self.meshes[b];
            count += m.idx.chunks_exact(3).filter(|t| is_mine(m.triangle_bone(t))).count();
        }

        let looks: Vec<Option<Look>> = e
            .add
            .iter()
            .map(|a| {
                if let Some(id) = a.look.as_ref().and_then(|l| u8::from_str_radix(l.strip_prefix('#')?, 16).ok()) {
                    return self.surface(id).or_else(|| self.look(is_mine));
                }
                let look = a.look.as_ref().map(|n| x.numbers(std::slice::from_ref(n)));
                let is = |b: Option<u16>| match &look {
                    Some(l) => x.bones.is_empty() || b.is_some_and(|b| l.contains(&b)),
                    None => is_mine(b),
                };
                let glass = a.look.as_ref().is_some_and(|n| n.starts_with("wind"));
                self.look(is).map(|l| if glass { self.pane(l, is) } else { l })
            })
            .collect();
        (looks, count)
    }

    /// Makes one edit. `near`: how many triangles its pieces have in the nearest level; `count`: how many here.
    fn edit(&mut self, e: &Edit, looks: Vec<Option<Look>>, count: usize, sources: &Sources, near: Option<usize>, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let mine = self.pieces(&e.bones);
        // a model without a skeleton is one piece
        let is_mine = |b: Option<u16>| x.bones.is_empty() || e.bones.is_empty() || b.map_or_else(|| e.bones.iter().any(|n| n == "body"), |b| mine.contains(&b));

        if e.matrix.is_some() {
            let t = to_model(&matrix(&e.matrix)?);
            let (nm, det) = cc::normal_matrix(&t);
            ensure!(det.abs() > 1e-12, "a part can't be scaled to nothing");
            for (b, _) in self.geoms {
                let m = self.meshes.get_mut(b).unwrap();
                let vs: Vec<usize> = (0..m.pos.len()).filter(|&v| is_mine(m.bone(v))).collect();
                if vs.is_empty() {
                    continue;
                }
                if det < 0.0 {
                    for i in 0..m.idx.len() / 3 {
                        if is_mine(m.triangle_bone(&m.idx[3 * i..3 * i + 3])) {
                            m.idx.swap(3 * i + 1, 3 * i + 2);
                        }
                    }
                }
                let rows: [[f32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| t[c][r]));
                for &v in &vs {
                    m.pos[v] = cc::apply(&t, m.pos[v]);
                    if let Some(n) = m.normal(v) {
                        m.set_normal(v, ms::unit(std::array::from_fn(|r| ms::dot(nm[r], n))));
                    }
                    m.turn_tangent(v, &rows, det < 0.0);
                    if let Some(b) = m.bound(v) {
                        m.bind(v, b);
                    }
                }
                r.moved += vs.len();
                self.changed.insert(*b);
            }
        }

        if e.remove {
            for (b, _) in self.geoms {
                let m = self.meshes.get_mut(b).unwrap();
                let keep: Vec<u32> = m.idx.chunks_exact(3).filter(|t| !is_mine(m.triangle_bone(t))).flatten().copied().collect();
                if keep.len() != m.idx.len() {
                    r.removed += (m.idx.len() - keep.len()) / 3;
                    m.idx = keep;
                    self.changed.insert(*b);
                }
            }
        }

        for (a, look) in e.add.iter().zip(looks) {
            let parts = &sources[&(a.from.clone(), a.from_bones.clone())];
            self.add(e, a, look, parts, near, count, r)?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, e: &Edit, a: &Add, look: Option<Look>, parts: &[Piece], near: Option<usize>, count: usize, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let total: usize = parts.iter().map(|p| p.idx.len() / 3).sum();
        // what it may have here: as much as it comes with up close; farther off the stock piece's share, or a
        // sixteenth where there was none
        let share = match near {
            _ if self.nearest => 1.0,
            _ if a.whole => self.left,
            Some(n) if n > 0 && count > 0 => (count as f32 / n as f32).min(1.0),
            Some(n) if n > 0 => return Ok(()), // the game leaves the piece out of this level
            _ => 0.06,
        };
        let budget = if self.nearest { 60_000 } else { ((total.min(if a.whole { 60_000 } else { 40_000 }) as f32 * share) as usize).clamp(60, if a.whole { 30_000 } else { 8_000 }) };
        if a.look.as_deref() == Some(LIVERY) {
            return self.print(e, a, parts, budget, total, r);
        }
        let Some(look) = look.or_else(|| self.look(|_| true)) else { return Ok(()) };
        let name = a.bone.as_ref().or(e.bones.first());
        let bone = name.and_then(|n| (0..x.bones.len() as u16).find(|&i| x.bone_name(Some(i)).eq_ignore_ascii_case(n)));
        // the farthest model has its body on the chassis, not on the body shell
        let bone = bone.map(|b| std::iter::successors(Some(b as usize), |&b| x.bones[b].parent).take(x.bones.len()).map(|b| b as u16).find(|&b| !self.idle.contains(&x.bone_name(Some(b)))).unwrap_or(b));
        let t = to_model(&matrix(&a.matrix)?);
        let (nm, det) = cc::normal_matrix(&t);
        ensure!(det.abs() > 1e-18, "a part can't be scaled to nothing");
        for p in parts {
            // a part of a vehicle goes where its own shader is, when asked to keep its finish
            let own = (a.own_look && p.colours.is_some())
                .then(|| self.geoms.iter().filter(|g| Some(g.1) == p.shader && holds(&self.meshes[&g.0], bone)).max_by_key(|g| self.meshes[&g.0].idx.len()))
                .flatten()
                .map(|g| Look { geometry: g.0, vertex: 0 });
            let mut to = own.unwrap_or(look);
            if !holds(&self.meshes[&to.geometry], bone) {
                // the finish's geometry can't follow this bone: one of the same shader that can, or the largest
                let shader = self.geoms.iter().find(|g| g.0 == to.geometry).map(|g| g.1);
                let finish = colours_of(&self.meshes[&to.geometry], to.vertex);
                let other = self.geoms.iter().filter(|g| holds(&self.meshes[&g.0], bone)).max_by_key(|g| (Some(g.1) == shader, self.meshes[&g.0].idx.len()));
                let Some(g) = other else {
                    r.notes.push(format!("level {}: no mesh that can follow {}", self.level, name.map_or("the body", |n| n.as_str())));
                    continue;
                };
                let m = &self.meshes[&g.0];
                let vertex = finish.and_then(|c| (0..m.pos.len()).find(|&v| colours_of(m, v) == Some(c))).unwrap_or(0);
                to = Look { geometry: g.0, vertex };
            }
            // a full mesh gives way to another of its shader with room; the finish goes along as the vertex's colours and UVs
            let need = (p.pos.len().min(60_000), (p.idx.len() / 3).min(budget));
            let free = |g: usize| {
                let m = &self.meshes[&g];
                (ms::MAX_VERTICES.saturating_sub(m.pos.len()), ms::MAX_TRIANGLES.saturating_sub(m.idx.len() / 3))
            };
            let fits = |g: usize| free(g).0 >= need.0 && free(g).1 >= need.1;
            let mut dress: Vec<(usize, u8, Vec<u8>)> = Vec::new();
            if !fits(to.geometry) {
                let shader = self.geoms.iter().find(|g| g.0 == to.geometry).map(|g| g.1);
                let other = self
                    .geoms
                    .iter()
                    .filter(|g| Some(g.1) == shader && holds(&self.meshes[&g.0], bone) && !self.meshes[&g.0].pos.is_empty())
                    .max_by_key(|g| (fits(g.0), if fits(g.0) { self.meshes[&g.0].idx.len() } else { free(g.0).0.min(3 * free(g.0).1) }));
                if let Some(g) = other.filter(|g| g.0 != to.geometry) {
                    dress = self.meshes[&to.geometry]
                        .streams
                        .iter()
                        .filter(|s| matches!(s.slot, 24 | 25 | 28 | 29))
                        .map(|s| (s.slot, s.format, s.data[s.size * to.vertex..s.size * (to.vertex + 1)].to_vec()))
                        .collect();
                    to = Look { geometry: g.0, vertex: 0 };
                }
            }
            let shader = self.geoms.iter().find(|g| g.0 == to.geometry).map(|g| g.1);
            let body = shader.is_some_and(|s| BODY.contains(&s));
            let worn = shader.and_then(|s| self.wear.0.get(&s));
            let m = self.meshes.get_mut(&to.geometry).unwrap();
            let want = (budget * (p.idx.len() / 3) / total.max(1)).max(12);
            let room = ms::MAX_VERTICES.saturating_sub(m.pos.len()).min(60_000);
            let (pos, idx) = lighten(p, want, room, ms::MAX_TRIANGLES.saturating_sub(m.idx.len() / 3));
            if idx.is_empty() {
                r.notes.push(format!("level {}: no room left for {}", self.level, plain(&p.name)));
                continue;
            }
            let from = m.pos.len();
            for &v in &pos {
                let place = cc::apply(&t, p.pos[v]);
                let at = m.push_copy(to.vertex, place) as usize;
                for (slot, format, bytes) in &dress {
                    if let Some(s) = m.streams.iter_mut().find(|s| s.slot == *slot && s.format == *format && s.size == bytes.len()) {
                        s.data[bytes.len() * at..bytes.len() * (at + 1)].copy_from_slice(bytes);
                    }
                }
                let normal = ms::unit(std::array::from_fn(|r| ms::dot(nm[r], p.nrm[v])));
                m.set_normal(at, normal);
                // a file's UVs are for its own pictures, which the car doesn't have: its part keeps the one place on the
                // car's textures that the finish was taken from, so it is plain
                if let (Some(uv), Some(_)) = (&p.uv, &p.colours) {
                    m.set_uv(at, uv[v], 28..=29);
                }
                // the wear (UV sets 30 and 31: mud and dirt on paint, rain spots and the wipers' sweep on glass) of the
                // stock surface the part covers, so it is where the game draws it on this car; off it, none on paint
                if let Some([u30, u31]) = worn.and_then(|s| s.at(place, normal)) {
                    m.set_uv(at, u30, 30..=30);
                    m.set_uv(at, u31, 31..=31);
                } else if body {
                    m.set_uv(at, NO_PATTERN, 30..=31);
                }
                if let (true, Some(c)) = (own.is_some(), &p.colours) {
                    for (slot, c) in [(24, &c[v][..4]), (25, &c[v][4..])] {
                        if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                            s.data[4 * at..4 * at + 4].copy_from_slice(c);
                        }
                    }
                }
                if let (Some(b), None) = (bone, m.follows) {
                    ensure!(m.tie(at, b), "bone {b} is past what the mesh can name");
                }
                if let Some(b) = bone.or_else(|| m.bone(at)) {
                    m.bind(at, b);
                }
            }
            for t in idx.chunks_exact(3) {
                let t = if det < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                m.idx.extend(t.map(|i| i + from as u32));
            }
            let end = m.pos.len();
            m.remake_tangents(from..end);
            r.added += idx.len() / 3;
            self.changed.insert(to.geometry);
        }
        Ok(())
    }

    /// Puts a livery part on: into a geometry of the stickers' shader that can follow its bone, at its own UVs on the
    /// livery picture, a little out from the surface it lies on (as livery.rs). A level without that shader has none.
    fn print(&mut self, e: &Edit, a: &Add, parts: &[Piece], budget: usize, total: usize, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let name = a.bone.as_ref().or(e.bones.first());
        let bone = name.and_then(|n| (0..x.bones.len() as u16).find(|&i| x.bone_name(Some(i)).eq_ignore_ascii_case(n)));
        let bone = bone.map(|b| std::iter::successors(Some(b as usize), |&b| x.bones[b].parent).take(x.bones.len()).map(|b| b as u16).find(|&b| !self.idle.contains(&x.bone_name(Some(b)))).unwrap_or(b));
        let chassis = (0..x.bones.len()).find(|&b| x.bone_name(Some(b as u16)) == "chassis").map(|b| b as u16);
        let t = to_model(&matrix(&a.matrix)?);
        let (nm, det) = cc::normal_matrix(&t);
        ensure!(det.abs() > 1e-18, "a part can't be scaled to nothing");
        let lift = if self.nearest { 0.004 } else { 0.012 };
        for p in parts {
            let Some(uv) = &p.uv else {
                r.notes.push(format!("level {}: {} has no UVs for the livery", self.level, plain(&p.name)));
                continue;
            };
            // a sticker geometry with room: one whose vertices name their bones (a door's livery opens with the door)
            let need = p.pos.len().min(60_000);
            let free = |m: &Mesh| ms::MAX_VERTICES.saturating_sub(m.pos.len());
            let named = |m: &Mesh| m.follows.is_none() && m.stream(20).is_some_and(|s| matches!(s.size, 1 | 2 | 4 | 8 | 16));
            let Some(g) = self
                .geoms
                .iter()
                .filter(|g| g.1 == crate::livery::DECAL && !self.meshes[&g.0].pos.is_empty())
                .max_by_key(|g| {
                    let m = &self.meshes[&g.0];
                    (free(m) >= need.min(1000), m.follows.is_none_or(|f| Some(f) == bone), named(m), free(m))
                })
                .map(|g| g.0)
            else {
                let note = format!("level {}: no geometry of the stickers' shader: no livery at this distance", self.level);
                if !r.notes.contains(&note) {
                    r.notes.push(note);
                }
                return Ok(());
            };
            let level = self.level;
            let m = self.meshes.get_mut(&g).unwrap();
            self.stickers.entry(g).or_insert((level, m.pos.len()));
            let want = (budget * (p.idx.len() / 3) / total.max(1)).max(12);
            let room = free(m).min(60_000);
            let (pos, idx) = lighten(p, want, room, ms::MAX_TRIANGLES.saturating_sub(m.idx.len() / 3));
            if idx.is_empty() {
                r.notes.push(format!("level {level}: no room left for {}", plain(&p.name)));
                continue;
            }
            let from = m.pos.len();
            for &v in &pos {
                let normal = ms::unit(std::array::from_fn(|r| ms::dot(nm[r], p.nrm[v])));
                let place: [f32; 3] = std::array::from_fn(|k| cc::apply(&t, p.pos[v])[k] + normal[k] * lift);
                let at = m.push_copy(0, place) as usize;
                m.set_normal(at, normal);
                m.set_uv(at, uv[v], 28..=29);
                if let Some(b) = bone {
                    if m.follows.is_none() && !m.tie(at, b) {
                        // a bone past what the mesh's numbers hold: numbered to the chassis, still bound to its own
                        ensure!(chassis.is_some_and(|c| m.tie(at, c)), "bone {b} is past what the stickers' mesh can name");
                    }
                    m.bind(at, b);
                }
            }
            for t in idx.chunks_exact(3) {
                let t = if det < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                m.idx.extend(t.map(|i| i + from as u32));
            }
            let end = m.pos.len();
            m.remake_tangents(from..end);
            r.added += idx.len() / 3;
            r.livery += idx.len() / 3;
            self.changed.insert(g);
        }
        Ok(())
    }

    /// The geometry with most triangles of surface `id` (the last byte of stream 24), and a vertex of it.
    fn surface(&self, id: u8) -> Option<Look> {
        let mut best: Option<(usize, Look)> = None;
        for (b, _) in self.geoms {
            let m = &self.meshes[b];
            let of = |t: &&[u32]| colours_of(m, t[0] as usize).is_some_and(|c| c[3] == id);
            let n = m.idx.chunks_exact(3).filter(of).count();
            if n > 0 && best.is_none_or(|x| n > x.0) {
                let vertex = m.idx.chunks_exact(3).find(of).unwrap()[0] as usize;
                best = Some((n, Look { geometry: *b, vertex }));
            }
        }
        best.map(|x| x.1)
    }

    /// The geometry with most triangles of the bones `is`, and a vertex there with the finish most of them have.
    fn look(&self, is: impl Fn(Option<u16>) -> bool) -> Option<Look> {
        let mut best: Option<(usize, Look)> = None;
        for (b, _) in self.geoms {
            let m = &self.meshes[b];
            let mut finishes: HashMap<[u8; 4], (usize, usize)> = HashMap::new();
            let mut n = 0;
            for t in m.idx.chunks_exact(3).filter(|t| is(m.triangle_bone(t))) {
                n += 1;
                finishes.entry(colours_of(m, t[0] as usize).unwrap_or_default()).or_insert((0, t[0] as usize)).0 += 1;
            }
            let Some(&(_, vertex)) = finishes.values().max_by_key(|f| (f.0, std::cmp::Reverse(f.1))) else { continue };
            if best.is_none_or(|x| n > x.0) {
                best = Some((n, Look { geometry: *b, vertex }));
            }
        }
        best.map(|x| x.1)
    }

    /// The finish of the middle of a window: towards its edges the glass is printed black or with dots, and a new
    /// window would be all of that.
    fn pane(&self, look: Look, is: impl Fn(Option<u16>) -> bool) -> Look {
        let m = &self.meshes[&look.geometry];
        let vs: Vec<usize> = m.idx.chunks_exact(3).filter(|t| is(m.triangle_bone(t))).flatten().map(|&v| v as usize).collect();
        let edge = |pick: fn(f32, f32) -> f32, from: f32| -> [f32; 3] { std::array::from_fn(|k| vs.iter().fold(from, |a, &v| pick(a, m.pos[v][k]))) };
        let (lo, hi) = (edge(f32::min, f32::MAX), edge(f32::max, f32::MIN));
        // as a share of the window's size each way, so that a wide one counts its height as much
        let off = |v: usize| (0..3).map(|k| ((2.0 * m.pos[v][k] - lo[k] - hi[k]) / (hi[k] - lo[k]).max(0.15)).powi(2)).sum::<f32>();
        Look { vertex: vs.iter().copied().min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(look.vertex), ..look }
    }
}

/// A place on the livery picture that is clear (no alpha) in a square of a 32nd of its size, the stock stickers of
/// its shader are moved onto, as UV. A picture with none gets one cleared in its bottom right corner.
fn clear_spot(picture: &mut image::RgbaImage, notes: &mut Vec<String>) -> [f32; 2] {
    let (w, h) = picture.dimensions();
    let cell = (w / 32).max(4);
    let clear = |x0: u32, y0: u32| (y0..y0 + cell).all(|y| (x0..x0 + cell).all(|x| picture.get_pixel(x, y)[3] < 8));
    for y0 in (0..h.saturating_sub(cell) + 1).step_by(cell as usize).rev() {
        for x0 in (0..w.saturating_sub(cell) + 1).step_by(cell as usize).rev() {
            if clear(x0, y0) {
                return [(x0 as f32 + cell as f32 / 2.0) / w as f32, (y0 as f32 + cell as f32 / 2.0) / h as f32];
            }
        }
    }
    let (x0, y0) = (w - cell, h - cell);
    for y in y0..h {
        for x in x0..w {
            picture.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
        }
    }
    notes.push(format!("the livery picture has no clear place: {cell} x {cell} pixels of its bottom right corner were cleared"));
    [(x0 as f32 + cell as f32 / 2.0) / w as f32, (y0 as f32 + cell as f32 / 2.0) / h as f32]
}

/// A piece's name once: a glTF's is `material | texture | node | mesh`, often the same word over and over.
fn plain(name: &str) -> String {
    let mut words: Vec<&str> = Vec::new();
    for w in name.split('|').map(str::trim).filter(|w| !w.is_empty()) {
        if !words.contains(&w) {
            words.push(w);
        }
    }
    words.join(", ")
}

/// Whether the geometry can hold vertices that follow `bone`.
fn holds(m: &Mesh, bone: Option<u16>) -> bool {
    match (bone, m.follows, m.stream(20)) {
        (None, ..) => true,
        (Some(b), Some(f), _) => b == f,
        (Some(b), None, Some(s)) => b < 256 || !matches!(s.size, 1 | 4),
        (Some(_), None, None) => true,
    }
}

pub(crate) fn colours_of(m: &Mesh, v: usize) -> Option<[u8; 4]> {
    let s = m.stream(24).filter(|s| s.size == 4)?;
    s.data.get(4 * v..4 * v + 4)?.try_into().ok()
}

/// The part with at most about `want` triangles, `vertices` vertices and `triangles` triangles: which of its vertices
/// are left, and the triangles over them.
fn lighten(p: &Piece, want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    lighten_mesh(&p.pos, &p.idx, want, vertices, triangles)
}

pub(crate) fn lighten_mesh(pos: &[[f32; 3]], idx: &[u32], want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    let mut idx: Vec<u32> = idx.chunks_exact(3).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).flatten().copied().collect();
    // from what is there: a limit far above it would never come down far enough in the rounds below
    let mut target = want.min(triangles).min(idx.len() / 3);
    let mut gone = false;
    for round in 0..12 {
        if idx.len() / 3 > target {
            let opt = if round < 2 { meshopt::SimplifyOptions::None } else { meshopt::SimplifyOptions::Prune | meshopt::SimplifyOptions::Permissive };
            let mut less = meshopt::simplify_decoder(&idx, pos, target * 3, 1.0, opt, None);
            if less.len() / 3 > target * 2 && round >= 2 {
                less = meshopt::simplify_sloppy_decoder(&less, pos, target * 3, 1.0, None);
            }
            // a part of small loose pieces can lose them all on the way to a few triangles: then it keeps some more
            if less.is_empty() {
                (gone, target) = (true, target * 2);
                continue;
            }
            idx = less;
        }
        let used: HashSet<u32> = idx.iter().copied().collect();
        let fits = used.len() <= vertices && idx.len() / 3 <= triangles;
        if fits && (idx.len() / 3 <= target * 2 || round >= 2) {
            break;
        }
        if !fits && gone {
            return (Vec::new(), Vec::new());
        }
        if !fits {
            target = (target as f32 * (vertices as f32 / used.len().max(1) as f32).min(0.9) * 0.95) as usize;
        }
        if target == 0 {
            return (Vec::new(), Vec::new());
        }
    }
    let mut keep: Vec<usize> = Vec::new();
    let mut to: HashMap<u32, u32> = HashMap::new();
    let idx: Vec<u32> = idx
        .iter()
        .map(|&i| {
            *to.entry(i).or_insert_with(|| {
                keep.push(i as usize);
                (keep.len() - 1) as u32
            })
        })
        .collect();
    if keep.len() > vertices || idx.len() / 3 > triangles { (Vec::new(), Vec::new()) } else { (keep, idx) }
}

// ---- glTF out ----

struct Glb {
    doc: Value,
    bin: Vec<u8>,
    views: Vec<Value>,
    accessors: Vec<Value>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
}

impl Default for Glb {
    fn default() -> Self {
        Glb { doc: json!({}), bin: Vec::new(), views: Vec::new(), accessors: Vec::new(), meshes: Vec::new(), nodes: Vec::new() }
    }
}

impl Glb {
    fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }
    fn floats<const N: usize>(&mut self, v: &[[f32; N]], bounds: bool) -> usize {
        let view = self.view(&v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(), Some(34962));
        let mut a = json!({ "bufferView": view, "componentType": 5126, "count": v.len(), "type": format!("VEC{N}") });
        if bounds {
            a["min"] = json!((0..N).map(|k| v.iter().map(|x| x[k]).fold(f32::MAX, f32::min)).collect::<Vec<_>>());
            a["max"] = json!((0..N).map(|k| v.iter().map(|x| x[k]).fold(f32::MIN, f32::max)).collect::<Vec<_>>());
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    fn primitive(&mut self, pos: &[[f32; 3]], nrm: &[[f32; 3]], uv: Option<&Vec<[f32; 2]>>, idx: &[u32], material: Option<usize>) -> Value {
        let (pv, nv) = (self.floats(pos, true), self.floats(nrm, false));
        let mut p = json!({ "attributes": { "POSITION": pv, "NORMAL": nv } });
        if let Some(uv) = uv {
            p["attributes"]["TEXCOORD_0"] = json!(self.floats(uv, false));
        }
        let view = self.view(&idx.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), Some(34963));
        self.accessors.push(json!({ "bufferView": view, "componentType": 5125, "count": idx.len(), "type": "SCALAR" }));
        p["indices"] = json!(self.accessors.len() - 1);
        if let Some(m) = material {
            p["material"] = json!(m);
        }
        p
    }
    fn mesh(&mut self, name: &str, primitives: Vec<Value>) {
        self.meshes.push(json!({ "name": name, "primitives": primitives }));
        self.nodes.push(json!({ "name": name, "mesh": self.meshes.len() - 1 }));
    }
    fn finish(mut self, generator: &str) -> Result<Vec<u8>> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.doc["asset"] = json!({ "version": "2.0", "generator": generator });
        self.doc["scene"] = json!(0);
        self.doc["scenes"] = json!([{ "nodes": (0..self.nodes.len()).collect::<Vec<_>>() }]);
        self.doc["nodes"] = json!(self.nodes);
        self.doc["meshes"] = json!(self.meshes);
        self.doc["accessors"] = json!(self.accessors);
        self.doc["bufferViews"] = json!(self.views);
        self.doc["buffers"] = json!([{ "byteLength": self.bin.len() }]);
        let mut js = serde_json::to_vec(&self.doc)?;
        js.resize(js.len().next_multiple_of(4), b' ');
        let total = 28 + js.len() + self.bin.len();
        ensure!(total <= u32::MAX as usize, "the model is over 4 GiB");
        Ok([b"glTF", &2u32.to_le_bytes()[..], &(total as u32).to_le_bytes(), &(js.len() as u32).to_le_bytes(), b"JSON", &js, &(self.bin.len() as u32).to_le_bytes(), b"BIN\0", &self.bin].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window 1 m square facing +y with its wear mask over all of it (UV set 30 from (0,0) to (1,1)), and 5 cm
    /// behind it the inside of a panel facing -y, without wear.
    fn window() -> Surface {
        let mut s = Surface::default();
        let quad = |s: &mut Surface, y: f32, n: f32, uv: &dyn Fn(f32, f32) -> [[f32; 2]; 2]| {
            let base = s.pos.len() as u32;
            for (x, z) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                s.pos.push([x, y, z]);
                s.nrm.push([0.0, n, 0.0]);
                s.uv.push(uv(x, z));
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                s.tris.push(t.map(|c| base + c));
            }
        };
        quad(&mut s, 0.0, 1.0, &|x, z| [[x, z], [0.5, 0.5]]);
        quad(&mut s, -0.05, -1.0, &|_, _| [NO_PATTERN; 2]);
        s.index();
        s
    }

    #[test]
    fn a_new_part_takes_the_wear_of_the_surface_it_covers() {
        let s = window();
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
        // a new window 2 cm out from the old one, near a corner: the mask where it is, not one corner's
        let at = s.at([0.9, 0.02, 0.1], [0.0, 1.0, 0.0]).unwrap();
        assert!(near(at[0], [0.9, 0.1]) && near(at[1], [0.5, 0.5]), "{at:?}");
        // facing inward, it is the panel's inside
        assert_eq!(s.at([0.9, -0.03, 0.1], [0.0, -1.0, 0.0]).unwrap(), [NO_PATTERN; 2]);
        // too far from any stock surface: none
        assert!(s.at([0.5, 0.6, 0.5], [0.0, 1.0, 0.0]).is_none());
        // past the window's edge it takes the edge's
        let edge = s.at([1.1, 0.0, 0.5], [0.0, 1.0, 0.0]).unwrap();
        assert!(near(edge[0], [1.0, 0.5]), "{edge:?}");
    }

    /// A grille or a set of bolts: loose pieces that each are less than what a simplifier may take away.
    #[test]
    fn a_part_of_loose_pieces_never_vanishes() {
        for across in [4usize, 9, 20] {
            let (mut pos, mut idx) = (Vec::new(), Vec::new());
            for k in 0..across * across {
                let (x, y, n) = ((k % across) as f32 * 0.05, (k / across) as f32 * 0.05, pos.len() as u32);
                pos.extend([[x, y, 0.0], [x + 0.01, y, 0.0], [x, y + 0.01, 0.0], [x, y, 0.01]]);
                idx.extend([0, 1, 2, 0, 3, 1, 0, 2, 3, 1, 3, 2].map(|i| i + n));
            }
            let p = Piece { nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, shader: None, colours: None, name: "bolts".into(), picture: None };
            for want in [12, 30, 60, 300] {
                let (keep, idx) = lighten(&p, want, 60_000, 60_000);
                assert!(!idx.is_empty() && idx.iter().all(|&i| (i as usize) < keep.len()), "{across} across, {want} wanted");
            }
            // without room nothing is left, as it should be
            assert!(lighten(&p, 60, 0, 60_000).1.is_empty());
        }
    }

    #[test]
    fn matrices_turn_between_the_axes() {
        // 2 up in the app is 2 up in the game
        let mut m = cc::IDENTITY;
        m[3] = [1.0, 2.0, 3.0, 1.0];
        assert_eq!(to_model(&m)[3], [1.0, -3.0, 2.0, 1.0]);
        assert_eq!(flat(&to_app(&to_model(&m))), flat(&m));
        // a point moved either way ends in the same place
        let a = 0.3f32;
        let turn: Mat4 = [[a.cos(), 0.0, -a.sin(), 0.0], [0.0, 1.0, 0.0, 0.0], [a.sin(), 0.0, a.cos(), 0.0], [1.0, 2.0, 3.0, 1.0]];
        let p = [0.4, 0.5, 0.6];
        let (x, y) = (cc::to_game(cc::apply(&turn, p)), cc::apply(&to_model(&turn), cc::to_game(p)));
        assert!((0..3).all(|k| (x[k] - y[k]).abs() < 1e-6), "{x:?} {y:?}");
    }

    #[test]
    fn entries_and_files_are_told_apart() {
        assert!(is_entry("levels.rpf/levels/x.rpf/vitello_hi.zft"));
        assert!(!is_entry(r"C:\parts\levels.rpf\x.obj"));
        assert!(!is_entry("part.glb"));
    }

    #[test]
    fn lighten_fits_room() {
        // a 60 x 60 grid: 3,600 vertices, 6,962 triangles, into room for 500
        let w = 60u32;
        let pos: Vec<[f32; 3]> = (0..w * w).map(|i| [(i % w) as f32 * 0.01, (i / w) as f32 * 0.01, ((i % 7) as f32) * 0.0001]).collect();
        let mut idx = Vec::new();
        for y in 0..w - 1 {
            for x in 0..w - 1 {
                let i = y * w + x;
                idx.extend([i, i + 1, i + w, i + 1, i + w + 1, i + w]);
            }
        }
        let (keep, idx) = lighten(&Piece { pos, nrm: Vec::new(), uv: None, idx, shader: None, colours: None, name: String::new(), picture: None }, usize::MAX, 500, usize::MAX);
        assert!(keep.len() <= 500 && idx.len() >= 300 && idx.iter().all(|&i| (i as usize) < keep.len()));
    }

    /// A converted car's livery picture: the stock stickers of its shader go to a clear place of it, or to a corner
    /// cleared for them when it has none, so they are not drawn.
    #[test]
    fn the_livery_picture_has_a_clear_spot_for_the_stock_stickers() {
        let mut notes = Vec::new();
        let mut opaque = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 0, 0, 255]));
        for y in 0..8 {
            for x in 8..16 {
                opaque.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
        let spot = clear_spot(&mut opaque.clone(), &mut notes);
        assert!(notes.is_empty());
        let at = |s: [f32; 2]| ((s[0] * 64.0) as u32, (s[1] * 64.0) as u32);
        assert_eq!(opaque.get_pixel(at(spot).0, at(spot).1)[3], 0, "{spot:?}");

        let mut full = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 0, 0, 255]));
        let spot = clear_spot(&mut full, &mut notes);
        assert_eq!(notes.len(), 1);
        assert_eq!(full.get_pixel(at(spot).0, at(spot).1)[3], 0);
        assert_eq!(full.get_pixel(0, 0)[3], 255);
    }
}
