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
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::car_convert::{Group, IDENTITY, Mat4, apply, bbox, mul, normal_matrix, normalize, smooth_normals, write_glb};

/// The detail the game drives the car with (bit 0 is the showroom's, bits 2 to 6 the ones further away).
const DETAIL: u16 = 2;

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

struct Model {
    /// the part it belongs to (2: the body, 4: brakes, 43: wheels, 34 to 37: bumpers, bonnet, skirts, ...)
    part: u32,
    /// the upgrades it is there for; none: always
    upgrades: Option<Vec<i32>>,
    path: String,
    matrix: Mat4,
    detail: u16,
    assembly: String,
}

struct Upgrade {
    id: i32,
    stock: bool,
    body: i32,
}

struct Scene {
    models: Vec<Model>,
    parts: Vec<(u32, Vec<Upgrade>)>,
}

impl Scene {
    fn read(b: &[u8]) -> Result<Scene> {
        let r = &mut R::new(b, 0);
        let version = r.u16()?;
        ensure!((5..=7).contains(&version), "its scene is version {version}, which isn't read");
        r.take(16 + 1 + 4)?;
        r.text()?;
        r.text()?;
        r.u16()?;
        let mut scene = Scene { models: Vec::new(), parts: Vec::new() };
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
                r.u8()?;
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
                list.push(Upgrade { id, stock, body });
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
        r.text()?; // the bone it hangs on; the matrix has its place already
        r.take(2 + 1 + 4)?;
        for _ in 0..r.count(8)? {
            r.text()?;
            let n = r.count(1)?;
            r.take(n)?;
        }
        for _ in 0..r.count(8)? {
            r.text()?;
            r.take(if version >= 21 { 8 } else { 4 })?;
        }
        if r.u8()? != 0 {
            r.take(8)?;
        }
        r.take(4)?;
        for _ in 0..r.count(10)? {
            let v = r.u16()?;
            r.text()?;
            r.take(8 + if v >= 2 { 16 } else { 3 } + 1 + if v >= 3 { 2 } else { 0 })?;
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
        Ok(Model { part, upgrades, path, matrix, detail, assembly })
    }

    /// The upgrade each part has on the car as it is sold.
    fn stock(&self) -> HashMap<u32, i32> {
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
        r.take(8)?;
        let n = r.count(4)?;
        r.take(n * 4 + 4)?;
        let mut uvs = [[0.0; 4]; 5];
        for uv in &mut uvs {
            *uv = r.floats()?;
        }
        let (scale, translate) = (r.floats()?, r.floats()?);
        Ok(Mesh { material, bone, detail, bucket, index_buffer, first_index: (a + c).max(0) as usize, base_vertex, indices, layout, buffers, scale, translate, uvs })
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

/// What a mesh looks like on the game car; None: there is nothing to see of it without its picture, or it isn't wanted.
fn look(template: &str, bucket: u16, inside: bool, assembly: &str, front: bool, livery: bool) -> Option<&'static str> {
    let (folder, name) = template.split_once('/').unwrap_or(("", template));
    if livery && !livery_sticker(template, bucket, assembly) {
        // A livery model is usually a copy of a body panel. Keep the decal/glass candidates only, or it z-fights
        // the ordinary body model and still cannot carry the panel's stock material.
        return None;
    }
    if livery {
        // the car's livery: its pictures on the paint and the windows (`add` keeps it only with its picture and UVs)
        return Some("Livery");
    }
    // stickers, badges, stitches and screws are pictures on a flat patch
    if bucket == DECAL && !name.starts_with("grille") && folder != "carpaint_default"
        || name.starts_with("wheelblur")
        || name.starts_with("defrostlines")
        || matches!(name, "nodraw" | "tintplanehack")
        || folder == "plates"
    {
        return None;
    }
    let lamp = match assembly {
        "primarylights" => "Headlight",
        "secondarylights" => "Taillight",
        _ if front => "Headlight",
        _ => "Taillight",
    };
    if bucket == SEE_THROUGH || folder == "glass" {
        if livery {
            return Some("Livery");
        }
        return Some(match assembly {
            _ if inside => return None,
            "secondarylights" => "Taillight",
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
        _ if name.starts_with("mirror_") => "Mirror",
        "leather" | "fabric" | "wood" => "Interior",
        "metal" | "wheel" | "brake" | "reflector" => "Metal",
        "rubber" => "Rubber",
        "carbonfiber" => "Carbon",
        _ => "Plastic",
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
        "Taillight" => [0.55, 0.02, 0.02, 1.0],
        "Metal" | "Mirror" | "Rim" => [0.55, 0.56, 0.58, 1.0],
        "Interior" => [0.12, 0.11, 0.1, 1.0],
        "Rubber" | "Tyre" => [0.025, 0.025, 0.025, 1.0],
        _ => [0.06, 0.06, 0.065, 1.0],
    }
}

#[derive(Default)]
struct Shape {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    idx: Vec<u32>,
    /// a livery's: each vertex's UV on its picture, and which of the car's livery pictures that is
    uv: Vec<[f32; 2]>,
    pic: Vec<u16>,
}

type Shapes = BTreeMap<(String, &'static str), Shape>;

impl Shape {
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
pub fn car(zip: &Path, out: &Path) -> Result<Value> {
    let file = std::fs::File::open(zip).with_context(|| format!("opening {}", zip.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).context("opening the zip")?;
    let names: HashMap<String, String> = zip.file_names().map(|n| (n.to_lowercase().replace('\\', "/"), n.to_owned())).collect();
    let scene = names.iter().filter(|n| n.0.ends_with(".carbin")).min_by_key(|n| (n.0.len(), n.0.clone())).context("this zip isn't a Forza car: there is no .carbin in it")?.1.clone();
    let mut open = |name: &str| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        zip.by_name(name)?.read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let scene = Scene::read(&open(&scene)?).context("reading the car's scene")?;
    let stock = scene.stock();

    let mut shapes = Shapes::new();
    let mut pictures: Vec<String> = Vec::new();
    let mut wheels: BTreeMap<&str, (Mat4, String)> = BTreeMap::new();
    let mut skipped: Vec<String> = Vec::new();
    let mut done: HashSet<String> = HashSet::new();
    for m in &scene.models {
        let path = m.path.to_lowercase().replace('\\', "/");
        let short = path.rsplit('/').next().unwrap_or("").trim_end_matches(".modelbin").to_owned();
        let on = m.upgrades.as_ref().is_none_or(|ids| stock.get(&m.part).is_some_and(|s| ids.contains(s)));
        if !on || short.ends_with("__slod") || m.detail & DETAIL == 0 {
            continue;
        }
        let Some(entry) = path.find("/scene/").and_then(|i| names.get(&path[i + 1..])) else {
            skipped.push(format!("{short}: not in the zip"));
            continue;
        };
        let assembly = m.assembly.to_lowercase();
        if m.part == 43 || assembly == "wheels" {
            wheels.insert(corner(m.matrix[3][0], m.matrix[3][2]), (m.matrix, entry.clone()));
            continue;
        }
        // Livery files also contain the picture geometry for window stickers. `add` keeps those decal/glass meshes
        // and drops the solid panel copies, so an opaque livery still follows the ordinary body path.
        let livery = short.contains("livery");
        // the game car keeps its own brakes, suspension and plates; windows have an inner side of their own here
        if matches!(assembly.as_str(), "brakes" | "controlarm" | "interiorwindows" | "plate") || !done.insert(format!("{short} {:?}", m.matrix)) {
            continue;
        }
        if let Err(e) = open(entry).and_then(|b| add(&b, m, &assembly, path.contains("/interior/"), livery, &mut shapes, &mut pictures)) {
            skipped.push(format!("{short}: {e:#}"));
        }
    }
    if !shapes.keys().any(|(_, look)| *look == "Paint") {
        // bare carbon all over: that is the bodywork
        for (part, _) in shapes.keys().filter(|(part, look)| *look == "Carbon" && part != "Cabin").cloned().collect::<Vec<_>>() {
            let s = shapes.remove(&(part.clone(), "Carbon")).unwrap();
            shapes.insert((part, "Paint"), s);
        }
    }
    ensure!(!shapes.is_empty(), "nothing of the car could be read ({})", skipped.first().map_or("it has no models", |s| s));

    // the livery: one picture (the game car's livery is one texture), the one most of its triangles are on
    let mut used = vec![0usize; pictures.len()];
    for ((_, look), s) in &shapes {
        if *look == "Livery" {
            for t in s.idx.chunks_exact(3) {
                used[s.pic[t[0] as usize] as usize] += 1;
            }
        }
    }
    let chosen = (0..pictures.len()).max_by_key(|&i| used[i]);
    let picture = chosen.and_then(|i| {
        let file = pictures[i].to_lowercase().replace('\\', "/");
        let name = names.keys().find(|n| n.starts_with("textures/") && file.ends_with(n.as_str()))?.clone();
        match open(&names[&name]).and_then(|b| swatch(&b)) {
            Ok((w, h, rgba)) => {
                let mut png = Vec::new();
                image::RgbaImage::from_raw(w as u32, h as u32, rgba)?.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
                Some((name, std::sync::Arc::new(png)))
            }
            Err(e) => {
                skipped.push(format!("the livery picture {name}: {e:#}"));
                None
            }
        }
    });
    for ((_, look), s) in shapes.iter_mut().filter(|(k, _)| k.1 == "Livery") {
        let keep = |t: &[u32]| picture.is_some() && t.iter().all(|&v| Some(s.pic[v as usize] as usize) == chosen);
        let before = s.idx.len() / 3;
        s.idx = s.idx.chunks_exact(3).filter(|t| keep(t)).flatten().copied().collect();
        if s.idx.len() / 3 < before {
            skipped.push(format!("{look}: {} triangles on another livery picture or none", before - s.idx.len() / 3));
        }
    }
    shapes.retain(|_, s| !s.idx.is_empty());

    // the wheels: the rim as wide and high as the arch above it asks for, with a tyre around it
    let mut radii: Vec<f32> = wheels
        .values()
        .map(|(m, _)| {
            let c = m[3];
            let arch = shapes
                .iter()
                .filter(|((_, look), _)| matches!(*look, "Paint" | "Carbon" | "Plastic"))
                .flat_map(|(_, s)| s.pos.iter())
                .filter(|p| p[0] * c[0] > 0.0 && p[0].abs() > c[0].abs() - 0.08 && (p[2] - c[2]).abs() < 0.07 && p[1] - c[1] > 0.22)
                .map(|p| p[1] - c[1])
                .fold(f32::MAX, f32::min);
            if arch < 1.0 { (arch * 0.9).clamp(0.27, 0.5) } else { 0.33 }
        })
        .collect();
    // one size for all: the converter takes their mean, and an arch that covers its wheel says little
    radii.sort_by(f32::total_cmp);
    let radius = radii.get(radii.len() / 2).copied();
    for (at, (matrix, entry)) in &wheels {
        let (radius, width) = (radius.unwrap(), 0.24);
        let (pos, nrm, idx) = tyre(radius, radius * 0.72, width);
        shapes.entry((format!("Wheel{at}"), "Tyre")).or_default().add(&Shape { pos, nrm, idx, ..Default::default() }, matrix);
        match open(entry).and_then(|b| rim(&b)) {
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
    let groups: Vec<Group> = shapes
        .into_iter()
        .map(|((part, look), s)| {
            let livery = look == "Livery" && s.uv.len() == s.pos.len();
            Group {
                name: part,
                material: Some(look.into()),
                rgba: colour(look),
                pos: s.pos.iter().map(turn).collect(),
                nrm: s.nrm.iter().map(turn).collect(),
                idx: s.idx,
                uv: livery.then_some(s.uv),
                picture: if livery { picture.as_ref().map(|p| p.1.clone()) } else { None },
            }
        })
        .collect();
    write_glb(out, &groups, "Vice City Studio (a Forza car)")?;
    Ok(json!({
        "file": out,
        "triangles": groups.iter().map(|g| g.idx.len() / 3).sum::<usize>(),
        "wheelRadius": radius,
        "wheels": wheels.len(),
        "skipped": skipped,
        "livery": picture.as_ref().map(|p| p.0.clone()),
        "parts": groups.iter().map(|g| json!({ "part": g.name, "look": g.material, "triangles": g.idx.len() / 3 })).collect::<Vec<_>>(),
    }))
}

/// Adds one model's meshes to the shapes of the parts they move with.
fn add(bytes: &[u8], model: &Model, assembly: &str, inside: bool, livery: bool, shapes: &mut Shapes, pictures: &mut Vec<String>) -> Result<()> {
    let blobs = bundle(bytes)?;
    let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
    let materials = templates(&blobs);
    for b in blobs.iter().filter(|b| &b.tag == b"Mesh") {
        let mesh = Mesh::read(b)?;
        let Some(made_of) = materials.get(&mesh.material) else { continue }; // there for its shadow only
        if mesh.detail & DETAIL == 0 || mesh.indices < 3 {
            continue;
        }
        let bone = usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i));
        let m = mul(&model.matrix, bone.map_or(&IDENTITY, |b| &b.2));
        let shape = triangles(&mesh, &blobs)?;
        let Some(bx) = bbox(shape.pos.iter()) else { continue };
        let mid = apply(&m, std::array::from_fn(|k| (bx.0[k] + bx.1[k]) / 2.0));
        // a whip aerial: the car's height would be its
        if model.path.to_lowercase().contains("antenna") && (bx.1[1] - bx.0[1]) > 0.15 {
            continue;
        }
        let Some(look) = look(made_of, mesh.bucket, inside, assembly, mid[2] > 0.0, livery) else { continue };
        let mut shape = shape;
        if look == "Livery" {
            // its UVs on the car's livery picture; a livery copy of a panel or a window without one is left out
            let material = blobs.iter().find(|b| &b.tag == b"MatI" && b.id() == mesh.material);
            let (Some(picture), Ok((numbered_shape, numbers))) = (material.and_then(livery_picture), numbered(&mesh, &blobs)) else { continue };
            let Some(uv) = uv0(&mesh, &blobs, &numbers) else { continue };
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
            }
            at = usize::try_from(*parent).ok().and_then(|p| bones.get(p));
        }
        let part = part.unwrap_or_else(|| if inside { "Cabin" } else { "Body" }.into());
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
    let inner = bundle(b.data).ok()?;
    let data = inner.iter().find(|x| &x.tag == b"MTPR")?.data;
    let mut at = 0;
    while let Some(i) = data[at..].windows(5).position(|w| w == b"Game:").map(|i| at + i) {
        let Some(n) = data[i..].windows(10).position(|w| w == b".swatchbin").filter(|n| *n < 400) else { break };
        let name = String::from_utf8_lossy(&data[i..i + n + 10]).into_owned();
        if name.to_lowercase().contains("\\textures\\livery\\") {
            return Some(name);
        }
        at = i + n;
    }
    None
}

/// The picture a material has its colours from. Its parameters name their pictures; which is which their names say.
fn diffuse(b: &Blob) -> Option<String> {
    let inner = bundle(b.data).ok()?;
    let data = inner.iter().find(|x| &x.tag == b"MTPR")?.data;
    let mut names = Vec::new();
    let mut at = 0;
    while let Some(i) = data[at..].windows(5).position(|w| w == b"Game:").map(|i| at + i) {
        let Some(n) = data[i..].windows(10).position(|w| w == b".swatchbin").filter(|n| *n < 400) else { break };
        names.push(String::from_utf8_lossy(&data[i..i + n + 10]).into_owned());
        at = i + n;
    }
    let file = |n: &str| n.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let wanted = |n: &&String| ["_diff", "basecolor", "base_color", "albedo", "_color", "_colour"].iter().any(|w| file(n).contains(w));
    let plain = |n: &&String| !["detail", "logo", "mask", "pattern"].iter().any(|w| file(n).contains(w));
    names.iter().find(|n| wanted(n) && plain(n)).or_else(|| names.iter().find(wanted)).cloned()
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
        if let Some(b) = blobs.iter().find(|b| &b.tag == b"Skin") {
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
    // the largest comes first; with its smaller copies it is a third larger
    let each = b.data.len() as f32 * 0.75 / blocks as f32;
    let (format, n) = if each > 40.0 {
        (Fmt::Rgba8, (w * h * 4) as usize)
    } else if each > 11.0 {
        (Fmt::Bc7, blocks * 16)
    } else {
        (Fmt::Bc1, blocks * 8)
    };
    let rgba = to_rgba(format, b.data.get(..n).context("a picture that ends too early")?, w, h)?;
    Ok((w as usize, h as usize, rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn materials_tell_looks() {
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "platform", true, false), Some("Paint"));
        assert_eq!(look("glass/glass_windshield", SEE_THROUGH, false, "windows", true, false), Some("Glass"));
        assert_eq!(look("glass/glass_detailed_ch1", SEE_THROUGH, false, "secondarylights", false, false), Some("Taillight"));
        assert_eq!(look("lamp/emitter_ch1", SOLID, false, "bumperf", true, false), Some("Headlight"));
        assert_eq!(look("badge/mfr_badge_ch1", DECAL, false, "bumperf", true, false), None);
        assert_eq!(look("detail/grille", DECAL, false, "bumperf", true, false), Some("Plastic"));
        assert_eq!(look("glass/glass", SEE_THROUGH, true, "gauges", true, false), None);
        assert_eq!(look("leather/leather", SOLID, true, "seats", true, false), Some("Interior"));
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
        assert_eq!(look("carpaint_default/livery_sticker", DECAL, false, "windows", true, true), Some("Livery"));
        assert_eq!(look("carpaint_default/livery_sticker", DECAL, false, "doors", true, true), Some("Livery"));
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "body", true, true), None);
        assert_eq!(look("carpaint_default/carpaint", SOLID, false, "body", true, false), Some("Paint"));
    }

    #[test]
    fn stock_parts_follow_the_stock_body() {
        let u = |id, stock, body| Upgrade { id, stock, body };
        let parts = vec![
            (2, vec![u(100, true, -1), u(200, false, -1)]),
            (34, vec![u(201, true, 200), u(101, true, 100)]),
            (9, vec![u(7, true, -1)]),
            (41, vec![u(5, false, 1)]),
        ];
        let s = Scene { models: Vec::new(), parts }.stock();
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

    #[test]
    fn other_files_are_refused() {
        assert!(bundle(b"PK\x03\x04aaaaaaaaaaaaaaaaaaaaaa").is_err());
        assert!(Scene::read(&[7, 0, 1, 2, 3]).is_err());
    }
}
