//! Forza Horizon cars: a car's own .zip from the game's `media\Cars` folder made into a glTF.
//!
//! The zip's `.carbin` is the car's scene: a list of `.modelbin` files with a transform each, some for every car, some
//! for one of its upgrades. Each `.modelbin` is a bundle of blobs: a skeleton, vertex and index buffers, materials and
//! the meshes that use them. What comes out is the stock car at the detail the game drives it with, its meshes joined
//! by the part they move with (body, bonnet, boot, each door) and by finish, with names `car_convert` tells apart.
//!
//! The wheels in the zip are rims of a fixed size; the game sizes them and puts tyres on from its database. Here the
//! tyre is sized from the wheel arch.
//!
//! The formats were worked out by Nenkai's ForzaTools and ForzaTechStudio (MIT, see packaging/licenses).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::car_convert::{Group, IDENTITY, Mat4, Tag, apply, bbox, mul, normal_matrix, normalize, smooth_normals, write_glb, write_glb_lit};
use crate::forza_parts::{self, Car, Version};

mod gauges;
pub(crate) mod prints;

/// The detail the game drives the car with (bit 0 is the showroom's, bits 2 to 6 the ones further away).
const DETAIL: u16 = 2;
/// The bit of the showroom's: the whole engine and engine bay, the inner sides of hood, boot and doors. Its models are
/// those called `__slod`, where the same thing has a plainer one for driving.
const SHOWROOM: u16 = 1;

struct R<'a> {
    b: &'a [u8],
    p: usize,
}

macro_rules! num {
    ($($name:ident),*) => { $(fn $name(&mut self) -> Result<$name> {
        Ok($name::from_le_bytes(self.take(size_of::<$name>())?.try_into().unwrap()))
    })* };
}

impl<'a> R<'a> {
    fn new(b: &'a [u8], p: usize) -> Self {
        R { b, p }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let s = self.p.checked_add(n).and_then(|e| self.b.get(self.p..e)).with_context(|| format!("the file ends at {:#x}", self.p))?;
        self.p += n;
        Ok(s)
    }
    num!(u8, u16, i16, u32, i32, f32);
    fn floats<const N: usize>(&mut self) -> Result<[f32; N]> {
        let mut o = [0.0; N];
        for v in o.iter_mut() {
            *v = self.f32()?;
        }
        Ok(o)
    }
    /// How many things follow, each at least `size` bytes.
    fn count(&mut self, size: usize) -> Result<usize> {
        let n = self.u32()? as usize;
        ensure!(n <= (self.b.len() - self.p) / size, "{n} things at {:#x}, more than fit", self.p - 4);
        Ok(n)
    }
    fn text(&mut self) -> Result<String> {
        let n = self.count(1)?;
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    /// A string with a 7-bit length, as .NET writes them.
    fn short_text(&mut self) -> Result<String> {
        let (mut n, mut shift) = (0usize, 0);
        loop {
            let c = self.u8()?;
            n |= ((c & 127) as usize) << shift;
            shift += 7;
            if c < 128 || shift > 28 {
                break;
            }
        }
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
    /// Rows for row vectors, which are columns for column vectors.
    fn matrix(&mut self) -> Result<Mat4> {
        let f = self.floats::<16>()?;
        Ok(std::array::from_fn(|c| std::array::from_fn(|r| f[c * 4 + r])))
    }
}

// ---- .carbin ----

pub(crate) struct Model {
    /// the part it belongs to (2: the body, 4: brakes, 43: wheels, 34 to 37: bumpers, bonnet, skirts, ...)
    pub part: u32,
    /// the upgrades it is there for; none: always
    pub upgrades: Option<Vec<i32>>,
    pub path: String,
    pub matrix: Mat4,
    pub detail: u16,
    pub assembly: String,
    /// the bone it hangs on; the matrix has its place already
    pub bone: String,
    pub ao: Vec<Shade>,
    /// the number each of its materials goes by
    pub materials: Vec<(String, u64)>,
}

/// A picture of the shade on a model, and the upgrade it is for (-1: any).
pub(crate) struct Shade {
    pub path: String,
    pub part: i32,
    pub id: i32,
}

pub(crate) struct Upgrade {
    pub id: i32,
    pub level: u8,
    pub stock: bool,
    /// the car body it goes with; -1: any
    pub body: i32,
}

pub(crate) struct Scene {
    /// the car's number, which its upgrades' ids start with
    pub ordinal: u32,
    pub models: Vec<Model>,
    pub parts: Vec<(u32, Vec<Upgrade>)>,
}

impl Scene {
    pub(crate) fn read(b: &[u8]) -> Result<Scene> {
        let r = &mut R::new(b, 0);
        let version = r.u16()?;
        ensure!((5..=7).contains(&version), "its scene is version {version}, which isn't read");
        r.take(16 + 1)?;
        let ordinal = r.u32()?;
        r.text()?;
        r.text()?;
        r.u16()?;
        let mut scene = Scene { ordinal, models: Vec::new(), parts: Vec::new() };
        for _ in 0..r.count(11)? {
            r.u8()?;
            let v = r.u16()?;
            let part = r.u32()?;
            for _ in 0..r.count(100)? {
                scene.models.push(Self::model(r, part, None)?);
            }
            if v >= 2 {
                r.take(32)?;
            }
        }
        for _ in 0..r.count(10)? {
            let v = r.u16()?;
            let part = r.u32()?;
            let mut list = Vec::new();
            for _ in 0..r.count(13)? {
                let uv = r.u16()?;
                let level = r.u8()?;
                let stock = r.u8()? != 0;
                let (id, body) = (r.i32()?, r.i32()?);
                r.u8()?;
                if uv < 3 {
                    for _ in 0..r.count(100)? {
                        scene.models.push(Self::model(r, part, Some(vec![id]))?);
                    }
                }
                if uv >= 2 {
                    r.take(32)?;
                }
                list.push(Upgrade { id, level, stock, body });
            }
            scene.parts.push((part, list));
            if v >= 3 {
                for _ in 0..r.count(100)? {
                    let ids = (0..r.count(4)?).map(|_| r.i32()).collect::<Result<Vec<_>>>()?;
                    scene.models.push(Self::model(r, part, Some(ids))?);
                }
            }
        }
        Ok(scene)
    }

    fn model(r: &mut R, part: u32, upgrades: Option<Vec<i32>>) -> Result<Model> {
        let version = r.u16()?;
        let path = r.text()?;
        let matrix = r.matrix()?;
        let detail = r.u16()?;
        let bone = r.text()?;
        r.take(2 + 1 + 4)?;
        for _ in 0..r.count(8)? {
            r.text()?;
            let n = r.count(1)?;
            r.take(n)?;
        }
        let mut materials = Vec::new();
        for _ in 0..r.count(8)? {
            let name = r.text()?;
            let number = if version >= 21 { u64::from_le_bytes(r.take(8)?.try_into().unwrap()) } else { r.u32()? as u64 };
            materials.push((name, number));
        }
        if r.u8()? != 0 {
            r.take(8)?;
        }
        r.take(4)?;
        let mut ao = Vec::new();
        for _ in 0..r.count(10)? {
            let v = r.u16()?;
            let path = r.text()?;
            ao.push(Shade { path, part: r.i32()?, id: r.i32()? });
            r.take(if v >= 2 { 16 } else { 3 } + 1 + if v >= 3 { 2 } else { 0 })?;
        }
        r.take(1 + 2 + 16)?;
        let assembly = r.text()?;
        r.take(16 + 16 + 4 + 4)?;
        let n = r.count(16)?;
        r.take(n * 16 + 1 + 4)?;
        if version >= 21 {
            r.take(4)?;
            r.text()?;
        }
        Ok(Model { part, upgrades, path, matrix, detail, assembly, bone, ao, materials })
    }

    /// The upgrade each part has on the car as it is sold.
    pub(crate) fn stock(&self) -> HashMap<u32, i32> {
        let first = |list: &[Upgrade]| list.iter().find(|u| u.stock).or(list.first()).map(|u| u.id);
        let body = self.parts.iter().find(|(p, _)| *p == 2).and_then(|(_, l)| first(l));
        let body = body.or_else(|| self.parts.iter().flat_map(|(_, l)| l.iter()).filter(|u| u.stock && u.body > 0).map(|u| u.body).min());
        self.parts
            .iter()
            .filter_map(|(part, list)| {
                let own = list.iter().filter(|u| u.stock).find(|u| Some(u.body) == body || u.body == -1).map(|u| u.id);
                Some((*part, own.or_else(|| first(list))?))
            })
            .collect()
    }
}

// ---- bundles (.modelbin, and the materials in it) ----

struct Blob<'a> {
    tag: [u8; 4],
    version: (u8, u8),
    meta: HashMap<[u8; 4], &'a [u8]>,
    data: &'a [u8],
}

impl Blob<'_> {
    fn id(&self) -> i32 {
        self.meta.get(b"Id  ").and_then(|b| b.get(..4)).map_or(-1, |b| i32::from_le_bytes(b.try_into().unwrap()))
    }
}

fn bundle(b: &[u8]) -> Result<Vec<Blob<'_>>> {
    let r = &mut R::new(b, 0);
    ensure!(r.u32()? == 0x4772_7562, "not a Forza bundle");
    let version = (r.u8()?, r.u8()?);
    let n = if version >= (1, 1) {
        r.take(2 + 8)?;
        r.u32()? as usize
    } else {
        let n = r.u16()? as usize;
        r.take(8)?;
        n
    };
    let mut out = Vec::new();
    for _ in 0..n {
        let tag = r.u32()?.to_be_bytes();
        let version = (r.u8()?, r.u8()?);
        let metas = r.u16()? as usize;
        let (meta_at, data_at, _, size) = (r.u32()? as usize, r.u32()? as usize, r.u32()?, r.u32()? as usize);
        let mut meta = HashMap::new();
        for k in 0..metas {
            let at = meta_at + k * 8;
            let m = &mut R::new(b, at);
            let (name, flags, offset) = (m.u32()?.to_be_bytes(), m.u16()?, m.u16()?);
            meta.insert(name, R::new(b, at + offset as usize).take((flags >> 4) as usize)?);
        }
        out.push(Blob { tag, version, meta, data: R::new(b, data_at).take(size)? });
    }
    Ok(out)
}

struct Mesh {
    material: i32,
    bone: i16,
    detail: u16,
    bucket: u16,
    index_buffer: i32,
    first_index: usize,
    base_vertex: i64,
    indices: usize,
    layout: i32,
    /// vertex buffer id, slot, stride, offset
    buffers: Vec<(i32, u32, usize, usize)>,
    /// the list of weights its vertices have, -1: none
    skin: i32,
    scale: [f32; 4],
    translate: [f32; 4],
    /// of each UV set: where u starts, how far it goes, and the same of v
    uvs: [[f32; 4]; 5],
}

/// How a mesh is drawn (its `bucket`).
const SOLID: u16 = 17;
const SEE_THROUGH: u16 = 28;
const DECAL: u16 = 56;

impl Mesh {
    /// Modders take a mesh off by making it no size at all: the file keeps its length.
    fn nothing(&self) -> bool {
        self.scale[..3].iter().all(|s| s.abs() < 1e-6)
    }

    fn read(b: &Blob) -> Result<Mesh> {
        let v = b.version;
        ensure!(v >= (1, 9), "a mesh of version {}.{} isn't read", v.0, v.1);
        let r = &mut R::new(b.data, 0);
        let materials = if v >= (1, 13) { r.count(8)? } else { 1 };
        ensure!(materials > 0, "a mesh without a material");
        r.i16()?;
        let material = r.i16()? as i32;
        r.take(4 + (materials - 1) * 8)?;
        let bone = r.i16()?;
        let detail = r.u16()?;
        r.take(2)?;
        let bucket = r.u16()?;
        r.take(2 + if v >= (1, 10) { 4 } else { 1 } + 1 + 1)?;
        let topology = r.u16()?;
        ensure!(topology == 4, "a mesh that isn't a triangle list ({topology})");
        let index_buffer = r.i32()?;
        let (a, c) = (r.i32()? as i64, r.i32()? as i64);
        let base_vertex = r.i32()? as i64;
        let indices = r.i32()?.max(0) as usize;
        r.take(4 + 8)?;
        if v >= (1, 11) {
            let n = r.count(4)?;
            r.take(n * 4)?;
        }
        let layout = r.i32()?;
        let mut buffers = Vec::new();
        for _ in 0..r.count(16)? {
            let id = r.i32()?;
            let (slot, stride, offset) = (r.u32()?, r.u32()? as usize, r.u32()? as usize);
            if v >= (1, 12) {
                r.u32()?;
            }
            buffers.push((id, slot, stride, offset));
        }
        r.i32()?;
        let skin = r.i32()?;
        let n = r.count(4)?;
        r.take(n * 4 + 4)?;
        let mut uvs = [[0.0; 4]; 5];
        for uv in &mut uvs {
            *uv = r.floats()?;
        }
        let (scale, translate) = (r.floats()?, r.floats()?);
        Ok(Mesh { material, bone, detail, bucket, index_buffer, first_index: (a + c).max(0) as usize, base_vertex, indices, layout, buffers, skin, scale, translate, uvs })
    }
}

/// A vertex layout's elements: name, slot, offset in the vertex, format (DXGI).
fn layout(b: &Blob) -> Result<Vec<(String, u32, usize, i32)>> {
    let r = &mut R::new(b.data, 0);
    let names = (0..r.u16()?).map(|_| r.text()).collect::<Result<Vec<_>>>()?;
    let mut at: HashMap<u32, usize> = HashMap::new();
    let mut out = Vec::new();
    for _ in 0..r.u16()? {
        let (name, _, slot, _) = (r.u16()? as usize, r.u16()?, r.u16()? as u32, r.u16()?);
        let (format, _, _) = (r.i32()?, r.i32()?, r.i32()?);
        let here = at.entry(slot).or_default();
        out.push((names.get(name).context("a vertex element without a name")?.clone(), slot, *here, format));
        *here += match format {
            2 => 16,
            6 => 12,
            10 | 11 | 13 | 16 => 8,
            _ => 4,
        };
    }
    Ok(out)
}

const SNORM16X4: i32 = 13;
const SNORM16X2: i32 = 37;
const FLOAT3: i32 = 6;

fn snorm(b: &[u8]) -> f32 {
    (i16::from_le_bytes([b[0], b[1]]) as f32 / 32767.0).max(-1.0)
}

/// A mesh's triangles in its bone's space, still in Forza's axes.
fn triangles(mesh: &Mesh, blobs: &[Blob]) -> Result<Shape> {
    Ok(numbered(mesh, blobs)?.0)
}

/// The triangles, and which vertex of its buffers each vertex is.
fn numbered(mesh: &Mesh, blobs: &[Blob]) -> Result<(Shape, Vec<usize>)> {
    let find = |tag: &[u8; 4], id: i32| blobs.iter().find(|b| &b.tag == tag && b.id() == id).with_context(|| format!("no {} {id}", String::from_utf8_lossy(tag)));
    let raw = find(b"IndB", mesh.index_buffer)?.data;
    let width = R::new(raw, 8).u16()? as usize;
    ensure!(width == 2 || width == 4, "indices of {width} bytes");
    let idx = R::new(raw, 16 + mesh.first_index * width).take(mesh.indices / 3 * 3 * width)?;
    let idx: Vec<i64> = idx.chunks_exact(width).map(|c| if width == 2 { u16::from_le_bytes([c[0], c[1]]) as i64 } else { u32::from_le_bytes(c.try_into().unwrap()) as i64 }).collect();

    let elements = layout(find(b"VLay", mesh.layout)?)?;
    let element = |name: &str| -> Result<(&[u8], usize, i32)> {
        let (_, slot, offset, format) = elements.iter().find(|e| e.0 == name).with_context(|| format!("no {name}"))?;
        let (id, _, stride, start) = mesh.buffers.iter().find(|b| b.1 == *slot).with_context(|| format!("no buffer for {name}"))?;
        let data = find(b"VerB", *id)?.data;
        Ok((data.get(16 + start + offset..).with_context(|| format!("{name} starts past its buffer"))?, *stride, *format))
    };
    let (ps, pstride, pformat) = element("POSITION")?;
    // a normal's x is the position's fourth number
    let normals = element("NORMAL").ok().filter(|n| n.2 == SNORM16X2 && pformat == SNORM16X4);

    let mut seen: HashMap<i64, u32> = HashMap::new();
    let mut s = Shape::default();
    let mut numbers = Vec::new();
    for i in idx {
        if let Some(&k) = seen.get(&i) {
            s.idx.push(k);
            continue;
        }
        let v = usize::try_from(i + mesh.base_vertex).context("a vertex before its buffer")?;
        let r = &mut R::new(ps, v * pstride);
        let p: [f32; 4] = match pformat {
            SNORM16X4 => {
                let b = r.take(8)?;
                std::array::from_fn(|k| snorm(&b[k * 2..]))
            }
            FLOAT3 => [r.f32()?, r.f32()?, r.f32()?, 0.0],
            _ => bail!("positions in format {pformat}"),
        };
        s.pos.push(std::array::from_fn(|k| p[k] * mesh.scale[k] + mesh.translate[k]));
        if let Some((ns, stride, _)) = normals {
            let n = R::new(ns, v * stride).take(4)?;
            s.nrm.push(normalize([p[3], snorm(n), snorm(&n[2..])]));
        }
        numbers.push(v);
        let k = s.pos.len() as u32 - 1;
        seen.insert(i, k);
        s.idx.push(k);
    }
    if s.nrm.is_empty() {
        s.nrm = smooth_normals(&s.pos, &s.idx);
    }
    Ok((s, numbers))
}

/// The skeleton's bones: name, parent, place in the model.
fn skeleton(b: &Blob) -> Result<Vec<(String, i16, Mat4)>> {
    let r = &mut R::new(b.data, 0);
    let mut out: Vec<(String, i16, Mat4)> = Vec::new();
    for _ in 0..r.u16()? {
        let name = r.text()?;
        let parent = r.i16()?;
        r.take(4)?;
        let own = r.matrix()?;
        let m = match usize::try_from(parent).ok().and_then(|p| out.get(p)) {
            Some(p) => mul(&p.2, &own),
            None => own,
        };
        out.push((name, parent, m));
    }
    Ok(out)
}

/// The end of the path of a material's template, which says what it is made of: "metal/chrome", "carpaint_default/carpaint".
fn template(b: &Blob) -> String {
    let path = bundle(b.data)
        .ok()
        .and_then(|inner| inner.iter().find(|x| &x.tag == b"MATI" || &x.tag == b"MATL").and_then(|x| R::new(x.data, 0).short_text().ok()))
        .unwrap_or_default()
        .to_lowercase()
        .replace('\\', "/");
    let mut end = path.trim_end_matches(".materialbin").rsplitn(3, '/');
    let (name, folder) = (end.next().unwrap_or(""), end.next().unwrap_or(""));
    format!("{folder}/{name}")
}

/// The materials by id: what they are made of, body paint by their own names too (a race car's is often bare carbon).
fn templates(blobs: &[Blob]) -> HashMap<i32, String> {
    let of = |b: &Blob| {
        let name = b.meta.get(b"Name").map_or(String::new(), |n| String::from_utf8_lossy(n).to_lowercase().replace('_', ""));
        let t = template(b);
        if name.starts_with("carpaint") && !name.contains("livery") && !t.starts_with("glass/") { "carpaint_default/carpaint".to_owned() } else { t }
    };
    blobs.iter().filter(|b| &b.tag == b"MatI").map(|b| (b.id(), of(b))).collect()
}

// ---- the car ----

/// A mesh of a model as it is seen, to tell whether a modified car's is another than the game's.
pub(crate) struct Piece {
    pub triangles: usize,
    /// the corners of its box and the mean of its vertices, in the model's space
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub mean: [f32; 3],
    /// nothing of it can be seen: its size was set to nothing, or it is in no detail level
    pub hidden: bool,
    pub made_of: String,
    /// of its material's values and pictures
    pub material: u32,
}

/// The meshes of a model at the level a converted car has it in (those only there for a shadow are left out), and those
/// that were taken off in place: no size, or metres away from the car.
pub(crate) fn pieces(bytes: &[u8]) -> Result<Vec<Piece>> {
    let blobs = bundle(bytes)?;
    let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
    let materials = templates(&blobs);
    let mut out = Vec::new();
    let meshes: Vec<(&Blob, Mesh)> = blobs.iter().filter(|b| &b.tag == b"Mesh").map(|b| Ok((b, Mesh::read(b)?))).collect::<Result<_>>()?;
    let level = if meshes.iter().any(|m| m.1.detail & SHOWROOM != 0) { SHOWROOM } else { DETAIL };
    for (_, mesh) in &meshes {
        let Some(made_of) = materials.get(&mesh.material) else { continue };
        if mesh.detail & level == 0 || mesh.indices < 3 {
            continue;
        }
        let m = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i)).map_or(IDENTITY, |b| b.2);
        let s = triangles(mesh, &blobs)?;
        let pos: Vec<[f32; 3]> = s.pos.iter().map(|p| apply(&m, *p)).collect();
        let Some((low, high)) = bbox(pos.iter()) else { continue };
        let n = pos.len() as f32;
        let mean = std::array::from_fn(|k| pos.iter().map(|p| p[k]).sum::<f32>() / n);
        let values = blobs.iter().find(|b| &b.tag == b"MatI" && b.id() == mesh.material).map_or(0, |b| crc32fast::hash(b.data));
        let away = mean.iter().any(|v| v.abs() > 8.0);
        out.push(Piece { triangles: mesh.indices / 3, low, high, mean, hidden: mesh.nothing() || away, made_of: made_of.clone(), material: values });
    }
    Ok(out)
}

/// What a mesh looks like on the game car; None: there is nothing to see of it without its picture, or it isn't wanted.
fn look(template: &str, bucket: u16, inside: bool, assembly: &str, front: bool, livery: bool, model: &str) -> Option<&'static str> {
    let (folder, name) = template.split_once('/').unwrap_or(("", template));
    let engine = assembly.starts_with("engine");
    if livery && !livery_sticker(template, bucket, assembly) {
        // A livery model is usually a copy of a body panel. Keep the decal/glass candidates only, or it z-fights
        // the ordinary body model and still cannot carry the panel's stock material.
        return None;
    }
    if livery {
        // the car's livery: its pictures on the paint and the windows (`add` keeps it only with its picture and UVs)
        return Some("Livery");
    }
    // a badge outside: `add` keeps it only with its pictures
    if bucket == DECAL && matches!(folder, "badge" | "label") && !inside && !engine {
        return Some("Livery");
    }
    // stickers, stitches and screws are pictures on a flat patch
    if bucket == DECAL && !name.starts_with("grille") && folder != "carpaint_default"
        || name.starts_with("wheelblur")
        || name.starts_with("defrostlines")
        || matches!(name, "nodraw" | "tintplanehack")
        || folder == "plates"
    {
        return None;
    }
    let named = lamp_named(model);
    let by_place = by_place(assembly, model);
    // the dark glass when it isn't see-through is the black gloss car mods put on grilles and window frames
    if by_place && bucket != SEE_THROUGH && (name == "glass_limotint" || name.starts_with("glass_wind")) {
        return Some("Plastic");
    }
    if by_place && !inside && name.starts_with("glass_wind") {
        return Some("Glass");
    }
    let lamp = match (named, assembly) {
        (Some(lamp), _) => lamp,
        (_, "primarylights") => "Headlight",
        // what shines in a tail light goes with the brakes, its glass with the lights
        (_, "secondarylights") if folder == "lamp" => "Brakelight",
        (_, "secondarylights") => "Taillight",
        (_, "doors") if model.to_lowercase().contains("mirror") => "Indicator",
        _ if front => "Headlight",
        _ => "Taillight",
    };
    if bucket == SEE_THROUGH || folder == "glass" {
        if livery {
            return Some("Livery");
        }
        return Some(match assembly {
            _ if inside => return None,
            _ if named.is_some() => lamp,
            "primarylights" | "secondarylights" => lamp,
            "bumperf" | "bumperr" | "fenders" | "platform" | "sideskirts" => lamp,
            _ if name == "glass_edge" => "Plastic",
            _ => "Glass",
        });
    }
    Some(match folder {
        "lamp" if inside => return None,
        "lamp" => lamp,
        "carpaint_default" => "Paint",
        _ if name == "trafficcarpaint" => "Paint",
        _ if name.starts_with("mirror_") => "Chrome",
        "leather" => "Leather",
        "fabric" if name.starts_with("carpet") => "Carpet",
        "fabric" => "Fabric",
        "metal" if name.starts_with("chrome") => "Chrome",
        "reflector" => "Chrome",
        "metal" if ["gunmetal", "titanium", "heat_treated", "copper", "bronze"].iter().any(|m| name.starts_with(m)) => "Darkmetal",
        // coloured parts of an engine: covers, caps, pipes
        "metal" if engine && (name.starts_with("anodized") || name.starts_with("gold")) => "Enginepaint",
        "paint" if engine => "Enginepaint",
        "metal" if engine => "Enginemetal",
        "metal" | "wheel" | "brake" => "Metal",
        "rubber" => "Rubber",
        "carbonfiber" => "Carbon",
        _ if inside => "Softtrim",
        _ => "Plastic",
    })
}

/// What a model is, from its file's name: `enginebay` of `enginebay_a__slod` and of `enginebay_b`.
fn thing(short: &str) -> &str {
    let s = short.strip_suffix("__slod").unwrap_or(short);
    s.rsplit_once('_').filter(|x| x.1.len() == 1).map_or(s, |x| x.0)
}

/// Whether only its place on the car can say which lamp a model is.
fn by_place(assembly: &str, model: &str) -> bool {
    !matches!(assembly, "primarylights" | "secondarylights") && lamp_named(model).is_none()
}

/// The lamp a model is, told by its file's name (`bumperfsidemarkers_a`, `glasschmsl_a`, `bumperfturnsignal_g`); None: the
/// name doesn't say, or it is a head or tail light, which its assembly says.
fn lamp_named(model: &str) -> Option<&'static str> {
    let name = model.rsplit(['/', '\\']).next().unwrap_or("").to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
    Some(if has(&["chmsl"]) {
        "Brakelight"
    } else if has(&["platelight", "licenselight"]) {
        "Platelight"
    } else if has(&["turnsignal", "indicator", "blinker"]) {
        "Indicator"
    } else if has(&["marker"]) {
        "Marker"
    } else if has(&["foglight", "foglamp"]) {
        "Foglight"
    } else if has(&["reverselight", "backuplight"]) {
        "Reverselight"
    } else {
        return None;
    })
}

/// Whether a livery mesh is a sticker candidate rather than a duplicate solid panel. Forza cars use both
/// material names and assembly names for these, so keep the test deliberately conservative and independent of
/// the drawable writer's material colours.
fn livery_sticker(template: &str, bucket: u16, assembly: &str) -> bool {
    if bucket != DECAL && !template.contains("glass") && !template.contains("window") {
        return false;
    }
    let text = format!("{} {}", template.to_lowercase(), assembly.to_lowercase());
    ["livery", "glass", "window", "windscreen", "windshield"].iter().any(|word| text.contains(word))
}

pub(crate) fn colour(look: &str) -> [f32; 4] {
    match look {
        "Paint" => [0.62, 0.05, 0.05, 1.0],
        "Glass" => [0.1, 0.12, 0.14, 0.45],
        "Headlight" => [0.85, 0.87, 0.9, 1.0],
        "Foglight" | "Reverselight" | "Platelight" => [0.85, 0.87, 0.9, 1.0],
        "Taillight" | "Brakelight" => [0.55, 0.02, 0.02, 1.0],
        "Gauges" => [0.02, 0.02, 0.022, 1.0],
        "Indicator" | "Marker" => [0.85, 0.3, 0.02, 1.0],
        "Metal" | "Rim" => [0.55, 0.56, 0.58, 1.0],
        "Chrome" => [0.8, 0.81, 0.83, 1.0],
        "Enginemetal" => [0.45, 0.45, 0.46, 1.0],
        "Darkmetal" => [0.2, 0.2, 0.21, 1.0],
        "Enginepaint" => [0.3, 0.05, 0.04, 1.0],
        "Leather" => [0.1, 0.085, 0.075, 1.0],
        "Fabric" => [0.14, 0.14, 0.15, 1.0],
        "Carpet" => [0.07, 0.07, 0.075, 1.0],
        "Softtrim" | "Interior" => [0.09, 0.09, 0.095, 1.0],
        "Rubber" | "Tyre" => [0.025, 0.025, 0.025, 1.0],
        _ => [0.06, 0.06, 0.065, 1.0],
    }
}

/// How far in from an end of the car its lamps reach, in metres.
const LAMP_DEEP: f32 = 1.0;

#[derive(Clone, Default)]
struct Shape {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    idx: Vec<u32>,
    /// a livery's: each vertex's UV on its picture, and which of the car's livery pictures that is
    uv: Vec<[f32; 2]>,
    pic: Vec<u16>,
}

type Shapes = BTreeMap<(String, &'static str), Shape>;

fn area(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
    [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]].iter().map(|x| x * x).sum::<f32>().sqrt() / 2.0
}

impl Shape {
    /// How broad it would be, laid out flat along its length: centimetres for a rod, more for a panel.
    fn breadth(&self) -> f32 {
        let Some((lo, hi)) = bbox(self.pos.iter()) else { return 0.0 };
        let long = (0..3).map(|k| hi[k] - lo[k]).fold(1e-6, f32::max);
        self.idx.chunks_exact(3).map(|t| area(self.pos[t[0] as usize], self.pos[t[1] as usize], self.pos[t[2] as usize])).sum::<f32>() / long
    }

    /// As it would be on the other side of the car.
    fn mirror(&mut self) {
        self.pos.iter_mut().chain(&mut self.nrm).for_each(|v| v[0] = -v[0]);
        self.idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    }

    /// Its triangles that `first` says so of, by their number, and the others.
    fn split(&self, first: impl Fn(usize) -> bool) -> [Shape; 2] {
        let of = |want: bool| {
            let mut to = Shape::default();
            let mut at: HashMap<u32, u32> = HashMap::new();
            for (_, t) in self.idx.chunks_exact(3).enumerate().filter(|(n, _)| first(*n) == want) {
                for &i in t {
                    let v = *at.entry(i).or_insert_with(|| {
                        to.pos.push(self.pos[i as usize]);
                        to.nrm.push(self.nrm[i as usize]);
                        to.uv.extend(self.uv.get(i as usize));
                        to.pic.extend(self.pic.get(i as usize));
                        to.pos.len() as u32 - 1
                    });
                    to.idx.push(v);
                }
            }
            to
        };
        [of(true), of(false)]
    }

    /// Which of its pieces each triangle is of: triangles that share a corner are of one.
    fn pieces(&self) -> Vec<u32> {
        fn root(of: &mut [u32], mut i: u32) -> u32 {
            while of[i as usize] != i {
                of[i as usize] = of[of[i as usize] as usize];
                i = of[i as usize];
            }
            i
        }
        let mut of: Vec<u32> = (0..self.pos.len() as u32).collect();
        for t in self.idx.chunks_exact(3) {
            let a = root(&mut of, t[0]);
            for &i in &t[1..] {
                let b = root(&mut of, i);
                of[b as usize] = a;
            }
        }
        self.idx.chunks_exact(3).map(|t| root(&mut of, t[0])).collect()
    }

    /// Its triangles in front of `front` on the car `m` puts it on, those between, and those behind `rear`.
    fn ends(&self, m: &Mat4, front: f32, rear: f32) -> [Shape; 3] {
        let z: Vec<f32> = self.pos.iter().map(|p| apply(m, *p)[2]).collect();
        let mut sorted: [Vec<&[u32]>; 3] = Default::default();
        for t in self.idx.chunks_exact(3) {
            let at = t.iter().map(|&i| z[i as usize]).sum::<f32>() / 3.0;
            sorted[if at > front { 0 } else if at < rear { 2 } else { 1 }].push(t);
        }
        let of = |t: Vec<&[u32]>| {
            let mut to = Shape::default();
            let mut at: HashMap<u32, u32> = HashMap::new();
            for &i in t.into_iter().flatten() {
                let v = *at.entry(i).or_insert_with(|| {
                    to.pos.push(self.pos[i as usize]);
                    to.nrm.push(self.nrm[i as usize]);
                    to.pos.len() as u32 - 1
                });
                to.idx.push(v);
            }
            to
        };
        sorted.map(of)
    }

    /// Adds another, moved by `m`.
    fn add(&mut self, s: &Shape, m: &Mat4) {
        let base = self.pos.len() as u32;
        let (nm, _) = normal_matrix(m);
        if s.uv.len() == s.pos.len() && s.pic.len() == s.pos.len() && self.uv.len() == self.pos.len() {
            self.uv.extend_from_slice(&s.uv);
            self.pic.extend_from_slice(&s.pic);
        }
        self.pos.extend(s.pos.iter().map(|p| apply(m, *p)));
        self.nrm.extend(s.nrm.iter().map(|n| normalize(std::array::from_fn(|r| (0..3).map(|c| nm[r][c] * n[c]).sum()))));
        let start = self.idx.len();
        self.idx.extend(s.idx.iter().map(|i| i + base));
        // a triangle's corners run so that it faces where its normals point once x is turned round (see `car`)
        let facing: f32 = self.idx[start..]
            .chunks_exact(3)
            .map(|t| {
                let [a, b, c] = [0, 1, 2].map(|k| self.pos[t[k] as usize]);
                let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
                let f = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let n = self.nrm[t[0] as usize];
                f[0] * n[0] + f[1] * n[1] + f[2] * n[2]
            })
            .sum();
        if facing > 0.0 {
            self.idx[start..].chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        }
    }
}

/// A plain tyre around the x axis, `width` wide from x = 0 inwards: its corners, normals and triangles.
pub(crate) fn tyre(radius: f32, rim: f32, width: f32) -> (Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    const ROUND: u32 = 48;
    let wall = (rim + radius) / 2.0;
    let profile = [(0.02, rim), (0.0, wall), (0.02, radius - 0.02), (0.05, radius), (width - 0.05, radius), (width - 0.02, radius - 0.02), (width, wall), (width - 0.02, rim)];
    let n = profile.len() as u32;
    let mut s = Shape::default();
    for k in 0..ROUND {
        let (sin, cos) = (k as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos();
        s.pos.extend(profile.iter().map(|(x, r)| [*x, r * cos, r * sin]));
        for j in 0..n - 1 {
            let (a, b) = (k * n + j, (k + 1) % ROUND * n + j);
            s.idx.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    let nrm = smooth_normals(&s.pos, &s.idx);
    (s.pos, nrm, s.idx)
}

const CORNERS: [&str; 4] = ["LF", "RF", "LR", "RR"];
/// Forza's x runs to the right, its z to the front.
fn corner(x: f32, z: f32) -> &'static str {
    CORNERS[if x < 0.0 { 0 } else { 1 } + if z > 0.0 { 0 } else { 2 }]
}

/// Reads the car in `zip` and writes it to `out` (.glb).
/// Every model of a car there is to see with some upgrades: which, and the detail it is taken in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Shown {
    /// its number in the scene
    pub model: usize,
    pub level: u16,
}

impl Scene {
    /// What there is to see of the car when its parts have the upgrades `ids`. What only the driving level has is taken from there,
    /// but not the stand-in of something the showroom has. Wheels are always there for driving only.
    pub(crate) fn shown(&self, ids: &HashMap<u32, i32>) -> Vec<Shown> {
        let on: Vec<(usize, &Model, String)> = self
            .models
            .iter()
            .enumerate()
            .filter(|(_, m)| m.upgrades.as_ref().is_none_or(|its| ids.get(&m.part).is_some_and(|s| its.contains(s))))
            .map(|(i, m)| (i, m, crate::forza_parts::short(&m.path)))
            .collect();
        let showroom: HashSet<&str> = on.iter().filter(|x| x.1.detail & SHOWROOM != 0).map(|x| thing(&x.2)).collect();
        on.iter()
            .filter_map(|(i, m, short)| {
                let level = if m.is_wheel() {
                    DETAIL
                } else if m.detail & SHOWROOM != 0 {
                    SHOWROOM
                } else if showroom.contains(thing(short)) || thing(short) == "enginebay" && showroom.contains("engine") {
                    return None;
                } else {
                    DETAIL
                };
                (m.detail & level != 0).then_some(Shown { model: *i, level })
            })
            .collect()
    }
}

/// How many triangles of a model there are to see at a detail.
fn seen(bytes: &[u8], level: u16) -> Result<usize> {
    let meshes = bundle(bytes)?.iter().filter(|b| &b.tag == b"Mesh").map(Mesh::read).collect::<Result<Vec<_>>>()?;
    Ok(meshes.iter().filter(|m| m.detail & level != 0 && !m.nothing()).map(|m| m.indices / 3).sum())
}

/// Whether what the showroom has of a thing is all but gone next to what drives: the game's own showroom models have more, not less.
fn emptied(showroom: usize, driving: usize) -> bool {
    driving >= 5_000 && driving / 10 >= showroom
}

/// A modified car can have its new engine only where it drives, with next to nothing left of the showroom's one (a ZR1 with 303,943
/// triangles against 2,436): that one is taken off, so that `shown` takes the other.
fn without_emptied(car: &mut Car) {
    let models: Vec<(usize, String)> = car.scene.models.iter().enumerate().map(|(i, m)| (i, forza_parts::plain(&m.path))).collect();
    for (i, path) in &models {
        let Some(of) = path.strip_suffix("__slod.modelbin").map(|p| format!("{p}.modelbin")) else { continue };
        let m = &car.scene.models[*i];
        let driven = models.iter().any(|(k, p)| *p == of && car.scene.models[*k].part == m.part && car.scene.models[*k].detail & (SHOWROOM | DETAIL) == DETAIL);
        let (Some(a), Some(b)) = (forza_parts::file_of(path), forza_parts::file_of(&of)) else { continue };
        if m.detail & SHOWROOM == 0 || !driven {
            continue;
        }
        let mut count = |file: &str, level: u16| car.read(file).and_then(|b| seen(&b, level)).ok();
        if let (Some(showroom), Some(driving)) = (count(&a, SHOWROOM), count(&b, DETAIL))
            && emptied(showroom, driving)
        {
            car.scene.models[*i].detail &= !SHOWROOM;
        }
    }
}

/// The squares a hood is looked at in from above, in metres, and how far under and over it what lies on it may be.
const SQUARE: f32 = 0.03;
const UNDER: f32 = 0.06;
const OVER: f32 = 0.15;

/// The top of some shapes in each square, seen from above.
fn tops<'a>(shapes: impl Iterator<Item = &'a Shape>) -> HashMap<(i32, i32), f32> {
    let mut map: HashMap<(i32, i32), f32> = HashMap::new();
    for s in shapes {
        for t in s.idx.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| s.pos[t[k] as usize]);
            let far = |p: [f32; 3], q: [f32; 3]| (p[0] - q[0]).abs().max((p[2] - q[2]).abs());
            // close enough that no square is missed
            let n = (far(a, b).max(far(b, c)).max(far(c, a)) / SQUARE * 1.5).ceil().clamp(1.0, 200.0) as usize;
            for i in 0..=n {
                for j in 0..=n - i {
                    let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                    let p: [f32; 3] = std::array::from_fn(|k| a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v);
                    let top = map.entry(((p[0] / SQUARE).floor() as i32, (p[2] / SQUARE).floor() as i32)).or_insert(f32::MIN);
                    *top = top.max(p[1]);
                }
            }
        }
    }
    map
}

/// The hoods that come in the file of another upgrade: a mod's front bumper can be its whole kit. Such a hood is made one of its
/// own (`Tag::Upgrade(n, "bonnet")`), so that it opens and the car's own goes for it, instead of both being on the car.
/// `kind`: what each upgrade is of. Returns the upgrades that have one.
fn hoods_of(sets: &mut BTreeMap<Option<Tag>, Shapes>, kind: &[&str], original: &[bool]) -> Vec<usize> {
    let body = |s: &Shapes| s.iter().filter(|(k, _)| matches!(k.1, "Paint" | "Carbon")).map(|(_, s)| s.clone()).collect::<Vec<_>>();
    let of = |want: &dyn Fn(&Tag) -> bool| sets.iter().filter(|s| s.0.as_ref().is_some_and(want)).flat_map(|s| body(s.1)).collect::<Vec<_>>();
    // the hood on the car, or the one a mod took off it
    let mut hood = tops(of(&|t| *t == Tag::Unit("bonnet".into(), false)).iter());
    if hood.is_empty() {
        hood = tops(of(&|t| matches!(t, Tag::Upgrade(n, k) if k == "bonnet" && original[*n])).iter());
    }
    if hood.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (n, kind) in kind.iter().enumerate().filter(|(_, k)| !matches!(**k, "kit" | "bonnet" | "body")) {
        let tag = Some(Tag::Upgrade(n, kind.to_string()));
        let Some(shapes) = sets.get(&tag) else { continue };
        let mut on: Shapes = BTreeMap::new();
        let mut off: Shapes = BTreeMap::new();
        for (key, s) in shapes {
            let pieces = s.pieces();
            let mut areas: HashMap<u32, (f32, f32)> = HashMap::new();
            for (t, piece) in s.idx.chunks_exact(3).zip(&pieces) {
                let [a, b, c] = [0, 1, 2].map(|k| s.pos[t[k] as usize]);
                let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
                let x = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let area = x.iter().map(|x| x * x).sum::<f32>().sqrt();
                let mid: [f32; 3] = std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.0);
                let there = hood.get(&((mid[0] / SQUARE).floor() as i32, (mid[2] / SQUARE).floor() as i32)).is_some_and(|top| (top - UNDER..top + OVER).contains(&mid[1]));
                let sum = areas.entry(*piece).or_default();
                *sum = (sum.0 + area, sum.1 + if there { area } else { 0.0 });
            }
            let [mine, rest] = s.split(|t| areas[&pieces[t]].1 > areas[&pieces[t]].0 * 0.85);
            if !mine.idx.is_empty() {
                on.entry(("Hood".into(), key.1)).or_default().add(&mine, &IDENTITY);
            }
            if !rest.idx.is_empty() {
                off.insert(key.clone(), rest);
            }
        }
        // a scoop or a badge on the hood is none
        let over = tops(body(&on).iter());
        if hood.keys().filter(|k| over.contains_key(k)).count() * 10 < hood.len() * 7 {
            continue;
        }
        sets.insert(tag, off);
        sets.insert(Some(Tag::Upgrade(n, "bonnet".into())), on);
        found.push(n);
    }
    found
}

impl Model {
    fn is_wheel(&self) -> bool {
        self.part == 43 || self.assembly.eq_ignore_ascii_case("wheels")
    }
}

/// The most triangles an upgrade is kept with, and a body kit, which can be all of the car: an option's model has less than
/// this in the game.
const UPGRADE: usize = 100_000;
const KIT: usize = 400_000;
/// And an engine: the game's own have up to 24,000. One of 300,000 filled the meshes the doors and the hood go into, which were then in the
/// cabin's and gone from 25 m away (seen in the game, 2026-12-29).
const ENGINE: usize = 50_000;
/// The most that can lie between the tyres and the arches over them.
const UNDER_ARCH: f32 = 0.08;
/// How high a car is at the most that has its wheels right under its arches.
const LOW_CAR: f32 = 1.26;
/// A headlight on a bone of its own that faces this many degrees up or down is a pop-up one, shut.
const POPPED: f32 = 20.0;
/// How much of the car's length an upgrade is of, from where on it is no hood, bumper or spoiler but a body.
const WHOLE_CAR: f32 = 0.66;

/// A Forza car's zip as a glTF: the car as it is sold, and each of its upgrades beside it (forza_parts.rs). `stock`: the game's own
/// zip of the car, or the folder it is in, to tell what a modified car has otherwise. A car with its wheel on the right gets
/// its cabin mirrored, as the game has only cars with it on the left, unless `keep_side`. Pop-up headlights come up, unless `lamps_shut`.
pub fn car(path: &Path, stock: Option<&Path>, out: &Path, keep_side: bool, lamps_shut: bool) -> Result<Value> {
    let mut car = Car::open(path)?;
    without_emptied(&mut car);
    let ids = car.scene.stock();
    let cars_in = stock.and_then(|s| if s.is_dir() { Some(s.to_owned()) } else { s.parent().map(Path::to_owned) });
    let stock = stock.map(|s| if s.is_dir() { s.join(format!("{}.zip", car.name)) } else { s.to_owned() }).filter(|s| s.is_file() && !same_file(s, path));
    let mut skipped: Vec<String> = Vec::new();
    let mut original = stock.and_then(|s| Car::open(&s).map_err(|e| skipped.push(format!("the game's own {}: {e:#}", s.display()))).ok());
    let found = forza_parts::detect(&mut car, original.as_mut())?;
    // a car as the game has it needs no second one, and one that says nothing of this car can't be one
    if found.by != "the game's car" || found.files.is_empty() {
        original = None;
    }
    let up = forza_parts::upgrades(&car.scene, &found, original.as_ref().map(|o| &o.scene));
    let mut told = forza_parts::report(&car, original.as_ref().map(|o| &o.scene), &found, &up);

    // what of the car goes when an upgrade is put on is kept apart
    let units: HashMap<usize, &'static str> = up.stock.iter().flat_map(|(k, l)| l.iter().map(move |v| (v.shown.model, *k))).collect();
    let mut pictures: Vec<prints::Print> = Vec::new();
    let mut wheels: BTreeMap<&str, (Mat4, String)> = BTreeMap::new();
    let mut sets: BTreeMap<Option<Tag>, Shapes> = BTreeMap::new();
    let mut wings: Vec<(Option<Tag>, Shapes)> = Vec::new();
    let on = car.scene.shown(&ids).into_iter().map(|shown| (units.get(&shown.model).map(|k| Tag::Unit(k.to_string(), forza_parts::is_loose(&car.scene.models[shown.model], k))), Version { original: false, shown }));
    let more = up.list.iter().enumerate().flat_map(|(i, u)| u.models.iter().map(move |v| (Some(Tag::Upgrade(i, u.kind.into())), *v)));
    let mut done: HashSet<String> = HashSet::new();
    // its number plates, which the game hangs its own in the place of
    let mut plates: Vec<(Mat4, u16, String)> = Vec::new();
    // and its gauges, in the place of which the game's come
    let mut cluster = gauges::Cluster::default();
    let mut wheel: Option<f32> = None;
    let mut read: HashMap<(bool, String), Vec<u8>> = HashMap::new();
    let all: Vec<(Option<Tag>, Version)> = on.chain(more).collect();
    // what a body kit has is told apart by kind, so that each can go back to its place
    let all: Vec<(Option<Tag>, Version)> = all
        .into_iter()
        .map(|(tag, v)| match tag {
            Some(Tag::Upgrade(n, k)) if k == "kit" => {
                let from = if v.original { original.as_ref().unwrap() } else { &car };
                (Some(Tag::Upgrade(n, forza_parts::kind_of(&from.scene.models[v.shown.model]).unwrap_or("body").into())), v)
            }
            tag => (tag, v),
        })
        .collect();
    // pop-up lamps are shut in the files: they come up, as nothing would shine otherwise. Those of an upgrade are looked at by themselves
    let upgrade_of = |tag: &Option<Tag>| if let Some(Tag::Upgrade(n, _)) = tag { Some(*n) } else { None };
    let mut lids: HashMap<Option<usize>, HashMap<String, Facing>> = HashMap::new();
    for (tag, v) in &all {
        let m = &if v.original { original.as_ref().unwrap() } else { &car }.scene.models[v.shown.model];
        let assembly = m.assembly.to_lowercase();
        let Some(entry) = forza_parts::file_of(&m.path).filter(|_| assembly == "primarylights") else { continue };
        let Ok(bytes) = (if v.original { original.as_mut().unwrap() } else { &mut car }).read(&entry) else { continue };
        let m = &if v.original { original.as_ref().unwrap() } else { &car }.scene.models[v.shown.model];
        // what can't be read is told of below
        let _ = facing(&bytes, m, v.shown.level, &assembly, lids.entry(upgrade_of(tag)).or_default());
    }
    let none = HashMap::new();
    let raised: HashMap<Option<usize>, HashMap<String, Mat4>> =
        lids.iter().filter(|_| !lamps_shut).map(|(n, l)| (*n, l.iter().filter_map(|(b, f)| Some((b.clone(), f.turn()?))).collect())).collect();
    if lids.get(&None).is_some_and(|l| l.values().any(|f| f.turn().is_some())) {
        told["popUps"] = json!(if lamps_shut { "shut" } else { "up" });
    }
    for (tag, v) in &all {
        let from = if v.original { original.as_ref().unwrap() } else { &car };
        let m = &from.scene.models[v.shown.model];
        let short = forza_parts::short(&m.path);
        let Some(entry) = forza_parts::file_of(&m.path).filter(|f| from.has(f)) else {
            let note = format!("{short}: not in the zip");
            if !skipped.contains(&note) {
                skipped.push(note);
            }
            continue;
        };
        let assembly = m.assembly.to_lowercase();
        if m.is_wheel() {
            wheels.insert(corner(m.matrix[3][0], m.matrix[3][2]), (m.matrix, entry));
            continue;
        }
        // Livery files also contain the picture geometry for window stickers. `add` keeps those decal/glass meshes
        // and drops the solid panel copies, so an opaque livery still follows the ordinary body path.
        let livery = short.contains("livery");
        if assembly == "plate" && short.starts_with("plate") && !short.starts_with("platelight") && !short.contains("bracket") && !v.original && !matches!(tag, Some(Tag::Upgrade(..))) {
            plates.push((m.matrix, v.shown.level, entry));
            continue;
        }
        // the game car keeps its own brakes, suspension and plates; windows have an inner side of their own here
        if matches!(assembly.as_str(), "brakes" | "controlarm" | "interiorwindows" | "plate") || !done.insert(format!("{:?} {short} {:?}", tag.as_ref().filter(|t| matches!(t, Tag::Upgrade(..))), m.matrix)) {
            continue;
        }
        let key = (v.original, entry.clone());
        if !read.contains_key(&key) {
            match (if v.original { original.as_mut().unwrap() } else { &mut car }).read(&entry) {
                Ok(b) => read.insert(key.clone(), b),
                Err(e) => {
                    skipped.push(format!("{short}: {e:#}"));
                    continue;
                }
            };
        }
        let m = &if v.original { original.as_ref().unwrap() } else { &car }.scene.models[v.shown.model];
        if wheel.is_none() && !v.original {
            wheel = steering(&read[&key], m);
        }
        if forza_parts::plain(&m.path).contains("gauge")
            && !matches!(tag, Some(Tag::Upgrade(..)))
            && let Err(e) = cluster.read(&read[&key], m, v.shown.level, &assembly)
        {
            skipped.push(format!("{short}: its gauges: {e:#}"));
        }
        let wing = assembly == "trunk" && !matches!(tag, Some(Tag::Upgrade(..))) && ["wing", "spoiler", "aileron"].iter().any(|w| short.starts_with(w));
        let to = if wing {
            wings.push((tag.clone(), Shapes::default()));
            &mut wings.last_mut().unwrap().1
        } else {
            sets.entry(tag.clone()).or_default()
        };
        if let Err(e) = add(&read[&key], m, v.shown.level, &assembly, forza_parts::plain(&m.path).contains("/interior/"), livery, raised.get(&upgrade_of(tag)).unwrap_or(&none), to, &mut pictures) {
            skipped.push(format!("{short}: {e:#}"));
        }
    }
    drop(read);
    let worn = |t: &Option<Tag>| !matches!(t, Some(Tag::Upgrade(..)));
    let boot = bbox(sets.iter().filter(|s| worn(s.0)).flat_map(|s| s.1).filter(|(k, _)| k.0 == "Trunk").flat_map(|(_, s)| s.pos.iter()));
    for (tag, shapes) in wings {
        let on_lid = boot.is_some_and(|b| bbox(shapes.values().flat_map(|s| s.pos.iter())).is_some_and(|w| rides(w, b)));
        for ((part, look), s) in shapes {
            let part = if on_lid && part == "Body" { "Trunk".into() } else { part };
            sets.entry(tag.clone()).or_default().entry((part, look)).or_default().add(&s, &IDENTITY);
        }
    }
    if !sets.iter().filter(|s| worn(s.0)).any(|s| s.1.keys().any(|(_, look)| *look == "Paint")) {
        // bare carbon all over: that is the bodywork
        for shapes in sets.values_mut() {
            for (part, _) in shapes.keys().filter(|(part, look)| *look == "Carbon" && !CABIN.contains(&part.as_str())).cloned().collect::<Vec<_>>() {
                let s = shapes.remove(&(part.clone(), "Carbon")).unwrap();
                shapes.insert((part, "Paint"), s);
            }
        }
    }
    ensure!(sets.iter().any(|s| worn(s.0) && !s.1.is_empty()), "nothing of the car could be read ({})", skipped.first().map_or("it has no models", |s| s));

    let right = wheel.is_some_and(|x| x > 0.1);
    if right && !keep_side {
        sets.values_mut().flatten().filter(|(k, _)| CABIN.contains(&k.0.as_str())).for_each(|(_, s)| s.mirror());
        cluster.swap_sides();
    }
    told["wheel"] = json!(match wheel {
        Some(x) if x > 0.1 => "right",
        Some(x) if x < -0.1 => "left",
        Some(_) => "middle",
        None => "",
    });
    told["mirrored"] = json!(right && !keep_side);
    let gauges = cluster.spots();
    if !gauges.is_empty() {
        sets.entry(None).or_default().insert(("Cabin".into(), "Gauges"), gauges::part(&gauges));
    }

    // the livery and the badges: one picture (the game car's livery is one texture)
    let cars: Vec<PathBuf> = cars_in.into_iter().chain(path.parent().map(Path::to_owned)).collect();
    let mut printed = 0;
    let picture = if pictures.is_empty() {
        None
    } else {
        let shapes = sets.iter_mut().flat_map(|(tag, s)| s.iter_mut().map(move |(k, s)| (k, worn(tag), s))).filter(|x| x.0.1 == "Livery").map(|x| (x.1, x.2));
        prints::pack(&pictures, shapes, &mut prints::Shelf::new(&mut car, original.as_mut(), &cars), &mut skipped).map(std::sync::Arc::new)
    };
    for ((_, look), s) in sets.values_mut().flatten() {
        if *look == "Livery" {
            if picture.is_none() {
                s.idx.clear();
            }
            printed += s.idx.len() / 3;
        }
    }
    told["printed"] = json!(printed);
    sets.values_mut().for_each(|s| s.retain(|_, s| !s.idx.is_empty()));

    // a mod's bumper can bring its own hood
    for n in hoods_of(&mut sets, &up.list.iter().map(|u| u.kind).collect::<Vec<_>>(), &up.list.iter().map(|u| u.original).collect::<Vec<_>>()) {
        if let Some(takes) = told["upgrades"][n]["takes"].as_array_mut().filter(|t| !t.contains(&json!("bonnet"))) {
            takes.push(json!("bonnet"));
        }
        told["upgrades"][n]["hood"] = json!(true);
    }

    // an upgrade has the detail of one part, whatever a mod brings, and so has an engine
    let lighter = |s: &mut Shape, most: usize, total: usize| {
        let want = (s.idx.len() / 3 * most / total).max(60);
        let (keep, idx) = crate::parts::lighten_shaded(&s.pos, &s.nrm, &s.idx, want, usize::MAX, usize::MAX);
        (s.pos, s.nrm) = (keep.iter().map(|&v| s.pos[v]).collect(), crate::parts::thinned_normals(&s.pos, &s.nrm, &keep, &idx));
        s.idx = idx;
    };
    for shapes in sets.iter_mut().filter(|s| worn(s.0)).map(|s| s.1) {
        let total = shapes.iter().filter(|(k, _)| k.0 == crate::car_convert::MOTOR).map(|(_, s)| s.idx.len() / 3).sum::<usize>();
        for (_, s) in shapes.iter_mut().filter(|(k, s)| total > ENGINE && k.0 == crate::car_convert::MOTOR && s.uv.is_empty()) {
            lighter(s, ENGINE, total);
        }
    }
    let mut totals: HashMap<usize, usize> = HashMap::new();
    for (tag, shapes) in &sets {
        if let Some(Tag::Upgrade(n, _)) = tag {
            *totals.entry(*n).or_default() += shapes.values().map(|s| s.idx.len() / 3).sum::<usize>();
        }
    }
    for (tag, shapes) in &mut sets {
        let Some(Tag::Upgrade(n, _)) = tag else { continue };
        let (most, total) = (if up.list[*n].kind == "kit" { KIT } else { UPGRADE }, totals[n]);
        for s in shapes.values_mut().filter(|s| total > most && s.uv.is_empty()) {
            lighter(s, most, total);
        }
    }

    // a mod's whole body can be in the file of its hood: that goes on with its kit, not as a hood
    let long = |of: &dyn Fn(&Option<Tag>) -> bool| {
        let z = sets.iter().filter(|s| of(s.0)).flat_map(|s| s.1.values()).flat_map(|s| s.idx.iter().map(|&i| s.pos[i as usize][2]));
        let (lo, hi) = z.fold((f32::MAX, f32::MIN), |(lo, hi), z| (lo.min(z), hi.max(z)));
        (hi - lo).max(0.0)
    };
    let length = long(&worn).max(0.1);
    for n in 0..up.list.len() {
        // a mod hides a part by emptying it, or leaves its file out; an upgrade can also only take a part off
        if !sets.iter().any(|s| matches!(s.0, Some(Tag::Upgrade(i, _)) if *i == n) && !s.1.is_empty()) {
            told["upgrades"][n]["empty"] = json!(true);
        }
    }
    for (n, u) in up.list.iter().enumerate().filter(|(_, u)| !matches!(u.kind, "kit" | "body")) {
        let share = long(&|t| matches!(t, Some(Tag::Upgrade(i, _)) if *i == n)) / length;
        let row = &mut told["upgrades"][n];
        row["length"] = json!((share * 100.0).round() / 100.0);
        if share > WHOLE_CAR && matches!(u.kind, "bonnet" | "bumper_f" | "bumper_r" | "spoiler") {
            row["slot"] = Value::Null;
        }
    }

    // how far over a wheel's middle the car's side begins
    let above = |sets: &BTreeMap<Option<Tag>, Shapes>, c: [f32; 4]| {
        sets.iter()
            .filter(|s| worn(s.0))
            .flat_map(|s| s.1)
            .filter(|((_, look), _)| matches!(*look, "Paint" | "Carbon" | "Plastic"))
            .flat_map(|(_, s)| s.pos.iter())
            .filter(|p| p[0] * c[0] > 0.0 && p[0].abs() > c[0].abs() - 0.08 && (p[2] - c[2]).abs() < 0.07 && p[1] - c[1] > 0.22)
            .map(|p| p[1] - c[1])
            .fold(f32::MAX, f32::min)
    };
    // the wheels: the rim as wide and high as the arch above it asks for, with a tyre around it
    let mut radii: Vec<f32> = wheels
        .values()
        .map(|(m, _)| {
            let arch = above(&sets, m[3]);
            if arch < 1.0 { (arch * 0.9).clamp(0.27, 0.5) } else { 0.33 }
        })
        .collect();
    // one size for all: the converter takes their mean, and an arch that covers its wheel says little
    radii.sort_by(f32::total_cmp);
    let mut radius = radii.get(radii.len() / 2).copied();
    // how wide the arches are says it better, where they can be told: some cars' wheels hang far under theirs (the HSV GTS by 20 cm), and go
    // up into them
    let (upright, idx): (Vec<Vec<[f32; 3]>>, Vec<&[u32]>) =
        sets.iter().filter(|s| worn(s.0)).flat_map(|s| s.1).filter(|((_, look), _)| *look == "Paint").map(|(_, s)| (s.pos.iter().map(|p| [p[0], p[2], p[1]]).collect(), &s.idx[..])).unzip();
    let body: Vec<(&[[f32; 3]], &[u32])> = upright.iter().map(|p| &p[..]).zip(idx).collect();
    if let Some((_, _, arches)) = bbox(upright.iter().flatten()).and_then(|all| crate::car_convert::wheels::arches_of(&body, all)) {
        let over = |z: f32| arches.iter().min_by(|a, b| (a.at - z).abs().total_cmp(&(b.at - z).abs())).filter(|a| (a.at - z).abs() < 0.12);
        let tyre = arches[0].tyre().min(arches[1].tyre());
        if wheels.values().all(|(m, _)| over(m[3][2]).is_some()) && (0.26..0.46).contains(&tyre) {
            radius = Some(tyre);
            for (m, _) in wheels.values_mut() {
                let top = over(m[3][2]).map_or(0.0, |a| a.top);
                if top - m[3][1] - tyre > 0.1 {
                    m[3][1] = top - tyre - 0.06;
                }
            }
        }
    }
    // and no car's tyres are larger than this beside it (the Aventador's arches are measured at their liners' far edge)
    let at = |f: fn(f32, f32) -> f32, from: f32| wheels.values().map(|(m, _)| m[3][2]).fold(from, f);
    let base = at(f32::max, f32::MIN) - at(f32::min, f32::MAX);
    radius = radius.map(|r| if base > 1.0 && r > 0.15 * base { 0.13 * base } else { r });
    // a sports car's wheels that still hang far under all their arches go up into them, all by as much (the Aventador SVJ stood 9 cm too
    // high); trucks and rally cars are meant to stand so
    let gap = wheels.values().map(|(m, _)| above(&sets, m[3])).map(|a| if a < 1.0 { a } else { 0.0 }).fold(f32::MAX, f32::min) - radius.unwrap_or(1.0);
    let roof = sets.iter().filter(|s| worn(s.0)).flat_map(|s| s.1).filter(|((_, look), _)| *look == "Paint").flat_map(|(_, s)| s.pos.iter()).map(|p| p[1]).fold(f32::MIN, f32::max);
    let ground = wheels.values().map(|(m, _)| m[3][1]).sum::<f32>() / wheels.len().max(1) as f32 + gap - 0.03 - radius.unwrap_or(0.0);
    if !wheels.is_empty() && gap > UNDER_ARCH && roof - ground < LOW_CAR {
        wheels.values_mut().for_each(|(m, _)| m[3][1] += gap - 0.03);
        told["wheelsUp"] = json!(gap - 0.03);
    }
    let shapes = sets.entry(None).or_default();
    for (at, (matrix, entry)) in &wheels {
        let (radius, width) = (radius.unwrap(), 0.24);
        let (pos, nrm, idx) = tyre(radius, radius * 0.72, width);
        shapes.entry((format!("Wheel{at}"), "Tyre")).or_default().add(&Shape { pos, nrm, idx, ..Default::default() }, matrix);
        match car.read(entry).and_then(|b| rim(&b)) {
            Ok(r) => {
                let b = bbox(r.pos.iter()).unwrap();
                let (wide, high) = (width / (b.1[0] - b.0[0]).max(1e-3), radius * 0.73 / b.1[1].max(1e-3));
                let size: Mat4 = [[wide, 0.0, 0.0, 0.0], [0.0, high, 0.0, 0.0], [0.0, 0.0, high, 0.0], [-b.0[0] * wide, 0.0, 0.0, 1.0]];
                shapes.entry((format!("Wheel{at}"), "Rim")).or_default().add(&r, &mul(matrix, &size));
            }
            Err(e) => skipped.push(format!("a rim: {e:#}")),
        }
    }

    // Forza's axes are left-handed: x is turned round. The writer takes the game's axes, (x, -z, y) of glTF's
    let turn = |v: &[f32; 3]| [-v[0], -v[2], v[1]];
    let groups: Vec<Group> = sets
        .into_iter()
        .flat_map(|(tag, shapes)| shapes.into_iter().map(move |(k, s)| (tag.clone(), k, s)))
        .map(|(tag, (part, look), s)| {
            let livery = look == "Livery" && s.uv.len() == s.pos.len();
            let told = livery || look == "Gauges";
            Group {
                name: part,
                material: Some(look.into()),
                rgba: colour(look),
                pos: s.pos.iter().map(turn).collect(),
                nrm: s.nrm.iter().map(turn).collect(),
                idx: s.idx,
                uv: told.then_some(s.uv),
                picture: if livery { picture.clone() } else { None },
                tag,
            }
        })
        .collect();
    // where its lamps shine from
    let lights = if car.has("lights.bin") && car.has("lightpresets.bin") {
        car.read("lights.bin").and_then(|a| crate::shine::forza(&a, &car.read("lightpresets.bin")?)).unwrap_or_else(|e| {
            skipped.push(format!("its lights: {e:#}"));
            Vec::new()
        })
    } else {
        Vec::new()
    };
    // and what else goes to a place of it: the exhausts' fumes, the number plates
    let mut lights = lights;
    // what shines in a lamp that came up came up with it
    let up = |f: &Facing| Some((f.mid.0.map(|v| v / f.mid.1.max(1e-9)), f.turn()?));
    let lifted: Vec<([f32; 3], Mat4)> = lids.get(&None).filter(|_| !lamps_shut).into_iter().flat_map(|l| l.values()).filter_map(up).collect();
    for l in lights.iter_mut().filter(|l| matches!(l.kind.as_str(), "headlight" | "highbeam" | "drlight")) {
        let at = [-l.at[0], l.at[2], -l.at[1]];
        let far = |to: &[f32; 3]| (0..3).map(|k| (at[k] - to[k]).powi(2)).sum::<f32>().sqrt();
        if let Some((mid, m)) = lifted.iter().filter(|x| far(&x.0) < 0.25).min_by(|a, b| far(&a.0).total_cmp(&far(&b.0))) {
            l.at = turn(&apply(m, *mid));
        }
    }
    if car.has("locators.xml") {
        match car.read("locators.xml") {
            Ok(b) => lights.extend(crate::shine::forza_places(&String::from_utf8_lossy(&b))),
            Err(e) => skipped.push(format!("where its exhausts are: {e:#}")),
        }
    }
    let mut hung: Vec<crate::shine::Shine> = Vec::new();
    for (matrix, level, entry) in plates {
        let place = car.read(&entry).and_then(|b| whole(&b, level)).map(|(pos, idx)| {
            let pos: Vec<[f32; 3]> = pos.iter().map(|p| turn(&apply(&matrix, *p))).collect();
            crate::shine::plate(&pos, &idx)
        });
        match place {
            // one at each end of the car: the zip has the plates of several countries in one place
            Ok(Some(p)) if hung.iter().all(|h| h.at[1] * p.at[1] < 0.0) => hung.push(p),
            Ok(_) => {}
            Err(e) => skipped.push(format!("where its number plate is: {e:#}")),
        }
    }
    lights.extend(hung);
    write_glb_lit(out, &groups, &lights, told.clone(), "Vice City Studio (a Forza car)")?;
    let groups = groups.iter().filter(|g| !matches!(g.tag, Some(Tag::Upgrade(..)))).collect::<Vec<_>>();
    Ok(json!({
        "forza": told,
        "file": out,
        "triangles": groups.iter().map(|g| g.idx.len() / 3).sum::<usize>(),
        "wheelRadius": radius,
        "wheels": wheels.len(),
        "skipped": skipped,
        "livery": picture.is_some(),
        "lights": lights,
        "gauges": gauges.iter().map(|s| json!({ "kind": format!("{:?}", s.kind), "at": s.mid, "half": s.half })).collect::<Vec<_>>(),
        "parts": groups.iter().map(|g| json!({ "part": g.name, "look": g.material, "triangles": g.idx.len() / 3 })).collect::<Vec<_>>(),
    }))
}

/// The parts of a car's cabin: what the driver holds and sits on is by itself, to be put where the game car's are.
const CABIN: [&str; 3] = ["Cabin", "SteeringWheel", "SeatFront"];

fn cabin_part(path: &str) -> &'static str {
    let name = forza_parts::short(path).to_lowercase();
    if name.starts_with("steeringwheel") {
        CABIN[1]
    } else if ["seatl", "seatr", "seatf", "seatbeltl", "seatbeltr"].iter().any(|n| name.starts_with(n)) {
        CABIN[2]
    } else {
        CABIN[0]
    }
}

/// Where a car's steering wheel is across it (negative: on the left), by the skeleton one of its models comes with.
fn steering(bytes: &[u8], model: &Model) -> Option<f32> {
    let blobs = bundle(bytes).ok()?;
    let bones = skeleton(blobs.iter().find(|b| &b.tag == b"Skel")?).ok()?;
    let b = bones.iter().find(|b| b.0.eq_ignore_ascii_case("boneSteeringWheelSpindle"))?;
    Some(mul(&model.matrix, &b.2)[3][0]).filter(|x| x.is_finite())
}

fn same_file(a: &Path, b: &Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// All of a model that shows at `level`, as one mesh in the model's own space.
fn whole(bytes: &[u8], level: u16) -> Result<(Vec<[f32; 3]>, Vec<u32>)> {
    let model = Model { part: 0, upgrades: None, path: String::new(), matrix: crate::car_convert::IDENTITY, detail: level, assembly: "body".into(), bone: String::new(), ao: Vec::new(), materials: Vec::new() };
    let mut shapes = Shapes::default();
    add(bytes, &model, level, "body", false, false, &HashMap::new(), &mut shapes, &mut Vec::new())?;
    let (mut pos, mut idx) = (Vec::new(), Vec::new());
    for s in shapes.into_values() {
        let base = pos.len() as u32;
        pos.extend(s.pos);
        idx.extend(s.idx.into_iter().map(|i| i + base));
    }
    Ok((pos, idx))
}

/// Whether a wing stands on the lid of the boot: some hang on the body's bone (the M4 GTS's), and would stay in the air as the
/// lid opens. Over the lid for the most part of its length, and not below it (+z: the front).
fn rides(wing: ([f32; 3], [f32; 3]), lid: ([f32; 3], [f32; 3])) -> bool {
    let over = wing.1[2].min(lid.1[2]) - wing.0[2].max(lid.0[2]);
    over > 0.5 * (wing.1[2] - wing.0[2]) && lid.1[2] - lid.0[2] > 0.25 && wing.1[1] > lid.1[1] - 0.05 && wing.0[1] > lid.0[1]
}

/// Modders also take a mesh off by putting it metres under the car, or beside it. Its middle, on the car.
fn off_the_car(mid: [f32; 3]) -> bool {
    mid[0].abs() > 4.0 || !(-1.5..5.0).contains(&mid[1])
}

/// Which way the lamps on one bone face: of what shines and of the glass over it, the sums of the normals (up, ahead); and the bone's place.
#[derive(Default)]
struct Facing {
    lit: [f32; 2],
    glass: [f32; 2],
    at: [f32; 3],
    /// the sum of its triangles' middles by their sizes, and of the sizes
    mid: ([f32; 3], f32),
}

impl Facing {
    /// How far a lamp has to turn up to face ahead, in degrees. None: it does.
    fn shut(&self) -> Option<f32> {
        let [up, ahead] = if self.lit != [0.0; 2] { self.lit } else { self.glass };
        Some((-up).atan2(ahead).to_degrees()).filter(|a| a.abs() > POPPED && up.hypot(ahead) > 1e-6)
    }

    /// The turn about its bone, across the car, that makes it face ahead.
    fn turn(&self) -> Option<Mat4> {
        let (s, c) = self.shut()?.to_radians().sin_cos();
        let [_, y, z] = self.at;
        Some([[1.0, 0.0, 0.0, 0.0], [0.0, c, -s, 0.0], [0.0, s, c, 0.0], [0.0, y - c * y - s * z, z + s * y - c * z, 1.0]])
    }
}

/// Notes which way the lamps of a model face that hang on a headlight's own bone, as pop-up lamps do.
fn facing(bytes: &[u8], model: &Model, level: u16, assembly: &str, found: &mut HashMap<String, Facing>) -> Result<()> {
    let blobs = bundle(bytes)?;
    let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
    let materials = templates(&blobs);
    for blob in blobs.iter().filter(|b| &b.tag == b"Mesh") {
        let mesh = Mesh::read(blob)?;
        let Some(bone) = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i)).filter(|b| on_a_lid(&b.0)) else { continue };
        let Some(made_of) = materials.get(&mesh.material) else { continue };
        if mesh.detail & level == 0 || mesh.indices < 3 || mesh.nothing() || look(made_of, mesh.bucket, false, assembly, true, false, &model.path) != Some("Headlight") {
            continue;
        }
        let m = mul(&model.matrix, &bone.2);
        let shape = triangles(&mesh, &blobs)?;
        let f = found.entry(bone.0.to_lowercase()).or_default();
        f.at = apply(&m, [0.0; 3]);
        let to = if made_of.starts_with("lamp/") { &mut f.lit } else { &mut f.glass };
        for t in shape.idx.chunks_exact(3) {
            let c = [0, 1, 2].map(|k| shape.pos[t[k] as usize]);
            let (size, n) = (area(c[0], c[1], c[2]), shape.nrm[t[0] as usize]);
            let mid = apply(&m, std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0));
            f.mid.0.iter_mut().zip(mid).for_each(|(sum, v)| *sum += size * v);
            f.mid.1 += size;
            for (sum, k) in to.iter_mut().zip([1, 2]) {
                *sum += size * (0..3).map(|j| n[j] * m[j][k]).sum::<f32>();
            }
        }
    }
    Ok(())
}

/// Whether a bone is one that a headlight comes up with.
fn on_a_lid(bone: &str) -> bool {
    bone.to_lowercase().contains("headlight")
}

/// Adds one model's meshes to the shapes of the parts they move with; what hangs on a bone of `raised` is turned by its matrix.
#[allow(clippy::too_many_arguments)]
fn add(bytes: &[u8], model: &Model, level: u16, assembly: &str, inside: bool, livery: bool, raised: &HashMap<String, Mat4>, shapes: &mut Shapes, pictures: &mut Vec<prints::Print>) -> Result<()> {
    let blobs = bundle(bytes)?;
    let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
    let materials = templates(&blobs);
    let meshes: Vec<(&Blob, Mesh)> = blobs.iter().filter(|b| &b.tag == b"Mesh").map(|b| Ok((b, Mesh::read(b)?))).collect::<Result<_>>()?;
    // a model of the showroom whose meshes are all for driving
    let level = if meshes.iter().any(|m| m.1.detail & level != 0) { level } else { DETAIL };
    for (_, mesh) in &meshes {
        let Some(made_of) = materials.get(&mesh.material) else { continue }; // there for its shadow only
        if mesh.detail & level == 0 || mesh.indices < 3 || mesh.nothing() {
            continue;
        }
        let bone = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i));
        let mut m = mul(&model.matrix, bone.map_or(&IDENTITY, |b| &b.2));
        if let Some(up) = bone.and_then(|b| raised.get(&b.0.to_lowercase())) {
            m = mul(up, &m);
        }
        let shape = triangles(mesh, &blobs)?;
        let Some(bx) = bbox(shape.pos.iter()) else { continue };
        let mid = apply(&m, std::array::from_fn(|k| (bx.0[k] + bx.1[k]) / 2.0));
        if off_the_car(mid) {
            continue;
        }
        // a whip aerial: the car's height would be its. The flap over the fuel cap can be in the same file (the M5 CS)
        if model.path.to_lowercase().contains("antenna") && (bx.1[1] - bx.0[1]) > 0.15 && shape.breadth() < 0.07 {
            continue;
        }
        let Some(look) = look(made_of, mesh.bucket, inside, assembly, mid[2] > 0.0, livery, &model.path) else { continue };
        let mut shape = shape;
        if look == "Livery" {
            // its UVs on the car's livery picture; a livery copy of a panel or a window without one is left out
            let material = blobs.iter().find(|b| &b.tag == b"MatI" && b.id() == mesh.material);
            let picture = |b| if livery { livery_picture(b).map(|colour| prints::Print { colour, livery, ..Default::default() }) } else { prints::of_badge(b) };
            let (Some(picture), Ok((numbered_shape, numbers))) = (material.and_then(picture), numbered(mesh, &blobs)) else { continue };
            let Some(mut uv) = uv0(mesh, &blobs, &numbers) else { continue };
            // pictures repeat: some badges are one or more to the side
            for k in 0..2 {
                let (low, high) = uv.iter().fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v[k]), r.1.max(v[k])));
                uv.iter_mut().for_each(|v| v[k] -= ((low + high) / 2.0).floor());
            }
            let at = pictures.iter().position(|p| *p == picture).unwrap_or_else(|| {
                pictures.push(picture);
                pictures.len() - 1
            }) as u16;
            shape = numbered_shape;
            shape.pic = vec![at; uv.len()];
            shape.uv = uv;
        }

        // what it moves with: the bones it hangs on say so
        let lid = || if mid[2] > 0.0 { "Hood" } else { "Trunk" };
        let mut part = None;
        let mut at = bone;
        for _ in 0..bones.len() {
            let Some((name, parent, _)) = at else { break };
            let name = name.to_lowercase();
            if name.contains("door") {
                let named = CORNERS.iter().find(|c| name.contains(&format!("door{}", c.to_lowercase()))).copied();
                part = Some(format!("Door{}", named.unwrap_or_else(|| corner(mid[0], mid[2]))));
            } else if name.contains("hood") || name.contains("trunk") {
                part = Some(lid().into());
            } else if inside && name.contains("steeringwheel") {
                // in many cars it is in the model of its column
                part = Some(CABIN[1].into());
            }
            at = usize::try_from(*parent).ok().and_then(|p| bones.get(p));
        }
        let engine = assembly.starts_with("engine") && thing(&forza_parts::short(&model.path)) == "engine";
        let part = part.unwrap_or_else(|| if inside { cabin_part(&model.path) } else if engine { crate::car_convert::MOTOR } else { "Body" }.into());
        // the lamps of the whole car in one mesh: each end's are its own, and what lies between is gloss black trim
        if matches!(look, "Headlight" | "Taillight") && by_place(assembly, &model.path) {
            if assembly == "platform" && mesh.bucket != SEE_THROUGH && mid[2].abs() < 0.9 && bx.1[2] - bx.0[2] < 1.0 {
                shapes.entry((part, "Plastic")).or_default().add(&shape, &m);
                continue;
            }
            let (low, high) = bbox(shape.pos.iter().map(|p| apply(&m, *p)).collect::<Vec<_>>().iter()).unwrap_or_default();
            if low[2] < -1.0 && high[2] > 1.0 {
                for (look, shape) in ["Headlight", "Plastic", "Taillight"].into_iter().zip(shape.ends(&m, high[2] - LAMP_DEEP, low[2] + LAMP_DEEP)) {
                    if !shape.idx.is_empty() {
                        shapes.entry((part.clone(), look)).or_default().add(&shape, &m);
                    }
                }
                continue;
            }
        }
        shapes.entry((part, look)).or_default().add(&shape, &m);
    }
    Ok(())
}

/// A Forza wheel on its own as a glTF: the left front wheel model of an aftermarket rim's zip
/// (`media/Cars/_library/scene/wheels`) or of a car's, at the detail the car converter takes, one group for each material
/// (named after it), without the blurred meshes of a turning wheel. As Forza made it: no tyre is added, nothing is sized.
pub fn wheel(zip: &Path, out: &Path) -> Result<Value> {
    let file = std::fs::File::open(zip).with_context(|| format!("opening {}", zip.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context("opening the zip")?;
    let names: Vec<String> = zip.file_names().map(str::to_owned).collect();
    let low = |n: &String| n.to_lowercase().replace('\\', "/");
    let model = names
        .iter()
        .filter(|n| low(n).ends_with("_wheellf.modelbin"))
        .min_by_key(|n| n.len())
        .context("there is no wheel in this zip (no *_WheelLF.modelbin)")?
        .clone();
    let mut bytes = Vec::new();
    zip.by_name(&model)?.read_to_end(&mut bytes)?;
    let blobs = bundle(&bytes)?;
    let materials = templates(&blobs);
    let mut shapes: BTreeMap<String, Shape> = BTreeMap::new();
    let (mut blurred, mut other) = (0usize, 0usize);
    let mut seen: BTreeMap<(u16, u16, bool), usize> = BTreeMap::new();
    for b in blobs.iter().filter(|b| &b.tag == b"Mesh") {
        let mesh = Mesh::read(b)?;
        *seen.entry((mesh.detail, mesh.bucket, materials.contains_key(&mesh.material))).or_default() += 1;
        if mesh.detail & DETAIL == 0 {
            continue;
        }
        match materials.get(&mesh.material) {
            // the aftermarket rims' solid meshes are in bucket 25 (17 with the flag 8 too; what it means isn't known)
            Some(m) if mesh.bucket == SOLID || mesh.bucket == SOLID | 8 => shapes.entry(m.clone()).or_default().add(&triangles(&mesh, &blobs)?, &IDENTITY),
            Some(_) => blurred += 1,
            None => other += 1,
        }
    }
    ensure!(!shapes.is_empty(), "the wheel in this zip has no meshes (detail, bucket, material known: count): {seen:?}");
    // Forza's wheel models are one unit wide whatever their size (the car's tuning sets the width): made 0.45 of the
    // wheel's height wide, the axle is the shortest side again
    let b = bbox(shapes.values().flat_map(|s| s.pos.iter())).context("no vertices")?;
    let high = (b.1[1] - b.0[1]).max(b.1[2] - b.0[2]);
    let wide = (0.45 * high / (b.1[0] - b.0[0]).max(1e-6)).min(1.0);
    let turn = |v: &[f32; 3]| [-v[0] * wide, -v[2], v[1]];
    let normal = |v: &[f32; 3]| normalize([-v[0] / wide, -v[2], v[1]]);
    let groups: Vec<Group> = shapes
        .into_iter()
        .map(|(material, s)| Group {
            name: "WheelLF".into(),
            rgba: colour(if ["rubber", "tyre", "tire"].iter().any(|w| material.contains(w)) { "Tyre" } else { "Rim" }),
            material: Some(material),
            pos: s.pos.iter().map(turn).collect(),
            nrm: s.nrm.iter().map(normal).collect(),
            idx: s.idx,
            uv: None,
            picture: None,
            tag: None,
        })
        .collect();
    write_glb(out, &groups, "Vice City Studio (a Forza wheel)")?;
    let all: Vec<[f32; 3]> = groups.iter().flat_map(|g| g.pos.iter().copied()).collect();
    let b = bbox(all.iter()).context("no vertices")?;
    Ok(json!({
        "file": out,
        "model": model,
        "triangles": groups.iter().map(|g| g.idx.len() / 3).sum::<usize>(),
        "box": [b.0, b.1],
        "widthScale": wide,
        "skipped": { "blurred": blurred, "unknown material": other },
        "meshes": seen.iter().map(|((d, b, k), n)| json!({ "detail": d, "bucket": b, "material": k, "count": n })).collect::<Vec<_>>(),
        "materials": groups.iter().map(|g| json!({ "material": g.material, "triangles": g.idx.len() / 3 })).collect::<Vec<_>>(),
    }))
}

/// A wheel model's rim, without the blurred one it turns into at speed.
fn rim(bytes: &[u8]) -> Result<Shape> {
    let blobs = bundle(bytes)?;
    let materials = templates(&blobs);
    let mut s = Shape::default();
    for b in blobs.iter().filter(|b| &b.tag == b"Mesh") {
        let mesh = Mesh::read(b)?;
        if mesh.detail & DETAIL != 0 && mesh.bucket == SOLID && materials.contains_key(&mesh.material) {
            s.add(&triangles(&mesh, &blobs)?, &IDENTITY);
        }
    }
    ensure!(!s.pos.is_empty(), "no meshes");
    Ok(s)
}

// ---- clothes ----

pub struct GarmentPart {
    pub name: String,
    pub material: String,
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    pub skin: Vec<Vec<(u16, f32)>>,
    /// the file name of the picture of its colours
    pub diffuse: Option<String>,
    /// and of its folds
    pub bump: Option<String>,
}

pub struct Garment {
    pub parts: Vec<GarmentPart>,
    /// name, parent, place
    pub bones: Vec<(String, i16, [f32; 3])>,
}

const UNORM16X2: i32 = 35;

fn half(b: &[u8]) -> f32 {
    let h = u16::from_le_bytes([b[0], b[1]]);
    let (sign, e, m) = (if h >> 15 == 1 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f32);
    sign * if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) }
}

/// A mesh's first UV set, a UV each of `numbers` (the vertices of its buffers).
fn uv0(mesh: &Mesh, blobs: &[Blob], numbers: &[usize]) -> Option<Vec<[f32; 2]>> {
    let vlay = blobs.iter().find(|b| &b.tag == b"VLay" && b.id() == mesh.layout)?;
    let (_, slot, offset, format) = layout(vlay).ok()?.into_iter().find(|e| e.0 == "TEXCOORD")?;
    if format != UNORM16X2 {
        return None;
    }
    let (id, _, stride, start) = mesh.buffers.iter().find(|b| b.1 == slot)?;
    let data = blobs.iter().find(|b| &b.tag == b"VerB" && b.id() == *id)?.data;
    let [u0, us, v0, vs] = mesh.uvs[0];
    numbers
        .iter()
        .map(|&v| {
            let b = R::new(data, 16 + start + offset + v * stride).take(4).ok()?;
            let f = |k: usize| u16::from_le_bytes([b[k], b[k + 1]]) as f32 / 65535.0;
            Some([u0 + us * f(0), v0 + vs * f(2)])
        })
        .collect()
}

/// The car's own livery picture a material names (`...\textures\livery\swatches\..._basecoloralpha_....swatchbin`):
/// its first UV set lies on it (checked on BMW_98_325iFD_89, 2026-12-18).
fn livery_picture(b: &Blob) -> Option<String> {
    names_in(b).into_iter().find(|n| n.to_lowercase().contains("\\textures\\livery\\"))
}

/// The pictures a material's parameters name, in their order.
fn names_in(b: &Blob) -> Vec<String> {
    let mut names = Vec::new();
    let Ok(inner) = bundle(b.data) else { return names };
    let Some(data) = inner.iter().find(|x| &x.tag == b"MTPR").map(|x| x.data) else { return names };
    let mut at = 0;
    while let Some(i) = data[at..].windows(5).position(|w| w == b"Game:").map(|i| at + i) {
        let Some(n) = data[i..].windows(10).position(|w| w == b".swatchbin").filter(|n| *n < 400) else { break };
        names.push(String::from_utf8_lossy(&data[i..i + n + 10]).into_owned());
        at = i + n;
    }
    names
}

/// The picture a material has its colours from. Its parameters name their pictures; which is which their names say.
fn diffuse(b: &Blob) -> Option<String> {
    let names = names_in(b);
    let file = |n: &str| n.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let wanted = |n: &&String| ["_diff", "basecolor", "base_color", "albedo", "_color", "_colour"].iter().any(|w| file(n).contains(w));
    let plain = |n: &&String| !["detail", "logo", "mask", "pattern"].iter().any(|w| file(n).contains(w));
    names.iter().find(|n| wanted(n) && plain(n)).or_else(|| names.iter().find(wanted)).cloned()
}

/// The bump map of a garment's folds, laid by the same UVs: not that of its weave, which has a scale of its own, nor the sheets of
/// stitches and trimmings that many garments share, which are laid by other UVs (a jacket had ribs and bands all over [game]).
fn folds(b: &Blob) -> Option<String> {
    let file = |n: &str| n.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let bump = |n: &String| ["_nrm", "_norm", "_bump"].iter().any(|w| file(n).contains(w)) && !["detail", "logo", "mask", "pattern", "weave", "fabric", "tile", "stitch", "trim"].iter().any(|w| file(n).contains(w));
    names_in(b).into_iter().find(bump)
}

/// A `.modelbin` of the characters' clothes, at its finest detail, with the bones its vertices follow.
pub fn garment(bytes: &[u8]) -> Result<Garment> {
    let blobs = bundle(bytes)?;
    let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
    let meshes: Vec<(&Blob, Mesh)> = blobs.iter().filter(|b| &b.tag == b"Mesh").map(|b| Ok((b, Mesh::read(b)?))).collect::<Result<_>>()?;
    let size = |bit: u16| meshes.iter().filter(|m| m.1.detail & bit != 0).map(|m| m.1.indices).sum::<usize>();
    let detail = (0..16).map(|b| 1u16 << b).rev().max_by_key(|b| size(*b)).unwrap_or(1);
    let text = |b: &Blob| b.meta.get(b"Name").map_or(String::new(), |n| String::from_utf8_lossy(n).trim_end_matches('\0').to_owned());
    let mut parts = Vec::new();
    for (blob, mesh) in meshes.iter().filter(|m| m.1.detail & detail != 0 && m.1.indices >= 3) {
        let (shape, numbers) = numbered(mesh, &blobs)?;
        let own = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i)).map_or(IDENTITY, |b| b.2);
        let turn = normal_matrix(&own).0;

        // the first UV set
        let uv = uv0(mesh, &blobs, &numbers).unwrap_or_default();

        // weights: pairs of halves, the weight and the number of the bone
        let mut skin = Vec::new();
        if let Some(b) = blobs.iter().find(|b| &b.tag == b"Skin" && b.id() == mesh.skin) {
            let (count, stride) = (R::new(b.data, 0).u32()? as usize, R::new(b.data, 8).u16()? as usize);
            if numbers.iter().all(|&v| v < count) && stride >= 4 && stride % 4 == 0 {
                for &v in &numbers {
                    let raw = R::new(b.data, 16 + v * stride).take(stride)?;
                    let all = raw.chunks_exact(4).map(|p| (half(&p[2..]), half(p)));
                    skin.push(all.filter(|(j, w)| *w > 0.0 && *j >= 0.0 && (*j as usize) < bones.len()).map(|(j, w)| (j as u16, w)).collect());
                }
            }
        }
        let material = blobs.iter().find(|b| &b.tag == b"MatI" && b.id() == mesh.material);
        parts.push(GarmentPart {
            name: text(blob),
            material: material.map(text).unwrap_or_default(),
            pos: shape.pos.iter().map(|p| apply(&own, *p)).collect(),
            nrm: shape.nrm.iter().map(|n| normalize(std::array::from_fn(|k| turn[k][0] * n[0] + turn[k][1] * n[1] + turn[k][2] * n[2]))).collect(),
            uv,
            idx: shape.idx,
            skin,
            diffuse: material.and_then(diffuse),
            bump: material.and_then(folds),
        });
    }
    ensure!(!parts.is_empty(), "the garment has no mesh");
    Ok(Garment { parts, bones: bones.into_iter().map(|(n, p, m)| (n, p, [m[3][0], m[3][1], m[3][2]])).collect() })
}

/// A `.swatchbin`'s picture: width, height, RGBA.
pub fn swatch(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>)> {
    use sixng_core::texture::{Fmt, to_rgba};
    let blobs = bundle(bytes)?;
    let b = blobs.first().context("an empty picture")?;
    let head = *b.meta.get(b"TXCH").context("a picture without a head")?;
    let (w, h) = (R::new(head, 24).u32()?, R::new(head, 28).u32()?);
    ensure!((1..=8192).contains(&w) && (1..=8192).contains(&h), "a picture of {w} x {h}");
    let blocks = (w.div_ceil(4) * h.div_ceil(4)) as usize;
    // the largest comes first; its head says the format (all three seen in the shared pictures, 2026-12-23), else its size
    let each = b.data.len() as f32 * 0.75 / blocks as f32;
    let (format, n) = match R::new(head, 64).u32().unwrap_or(0) {
        3 if each < 11.0 => (Fmt::Bc4, blocks * 8),
        5 if each > 11.0 && each < 40.0 => (Fmt::Bc5, blocks * 16),
        _ if each > 40.0 => (Fmt::Rgba8, (w * h * 4) as usize),
        _ if each > 11.0 => (Fmt::Bc7, blocks * 16),
        _ => (Fmt::Bc1, blocks * 8),
    };
    let rgba = to_rgba(format, b.data.get(..n).context("a picture that ends too early")?, w, h)?;
    Ok((w as usize, h as usize, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wing_rides_on_the_lid_it_stands_over() {
        let lid = ([-0.6, 0.45, -2.39], [0.6, 0.9, -1.67]);
        assert!(rides(([-0.6, 0.9, -2.33], [0.6, 1.15, -2.04]), lid));
        // over the rear window, and low at the bumper
        assert!(!rides(([-0.5, 1.2, -1.75], [0.5, 1.35, -1.3]), lid));
        assert!(!rides(([-0.7, 0.2, -2.45], [0.7, 0.4, -2.1]), lid));
    }

    #[test]
    fn lamps_of_both_ends_part() {
        let p = |z: f32| [0.0, 0.0, z];
        let at = [2.0, 2.1, 1.9, -2.0, -2.1, -1.9, 0.1, 0.2, -0.1];
        let s = Shape { pos: at.map(p).to_vec(), nrm: vec![[0.0, 1.0, 0.0]; 9], idx: vec![3, 4, 5, 6, 7, 8, 0, 1, 2], ..Default::default() };
        let parts = s.ends(&IDENTITY, 1.2, -1.2).map(|s| (s.pos, s.idx));
        assert_eq!(parts, [0, 6, 3].map(|k| (at[k..k + 3].iter().map(|z| p(*z)).collect(), vec![0, 1, 2])));
    }

    #[test]
    fn materials_tell_looks() {
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "platform", true, false, ""), Some("Paint"));
        assert_eq!(look("glass/glass_windshield", SEE_THROUGH, false, "windows", true, false, ""), Some("Glass"));
        assert_eq!(look("glass/glass_detailed_ch1", SEE_THROUGH, false, "secondarylights", false, false, ""), Some("Taillight"));
        assert_eq!(look("lamp/emitter_ch1", SOLID, false, "bumperf", true, false, ""), Some("Headlight"));
        assert_eq!(look("lamp/emitter", SOLID, false, "secondarylights", false, false, ""), Some("Brakelight"));
        assert_eq!(look("glass/glass", SEE_THROUGH, false, "fenders", true, false, "x/glassFendersSideMarkers_a.modelbin"), Some("Marker"));
        assert_eq!(look("lamp/emitter", SOLID, false, "bumperf", true, false, "x/bumperFTurnSignal_g.modelbin"), Some("Indicator"));
        assert_eq!(look("glass/glass_limotint", SOLID, false, "platform", false, false, "x/body_a.modelbin"), Some("Plastic"));
        assert_eq!(look("glass/glass_window_side", SEE_THROUGH, false, "platform", false, false, "x/body_a.modelbin"), Some("Glass"));
        assert_eq!(look("lamp/emitter_ch1", SOLID, false, "doors", false, false, "x/wingMirrorL_a.modelbin"), Some("Indicator"));
        assert_eq!(look("glass/glass_limotint", SOLID, false, "secondarylights", false, false, ""), Some("Taillight"));
        assert_eq!(look("badge/mfr_badge_ch1", DECAL, false, "bumperf", true, false, ""), Some("Livery"));
        assert_eq!(look("badge/mfr_badge_ch1", DECAL, true, "steeringwheel", true, false, ""), None);
        assert_eq!(look("detail/grille", DECAL, false, "bumperf", true, false, ""), Some("Plastic"));
        assert_eq!(look("glass/glass", SEE_THROUGH, true, "gauges", true, false, ""), None);
        assert_eq!(look("leather/leather", SOLID, true, "seats", true, false, ""), Some("Leather"));
        assert_eq!(look("fabric/carpet", SOLID, true, "floor", true, false, ""), Some("Carpet"));
        assert_eq!(look("fabric/alcantara_ch1", SOLID, true, "seats", true, false, ""), Some("Fabric"));
        assert_eq!(look("plastic/plastic", SOLID, true, "dash", true, false, ""), Some("Softtrim"));
        assert_eq!(look("plastic/plastic", SOLID, false, "engine", true, false, ""), Some("Plastic"));
        assert_eq!(look("metal/aluminum", SOLID, false, "engine", true, false, ""), Some("Enginemetal"));
        assert_eq!(look("metal/aluminum", SOLID, true, "dash", true, false, ""), Some("Metal"));
        assert_eq!(look("metal/anodizedmetal", SOLID, false, "engine", true, false, ""), Some("Enginepaint"));
        assert_eq!(look("metal/chrome", SOLID, false, "exhaust", true, false, ""), Some("Chrome"));
        assert_eq!((thing("enginebay_a__slod"), thing("enginebay_b"), thing("engine_a"), thing("body")), ("enginebay", "enginebay", "engine", "body"));
    }

    #[test]
    fn livery_keeps_stickers_but_not_solid_panel_copies() {
        assert!(livery_sticker("carpaint_default/livery", DECAL, "body"));
        assert!(livery_sticker("glass/window", SOLID, "body"));
        assert!(livery_sticker("carpaint_default/carpaint", DECAL, "windscreen"));
        assert!(!livery_sticker("carpaint_default/carpaint", SOLID, "body"));
    }

    /// The car's livery stickers (`carpaint_default/livery_sticker`, on the paint and the windows) were made paint
    /// panels: opaque, the car's colour, no picture (BMW_98_325iFD_89, 2026-12-18). They are the livery now.
    #[test]
    fn livery_stickers_are_the_livery_not_paint() {
        assert_eq!(look("carpaint_default/livery_sticker", DECAL, false, "windows", true, true, ""), Some("Livery"));
        assert_eq!(look("carpaint_default/livery_sticker", DECAL, false, "doors", true, true, ""), Some("Livery"));
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "body", true, true, ""), None);
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "body", true, false, ""), Some("Paint"));
    }

    #[test]
    fn stock_parts_follow_the_stock_body() {
        let u = |id, stock, body| Upgrade { id, level: 0, stock, body };
        let parts = vec![
            (2, vec![u(100, true, -1), u(200, false, -1)]),
            (34, vec![u(201, true, 200), u(101, true, 100)]),
            (9, vec![u(7, true, -1)]),
            (41, vec![u(5, false, 1)]),
        ];
        let s = Scene { ordinal: 0, models: Vec::new(), parts }.stock();
        assert_eq!((s[&2], s[&34], s[&9], s[&41]), (100, 101, 7, 5));
    }

    #[test]
    fn a_tyre_is_round_and_faces_out() {
        let (pos, nrm, _) = tyre(0.33, 0.24, 0.24);
        let b = bbox(pos.iter()).unwrap();
        assert!((b.1[1] - 0.33).abs() < 1e-4 && (b.1[0] - 0.24).abs() < 1e-4 && b.0[0].abs() < 1e-4);
        let top = pos.iter().position(|p| (p[1] - 0.33).abs() < 1e-5 && p[2].abs() < 1e-5).unwrap();
        assert!(nrm[top][1] > 0.8, "{:?}", nrm[top]);
    }

    /// What a mod put away under the ground is not the car's; its lowest and highest parts are.
    #[test]
    fn what_a_mod_put_away_is_left_out() {
        assert!(off_the_car([0.5, -5.4, 1.8]) && off_the_car([0.0, 9.0, 0.0]) && off_the_car([6.0, 0.4, 0.0]));
        assert!(!off_the_car([0.0, -0.4, 2.2]) && !off_the_car([1.1, 3.2, -6.0]));
    }

    /// A mod's kit in one file: its hood is told from its bumper by where it lies, and a scoop alone is no hood.
    #[test]
    fn a_kits_hood_is_its_own() {
        let plate = |x: f32, y: f32, (z0, z1): (f32, f32)| Shape { pos: vec![[-x, y, z0], [x, y, z0], [x, y, z1], [-x, y, z1]], nrm: vec![[0.0, 1.0, 0.0]; 4], idx: vec![0, 2, 1, 0, 3, 2], ..Default::default() };
        let key = || ("Body".to_string(), "Paint");
        let mut kit = plate(0.75, 0.52, (0.8, 2.1));
        kit.add(&plate(0.9, 0.1, (2.0, 2.3)), &IDENTITY);
        let mut sets: BTreeMap<Option<Tag>, Shapes> = BTreeMap::new();
        sets.insert(Some(Tag::Unit("bonnet".into(), false)), [(key(), plate(0.75, 0.5, (0.8, 2.1)))].into());
        sets.insert(Some(Tag::Upgrade(0, "bumper_f".into())), [(key(), kit)].into());
        sets.insert(Some(Tag::Upgrade(1, "bumper_f".into())), [(key(), plate(0.2, 0.55, (1.2, 1.6)))].into());
        assert_eq!(hoods_of(&mut sets, &["bumper_f", "bumper_f"], &[false, false]), [0]);
        let (hood, bumper) = (&sets[&Some(Tag::Upgrade(0, "bonnet".into()))], &sets[&Some(Tag::Upgrade(0, "bumper_f".into()))]);
        assert_eq!((hood.len(), hood[&("Hood".to_string(), "Paint")].idx.len(), hood[&("Hood".to_string(), "Paint")].pos[0][1]), (1, 6, 0.52));
        assert_eq!((bumper[&key()].idx.len(), bumper[&key()].pos[0][1]), (6, 0.1));
        assert_eq!(sets[&Some(Tag::Upgrade(1, "bumper_f".into()))][&key()].idx.len(), 6);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(bundle(b"PK\x03\x04aaaaaaaaaaaaaaaaaaaaaa").is_err());
        assert!(Scene::read(&[7, 0, 1, 2, 3]).is_err());
    }

    /// The meshes and bones of a car's models whose path has VCS_WHAT in it, in the car's space (VCS_CARS: zips, or folders of them, with
    /// `;` between; VCS_OUT: a JSON file). Only looks.
    #[test]
    #[ignore = "needs Forza Horizon 6"]
    fn meshes_of_some_models() {
        use rayon::prelude::*;
        let what = std::env::var("VCS_WHAT").unwrap().to_lowercase();
        let mut zips: Vec<std::path::PathBuf> = Vec::new();
        for p in std::env::var("VCS_CARS").unwrap().split(';').map(std::path::PathBuf::from) {
            if p.is_dir() {
                zips.extend(std::fs::read_dir(&p).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))));
            } else {
                zips.push(p);
            }
        }
        let one = |path: &std::path::PathBuf| -> Result<Value> {
            let mut car = Car::open(path)?;
            let shown = car.scene.shown(&car.scene.stock());
            let mut rows = Vec::new();
            for s in shown {
                let (short, matrix, entry, assembly) = {
                    let m = &car.scene.models[s.model];
                    let p = m.path.to_lowercase().replace('\\', "/");
                    let Some(e) = forza_parts::file_of(&m.path).filter(|f| p.contains(&what) && car.has(f)) else { continue };
                    (forza_parts::short(&m.path).to_string(), m.matrix, e, m.assembly.clone())
                };
                let b = car.read(&entry)?;
                let blobs = bundle(&b)?;
                let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
                let mats = templates(&blobs);
                let mut meshes = Vec::new();
                for x in blobs.iter().filter(|b| &b.tag == b"Mesh") {
                    let mesh = Mesh::read(x)?;
                    let bone = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i));
                    let m = mul(&matrix, bone.map_or(&IDENTITY, |b| &b.2));
                    let at = triangles(&mesh, &blobs).ok().and_then(|s| bbox(s.pos.iter().map(|p| apply(&m, *p)).collect::<Vec<_>>().iter()));
                    let shape = std::env::var("VCS_SHAPES").is_ok().then(|| triangles(&mesh, &blobs).ok().map(|s| json!([s.pos.iter().map(|p| apply(&m, *p)).collect::<Vec<_>>(), s.idx]))).flatten();
                    meshes.push(json!({ "bone": bone.map(|b| b.0.clone()), "template": mats.get(&mesh.material), "bucket": mesh.bucket, "detail": mesh.detail & s.level, "triangles": mesh.indices / 3, "box": at, "shape": shape }));
                }
                let names: Vec<_> = bones.iter().map(|b| json!([b.0, b.1, mul(&matrix, &b.2)])).collect();
                rows.push(json!({ "model": short, "assembly": assembly, "level": s.level, "bones": names, "meshes": meshes }));
            }
            Ok(json!({ "car": car.name, "models": rows }))
        };
        let all: Vec<Value> = zips.par_iter().map(|p| one(p).unwrap_or_else(|e| json!({ "car": p.file_stem().map(|s| s.to_string_lossy().into_owned()), "error": format!("{e:#}") }))).collect();
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&all).unwrap()).unwrap();
        println!("{} cars", all.len());
    }

    #[test]
    fn an_emptied_showroom_model_gives_way() {
        assert!(emptied(2_436, 303_943), "the ZR1's new engine");
        assert!(!emptied(23_637, 3_907), "the game's own ZR1");
        assert!(!emptied(0, 0) && !emptied(0, 90), "both taken off, or only a rest");
        assert!(!emptied(9_000, 60_000), "a plainer one is still one");
    }

    /// What each detail bit of a car holds (VCS_CAR: its zip). Only looks.
    #[test]
    #[ignore = "needs Forza Horizon 6"]
    fn what_the_details_hold() {
        let path = std::env::var("VCS_CAR").unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let names: HashMap<String, String> = zip.file_names().map(|n| (n.to_lowercase().replace('\\', "/"), n.to_owned())).collect();
        let mut open = |n: &str| { let mut b = Vec::new(); zip.by_name(n).unwrap().read_to_end(&mut b).unwrap(); b };
        let scene = names.iter().filter(|n| n.0.ends_with(".carbin")).min_by_key(|n| n.0.len()).unwrap().1.clone();
        let scene = Scene::read(&open(&scene)).unwrap();
        let stock = scene.stock();
        let mut sum = [0usize; 8];
        for m in &scene.models {
            let p = m.path.to_lowercase().replace('\\', "/");
            if !m.upgrades.as_ref().is_none_or(|ids| stock.get(&m.part).is_some_and(|s| ids.contains(s))) { continue }
            let Some(e) = p.find("/scene/").and_then(|i| names.get(&p[i + 1..])) else { println!("- {p} not in zip"); continue };
            let b = open(e);
            let blobs = bundle(&b).unwrap();
            let mats = templates(&blobs);
            let mut n = [0usize; 8];
            let mut used: BTreeMap<String, usize> = BTreeMap::new();
            for x in blobs.iter().filter(|b| &b.tag == b"Mesh") {
                let Ok(mesh) = Mesh::read(x) else { continue };
                let Some(t) = mats.get(&mesh.material) else { continue };
                for k in 0..8 { if mesh.detail & m.detail & (1 << k) != 0 { n[k] += mesh.indices / 3 } }
                if mesh.detail & 1 != 0 { *used.entry(format!("{t}:{}", mesh.bucket)).or_default() += mesh.indices / 3 }
            }
            (0..8).for_each(|k| sum[k] += n[k]);
            println!("{:>16} {:<32} {:08b} {:?} {}", m.assembly, p.rsplit('/').next().unwrap(), m.detail, &n[..4], if p.contains("engine") || p.contains("interior") { format!("{used:?}") } else { String::new() });
        }
        println!("SUM {sum:?}");
    }

    /// Research (2026-12-21): the pictures each material of a car names (`VCS_ZIP`), by what it is made of, and
    /// whether the car's zip or the shared `_library/Textures.zip` (`VCS_LIBRARY`) holds them.
    #[test]
    #[ignore]
    fn pictures_of_the_materials() {
        use std::collections::BTreeMap;
        let mut car = Car::open(Path::new(&std::env::var("VCS_ZIP").unwrap())).unwrap();
        let library: std::collections::HashSet<String> = std::env::var("VCS_LIBRARY").ok().map(|l| {
            let mut z = zip::ZipArchive::new(std::fs::File::open(l).unwrap()).unwrap();
            (0..z.len()).map(|i| z.by_index(i).unwrap().name().to_lowercase().replace('\\', "/")).collect()
        }).unwrap_or_default();
        let names: Vec<String> = car.names().filter(|n| n.ends_with(".modelbin")).cloned().collect();
        let mut by: BTreeMap<String, BTreeMap<String, (usize, &str)>> = BTreeMap::new();
        for n in names {
            let bytes = car.read(&n).unwrap();
            let Ok(blobs) = bundle(&bytes) else { continue };
            for b in blobs.iter().filter(|b| &b.tag == b"MatI") {
                let t = template(b);
                let Ok(inner) = bundle(b.data) else { continue };
                let Some(data) = inner.iter().find(|x| &x.tag == b"MTPR").map(|x| x.data) else { continue };
                let mut at = 0;
                while let Some(i) = data[at..].windows(5).position(|w| w == b"Game:").map(|i| at + i) {
                    let Some(k) = data[i..].windows(10).position(|w| w == b".swatchbin").filter(|k| *k < 400) else { break };
                    let name = String::from_utf8_lossy(&data[i..i + k + 10]).to_lowercase().replace('\\', "/");
                    at = i + k;
                    let own = name.find("/textures/").map(|j| name[j + 1..].to_string()).filter(|r| car.has(r));
                    let lib = name.find("/_library/textures/").map(|j| name[j + 19..].to_string()).filter(|r| library.contains(r));
                    let place = if own.is_some() { "car" } else if lib.is_some() { "library" } else { "?" };
                    let e = by.entry(t.clone()).or_default().entry(name.rsplit('/').next().unwrap().to_string()).or_insert((0, place));
                    e.0 += 1;
                }
            }
        }
        for (t, m) in by {
            println!("{t}: {}", m.iter().take(8).map(|(n, (c, p))| format!("{n} x{c} [{p}]")).collect::<Vec<_>>().join(", "));
        }
    }

    /// Only looks: the meshes of a car as it is sold (`VCS_ZIP`), those whose model or bone has `VCS_NAME` in it: what each is made of and
    /// taken for, the bones it hangs on, where it is, and the way its faces look on the whole.
    #[test]
    #[ignore]
    fn meshes_of_a_car() {
        let mut car = Car::open(Path::new(&std::env::var("VCS_ZIP").unwrap())).unwrap();
        let named = std::env::var("VCS_NAME").unwrap_or_default().to_lowercase();
        let ids = car.scene.stock();
        for s in car.scene.shown(&ids) {
            let m = &car.scene.models[s.model];
            let (path, assembly, matrix) = (m.path.to_lowercase(), m.assembly.to_lowercase(), m.matrix);
            let Some(entry) = forza_parts::file_of(&m.path) else { continue };
            let Ok(bytes) = car.read(&entry) else {
                println!("{path}: not in the zip");
                continue;
            };
            let blobs = bundle(&bytes).unwrap();
            let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(|b| skeleton(b).unwrap()).unwrap_or_default();
            let made = templates(&blobs);
            for b in blobs.iter().filter(|b| &b.tag == b"Mesh") {
                let mesh = Mesh::read(b).unwrap();
                let bone = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i));
                let mut on = Vec::new();
                let mut at = bone;
                while let Some((n, up, _)) = at {
                    on.push(n.clone());
                    at = usize::try_from(*up).ok().and_then(|p| bones.get(p)).filter(|_| on.len() < 9);
                }
                if !path.contains(&named) && !on.iter().any(|n| n.to_lowercase().contains(&named)) || mesh.detail & s.level == 0 || mesh.indices < 3 {
                    continue;
                }
                let place = mul(&matrix, bone.map_or(&IDENTITY, |b| &b.2));
                let shape = triangles(&mesh, &blobs).unwrap();
                let pos: Vec<[f32; 3]> = shape.pos.iter().map(|p| apply(&place, *p)).collect();
                let Some((lo, hi)) = bbox(pos.iter()) else { continue };
                let mut way = [0.0f32; 3];
                for n in &shape.nrm {
                    (0..3).for_each(|k| way[k] += (0..3).map(|j| n[j] * place[j][k]).sum::<f32>() / shape.nrm.len() as f32);
                }
                let t = made.get(&mesh.material).cloned().unwrap_or_default();
                let to = look(&t, mesh.bucket, path.contains("/interior/"), &assembly, lo[2] + hi[2] > 0.0, path.contains("livery"), &path);
                println!("{assembly} {} | {t}:{} -> {to:?} | {} tris | {on:?} at {:.3?} | {lo:.2?} {hi:.2?} | {way:.2?}", path.rsplit(['/', '\\']).next().unwrap(), mesh.bucket, mesh.indices / 3, bone.map(|b| apply(&mul(&matrix, &b.2), [0.0; 3])));
            }
        }
    }

    /// Only looks: the lamps of every car in `VCS_CARS` that hang on a bone of their own, with the way they face shut (up, ahead) and where
    /// that bone is.
    #[test]
    #[ignore]
    fn lamps_on_bones() {
        use rayon::prelude::*;
        let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("VCS_CARS").unwrap()).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"))).collect();
        files.sort();
        files.par_iter().for_each(|f| {
            let Ok(mut car) = Car::open(f) else { return };
            let ids = car.scene.stock();
            let mut by: BTreeMap<(String, bool), ([f32; 3], f32, [f32; 3])> = BTreeMap::new();
            let shown: Vec<(usize, u16)> = car.scene.shown(&ids).iter().map(|s| (s.model, s.level)).collect();
            for (k, level) in shown {
                let (path, assembly, matrix) = (car.scene.models[k].path.to_lowercase(), car.scene.models[k].assembly.to_lowercase(), car.scene.models[k].matrix);
                if assembly != "primarylights" {
                    continue;
                }
                let Some(bytes) = forza_parts::file_of(&car.scene.models[k].path).and_then(|e| car.read(&e).ok()) else { continue };
                let Ok(blobs) = bundle(&bytes) else { continue };
                let bones = blobs.iter().find(|b| &b.tag == b"Skel").and_then(|b| skeleton(b).ok()).unwrap_or_default();
                let made = templates(&blobs);
                for b in blobs.iter().filter(|b| &b.tag == b"Mesh") {
                    let Ok(mesh) = Mesh::read(b) else { continue };
                    let Some(bone) = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i)).filter(|b| !b.0.to_lowercase().contains("root")) else { continue };
                    let Some(t) = made.get(&mesh.material) else { continue };
                    if mesh.detail & level == 0 || mesh.indices < 3 || look(t, mesh.bucket, false, &assembly, true, false, &path) != Some("Headlight") {
                        continue;
                    }
                    let place = mul(&matrix, &bone.2);
                    let Ok(s) = triangles(&mesh, &blobs) else { continue };
                    let e = by.entry((bone.0.clone(), t.starts_with("lamp/"))).or_default();
                    for t in s.idx.chunks_exact(3) {
                        let [a, b, c] = [0, 1, 2].map(|k| apply(&place, s.pos[t[k] as usize]));
                        let area = area(a, b, c);
                        let n: [f32; 3] = std::array::from_fn(|k| (0..3).map(|j| s.nrm[t[0] as usize][j] * place[j][k]).sum());
                        (0..3).for_each(|k| e.0[k] += area * n[k]);
                        e.1 += area;
                    }
                    e.2 = apply(&place, [0.0; 3]);
                }
            }
            for ((bone, lit), (n, area, at)) in by.iter().filter(|x| !x.0.0.to_lowercase().ends_with('r')) {
                println!("POP {} {bone} {} | up {:.2} ahead {:.2} | {:.0} deg | at {at:.2?}", f.file_stem().unwrap().to_string_lossy(), if *lit { "lit" } else { "glass" }, n[1] / area, n[2] / area, n[1].atan2(n[2]).to_degrees());
            }
        });
    }
}
