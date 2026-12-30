//! GTA V add-on cars (the kind made for FiveM): a car's `.yft` and `.ytd` made into a glTF the Car Converter takes.
//!
//! Both are RSC7 resources: `RSC7`, u32 version, u32 system flags, u32 graphics flags, then a raw deflate stream of the
//! system pages followed by the graphics pages. Pointers are 0x5xxxxxxx into the first and 0x6xxxxxxx into the second.
//!
//! - Fragment (`.yft`, version 162): +0x30 the drawable, +0xF0 the physics group, whose first level (+0x10) has the
//!   children at +0xD0 (count: u8 at +0x11E); a child's bone tag is at +0x12 and its own drawable at +0xA0. The wheels
//!   are drawn by theirs.
//! - Drawable: +0x10 shaders, +0x18 skeleton, +0x50 the models of the highest detail. A model has geometries, each with
//!   a shader's number; a geometry its vertex buffer (+0x18), index buffer (+0x38) and bones (+0x68). The counts in the
//!   buffers are the ones to go by: ZModeler leaves the geometry's own at 0.
//! - Texture dictionary (`.ytd`, version 13, or the drawable's own): textures at +0x30.
//!
//! The layouts were read off the Wraith of `references/Models/5m cars`. The pack's scripts are never looked at.

use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sixng_core::meta7a::joaat;
use sixng_core::texture::{Fmt, to_rgba};

use crate::car_convert::{Group, IDENTITY, Mat4, Picture, Tag, apply, bbox, mul, names_place, names_say, screen_byte, normal_matrix, normalize, smooth_normals, write_glb_lit};
use crate::shine::{self, Shine};

pub mod clothes;
mod design;
mod kit;
mod tidy;

/// No car comes near these; a broken file would ask for more.
const LARGEST: usize = 1 << 30;
const MOST_TRIANGLES: usize = 10_000_000;

struct Res {
    data: Vec<u8>,
    system: usize,
}

fn pages(flags: u32) -> usize {
    let counts = [flags >> 27 & 1, flags >> 26 & 1, flags >> 25 & 1, flags >> 24 & 1, flags >> 17 & 0x7f, flags >> 11 & 0x3f, flags >> 7 & 0xf, flags >> 5 & 3, flags >> 4 & 1];
    (0x200usize << (flags & 15)) * counts.iter().enumerate().map(|(i, n)| (*n as usize) << i).sum::<usize>()
}

impl Res {
    /// `part`: only the system pages, where names and sizes are.
    fn read(path: &Path, version: u32, part: bool) -> Result<Res> {
        let b = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&b, version, part).with_context(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
    }

    fn parse(b: &[u8], version: u32, part: bool) -> Result<Res> {
        ensure!(!b.starts_with(b"FXAP"), "its maker locked it for FiveM (asset escrow), so it can't be read");
        ensure!(b.len() > 16 && b.starts_with(b"RSC7"), "it isn't a model or texture file of GTA V");
        let n = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        ensure!(n(4) == version, "it is of version {}, and {version} is read (GTA V Enhanced has others: use the pack for the older game)", n(4));
        let (system, graphics) = (pages(n(8)), pages(n(12)));
        ensure!(system + graphics <= LARGEST, "its head asks for {} MB", (system + graphics) >> 20);
        let want = if part { system } else { system + graphics };
        let mut data = Vec::new();
        flate2::read::DeflateDecoder::new(&b[16..]).take(want as u64).read_to_end(&mut data).context("unpacking it")?;
        ensure!(data.len() >= system, "it ends too early");
        Ok(Res { data, system })
    }

    fn at(&self, p: u64, n: usize) -> Result<&[u8]> {
        let o = match p >> 28 {
            5 => (p & 0xfff_ffff) as usize,
            6 => self.system + (p & 0xfff_ffff) as usize,
            _ => bail!("{p:#x} is not a place in the file"),
        };
        o.checked_add(n).and_then(|e| self.data.get(o..e)).with_context(|| format!("{n} bytes at {p:#x} are past its end"))
    }
    fn u8(&self, p: u64) -> Result<u8> {
        Ok(self.at(p, 1)?[0])
    }
    fn u16(&self, p: u64) -> Result<u16> {
        Ok(u16::from_le_bytes(self.at(p, 2)?.try_into().unwrap()))
    }
    fn u32(&self, p: u64) -> Result<u32> {
        Ok(u32::from_le_bytes(self.at(p, 4)?.try_into().unwrap()))
    }
    fn ptr(&self, p: u64) -> Result<u64> {
        let v = u64::from_le_bytes(self.at(p, 8)?.try_into().unwrap());
        ensure!(v >> 32 == 0, "{v:#x} at {p:#x} is not a place in the file");
        Ok(v)
    }
    fn floats<const N: usize>(&self, p: u64) -> Result<[f32; N]> {
        let b = self.at(p, N * 4)?;
        Ok(std::array::from_fn(|i| f32_at(b, i * 4)))
    }
    fn text(&self, p: u64) -> Result<String> {
        if p == 0 {
            return Ok(String::new());
        }
        let mut out = Vec::new();
        for i in 0..256 {
            match self.u8(p + i)? {
                0 => break,
                c => out.push(c),
            }
        }
        Ok(String::from_utf8_lossy(&out).into_owned())
    }
    /// A list of pointers: where it is, u16 count.
    fn list(&self, p: u64) -> Result<Vec<u64>> {
        let (at, n) = (self.ptr(p)?, self.u16(p + 8)? as u64);
        (0..n).map(|i| self.ptr(at + 8 * i)).collect()
    }
}

fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}

const BASE: u64 = 0x5000_0000;

// ---- pictures ----

/// The textures of a dictionary: name, place.
fn textures(r: &Res, dict: u64) -> Result<Vec<(String, u64)>> {
    r.list(dict + 0x30)?.into_iter().map(|t| Ok((r.text(r.ptr(t + 0x28)?)?.to_lowercase(), t))).collect()
}

type Pixels = (u32, u32, Vec<u8>);

/// A texture's largest picture as RGBA.
fn picture(r: &Res, t: u64) -> Result<Pixels> {
    let (w, h, stride) = (r.u16(t + 0x50)? as u32, r.u16(t + 0x52)? as u32, r.u16(t + 0x56)? as usize);
    ensure!((1..=16384).contains(&w) && (1..=16384).contains(&h), "a picture of {w} x {h}");
    let blocks = (w.div_ceil(4) * h.div_ceil(4)) as usize;
    let data = r.ptr(t + 0x70)?;
    let format = r.u32(t + 0x58)?;
    let (f, n) = match &format.to_le_bytes() {
        b"DXT1" => (Fmt::Bc1, blocks * 8),
        b"DXT3" => (Fmt::Bc2, blocks * 16),
        b"DXT5" => (Fmt::Bc3, blocks * 16),
        b"ATI1" => (Fmt::Bc4, blocks * 8),
        b"ATI2" => (Fmt::Bc5, blocks * 16),
        b"BC7 " => (Fmt::Bc7, blocks * 16),
        // A8R8G8B8 and X8R8G8B8, A8B8G8R8
        [21 | 22 | 32, 0, 0, 0] => {
            ensure!(stride >= w as usize * 4, "rows of {stride} bytes for {w} pixels");
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h as u64 {
                for p in r.at(data + y * stride as u64, w as usize * 4)?.chunks_exact(4) {
                    out.extend(if format == 32 { [p[0], p[1], p[2], p[3]] } else { [p[2], p[1], p[0], if format == 22 { 255 } else { p[3] }] });
                }
            }
            return Ok((w, h, out));
        }
        _ => bail!("format {format:#x} isn't read"),
    };
    Ok((w, h, to_rgba(f, r.at(data, n)?, w, h)?))
}

/// What a texture gives a material: its colour on the whole, and a picture where it isn't the same all over.
struct Look {
    colour: [f32; 3],
    picture: Option<Picture>,
}

fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The texture, its longest side at most `most`; without its alpha unless it is a livery's (most keep something else
/// there).
fn look_of((w, h, mut rgba): Pixels, most: u32, livery: bool) -> Result<Look> {
    let (mut lo, mut hi, mut sum) = ([255u8; 3], [0u8; 3], [0u64; 3]);
    for p in rgba.chunks_exact_mut(4) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
            sum[k] += p[k] as u64;
        }
        if !livery {
            p[3] = 255;
        }
    }
    let colour = sum.map(|s| linear((s as f64 / (w as f64 * h as f64) / 255.0) as f32));
    if !livery && (0..3).all(|k| hi[k].saturating_sub(lo[k]) < 12) {
        return Ok(Look { colour, picture: None });
    }
    let mut im = image::RgbaImage::from_raw(w, h, rgba).context("a picture of another size than it says")?;
    if w.max(h) > most {
        let s = |v: u32| (v as u64 * most as u64 / w.max(h) as u64).max(1) as u32;
        im = image::imageops::thumbnail(&im, s(w), s(h));
    }
    let mut png = Vec::new();
    im.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok(Look { colour, picture: Some(std::sync::Arc::new(png)) })
}

// ---- the drawable ----

struct Bone {
    name: String,
    parent: Option<usize>,
    tag: u16,
    world: Mat4,
}

fn skeleton(r: &Res, at: u64) -> Result<Vec<Bone>> {
    let (bones, n) = (r.ptr(at + 0x20)?, r.u16(at + 0x5E)? as u64);
    let mut out: Vec<Bone> = Vec::new();
    for i in 0..n {
        let b = bones + 80 * i;
        let [x, y, z, w] = r.floats::<4>(b)?;
        let ([px, py, pz], [sx, sy, sz]) = (r.floats::<3>(b + 0x10)?, r.floats::<3>(b + 0x20)?);
        let own: Mat4 = [
            [(1.0 - 2.0 * (y * y + z * z)) * sx, 2.0 * (x * y + z * w) * sx, 2.0 * (x * z - y * w) * sx, 0.0],
            [2.0 * (x * y - z * w) * sy, (1.0 - 2.0 * (x * x + z * z)) * sy, 2.0 * (y * z + x * w) * sy, 0.0],
            [2.0 * (x * z + y * w) * sz, 2.0 * (y * z - x * w) * sz, (1.0 - 2.0 * (x * x + y * y)) * sz, 0.0],
            [px, py, pz, 1.0],
        ];
        // parents come first
        let parent = usize::try_from(r.u16(b + 0x32)? as i16).ok().filter(|&p| p < out.len());
        let world = parent.map_or(own, |p| mul(&out[p].world, &own));
        out.push(Bone { name: r.text(r.ptr(b + 0x38)?)?.to_lowercase(), parent, tag: r.u16(b + 0x44)?, world });
    }
    Ok(out)
}

#[derive(Clone, Debug, Default)]
struct Shader {
    /// joaat of its file, such as `vehicle_paint1.sps`
    file: u32,
    /// drawn with the see-through things
    blended: bool,
    diffuse: String,
    bump: String,
    /// what a livery is printed with
    second: String,
    specular: String,
    /// which of the car's colours it takes, where the material leaves that to the car: 1 body, 2 second, 4 rims, 6 trim, 7 dashboard
    slot: Option<u8>,
}

fn shaders(r: &Res, group: u64) -> Result<Vec<Shader>> {
    let mut out = Vec::new();
    for s in r.list(group + 0x10)? {
        let (params, n, bucket) = (r.ptr(s)?, r.u8(s + 0x10)? as u64, r.u8(s + 0x11)?);
        let kinds: Vec<(u8, u64)> = (0..n).map(|k| Ok((r.u8(params + 16 * k)?, r.ptr(params + 16 * k + 8)?))).collect::<Result<_>>()?;
        // the values lie after the parameters, the names' hashes after the values
        let names = params + 16 * n + 16 * kinds.iter().map(|k| k.0 as u64).sum::<u64>();
        let texture = |name: &str| -> Result<String> {
            for (k, (kind, at)) in kinds.iter().enumerate() {
                if *kind == 0 && *at != 0 && r.u32(names + 4 * k as u64)? == joaat(name) {
                    return Ok(r.text(r.ptr(at + 0x28)?)?.to_lowercase());
                }
            }
            Ok(String::new())
        };
        // a colour of (2, n, n) is none but the car's own number n
        let mut slot = None;
        for (k, (kind, at)) in kinds.iter().enumerate() {
            if *kind == 1 && *at != 0 && r.u32(names + 4 * k as u64)? == joaat("matdiffusecolor") {
                let c = r.floats::<3>(*at)?;
                slot = (c[0] == 2.0 && c[1] == c[2] && (1.0..=7.0).contains(&c[1])).then_some(c[1] as u8);
            }
        }
        out.push(Shader {
            slot,
            file: r.u32(s + 0x18)?,
            blended: bucket == 1,
            diffuse: texture("diffusesampler")?,
            bump: texture("bumpsampler")?,
            second: texture("diffusesampler2")?,
            specular: texture("specsampler")?,
        });
    }
    Ok(out)
}

/// The triangles of one geometry that hang on one bone, in the car's space (z up, front +y).
#[derive(Default)]
struct Chunk {
    shader: usize,
    bone: usize,
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: [Vec<[f32; 2]>; 2],
    idx: Vec<u32>,
    /// in the shader of tyres, and not a wheel's
    stray: bool,
    /// of the front seats
    front_seat: bool,
    /// of this part of the car's tuning kit
    kit: Option<usize>,
}

impl Chunk {
    fn moved(mut self, m: &Mat4) -> Self {
        let (nm, _) = normal_matrix(m);
        self.pos.iter_mut().for_each(|p| *p = apply(m, *p));
        self.nrm.iter_mut().for_each(|n| *n = normalize(std::array::from_fn(|r| nm[r][0] * n[0] + nm[r][1] * n[1] + nm[r][2] * n[2])));
        self
    }
}

/// Where each of a vertex's numbers is, by their order (0 place, 1 weights, 2 bones, 3 normal, 6 and 7 UVs): offset
/// and kind; and how many bytes they take.
fn layout(flags: u32, kinds: u64) -> Result<(HashMap<u32, (usize, u8)>, usize)> {
    let mut at = 0;
    let mut out = HashMap::new();
    for i in 0..16 {
        if flags >> i & 1 == 0 {
            continue;
        }
        let kind = (kinds >> (4 * i) & 15) as u8;
        out.insert(i, (at, kind));
        at += match kind {
            1 | 2 | 8 | 9 | 10 => 4,
            3 | 5 => 8,
            6 => 12,
            7 => 16,
            _ => bail!("a vertex number of kind {kind}"),
        };
    }
    Ok((out, at))
}

fn half(b: &[u8]) -> f32 {
    let h = u16::from_le_bytes([b[0], b[1]]);
    let (sign, e, m) = (if h >> 15 == 1 { -1.0 } else { 1.0 }, (h >> 10 & 31) as i32, (h & 1023) as f32);
    sign * if e == 0 { m * 2f32.powi(-24) } else { (1.0 + m / 1024.0) * 2f32.powi(e - 15) }
}

/// A geometry as the file has it: normals and UVs only when all its vertices have them, and the bones each hangs on.
#[derive(Default)]
struct Geometry {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: [Vec<[f32; 2]>; 2],
    skin: Vec<Vec<(u16, f32)>>,
    idx: Vec<u32>,
}

fn geometry(r: &Res, at: u64) -> Result<Geometry> {
    let (vb, ib) = (r.ptr(at + 0x18)?, r.ptr(at + 0x38)?);
    let (stride, n) = (r.u16(vb + 8)? as usize, r.u32(vb + 0x18)? as usize);
    let made = r.ptr(vb + 0x30)?;
    let kinds = u64::from_le_bytes(r.at(made + 8, 8)?.try_into().unwrap());
    let (at_of, size) = layout(r.u32(made)?, kinds)?;
    ensure!(size <= stride, "vertices of {stride} bytes that need {size}");
    let points = r.at(r.ptr(vb + 0x10)?, n.checked_mul(stride).context("too many vertices")?)?;
    let count = r.u32(ib + 8)? as usize / 3 * 3;
    ensure!(count / 3 <= MOST_TRIANGLES, "more than {MOST_TRIANGLES} triangles");
    let idx: Vec<u32> = r.at(r.ptr(ib + 0x10)?, count * 2)?.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as u32).collect();
    ensure!(idx.iter().all(|&i| (i as usize) < n), "a triangle on a vertex that isn't there");
    let palette: Vec<u16> = match (r.ptr(at + 0x68)?, r.u16(at + 0x72)? as u64) {
        (p, n) if p != 0 => (0..n).map(|i| r.u16(p + 2 * i)).collect::<Result<_>>()?,
        _ => Vec::new(),
    };
    let Some(&(place, 6)) = at_of.get(&0) else { bail!("vertices without a place") };
    let f3 = |v: &[u8], o: usize| -> [f32; 3] { std::array::from_fn(|k| f32_at(v, o + 4 * k)) };
    let uv = |v: &[u8], set: u32| -> Option<[f32; 2]> {
        let (o, kind) = *at_of.get(&set)?;
        match kind {
            5..=7 => Some([f32_at(v, o), f32_at(v, o + 4)]),
            1 | 3 => Some([half(&v[o..]), half(&v[o + 2..])]),
            _ => None,
        }
    };
    let mut g = Geometry { idx, ..Geometry::default() };
    for v in points.chunks_exact(stride.max(1)).take(n) {
        g.pos.push(f3(v, place));
        match at_of.get(&3) {
            Some(&(o, 6 | 7)) => g.nrm.push(normalize(f3(v, o))),
            Some(&(o, 10)) => g.nrm.push(normalize(std::array::from_fn(|k| v[o + k] as i8 as f32 / 127.0))),
            _ => {}
        }
        for (k, set) in [6, 7].into_iter().enumerate() {
            g.uv[k].extend(uv(v, set));
        }
        if let (Some(&(w, _)), Some(&(b, _))) = (at_of.get(&1), at_of.get(&2)) {
            g.skin.push((0..4).filter(|k| v[w + k] > 0).map(|k| (palette.get(v[b + k] as usize).map_or(v[b + k] as u16, |b| *b), v[w + k] as f32 / 255.0)).collect());
        }
    }
    Ok(g)
}

fn chunks(r: &Res, drawable: u64, bones: &[Bone]) -> Result<Vec<Chunk>> {
    let mut out = Vec::new();
    let mut triangles = 0;
    let models = r.ptr(drawable + 0x50)?;
    if models == 0 {
        return Ok(out);
    }
    for model in r.list(models)? {
        let (geometries, shader_of, binding) = (r.list(model + 8)?, r.ptr(model + 0x20)?, r.u32(model + 0x28)?);
        let (skinned, own) = (binding >> 8 & 0xff != 0, (binding >> 24) as usize);
        for (g, at) in geometries.into_iter().enumerate() {
            let shader = r.u16(shader_of + 2 * g as u64)? as usize;
            let read = geometry(r, at)?;
            triangles += read.idx.len() / 3;
            ensure!(triangles <= MOST_TRIANGLES, "more than {MOST_TRIANGLES} triangles");
            // the bone with the most weight; a car's triangles are on one each
            let bone_of = |v: u32| -> usize { read.skin.get(v as usize).map_or(own, |w| w.iter().fold((own, -1.0), |m, w| if w.1 > m.1 { (w.0 as usize, w.1) } else { m }).0) };
            let mut by: BTreeMap<usize, (Chunk, HashMap<u32, u32>)> = BTreeMap::new();
            for t in read.idx.chunks_exact(3) {
                let bone = if skinned { bone_of(t[0]) } else { own };
                let (c, seen) = by.entry(bone).or_insert_with(|| (Chunk { shader, bone, ..Chunk::default() }, HashMap::new()));
                for &i in t {
                    let k = *seen.entry(i).or_insert_with(|| {
                        let i = i as usize;
                        c.pos.push(read.pos[i]);
                        c.nrm.extend(read.nrm.get(i));
                        for k in 0..2 {
                            c.uv[k].extend(read.uv[k].get(i));
                        }
                        c.pos.len() as u32 - 1
                    });
                    c.idx.push(k);
                }
            }
            for (mut c, _) in by.into_values() {
                if c.nrm.len() != c.pos.len() {
                    c.nrm = smooth_normals(&c.pos, &c.idx);
                }
                // a model that isn't skinned is in the space of its bone
                out.push(if skinned { c } else { c.moved(bones.get(own).map_or(&IDENTITY, |b| &b.world)) });
            }
        }
    }
    Ok(out)
}

// ---- the car ----

/// The paint of the glTF, for looks: the converted car's is chosen in the game or its editor.
const PAINT: [u8; 3] = [200, 62, 62];
const CORNERS: [&str; 4] = ["LF", "RF", "LR", "RR"];

/// What a bone's triangles move with; None for what the game's car keeps of its own (hubs, brakes, suspension).
fn moves_with(bones: &[Bone], bone: usize) -> Option<String> {
    let mut at = Some(bone);
    for _ in 0..bones.len() {
        let Some(b) = at.and_then(|i| bones.get(i)) else { break };
        let n = b.name.as_str();
        let door = ["door_dside_f", "door_pside_f", "door_dside_r", "door_pside_r"].iter().position(|d| n.starts_with(d));
        if let Some(k) = door {
            return Some(format!("Door{}", CORNERS[k]));
        }
        if n.starts_with("bonnet") {
            return Some("Hood".into());
        }
        if n.starts_with("boot") {
            return Some("Trunk".into());
        }
        if let Some(corner) = n.strip_prefix("wheel_").and_then(|c| CORNERS.iter().find(|k| c.eq_ignore_ascii_case(k))) {
            return Some(format!("Wheel{corner}"));
        }
        if n.starts_with("steering") {
            return Some("SteeringWheel".into());
        }
        if ["hub_", "suspension_", "transmission_"].iter().any(|s| n.starts_with(s)) {
            return None;
        }
        at = b.parent;
    }
    Some("Body".into())
}

/// The extra a bone is of, `extra_3`: what GTA V puts on some of a car and leaves off others (roof racks, bars, spoilers).
fn extra_of(bones: &[Bone], bone: usize) -> Option<String> {
    std::iter::successors(Some(bone), |&b| bones.get(b)?.parent)
        .take(bones.len())
        .filter_map(|b| bones.get(b))
        .find(|b| b.name.strip_prefix("extra_").is_some_and(|n| n.parse::<u8>().is_ok()))
        .map(|b| b.name.clone())
}

fn on_lamp(bone: &str) -> bool {
    ["light", "indicator"].iter().any(|s| bone.contains(s)) && !["interior", "doorlight", "dashlight"].iter().any(|s| bone.starts_with(s))
}

/// What a shader looks like, or None when it isn't taken over: number plates, the pictures on glassy pieces that
/// badges are (tidy.rs makes shapes of those), and the glass has an inside of its own in this game. `along`: where its middle is between the rear (-1)
/// and the front (1) of the car.
fn look(s: &Shader, bone: &str, along: f32) -> Option<&'static str> {
    let is = |names: &[&str]| names.iter().any(|n| joaat(&format!("vehicle_{n}.sps")) == s.file);
    let has = |words: &[&str]| words.iter().any(|w| s.diffuse.contains(w) || s.specular.contains(w));
    let lamp = if along > 0.0 { "Headlight" } else { "Taillight" };
    if is(&["badges", "decal", "decal2", "licenseplate", "vehglass_inner", "vehglass_crack", "blurredrotor", "blurredrotor_emissive"]) {
        return None;
    }
    if (1..=9).any(|i| is(&[&format!("paint{i}"), &format!("paint{i}_enveff")])) {
        return Some("Paint");
    }
    // no car of this game but the police's has lights that flash: a siren's stay off, not lit with the headlights
    if bone.starts_with("siren") || is(&["lightsemissive_siren"]) {
        return Some(if s.blended || is(&["vehglass"]) { "Siren glass" } else { "Chrome" });
    }
    // strips of light round the lamps are often made as a dashboard's
    if is(&["dash_emissive", "dash_emissive_opaque"]) && along.abs() > 0.65 {
        return Some(lamp);
    }
    if is(&["lightsemissive"]) {
        // the lit signs of a dashboard are made of it too
        return Some(if on_lamp(bone) || along.abs() > 0.65 { lamp } else { "Plastic" });
    }
    if is(&["vehglass"]) || s.blended && !is(&["mesh", "mesh_enveff", "dash_emissive", "interior", "interior2", "cutout", "tire"]) {
        let window = bone.starts_with("window") || bone.starts_with("windscreen");
        return Some(if !window && (on_lamp(bone) || along.abs() > 0.65) { lamp } else { "Glass" });
    }
    Some(if is(&["tire"]) {
        if has(&["tire", "tyre"]) { "Tyre" } else { "Rim" }
    } else if has(&["chrome"]) {
        "Chrome"
    } else if has(&["alu", "metal", "steel", "acier", "mirror"]) {
        "Metal"
    } else if has(&["carpet"]) {
        "Carpet"
    } else if has(&["leather"]) {
        "Leather"
    } else if has(&["alcantara", "fabric", "cloth", "suede"]) {
        "Fabric"
    } else if has(&["wood"]) || is(&["interior", "interior2", "dash_emissive", "dash_emissive_opaque"]) {
        "Interior"
    } else if has(&["rubber", "tire", "tyre"]) {
        "Rubber"
    } else if has(&["carbon"]) {
        "Carbon"
    } else {
        "Plastic"
    })
}

/// Rims in the colour the pack paints them, and what is in the cabin's own colour (car_convert.rs knows it by this name).
const RIM_COAT: &str = "Rim coat";
pub(crate) const CABIN: &str = "Cabin own trim";

fn colour(look: &str, paint: [f32; 3]) -> [f32; 4] {
    match look {
        "Paint" | "Paint second" | RIM_COAT | CABIN => [paint[0], paint[1], paint[2], 1.0],
        "Glass" | "Siren glass" => [0.1, 0.12, 0.14, 0.45],
        "Headlight" => [0.85, 0.87, 0.9, 1.0],
        "Taillight" => [0.55, 0.02, 0.02, 1.0],
        _ => crate::forza::colour(look),
    }
}

/// The finish the converter has to give each look.
fn finish(look: &str) -> &'static str {
    match look {
        "Paint" | "Paint second" => "paint",
        "Glass" | "Siren glass" => "glass",
        "Headlight" => "headlight",
        "Taillight" => "taillight",
        "Metal" => "metal",
        "Chrome" => "chrome",
        "Leather" => "leather",
        "Fabric" => "fabric",
        "Carpet" => "carpet",
        "Interior" => "softtrim",
        "Rubber" => "rubber",
        "Tyre" | "Rim" | RIM_COAT => "wheel",
        CABIN => "cabin",
        _ => "plastic",
    }
}

/// A material's name: its look, and its texture where that doesn't make the converter think of something else.
pub(crate) fn material(part: &str, look: &str, texture: &str, number: usize) -> String {
    if texture.is_empty() || matches!(look, "Paint" | "Paint second" | "Glass" | "Siren glass" | "Tyre" | RIM_COAT | CABIN) {
        return look.to_owned();
    }
    let clean: String = texture.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' }).collect();
    let named = format!("{look} {}", clean.split_whitespace().collect::<Vec<_>>().join(" "));
    if names_say(part, &named) == finish(look) && !names_place(&clean) { named } else { format!("{look} {number}") }
}

/// The liveries of a car among its textures: `<car>_sign_1` and on.
fn signs(names: impl Iterator<Item = String>) -> Vec<String> {
    let mut v: Vec<String> = names.filter(|n| n.rsplit_once("_sign_").is_some_and(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))).collect();
    v.sort_by_key(|n| (n.len(), n.clone()));
    v.dedup();
    v
}

fn is_a(p: &Path, extension: &str) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

fn stem(p: &Path) -> String {
    p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// The cars of an unpacked pack: every `.yft` with wheels in a folder, or the one `.yft` that `path` is.
pub fn cars(path: &Path) -> Result<Value> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut folders = Vec::new();
    if path.is_dir() {
        folders.push((path.to_owned(), 0));
    } else {
        files.extend([path.to_owned(), path.with_extension("ytd")].into_iter().filter(|p| p.is_file()));
        ensure!(!files.is_empty(), "there is no file {}", path.display());
    }
    while let Some((f, deep)) = folders.pop() {
        for e in std::fs::read_dir(&f).with_context(|| format!("reading {}", f.display()))? {
            let e = e?;
            let kind = e.file_type()?;
            if kind.is_dir() && deep < 8 {
                folders.push((e.path(), deep + 1));
            } else if kind.is_file() {
                files.push(e.path());
            }
        }
    }
    files.sort();
    // two packs in one folder may each have a car of the same name
    let of = |p: &PathBuf| (stem(p), p.parent().map(Path::to_owned));
    let yfts: BTreeMap<(String, Option<PathBuf>), &PathBuf> = files.iter().filter(|p| is_a(p, "yft")).map(|p| (of(p), p)).collect();
    let ytds: BTreeMap<(String, Option<PathBuf>), &PathBuf> = files.iter().filter(|p| is_a(p, "ytd")).map(|p| (of(p), p)).collect();
    let mut out = Vec::new();
    for (key @ (name, folder), file) in &yfts {
        if name.strip_suffix("_hi").is_some_and(|n| yfts.contains_key(&(n.to_owned(), folder.clone()))) {
            continue;
        }
        let read = Res::read(file, 162, true).and_then(|r| skeleton(&r, r.ptr(r.ptr(BASE + 0x30)? + 0x18)?));
        // parts for a tuning shop are .yft files too: they have no wheels
        if read.as_ref().is_ok_and(|b| !b.iter().any(|b| b.name.starts_with("wheel_"))) {
            continue;
        }
        let liveries = ytds.get(key).and_then(|y| Res::read(y, 13, true).and_then(|r| textures(&r, BASE)).ok()).map(|t| signs(t.into_iter().map(|t| t.0)).len());
        out.push(json!({ "name": name, "file": file, "liveries": liveries.unwrap_or(0), "problem": read.err().map(|e| format!("{e:#}")) }));
    }
    Ok(json!({ "cars": out }))
}

/// Reads the car in `yft` (its `_hi` copy when that is beside it) and writes it to `out` (.glb). Pictures come from
/// the file itself and the `.ytd`s beside it. `livery`: the number of the one to print on its paint, from 1.
pub fn car(yft: &Path, livery: Option<usize>, out: &Path) -> Result<Value> {
    let name = stem(yft);
    let name = name.strip_suffix("_hi").unwrap_or(&name).to_owned();
    let folder = yft.parent().unwrap_or(Path::new(""));
    let fine = folder.join(format!("{name}_hi.yft"));
    let r = Res::read(if fine.is_file() { &fine } else { yft }, 162, false)?;

    let drawable = r.ptr(BASE + 0x30)?;
    ensure!(drawable != 0, "there is no model in it");
    let bones = skeleton(&r, r.ptr(drawable + 0x18)?).context("its skeleton")?;
    let group = r.ptr(drawable + 0x10)?;
    let mut shaders = shaders(&r, group).context("its materials")?;
    let mut skipped: Vec<String> = Vec::new();
    let mut all = chunks(&r, drawable, &bones).context("its meshes")?;
    all.extend(wheels(&r, &bones, &mut skipped)?);
    ensure!(!all.is_empty(), "there is nothing to see in it");

    // the pictures, by name: the file's own, the car's dictionary, then whatever else lies beside it
    let mut ytds: Vec<PathBuf> = std::fs::read_dir(folder).map(|d| d.flatten().map(|e| e.path()).filter(|p| is_a(p, "ytd")).collect()).unwrap_or_default();
    // a big pack has every car's dictionary in one folder, and other cars' aren't wanted
    let of_it = |p: &PathBuf| stem(p).trim_end_matches("+hi").trim_end_matches("_hi") == name;
    ytds.retain(|p| of_it(p) || !stem(p).ends_with("+hi") && !folder.join(format!("{}.yft", stem(p))).is_file());
    ytds.sort_by_key(|p| (!of_it(p), p.clone()));
    ytds.truncate(8);
    let mut books: Vec<Res> = Vec::new();
    let mut pictures: HashMap<String, (usize, u64)> = HashMap::new();
    let own = r.ptr(group + 8)?;
    if own != 0 {
        pictures.extend(textures(&r, own)?.into_iter().map(|(n, t)| (n, (usize::MAX, t))));
    }
    for p in &ytds {
        match Res::read(p, 13, false).and_then(|b| Ok((textures(&b, BASE)?, b))) {
            Ok((list, b)) => {
                for (n, t) in list {
                    pictures.entry(n).or_insert((books.len(), t));
                }
                books.push(b);
            }
            Err(e) => skipped.push(format!("{e:#}")),
        }
    }
    let open = |n: &str| pictures.get(n).map(|(b, t)| picture(books.get(*b).unwrap_or(&r), *t).with_context(|| format!("the picture {n}")));

    let liveries = signs(pictures.keys().cloned());
    let print: Option<Look> = match livery {
        None => None,
        Some(n) => {
            let sign = n.checked_sub(1).and_then(|i| liveries.get(i)).with_context(|| format!("it has {} liveries, and number {n} was asked for", liveries.len()))?;
            Some(look_of(open(sign).unwrap()?, 2048, true)?)
        }
    };
    let maker = tidy::colours(folder, &name);
    let own = |n: usize| maker.as_ref().and_then(|c| c.get(n)).copied();
    let screen = |c: [u8; 3]| c.map(|v| linear(v as f32 / 255.0));
    let [paint, second] = [0, 1].map(|n| screen(own(n).unwrap_or(PAINT)));
    let rims = own(3).map(screen);
    // the game's cabins are black: one of the car's own colour is where the pack has one that isn't
    let cabin = own(4).filter(|c| c.iter().any(|v| *v >= 0x40)).map(screen);
    // a car of this game has one colour of paint: a second one that is all but black goes as black trim
    let dark = maker.as_ref().is_some_and(|c| c[0] != c[1] && c[1].iter().all(|v| *v < 0x40));

    let body = bbox(all.iter().flat_map(|c| c.pos.iter())).context("there is nothing to see in it")?;
    let (middle, reach) = ((body.0[1] + body.1[1]) / 2.0, ((body.1[1] - body.0[1]) / 2.0).max(1e-3));
    let tidied = tidy(&mut all, &shaders, &bones, print.is_some());
    // the parts of its tuning kit; one of them is on the car where that has no bonnet without
    let beside = |m: &str| m != name && folder.join(format!("{m}.yft")).is_file();
    let mut kit = Vec::new();
    for p in kit::parts(&kit::metas(folder, "carvariations"), &kit::metas(folder, "carcols"), &name, beside) {
        match kit::chunks_of(folder, &p, &bones, &mut shaders) {
            Ok(of) if of.is_empty() => {}
            Ok(of) => kit.push((p, of)),
            Err(e) => skipped.push(format!("{}: {e:#}", p.label)),
        }
    }
    let bonnet = bones.iter().position(|b| b.name == "bonnet");
    if bonnet.is_some_and(|b| all.iter().all(|c| c.bone != b)) {
        if let Some(i) = kit.iter().position(|(p, _)| p.kind == "bonnet") {
            let mut on = kit.remove(i).1;
            on.iter_mut().for_each(|c| c.bone = bonnet.unwrap());
            all.extend(on);
        }
    }
    // what goes for a part of the kit is a piece of its own
    let hides: Vec<String> = kit.iter().flat_map(|k| k.0.hides.iter().cloned()).collect();
    let unit = |bone: usize| extra_of(&bones, bone).or_else(|| kit::hidden_with(&bones, bone, &hides));
    let upgrades: Vec<Value> = kit.iter().enumerate().map(|(n, (p, _))| {
        let takes: std::collections::BTreeSet<String> = all.iter().filter(|c| kit::hidden_with(&bones, c.bone, &p.hides).is_some()).filter_map(|c| unit(c.bone)).collect();
        json!({ "n": n, "kind": p.kind, "slot": p.slot, "id": n, "label": p.label, "takes": takes, "original": false, "modified": false })
    }).collect();
    let kinds: Vec<&'static str> = kit.iter().map(|k| k.0.kind).collect();
    all.extend(kit.into_iter().enumerate().flat_map(|(n, (_, of))| of.into_iter().map(move |c| Chunk { kit: Some(n), ..c })));
    // with no livery asked for, the picture its paint is drawn with is one where it is a design
    let own_print = if print.is_some() {
        None
    } else {
        let mut drawn: BTreeMap<&str, Vec<&Chunk>> = BTreeMap::new();
        for c in all.iter().filter(|c| c.kit.is_none()) {
            let on = shaders.get(c.shader).filter(|s| !s.diffuse.is_empty() && look(s, "", 0.0) == Some("Paint"));
            if let Some(s) = on.filter(|_| moves_with(&bones, c.bone).is_some_and(|p| !p.starts_with("Wheel"))) {
                drawn.entry(&s.diffuse).or_default().push(c);
            }
        }
        let designs = drawn.iter().filter_map(|(n, chunks)| {
            let p = open(n)?.ok()?;
            let (area, is) = design::is_one(chunks.iter().copied(), &p);
            is.then_some((area, *n, p))
        });
        designs.max_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, n, (w, h, mut rgba))| {
            // the paint's colour is under it, and what else the picture says beside its colours isn't how solid it is
            for p in rgba.chunks_exact_mut(4) {
                for k in 0..3 {
                    p[k] = screen_byte(linear(p[k] as f32 / 255.0) * paint[k]);
                }
                p[3] = 255;
            }
            look_of((w, h, rgba), 2048, true).map(|l| (n.to_owned(), l))
        }).transpose()?
    };
    // the second layer of old paint: rust and scratches, see-through elsewhere
    let mut wear: HashMap<&str, Option<Look>> = HashMap::new();
    let mut seen: HashMap<String, Option<Look>> = HashMap::new();
    // by part, material and texture: some materials of one name have several
    let mut groups: BTreeMap<(String, String, &str), Group> = BTreeMap::new();
    let (mut left_out, mut missing) = (0usize, Vec::new());
    let mut plates: Vec<Shine> = Vec::new();
    let mut raw: HashMap<&str, Option<Pixels>> = HashMap::new();
    let mut badges: Vec<(String, Option<String>, [Chunk; 2])> = Vec::new();
    for c in &all {
        let Some(b) = bbox(c.pos.iter()) else { continue };
        let along = ((b.0[1] + b.1[1]) / 2.0 - middle) / reach;
        let bone = bones.get(c.bone).map_or("", |b| b.name.as_str());
        if c.kit.is_none() && shaders.get(c.shader).is_some_and(|s| s.file == joaat("vehicle_licenseplate.sps")) {
            let pos: Vec<[f32; 3]> = c.pos.iter().map(|v| [-v[0], -v[1], v[2]]).collect();
            plates.extend(shine::plate(&pos, &c.idx).filter(|p| plates.iter().all(|o| o.at[1] * p.at[1] < 0.0)));
        }
        if let Some(s) = shaders.get(c.shader).filter(|s| ["badges", "decal", "decal2"].iter().any(|n| s.file == joaat(&format!("vehicle_{n}.sps")))) {
            if c.kit.is_some() {
                continue;
            }
            if let (Some(part), Some(picture)) = (moves_with(&bones, c.bone).filter(|p| !p.starts_with("Wheel")), raw.entry(&s.diffuse).or_insert_with(|| open(&s.diffuse).and_then(Result::ok)).as_ref()) {
                if !bone.starts_with("wind") {
                    for p in c.pieces().iter().filter(|p| tidy::worth_it(p)) {
                        badges.push((part.clone(), unit(c.bone), tidy::badge(p, picture)));
                    }
                }
                continue;
            }
        }
        let (Some(part), Some((s, mut look))) = (moves_with(&bones, c.bone), shaders.get(c.shader).and_then(|s| Some((s, look(s, bone, along)?)))) else {
            left_out += c.idx.len() / 3;
            continue;
        };
        let part = if c.front_seat && part == "Body" { "SeatFront".into() } else { part };
        if c.stray {
            let shiny = ["chrome", "alu", "metal"].iter().any(|w| s.diffuse.contains(w) || s.specular.contains(w));
            look = if shiny { "Chrome" } else { "Plastic" };
        } else if part.starts_with("Wheel") && look != "Tyre" {
            look = if s.slot == Some(4) && rims.is_some() { RIM_COAT } else { "Rim" };
        } else if look == "Paint" && s.slot == Some(2) {
            look = if dark { "Plastic" } else { "Paint second" };
        } else if cabin.is_some() && matches!(look, "Interior" | "Leather" | "Fabric" | "Carpet" | "Plastic") && (s.slot == Some(6) || s.slot == Some(7) && own(5) == own(4)) {
            look = CABIN;
        }
        // an extra is a part of its own, to take off or to put into a shop's slot; so is what goes for a part of the tuning kit
        let own_piece = unit(c.bone).filter(|_| c.kit.is_none() && !part.starts_with("Wheel"));
        let home = c.kit.map(|n| format!("{part} kit {n}")).or_else(|| own_piece.as_ref().map(|e| format!("{part} {e}"))).unwrap_or_else(|| part.clone());
        let tag = c.kit.map(|n| Tag::Upgrade(n, kinds[n].into())).or_else(|| own_piece.map(|e| Tag::Unit(e, false)));
        // a glTF's front faces +z, which is -y here
        let turn = |v: &[f32; 3]| [-v[0], -v[1], v[2]];
        // `out`: how far above the surface, in metres
        let add = |g: &mut Group, uv: &[[f32; 2]], out: f32| {
            let base = g.pos.len() as u32;
            g.pos.extend(c.pos.iter().zip(&c.nrm).map(|(p, n)| turn(&std::array::from_fn(|k| p[k] + n[k] * out))));
            g.nrm.extend(c.nrm.iter().map(turn));
            g.idx.extend(c.idx.iter().map(|i| i + base));
            if let Some(to) = g.uv.as_mut() {
                to.extend((0..c.pos.len()).map(|i| uv.get(i).copied().unwrap_or_default()));
            }
        };
        let signed = print.as_ref().filter(|_| look == "Paint" && s.second.contains("_sign_")).map(|p| (p, &c.uv[1]));
        let own = own_print.as_ref().filter(|(n, _)| look.starts_with("Paint") && *n == s.diffuse).map(|(_, p)| (p, &c.uv[0]));
        if let Some((p, uv)) = signed.or(own).filter(|(_, uv)| uv.len() == c.pos.len()) {
            let g = groups.entry((home.clone(), "Livery".into(), "")).or_insert_with(|| {
                let mut g = Group::new(part.clone(), Some("Livery".into()), [p.colour[0], p.colour[1], p.colour[2], 1.0]);
                (g.uv, g.picture, g.tag) = (Some(Vec::new()), p.picture.clone(), tag.clone());
                g
            });
            // over the paint, which shows where the livery is see-through and on the models for far away
            add(g, uv, 0.001);
        }
        if look.starts_with("Paint") && print.is_none() && own_print.is_none() && !s.second.is_empty() && !s.second.contains("_sign_") && c.uv[1].len() == c.pos.len() {
            let layer = wear.entry(&s.second).or_insert_with(|| open(&s.second).and_then(Result::ok).filter(|p| design::is_wear(p)).and_then(|p| look_of(p, 1024, true).ok()));
            if let Some(l) = layer {
                let g = groups.entry((home.clone(), "Livery".into(), &s.second)).or_insert_with(|| {
                    let mut g = Group::new(part.clone(), Some("Livery".into()), [l.colour[0], l.colour[1], l.colour[2], 1.0]);
                    (g.uv, g.picture, g.tag) = (Some(Vec::new()), l.picture.clone(), tag.clone());
                    g
                });
                add(g, &c.uv[1], 0.001);
            }
        }
        let drawn = if matches!(look, "Paint" | "Paint second" | "Glass" | "Siren glass" | RIM_COAT | CABIN) || s.diffuse.is_empty() {
            &None
        } else {
            seen.entry(s.diffuse.clone()).or_insert_with(|| match open(&s.diffuse) {
                Some(p) => p.and_then(|p| look_of(p, 1024, false)).map_err(|e| skipped.push(format!("{e:#}"))).ok(),
                None => {
                    missing.push(s.diffuse.clone());
                    None
                }
            })
        };
        let name = material(&part, look, &s.diffuse, c.shader);
        let g = groups.entry((home, name.clone(), if drawn.is_some() { &s.diffuse } else { "" })).or_insert_with(|| {
            let mut g = Group::new(part.clone(), Some(name.clone()), colour(
                look,
                match look {
                    "Paint second" => second,
                    RIM_COAT => rims.unwrap_or(paint),
                    CABIN => cabin.unwrap_or(paint),
                    _ => paint,
                },
            ));
            if let Some(l) = drawn {
                g.rgba = [l.colour[0], l.colour[1], l.colour[2], 1.0];
                (g.uv, g.picture) = (l.picture.as_ref().map(|_| Vec::new()), l.picture.clone());
            }
            g.tag = tag;
            g
        });
        add(g, &c.uv[0], 0.0);
    }
    // the biggest badges first
    badges.sort_by_key(|(_, _, b)| std::cmp::Reverse(bbox(b.iter().flat_map(|c| &c.pos)).map_or(0, |b| (0..3).map(|k| ((b.1[k] - b.0[k]) * 1e4) as i64).max().unwrap_or(0))));
    let mut lettering = 0;
    for (part, own_piece, both) in badges {
        let more = both.iter().map(|c| c.idx.len() / 3).sum::<usize>();
        if lettering + more > MOST_LETTERING {
            left_out += more;
            continue;
        }
        lettering += more;
        for (c, look) in both.iter().zip(["Chrome", "Plastic"]).filter(|(c, _)| !c.idx.is_empty()) {
            let name = format!("{look} lettering");
            // what is stuck on an extra comes off with it
            let home = own_piece.as_ref().map_or_else(|| part.clone(), |e| format!("{part} {e}"));
            let g = groups.entry((home, name.clone(), "")).or_insert_with(|| {
                let mut g = Group::new(part.clone(), Some(name), colour(look, paint));
                g.tag = own_piece.clone().map(|e| Tag::Unit(e, false));
                g
            });
            let base = g.pos.len() as u32;
            // a hair above what it is stuck on
            g.pos.extend(c.pos.iter().zip(&c.nrm).map(|(p, n)| { let p: [f32; 3] = std::array::from_fn(|k| p[k] + n[k] * 0.0006); [-p[0], -p[1], p[2]] }));
            g.nrm.extend(c.nrm.iter().map(|v| [-v[0], -v[1], v[2]]));
            g.idx.extend(c.idx.iter().map(|i| i + base));
        }
    }
    let mut groups: Vec<Group> = groups.into_values().collect();
    off_the_ground(&mut groups);
    groups.retain(|g| !g.idx.is_empty());
    ensure!(!groups.is_empty(), "nothing of the car could be read");
    // a part of the kit has the detail of one part
    let mut totals: HashMap<usize, usize> = HashMap::new();
    let of_kit = |g: &Group| if let Some(Tag::Upgrade(n, _)) = &g.tag { Some(*n) } else { None };
    groups.iter().for_each(|g| if let Some(n) = of_kit(g) { *totals.entry(n).or_default() += g.idx.len() / 3 });
    for g in groups.iter_mut().filter(|g| g.uv.is_none()) {
        let Some(total) = of_kit(g).map(|n| totals[&n]).filter(|t| *t > kit::MOST_TRIANGLES) else { continue };
        let (keep, idx) = crate::parts::lighten_shaded(&g.pos, &g.nrm, &g.idx, (g.idx.len() / 3 * kit::MOST_TRIANGLES / total).max(60), usize::MAX, usize::MAX);
        (g.pos, g.nrm) = (keep.iter().map(|&v| g.pos[v]).collect(), crate::parts::thinned_normals(&g.pos, &g.nrm, &keep, &idx));
        g.idx = idx;
    }
    // where its lamps shine from: the game hangs its lights on bones, as this one does
    let lights: Vec<Shine> = bones
        .iter()
        .filter_map(|b| {
            let kind = shine::gta_lamp(&b.name)?;
            let at = b.world[3];
            let to = if kind == "platelight" { [0.0, 0.0, -1.0] } else if matches!(kind, "overheat" | "engine") { [0.0, 0.0, 1.0] } else if kind == "exhaust" { [0.0, -1.0, 0.0] } else { [0.0, if at[1] > middle { 1.0 } else { -1.0 }, 0.0] };
            // as the meshes: a glTF's front faces +z, which is -y here
            Some(Shine { kind: kind.into(), at: [-at[0], -at[1], at[2]], to: [0.0, -to[1], to[2]], colour: None, count: 1 })
        })
        .chain(plates)
        .collect();
    let told = if upgrades.is_empty() { Value::Null } else { json!({ "upgrades": upgrades }) };
    write_glb_lit(out, &groups, &lights, told, "Vice City Studio (a GTA V car)")?;
    missing.sort();
    Ok(json!({
        "file": out,
        "name": name,
        "triangles": groups.iter().map(|g| g.idx.len() / 3).sum::<usize>(),
        "leftOut": left_out,
        "lettering": lettering,
        "tidied": tidied,
        "colours": maker.map(|c| c.iter().map(|c| format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])).collect::<Vec<_>>()),
        "liveries": liveries,
        "kit": upgrades,
        "design": own_print.as_ref().map(|p| &p.0),
        "lights": lights,
        "wheels": CORNERS.iter().filter(|c| groups.iter().any(|g| g.name == format!("Wheel{c}"))).count(),
        // textures of the base game, which a pack leaves to it
        "missing": missing,
        "skipped": skipped,
        "parts": groups.iter().map(|g| json!({ "part": g.name, "look": g.material, "triangles": g.idx.len() / 3 })).collect::<Vec<_>>(),
    }))
}

/// Triangles of badges and lettering a car gets at most.
const MOST_LETTERING: usize = 24_000;

/// Puts right what a GTA V car's meshes have that this game's don't (tidy.rs), before each gets its look. `livery`: one is
/// printed on it, so the skin that carries it stays. Says what was done.
fn tidy(all: &mut Vec<Chunk>, shaders: &[Shader], bones: &[Bone], livery: bool) -> Value {
    let of = |s: usize, names: &[&str]| shaders.get(s).is_some_and(|s| names.iter().any(|n| joaat(&format!("vehicle_{n}.sps")) == s.file));
    let paint = |s: usize| shaders.get(s).is_some_and(|s| look(s, "", 0.0) == Some("Paint"));
    let carries = |s: usize| paint(s) && shaders[s].second.contains("_sign_");
    let bone = |c: &Chunk| bones.get(c.bone).map_or("", |b| b.name.as_str());
    let on_wheel = |c: &Chunk| moves_with(bones, c.bone).is_some_and(|p| p.starts_with("Wheel"));

    // what is looked at piece by piece
    let steers = all.iter().filter(|c| bone(c).starts_with("steering")).flat_map(|c| &c.pos);
    let right = bbox(steers).is_some_and(|b| (b.0[0] + b.1[0]) / 2.0 > 0.08);
    let panes = all.iter().filter(|c| of(c.shader, &["vehglass"]) && (bone(c).starts_with("window") || bone(c).starts_with("windscreen")));
    let cabin = bbox(panes.flat_map(|c| &c.pos)).filter(|_| right);
    let plain = (!livery && all.iter().any(|c| carries(c.shader))).then(|| tidy::Near::new(all.iter().filter(|c| paint(c.shader) && !carries(c.shader))));
    // between the two rows
    let row = |n: &str| bones.iter().filter(|b| b.name.starts_with("seat_") && b.name.ends_with(n)).map(|b| b.world[3][1]).reduce(f32::max);
    let middle = row("_f").map(|f| row("_r").map_or(f - 0.55, |r| (f + r) / 2.0));
    let (mut grown, mut turned, mut skins, mut strays) = (0, 0, 0, 0);
    let mut out: Vec<Chunk> = Vec::with_capacity(all.len());
    for c in std::mem::take(all) {
        let siren = bone(&c).starts_with("siren");
        let tyre = of(c.shader, &["tire"]) && !on_wheel(&c);
        let inside = cabin.is_some() && !paint(c.shader) && !of(c.shader, &["vehglass", "vehglass_inner", "vehglass_crack", "licenseplate"]) && matches!(moves_with(bones, c.bone).as_deref(), Some("Body" | "SteeringWheel"));
        let skin = plain.is_some() && carries(c.shader);
        let seat = middle.filter(|_| bone(&c).starts_with("seat"));
        if !(siren || tyre || inside || skin || seat.is_some()) {
            out.push(c);
            continue;
        }
        let mut rest = Chunk { shader: c.shader, bone: c.bone, ..Chunk::default() };
        for mut p in c.pieces() {
            if siren {
                grown += usize::from(tidy::grow(&mut p));
            }
            if skin && plain.as_ref().is_some_and(|n| n.under(&p)) {
                skins += p.idx.len() / 3;
                continue;
            }
            if let (true, Some(g), Some(b)) = (inside, cabin, bbox(p.pos.iter())) {
                // from the pedals under the windscreen to the rear window, up to the roof
                if b.0[0] > g.0[0] && b.1[0] < g.1[0] && b.0[1] > g.0[1] && b.1[1] < g.1[1] + 0.25 && b.1[2] < g.1[2] + 0.03 {
                    let written = shaders.get(p.shader).is_some_and(|s| tidy::written(s.file));
                    tidy::mirror(&mut p, written);
                    turned += p.idx.len() / 3;
                }
            }
            // the front seats go where the driver of this game's car sits
            if let (Some(y), Some(b)) = (seat, bbox(p.pos.iter())) && b.0[1] + b.1[1] > 2.0 * y {
                p.front_seat = true;
                out.push(p);
                continue;
            }
            // the shader of tyres is also what is matt or shiny black elsewhere
            if tyre && !round_at_a_wheel(&p, bones) {
                strays += p.idx.len() / 3;
                p.stray = true;
                out.push(p);
                continue;
            }
            let base = rest.pos.len() as u32;
            rest.idx.extend(p.idx.iter().map(|i| i + base));
            rest.pos.extend(p.pos);
            rest.nrm.extend(p.nrm);
            for (to, from) in rest.uv.iter_mut().zip(p.uv) {
                to.extend(from);
            }
        }
        if !rest.idx.is_empty() {
            out.push(rest);
        }
    }
    *all = out;
    json!({ "sirensGrown": grown, "drivenFrom": if right { "right" } else { "left" }, "cabinMoved": turned, "liverySkin": skins, "blackTrim": strays })
}

/// Whether a piece is a wheel's: as high as it is long, with a wheel's middle for its own.
fn round_at_a_wheel(c: &Chunk, bones: &[Bone]) -> bool {
    let Some(b) = bbox(c.pos.iter()) else { return false };
    let (long, high) = (b.1[1] - b.0[1], b.1[2] - b.0[2]);
    let mid = [1, 2].map(|k| (b.0[k] + b.1[k]) / 2.0);
    high > 0.1 && (0.8..1.25).contains(&(long / high)) && bones.iter().any(|w| w.name.starts_with("wheel_") && (w.world[3][1] - mid[0]).hypot(w.world[3][2] - mid[1]) < 0.06)
}

/// The four wheels. They are models of their own, and one is often drawn at all four corners, turned round on the
/// other side.
fn wheels(r: &Res, bones: &[Bone], skipped: &mut Vec<String>) -> Result<Vec<Chunk>> {
    let places: Vec<Option<usize>> = CORNERS.iter().map(|c| bones.iter().position(|b| b.name == format!("wheel_{}", c.to_lowercase()))).collect();
    let mut models: [Option<u64>; 4] = [None; 4];
    let physics = r.ptr(BASE + 0xF0)?;
    let level = if physics == 0 { 0 } else { r.ptr(physics + 0x10)? };
    let children = if level == 0 { 0 } else { r.ptr(level + 0xD0)? };
    let count = if children == 0 { 0 } else { r.u8(level + 0x11E)? as u64 };
    for i in 0..count {
        let c = r.ptr(children + 8 * i)?;
        let (tag, d) = (r.u16(c + 0x12)?, r.ptr(c + 0xA0)?);
        let corner = (0..4).find(|&k| places[k].is_some_and(|b| bones[b].tag == tag));
        if let Some(k) = corner.filter(|_| d != 0) {
            match chunks(r, d, &[]) {
                Ok(v) if !v.is_empty() => models[k] = Some(d),
                Ok(_) => {}
                Err(e) => skipped.push(format!("a wheel: {e:#}")),
            }
        }
    }
    let mut out = Vec::new();
    for k in 0..4 {
        let Some(bone) = places[k] else { continue };
        // its own, the one across, then the front ones
        let Some((from, d)) = [k, k ^ 1, k & 1, k & 1 ^ 1].into_iter().find_map(|f| Some((f, models[f]?))) else { continue };
        let half_turn = [[-1.0, 0.0, 0.0, 0.0], [0.0, -1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        let m = if (from ^ k) & 1 == 1 { mul(&bones[bone].world, &half_turn) } else { bones[bone].world };
        out.extend(chunks(r, d, &[])?.into_iter().map(|c| Chunk { bone, ..c }.moved(&m)));
    }
    Ok(out)
}

/// Takes out what lies flat on the ground the tyres stand on: the light some cars throw there with a door open, a picture that game shows
/// by itself then.
fn off_the_ground(groups: &mut [Group]) {
    let low = |g: &Group| g.pos.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
    let ground = groups.iter().filter(|g| g.name.starts_with("Wheel")).map(low).fold(f32::MAX, f32::min);
    if ground == f32::MAX {
        return;
    }
    for g in groups.iter_mut().filter(|g| !g.name.starts_with("Wheel")) {
        g.idx = g.idx.chunks_exact(3).filter(|t| t.iter().any(|&i| g.pos[i as usize][2] > ground + 0.03)).flatten().copied().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shader(file: &str, diffuse: &str, specular: &str, blended: bool) -> Shader {
        Shader { file: joaat(&format!("{file}.sps")), blended, diffuse: diffuse.into(), bump: String::new(), specular: specular.into(), second: String::new(), slot: None }
    }

    #[test]
    fn light_on_the_ground_is_no_part() {
        let of = |part: &str, z: [f32; 3]| {
            let mut g = Group::new(part.into(), None, [1.0; 4]);
            (g.pos, g.nrm, g.idx) = (vec![[0.0, 0.0, z[0]], [1.0, 0.0, z[1]], [0.0, 1.0, z[2]]], vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2]);
            g
        };
        // a wheel, light on the ground, a sill, a skirt that comes down to it
        let mut all = [of("WheelLF", [-0.3, 0.3, 0.3]), of("DoorLF", [-0.29; 3]), of("Body", [-0.1; 3]), of("Body", [-0.29, -0.1, -0.1])];
        off_the_ground(&mut all);
        assert_eq!(all.map(|g| g.idx.len()), [3, 0, 3, 3]);
    }

    #[test]
    fn shaders_tell_looks() {
        let of = |f: &str, d: &str, s: &str, b: bool, bone: &str, along: f32| look(&shader(f, d, s, b), bone, along);
        assert_eq!(of("vehicle_paint3", "vehicle_generic_smallspecmap", "", false, "bodyshell", 0.0), Some("Paint"));
        assert_eq!(of("vehicle_vehglass", "glasssign", "", true, "windscreen", 0.3), Some("Glass"));
        assert_eq!(of("vehicle_vehglass", "redlight_glass", "", true, "misc_c", -0.9), Some("Taillight"));
        assert_eq!(of("vehicle_vehglass_inner", "gls_interior", "", true, "windscreen", 0.3), None);
        assert_eq!(of("vehicle_lightsemissive", "symbols", "", true, "steeringwheel", 0.1), Some("Plastic"));
        assert_eq!(of("vehicle_lightsemissive", "lightss", "", true, "headlight_l", 0.6), Some("Headlight"));
        assert_eq!(of("vehicle_mesh", "black3", "chrome_s", false, "bumper_f", 0.9), Some("Chrome"));
        assert_eq!(of("vehicle_mesh", "leather_dot1", "leather_specs", false, "seat", 0.0), Some("Leather"));
        assert_eq!(of("vehicle_tire", "tire_diff", "tire-s", false, "wheel_lf", 0.7), Some("Tyre"));
        assert_eq!(of("vehicle_badges", "rol_badge", "", true, "boot", -0.9), None);
        assert_eq!(of("vehicle_dash_emissive", "drl", "", true, "bodyshell", 0.9), Some("Headlight"));
        assert_eq!(of("vehicle_dash_emissive", "dials", "", true, "bodyshell", 0.2), Some("Interior"));
        assert_eq!(of("vehicle_lightsemissive", "blue", "", true, "siren3", 0.0), Some("Siren glass"));
        assert_eq!(of("some_shader_of_a_mod", "", "", false, "bodyshell", 0.0), Some("Plastic"));
    }

    /// A material keeps its texture's name only where the converter then still gives it the finish it should have.
    #[test]
    fn names_dont_mislead_the_converter() {
        assert_eq!(material("Body", "Metal", "black3", 1), "Metal black3");
        assert_eq!(material("Body", "Plastic", "doorjambs_a_ao", 7), "Plastic 7");
        for part in ["Body", "Hood", "Trunk", "DoorLF"] {
            for look in ["Paint", "Paint second", "Glass", "Siren glass", "Headlight", "Taillight", "Metal", "Chrome", "Leather", "Fabric", "Carpet", "Interior", "Rubber", "Carbon", "Plastic"] {
                for texture in ["", "brake_disk_d", "doorjambs_a_ao", "lights_n", "rear_a_ao", "red glass", "chrome_s", "black3", "paint", "tyre"] {
                    let n = material(part, look, texture, 7);
                    assert_eq!(names_say(part, &n), finish(look), "{part}, {n}");
                }
            }
        }
        assert_eq!([names_say("WheelLF", "Tyre"), names_say("WheelRR", "Rim")], ["wheel"; 2]);
    }

    #[test]
    fn parts_go_by_their_bones() {
        let b = |name: &str, parent: Option<usize>| Bone { name: name.into(), parent, tag: 0, world: IDENTITY };
        let bones = [b("chassis", None), b("door_pside_f", Some(0)), b("window_rf", Some(1)), b("bonnet", Some(0)), b("boot", Some(0)), b("hub_lf", Some(0)), b("wheel_lr", Some(0)), b("door_dside_r", Some(0))];
        let of = |i| moves_with(&bones, i);
        assert_eq!([of(0), of(2), of(3), of(4)], ["Body", "DoorRF", "Hood", "Trunk"].map(|s| Some(s.to_owned())));
        assert_eq!([of(5), of(6), of(7), of(99)], [None, Some("WheelLR".to_owned()), Some("DoorLR".to_owned()), Some("Body".to_owned())]);
    }

    #[test]
    fn other_files_are_refused() {
        let no = |b: &[u8]| format!("{:#}", Res::parse(b, 162, false).err().unwrap());
        assert!(no(b"FXAP0000000000000000").contains("locked"));
        assert!(no(b"RPF70000000000000000").contains("isn't a model"));
        let head = |v: u32, flags: u32| [b"RSC7".to_vec(), v.to_le_bytes().to_vec(), flags.to_le_bytes().to_vec(), vec![0; 12]].concat();
        assert!(no(&head(171, 1 << 17)).contains("version 171"));
        assert!(no(&head(162, 0x7f << 17 | 15)).contains("asks for"));
        assert!(Res::parse(&head(162, 1 << 17), 162, false).is_err());
        assert_eq!(pages(1 << 17), 0x200 << 4);
        assert_eq!(signs(["a_sign_10", "a_sign_2", "a_signal_1", "design_x", "a_sign_"].map(String::from).into_iter()), ["a_sign_2", "a_sign_10"]);
    }

    /// A right-hand-drive car's dials go to the left and its mirror stays; what is black in the shader of tyres is no tyre.
    #[test]
    fn cars_are_tidied() {
        let bone = |name: &str, at: [f32; 3]| Bone { name: name.into(), parent: None, tag: 0, world: [IDENTITY[0], IDENTITY[1], IDENTITY[2], [at[0], at[1], at[2], 1.0]] };
        let bones = [bone("chassis", [0.0; 3]), bone("steeringwheel", [0.0; 3]), bone("windscreen", [0.0; 3]), bone("wheel_lf", [-0.8, 1.4, 0.3])];
        let shaders = [shader("vehicle_vehglass", "", "", true), shader("vehicle_mesh", "", "", false), shader("vehicle_dash_emissive", "", "", true), shader("vehicle_tire", "black", "", false)];
        let piece = |shader: usize, bone: usize, lo: [f32; 3], hi: [f32; 3]| Chunk {
            shader, bone,
            pos: vec![lo, [hi[0], lo[1], hi[2]], hi],
            nrm: vec![[0.0, 0.0, 1.0]; 3],
            uv: [vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], vec![]],
            idx: vec![0, 1, 2],
            ..Chunk::default()
        };
        let mut all = vec![
            piece(0, 2, [-0.6, -1.0, 0.6], [0.6, 0.9, 1.2]),
            piece(1, 1, [0.2, 0.4, 0.5], [0.5, 0.5, 0.8]),
            piece(2, 0, [0.25, 0.6, 0.6], [0.45, 0.65, 0.7]),
            piece(1, 0, [0.8, 0.5, 0.7], [1.0, 0.6, 0.9]),
            piece(3, 0, [-0.2, -2.0, 0.1], [0.2, -1.9, 0.2]),
            piece(3, 0, [-0.9, 1.1, 0.0], [-0.7, 1.7, 0.6]),
        ];
        let told = tidy(&mut all, &shaders, &bones, false);
        assert_eq!((told["drivenFrom"].as_str(), told["cabinMoved"].as_u64(), told["blackTrim"].as_u64()), (Some("right"), Some(2), Some(1)), "{told}");
        let x: Vec<f32> = all.iter().map(|c| c.pos[0][0]).collect();
        assert_eq!(x, [-0.6, -0.2, -0.25, 0.8, -0.2, -0.9]);
        assert_eq!(all.iter().map(|c| c.stray).collect::<Vec<_>>(), [false, false, false, false, true, false]);
        // its writing still reads from left to right
        assert_eq!((all[2].uv[0][0][0], all[1].uv[0][0][0]), (1.0, 0.0));
    }

    /// One triangle on two bones' worth of palette, and one broken index.
    #[test]
    fn a_model_is_read() {
        let mut d = vec![0u8; 0x1000];
        let mut put = |at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        let p = |at: u64| (BASE + at).to_le_bytes();
        put(0x50, &p(0x100)); // drawable at 0: its models
        put(0x100, &p(0x110));
        put(0x108, &1u16.to_le_bytes());
        put(0x110, &p(0x200)); // the model
        put(0x208, &p(0x240));
        put(0x210, &1u16.to_le_bytes());
        put(0x220, &p(0x250));
        put(0x228, &0x100u32.to_le_bytes()); // skinned
        put(0x240, &p(0x300)); // its geometry
        put(0x250, &3u16.to_le_bytes()); // its shader
        put(0x318, &p(0x400));
        put(0x338, &p(0x480));
        put(0x368, &p(0x4c0));
        put(0x372, &2u16.to_le_bytes());
        put(0x4c0, &[5, 0, 9, 0]); // its bones
        put(0x408, &28u16.to_le_bytes());
        put(0x410, &p(0x600));
        put(0x418, &3u32.to_le_bytes());
        put(0x430, &p(0x440));
        put(0x440, &0b1000111u32.to_le_bytes()); // place, weights, bones, UVs
        put(0x448, &(6u64 | 9 << 4 | 8 << 8 | 5 << 24).to_le_bytes());
        put(0x488, &3u32.to_le_bytes());
        put(0x490, &p(0x4d0));
        put(0x4d0, &[0, 0, 1, 0, 2, 0]);
        for (i, v) in [[0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].iter().enumerate() {
            let at = 0x600 + 28 * i;
            v.iter().enumerate().for_each(|(k, v)| put(at + 4 * k, &v.to_le_bytes()));
            put(at + 12, &[0, 255, 0, 0, 0, 1, 0, 0]);
            put(at + 20, &0.25f32.to_le_bytes());
            put(at + 24, &(i as f32).to_le_bytes());
        }
        let mut r = Res { system: d.len(), data: d };
        let c = chunks(&r, BASE, &[]).unwrap();
        assert_eq!((c.len(), c[0].bone, c[0].shader, &c[0].idx), (1, 9, 3, &vec![0, 1, 2]));
        assert_eq!((c[0].pos[1], c[0].nrm[2], c[0].uv[0][2]), ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.25, 2.0]));
        r.data[0x4d4] = 3;
        assert!(chunks(&r, BASE, &[]).is_err());
        r.data[0x4d4] = 2;
        r.data[0x41b] = 0x7f;
        assert!(chunks(&r, BASE, &[]).is_err());
    }
}
