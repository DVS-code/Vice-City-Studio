//! Same-length geometry edits of a decoded model resource (`.zdr`, `.zdd`, `.zft`).
//!
//! The layouts are vicerpf's (docs/FORMAT.md, "Models"; src/model.rs; MIT, Copyright (c) 2026 Ethan Aldrich): a
//! drawable has its high-detail model list at +0x50, a model its geometries at +0x08 (count +0x36), a geometry its
//! vertex buffer at +0x08, whose data (+0x18, physical block) starts with a header and whose declaration (+0x40)
//! gives each stream's offset (+0x00), size (+0xD0) and DXGI format (+0x104). Positions of size 8, format 0x10 are
//! quantized: three fields (24, 24 and 16 bits), each `field * scale + offset`, the offsets at +0x60 of the vertex
//! data and the scales at +0x70, the axis each field holds by +0x6C. UV set 0 is stream 28, normals stream 4.
//! A geometry's meshlets (+0x40) reference its vertices by number; the largest number + 1 is how many vertices
//! vicerpf's glTF has for it.
//!
//! Two edits keep the resource's length:
//! - `scale`: every quantized buffer scaled, per axis, about a pivot. No vertex is rewritten: scale' = scale * k and
//!   offset' = c + (offset - c) * k give `c + k * (v - c)` for every vertex.
//! - `import`: the vertex positions (and normals) of an edited glTF, as `vicerpf convert` writes it from this
//!   very entry, written back into the entry's own vertex buffers, quantized again over their new range. The
//!   triangles, UVs, skin and every count stay as they are, so the edit must keep the mesh's vertices (move
//!   them; don't add or delete any). Vertices are matched to the glTF's by order where a primitive has the
//!   geometry's vertices and UVs in order, else by UV and nearness; a vertex left unmatched (lower detail
//!   levels, which the glTF lacks) moves as its nearest matched vertex moved.
//!
//! The bounds follow (read here, from ped clothing; not in vicerpf's notes): a drawable's +0x20 is a sphere
//! (centre, radius), +0x30 and +0x40 its box (min, max; w 0); a model's +0x18 points to boxes of 32 bytes
//! (min x y z w, max x y z w), one when the model has one geometry, else one for all and then one a geometry (2,100 of
//! the game's files: 1,374 models in that order, none with the one for all last). Left at their old size, the game drew
//! grown clothing with blocks of wrong lighting and shadow on screen, and left out a car's boot lid whose mesh had a box
//! that ended before it.

use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;

use crate::mesh_store;

mod quality;

struct R<'a> {
    d: &'a [u8],
    virt: usize,
}

impl R<'_> {
    fn u16(&self, o: usize) -> Option<u16> {
        Some(u16::from_le_bytes(self.d.get(o..o + 2)?.try_into().ok()?))
    }
    fn u32(&self, o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.d.get(o..o + 4)?.try_into().ok()?))
    }
    fn u64(&self, o: usize) -> Option<u64> {
        Some(u64::from_le_bytes(self.d.get(o..o + 8)?.try_into().ok()?))
    }
    fn v(&self, o: usize) -> Option<usize> {
        let p = self.u64(o)?;
        (0x5000_0000..0x5000_0000 + self.virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    }
    fn p(&self, o: usize) -> Option<usize> {
        let p = self.u64(o)?;
        (0x6000_0000..0x6000_0000 + (self.d.len() - self.virt) as u64).contains(&p).then(|| self.virt + (p - 0x6000_0000) as usize)
    }
    fn geometry_like(&self, g: usize) -> bool {
        (|| Some(self.p(self.v(g + 8)? + 0x18)? > 0 && self.v(self.v(g + 8)? + 0x40).is_some()))().unwrap_or(false)
    }
    /// The models of the model list at `l`, when it is one (vicerpf's `models`, its checks).
    fn models(&self, l: usize) -> Option<Vec<usize>> {
        let (a, n) = (self.v(l)?, self.u16(l + 8)? as usize);
        if n == 0 || n > 64 {
            return None;
        }
        let mut out = Vec::new();
        for i in 0..n {
            let m = self.v(a + 8 * i)?;
            let (ga, gn) = (self.v(m + 8)?, self.u16(m + 0x36)? as usize);
            if gn == 0 || gn > 1024 {
                return None;
            }
            for k in 0..gn {
                if !self.geometry_like(self.v(ga + 8 * k)?) {
                    return None;
                }
            }
            out.push(m);
        }
        Some(out)
    }
}

fn f32_at(d: &[u8], o: usize) -> f32 {
    f32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
fn put_f32(d: &mut [u8], o: usize, v: f32) {
    d[o..o + 4].copy_from_slice(&v.to_le_bytes());
}

/// Which field holds each axis (x, y, z; z up), by the header's +0x6C (vicerpf's `positions`).
fn axis_fields(order: u32) -> Option<[usize; 3]> {
    match order {
        0 => Some([2, 1, 0]),
        1 => Some([1, 2, 0]),
        2 => Some([0, 1, 2]),
        _ => None,
    }
}

const FIELD_BITS: [u32; 3] = [24, 24, 16];

fn unpack(q: u64) -> [u64; 3] {
    [(q >> 8) & 0xFF_FFFF, ((q >> 32) & 0xFFFF) << 8 | (q & 0xFF), q >> 48]
}
fn pack(f: [u64; 3]) -> u64 {
    (f[0] & 0xFF_FFFF) << 8 | (f[1] & 0xFF) | ((f[1] >> 8) & 0xFFFF) << 32 | (f[2] & 0xFFFF) << 48
}

/// A geometry's vertex buffer with quantized positions.
pub(crate) struct Buffer {
    /// the geometry (virtual block)
    pub(crate) g: usize,
    vd: usize,
    decl: usize,
    /// vertices the buffer holds (to its next stream)
    pub(crate) n: usize,
    /// vertices the meshlets reference (vicerpf's glTF count); 0 when not read
    pub(crate) used: usize,
    axes: [usize; 3],
}

pub(crate) struct Model {
    /// its place in the virtual block
    pub(crate) at: usize,
    boxes: Option<usize>,
    /// index into `Layout::drawables`
    pub(crate) drawable: usize,
    /// indices into `Layout::buffers`, one a geometry
    pub(crate) geoms: Vec<usize>,
    /// per geometry, its shader's place in the drawable's shader group
    pub(crate) shaders: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Layout {
    pub(crate) drawables: Vec<usize>,
    /// per drawable, its number in vicerpf's glTF (`drawable0_shader3`)
    numbers: Vec<Option<usize>>,
    /// models of every detail level, with the list (0 = high) they came from
    pub(crate) models: Vec<(usize, Model)>,
    pub(crate) buffers: Vec<Buffer>,
    /// per buffer: its geometry's meshlet buffer (virtual) and the meshlets' data (physical)
    meshlets: Vec<Option<(usize, usize)>>,
    /// vertex buffers with another position form (three floats), left alone
    skipped: usize,
}

/// How many vertices a geometry's meshlets reference (their largest number + 1).
fn used_vertices(r: &R, g: usize) -> Option<usize> {
    let ml = r.v(r.v(g + 0x40)?)?;
    let md = r.p(ml + 0x18)?;
    let md_len = r.u32(ml + 8)? as usize * (r.u16(ml + 0xC)? & 0xFFF) as usize;
    let (cnt, ntri, nref) = (r.u16(md)? as usize, r.u32(md + 4)? as usize, r.u32(md + 8)? as usize);
    let refs = md + 12 + 16 * cnt + 4 * ntri;
    let wide = 12 + 16 * cnt + 4 * ntri + 2 * nref > md_len.max(1) && md_len > 0;
    let mut max = None;
    for i in 0..nref {
        let v = if wide { r.u32(refs + 4 * i)? } else { r.u16(refs + 2 * i)? as u32 };
        max = max.max(Some(v));
    }
    max.map(|m| m as usize + 1)
}

pub(crate) fn layout(d: &[u8], virt: usize) -> Result<Layout> {
    ensure!(virt <= d.len() && virt % 16 == 0, "virtual block of {virt} bytes in a resource of {}", d.len());
    let r = R { d, virt };
    let mut out = Layout { drawables: Vec::new(), numbers: Vec::new(), models: Vec::new(), buffers: Vec::new(), meshlets: Vec::new(), skipped: 0 };
    let mut seen_models: Vec<usize> = Vec::new();
    let mut by_vd: HashMap<usize, usize> = HashMap::new();
    // drawables first (a model list at +0x50, as vicerpf finds them), then their lists high detail first: scanned
    // in one go, a drawable's +0x50 would also be read as the +0x60 of the place 16 bytes before it
    for o in (0..virt.saturating_sub(0x70)).step_by(16) {
        if r.v(o + 0x50).and_then(|l| r.models(l)).is_some() {
            out.drawables.push(o);
            // vicerpf leaves out one whose shader group is neither here nor none
            let told = r.v(o + 0x10).is_some() || d[o + 0x10..o + 0x18] == [0; 8];
            out.numbers.push(told.then(|| out.numbers.iter().flatten().count()));
        }
    }
    for (lod, list) in [0x50, 0x58, 0x60, 0x68].into_iter().enumerate() {
        for (di, &o) in out.drawables.clone().iter().enumerate() {
            let Some(models) = r.v(o + list).and_then(|l| r.models(l)) else { continue };
            for m in models {
                if seen_models.contains(&m) {
                    continue;
                }
                seen_models.push(m);
                let (ga, gn) = (r.v(m + 8).context("geometries")?, r.u16(m + 0x36).unwrap_or(0) as usize);
                let mut model = Model { at: m, drawable: di, boxes: r.v(m + 0x18).filter(|b| b + 32 * if gn == 1 { 1 } else { gn + 1 } <= virt), geoms: Vec::new(), shaders: Vec::new() };
                for k in 0..gn {
                    let shader = r.v(m + 0x20).and_then(|s| r.u16(s + 2 * k)).unwrap_or(0) as usize;
                    let g = r.v(ga + 8 * k).context("geometry")?;
                    let vb = r.v(g + 8).context("vertex buffer")?;
                    let vd = r.p(vb + 0x18).context("vertex data")?;
                    let decl = r.v(vb + 0x40).context("declaration")?;
                    ensure!(decl + 0x138 <= virt, "declaration past the virtual block");
                    if let Some(&i) = by_vd.get(&vd) {
                        model.geoms.push(i);
                        model.shaders.push(shader);
                        continue;
                    }
                    let axes = axis_fields(r.u32(vd + 0x6C).unwrap_or(9));
                    if (d[decl + 0xD0], d[decl + 0x104]) != (8, 0x10) || axes.is_none() {
                        out.skipped += 1;
                        continue;
                    }
                    // how many vertices: up to the next stream (as vicerpf's vertex_sets)
                    let start = r.u32(decl).context("position offset")? as usize;
                    let next = (1..52)
                        .filter(|&s| d[decl + 0xD0 + s] != 0)
                        .filter_map(|s| r.u32(decl + 4 * s))
                        .map(|o| o as usize)
                        .filter(|&o| o > start)
                        .min()
                        .context("no stream after the positions")?;
                    let n = (next - start) / 8;
                    let used = used_vertices(&r, g).unwrap_or(0).min(n);
                    by_vd.insert(vd, out.buffers.len());
                    model.geoms.push(out.buffers.len());
                    model.shaders.push(shader);
                    out.buffers.push(Buffer { g, vd, decl, n, used, axes: axes.unwrap() });
                    out.meshlets.push((|| {
                        let ml = r.v(r.v(g + 0x40)?)?;
                        Some((ml, r.p(ml + 0x18)?))
                    })());
                }
                out.models.push((lod, model));
            }
        }
    }
    Ok(out)
}

impl Buffer {
    fn pos_at(&self, d: &[u8]) -> usize {
        self.vd + u32::from_le_bytes(d[self.decl..self.decl + 4].try_into().unwrap()) as usize
    }
    /// The positions (x, y, z) of the first `n` vertices.
    pub(crate) fn positions(&self, d: &[u8], n: usize) -> Vec<[f32; 3]> {
        let pos = self.pos_at(d);
        let off = [f32_at(d, self.vd + 0x60), f32_at(d, self.vd + 0x64), f32_at(d, self.vd + 0x68)];
        let sc = [f32_at(d, self.vd + 0x70), f32_at(d, self.vd + 0x74), f32_at(d, self.vd + 0x78)];
        (0..n)
            .map(|i| {
                let f = unpack(u64::from_le_bytes(d[pos + 8 * i..pos + 8 * i + 8].try_into().unwrap()));
                let v: [f32; 3] = std::array::from_fn(|k| f[k] as f32 * sc[k] + off[k]);
                [v[self.axes[0]], v[self.axes[1]], v[self.axes[2]]]
            })
            .collect()
    }
    /// Writes `p` (one position a vertex, `p.len() <= n`) quantized over its own range; the vertices after it keep
    /// their place under the new offset and scale (they are taken into the range).
    pub(crate) fn write_positions(&self, d: &mut [u8], p: &[[f32; 3]]) {
        let mut all = self.positions(d, self.n);
        all[..p.len()].copy_from_slice(p);
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        for v in &all {
            for a in 0..3 {
                lo[a] = lo[a].min(v[a]);
                hi[a] = hi[a].max(v[a]);
            }
        }
        let mut off = [0f32; 3];
        let mut sc = [0f32; 3];
        for a in 0..3 {
            let f = self.axes[a];
            let max = ((1u64 << FIELD_BITS[f]) - 1) as f32;
            off[f] = lo[a];
            sc[f] = if hi[a] > lo[a] { (hi[a] - lo[a]) / max } else { 1.0 / max };
        }
        let pos = self.pos_at(d);
        for (i, v) in all.iter().enumerate() {
            let mut f = [0u64; 3];
            for a in 0..3 {
                let k = self.axes[a];
                let max = (1u64 << FIELD_BITS[k]) - 1;
                f[k] = (((v[a] - off[k]) / sc[k]).round().max(0.0) as u64).min(max);
            }
            d[pos + 8 * i..pos + 8 * i + 8].copy_from_slice(&pack(f).to_le_bytes());
        }
        for k in 0..3 {
            put_f32(d, self.vd + 0x60 + 4 * k, off[k]);
            put_f32(d, self.vd + 0x70 + 4 * k, sc[k]);
        }
    }
    fn uvs(&self, d: &[u8], n: usize) -> Option<Vec<[f32; 2]>> {
        let (size, ty) = (d[self.decl + 0xD0 + 28], d[self.decl + 0x104 + 28]);
        let at = self.vd + u32::from_le_bytes(d[self.decl + 4 * 28..self.decl + 4 * 28 + 4].try_into().unwrap()) as usize;
        let i16_at = |o: usize| i16::from_le_bytes(d[o..o + 2].try_into().unwrap()) as f32 / 8192.0;
        match (size, ty) {
            (4, 0x26) => Some((0..n).map(|i| [i16_at(at + 4 * i), i16_at(at + 4 * i + 2)]).collect()),
            (8, 0x10) => Some((0..n).map(|i| [f32_at(d, at + 8 * i), f32_at(d, at + 8 * i + 4)]).collect()),
            _ => None,
        }
    }
    /// Writes UV set 0 of the first vertices in the stream's own form. False when that can't hold them.
    fn write_uvs(&self, d: &mut [u8], uvs: &[[f32; 2]]) -> bool {
        let (size, ty) = (d[self.decl + 0xD0 + 28], d[self.decl + 0x104 + 28]);
        let at = self.vd + u32::from_le_bytes(d[self.decl + 4 * 28..self.decl + 4 * 28 + 4].try_into().unwrap()) as usize;
        match (size, ty) {
            (4, 0x26) => {
                // 16 bits a number, up to 4 each way
                if uvs.iter().flatten().any(|v| !(v * 8192.0).round().is_finite() || (v * 8192.0).round().abs() > i16::MAX as f32) {
                    return false;
                }
                for (i, v) in uvs.iter().flatten().enumerate() {
                    d[at + 2 * i..at + 2 * i + 2].copy_from_slice(&((v * 8192.0).round() as i16).to_le_bytes());
                }
            }
            (8, 0x10) => uvs.iter().flatten().enumerate().for_each(|(i, v)| put_f32(d, at + 4 * i, *v)),
            _ => return false,
        }
        true
    }
    /// Writes unit normals into a 10-bit octahedral normal stream (format 0x29, bit 31 set; the bits above the two
    /// fields are kept). Returns false when the stream has another form.
    pub(crate) fn write_normals(&self, d: &mut [u8], normals: &[Option<[f32; 3]>]) -> bool {
        let (size, ty) = (d[self.decl + 0xD0 + 4], d[self.decl + 0x104 + 4]);
        if (size, ty) != (4, 0x29) {
            return false;
        }
        let at = self.vd + u32::from_le_bytes(d[self.decl + 16..self.decl + 20].try_into().unwrap()) as usize;
        for (i, n) in normals.iter().enumerate() {
            let Some(n) = n else { continue };
            let w = u32::from_le_bytes(d[at + 4 * i..at + 4 * i + 4].try_into().unwrap());
            if w >> 31 != 1 {
                continue;
            }
            let s = n[0].abs() + n[1].abs() + n[2].abs();
            if !(s > 0.0) {
                continue;
            }
            let (px, py, pz) = (n[0] / s, n[1] / s, n[2] / s);
            let (x, y) = if pz >= 0.0 { (px, py) } else { ((1.0 - py.abs()).copysign(px), (1.0 - px.abs()).copysign(py)) };
            let q = |v: f32| (((v.clamp(-1.0, 1.0) + 1.0) / 2.0 * 1023.0).round() as u32).min(1023);
            let w2 = (w & !0xF_FFFF) | q(x) | q(y) << 10;
            d[at + 4 * i..at + 4 * i + 4].copy_from_slice(&w2.to_le_bytes());
        }
        true
    }
}

/// The box (min, max) of `ps`.
pub(crate) fn extent(ps: &[[f32; 3]]) -> Option<([f32; 3], [f32; 3])> {
    if ps.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for v in ps {
        for a in 0..3 {
            lo[a] = lo[a].min(v[a]);
            hi[a] = hi[a].max(v[a]);
        }
    }
    Some((lo, hi))
}

fn union(a: Option<([f32; 3], [f32; 3])>, b: Option<([f32; 3], [f32; 3])>) -> Option<([f32; 3], [f32; 3])> {
    match (a, b) {
        (Some(a), Some(b)) => Some((std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k])))),
        (a, b) => a.or(b),
    }
}

fn read_box(d: &[u8], o: usize) -> ([f32; 3], [f32; 3]) {
    (std::array::from_fn(|k| f32_at(d, o + 4 * k)), std::array::from_fn(|k| f32_at(d, o + 16 + 4 * k)))
}
fn write_box(d: &mut [u8], o: usize, b: ([f32; 3], [f32; 3])) {
    for k in 0..3 {
        put_f32(d, o + 4 * k, b.0[k]);
        put_f32(d, o + 16 + 4 * k, b.1[k]);
    }
}

/// How long one of a vehicle model's bone sets is: a bit a bone, for any number of them.
const BONE_SET: usize = 144;

/// The bones the triangles of a mesh follow, and the root, as a vehicle model keeps them.
fn followed(m: &mesh_store::Mesh) -> [u8; BONE_SET] {
    let mut set = [0; BONE_SET];
    set[0] = 1;
    let mut add = |b: u16| if let Some(s) = set.get_mut(b as usize / 8) { *s |= 1 << (b % 8) };
    match m.follows {
        Some(b) => add(b),
        None => m.idx.iter().flat_map(|&v| m.bones(v as usize)).for_each(|b| add(b.0)),
    }
    set
}

/// Where each of `l`'s models keeps which bones its meshes follow: its +0x28, a set of 144 bytes a mesh. The game draws nothing that is
/// on a bone none of them has. To be asked of the game's own model, before anything is put into it: None where the sets there
/// aren't those of its meshes (clothing has them in another form).
pub(crate) fn bone_sets(d: &[u8], virt: usize, l: &Layout) -> Vec<Option<usize>> {
    let r = R { d, virt };
    let of = |m: &Model| {
        let at = r.v(m.at + 0x28).filter(|at| at + BONE_SET * m.geoms.len() <= virt)?;
        let same = m.geoms.iter().enumerate().filter(|(k, g)| mesh_store::read(d, virt, l.buffers[**g].g).is_ok_and(|x| d[at + BONE_SET * k..][..BONE_SET] == followed(&x))).count();
        // a few of the game's own have a mesh or two that are off
        (2 * same >= m.geoms.len()).then_some(at)
    };
    l.models.iter().map(|(_, m)| of(m)).collect()
}

/// Tells the models at `sets` (`bone_sets`) which bones the `changed` ones of their meshes follow now.
pub(crate) fn set_bones(d: &mut [u8], virt: usize, l: &Layout, sets: &[Option<usize>], changed: impl Fn(usize) -> bool) -> Result<()> {
    for ((_, m), at) in l.models.iter().zip(sets) {
        let Some(at) = at else { continue };
        for (k, &g) in m.geoms.iter().enumerate().filter(|g| changed(*g.1)) {
            let set = followed(&mesh_store::read(d, virt, l.buffers[g].g)?);
            d[at + BONE_SET * k..][..BONE_SET].copy_from_slice(&set);
        }
    }
    Ok(())
}

/// The boxes of a model at `b` grown to hold its meshes, which reach as far as `ext` says: the whole model's comes first,
/// then each mesh's; a model of one mesh has only the one.
fn grow_boxes(d: &mut [u8], b: usize, ext: &[Option<([f32; 3], [f32; 3])>]) {
    let whole = ext.iter().fold(None, |acc, e| union(acc, *e));
    let each = ext.iter().copied().filter(|_| ext.len() > 1);
    for (i, e) in std::iter::once(whole).chain(each).enumerate() {
        let o = b + 32 * i;
        write_box(d, o, union(Some(read_box(d, o)), e).unwrap());
    }
}

/// Where `scale` scales about.
#[derive(Clone, Copy, Debug)]
pub enum Pivot {
    /// each vertex buffer about the centre of its own vertices (fine for one-piece clothing)
    Own,
    /// the model's origin
    Origin,
    /// the centre of the first drawable's box at its bottom: the model grows up from where it stands (vehicles)
    Base,
}

impl std::str::FromStr for Pivot {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        Ok(match s {
            "own" => Pivot::Own,
            "origin" => Pivot::Origin,
            "base" => Pivot::Base,
            _ => bail!("--about is own, origin or base"),
        })
    }
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ScaleReport {
    /// Vertex buffers whose quantized positions were rescaled.
    pub scaled: usize,
    /// Vertex buffers with another position form (three floats), left alone.
    pub skipped: usize,
    pub vertices: usize,
    /// Drawables and model boxes whose bounds were scaled.
    pub drawables: usize,
    pub model_boxes: usize,
    pub pivot: Option<[f32; 3]>,
}

/// Scales every quantized vertex buffer of the drawables in `d` (virtual block `virt` bytes) by `k` (per axis:
/// x, y, z) about `pivot`. Every model list of a drawable (the detail levels at +0x50 to +0x68) is taken, so
/// the lower detail levels change too.
pub fn scale(d: &mut [u8], virt: usize, k: [f32; 3], pivot: Pivot) -> Result<ScaleReport> {
    let l = layout(d, virt)?;
    let mut report = ScaleReport { skipped: l.skipped, ..Default::default() };
    let centre: Option<[f32; 3]> = match pivot {
        Pivot::Own => None,
        Pivot::Origin => Some([0.0; 3]),
        Pivot::Base => {
            let &o = l.drawables.first().context("no drawable")?;
            let (lo, hi) = read_box(d, o + 0x30);
            Some([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]])
        }
    };
    report.pivot = centre;
    for b in &l.buffers {
        let c = match centre {
            Some(c) => c,
            None => match extent(&b.positions(d, b.n)) {
                Some((lo, hi)) => std::array::from_fn(|a| (lo[a] + hi[a]) / 2.0),
                None => continue,
            },
        };
        for a in 0..3 {
            let f = b.axes[a];
            let (o, s) = (f32_at(d, b.vd + 0x60 + 4 * f), f32_at(d, b.vd + 0x70 + 4 * f));
            put_f32(d, b.vd + 0x60 + 4 * f, c[a] + (o - c[a]) * k[a]);
            put_f32(d, b.vd + 0x70 + 4 * f, s * k[a]);
        }
        report.scaled += 1;
        report.vertices += b.n;
    }
    let grow = |d: &mut [u8], o: usize, c: Option<[f32; 3]>| {
        let (lo, hi) = read_box(d, o);
        let c = c.unwrap_or(std::array::from_fn(|a| (lo[a] + hi[a]) / 2.0));
        let (a, b): ([f32; 3], [f32; 3]) = (std::array::from_fn(|i| c[i] + (lo[i] - c[i]) * k[i]), std::array::from_fn(|i| c[i] + (hi[i] - c[i]) * k[i]));
        write_box(d, o, (std::array::from_fn(|i| a[i].min(b[i])), std::array::from_fn(|i| a[i].max(b[i]))));
    };
    let kmax = k.iter().fold(0f32, |m, v| m.max(v.abs()));
    for &o in &l.drawables {
        let sphere: [f32; 3] = std::array::from_fn(|i| f32_at(d, o + 0x20 + 4 * i));
        let c = centre.unwrap_or(sphere);
        for i in 0..3 {
            put_f32(d, o + 0x20 + 4 * i, c[i] + (sphere[i] - c[i]) * k[i]);
        }
        let radius = f32_at(d, o + 0x2C);
        put_f32(d, o + 0x2C, radius * kmax);
        grow(d, o + 0x30, centre);
        report.drawables += 1;
    }
    for (_, m) in &l.models {
        let Some(b) = m.boxes else { continue };
        for i in 0..if m.geoms.len() <= 1 { 1 } else { m.geoms.len() + 1 } {
            grow(d, b + 32 * i, centre);
            report.model_boxes += 1;
        }
    }
    Ok(report)
}

// ---- glTF in ----

/// A primitive of a glTF: positions and normals in the game's axes (z up), UVs, triangles.
pub(crate) struct Prim {
    /// its mesh in the file, and which primitive of it
    from: (usize, usize),
    /// The (drawable, shader) its material is named after: `drawable0_shader3`, as vicerpf names them.
    piece: Option<(usize, usize)>,
    /// the names of its material and of its mesh, as the file has them
    pub(crate) material: Option<String>,
    /// its material's number in the file
    pub(crate) material_index: Option<usize>,
    /// its material's colour, linear, where that is one colour or the file says what it is on the whole
    pub(crate) colour: Option<[f32; 4]>,
    pub(crate) mesh: Option<String>,
    pub(crate) positions: Vec<[f32; 3]>,
    pub(crate) normals: Option<Vec<[f32; 3]>>,
    pub(crate) uvs: Option<Vec<[f32; 2]>>,
    pub(crate) indices: Vec<u32>,
    /// where its UVs are in the file, and how far apart
    uvs_at: Option<(usize, usize)>,
}

/// `drawable0_shader3` and, as Blender names a second one, `drawable0_shader3.001`.
fn piece_named(name: &str) -> Option<(usize, usize)> {
    let name = match name.rsplit_once('.') {
        Some((n, copy)) if !copy.is_empty() && copy.bytes().all(|c| c.is_ascii_digit()) => n,
        _ => name,
    };
    let (d, s) = name.strip_prefix("drawable")?.split_once("_shader")?;
    Some((d.parse().ok()?, s.parse().ok()?))
}

type M4 = [[f64; 4]; 4];

/// A node's own matrix, by rows.
fn node_matrix(n: &serde_json::Value) -> M4 {
    if let Some(m) = n["matrix"].as_array().filter(|m| m.len() == 16) {
        return std::array::from_fn(|r| std::array::from_fn(|c| m[4 * c + r].as_f64().unwrap_or(0.0)));
    }
    let v = |key: &str, i: usize, or: f64| n[key][i].as_f64().unwrap_or(or);
    let [x, y, z, w] = [v("rotation", 0, 0.0), v("rotation", 1, 0.0), v("rotation", 2, 0.0), v("rotation", 3, 1.0)];
    let turn = [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ];
    std::array::from_fn(|r| {
        std::array::from_fn(|c| match (r, c) {
            (3, 3) => 1.0,
            (3, _) => 0.0,
            (_, 3) => v("translation", r, 0.0),
            _ => turn[r][c] * v("scale", c, 1.0),
        })
    })
}

/// The meshes a glTF shows, each with the matrix of its node. A mesh on a skeleton is already in its place: the
/// format says its node's own matrix doesn't count.
pub(crate) fn placed_meshes(json: &serde_json::Value) -> Result<Vec<(usize, Option<M4>)>> {
    let empty = Vec::new();
    let nodes = json["nodes"].as_array().unwrap_or(&empty);
    let mut child = vec![false; nodes.len()];
    let children = |n: &serde_json::Value| -> Vec<usize> { n["children"].as_array().into_iter().flatten().filter_map(|c| c.as_u64()).map(|c| c as usize).collect() };
    for c in nodes.iter().flat_map(children) {
        *child.get_mut(c).context("glb: a child that isn't there")? = true;
    }
    let one: M4 = std::array::from_fn(|r| std::array::from_fn(|c| (r == c) as u8 as f64));
    let mut todo: Vec<(usize, M4)> = (0..nodes.len()).rev().filter(|&i| !child[i]).map(|i| (i, one)).collect();
    let mut out = Vec::new();
    let mut seen = vec![false; nodes.len()];
    while let Some((i, above)) = todo.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        let own = node_matrix(&nodes[i]);
        let m: M4 = std::array::from_fn(|r| std::array::from_fn(|c| (0..4).map(|k| above[r][k] * own[k][c]).sum()));
        if let Some(mesh) = nodes[i]["mesh"].as_u64() {
            out.push((mesh as usize, (nodes[i].get("skin").is_none() && m != one).then_some(m)));
        }
        todo.extend(children(&nodes[i]).into_iter().rev().map(|c| (c, m)));
    }
    if out.is_empty() {
        out = (0..json["meshes"].as_array().map_or(0, Vec::len)).map(|i| (i, None)).collect();
    }
    Ok(out)
}

impl Prim {
    /// A primitive of these places and triangles, without names, normals or UVs.
    pub(crate) fn plain(positions: Vec<[f32; 3]>, indices: Vec<u32>) -> Self {
        Self { from: (0, 0), piece: None, material: None, mesh: None, positions, normals: None, uvs: None, indices, uvs_at: None, material_index: None, colour: None }
    }

    /// Moves it as its node says (a matrix in the glTF's axes).
    fn place(&mut self, m: &M4) {
        let a: [[f64; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| m[r][c]));
        let minor = |r: usize, c: usize| {
            let (r1, r2, c1, c2) = ((r + 1) % 3, (r + 2) % 3, (c + 1) % 3, (c + 2) % 3);
            a[r1][c1] * a[r2][c2] - a[r1][c2] * a[r2][c1]
        };
        let det: f64 = (0..3).map(|c| a[0][c] * minor(0, c)).sum();
        // the game's axes are (x, -z, y) of the glTF's
        let gltf = |v: &[f32; 3]| [v[0] as f64, v[2] as f64, -v[1] as f64];
        let game = |v: [f64; 3]| [v[0] as f32, -v[2] as f32, v[1] as f32];
        for p in &mut self.positions {
            let v = gltf(p);
            *p = game(std::array::from_fn(|r| (0..3).map(|c| a[r][c] * v[c]).sum::<f64>() + m[r][3]));
        }
        for n in self.normals.iter_mut().flatten() {
            let v = gltf(n);
            // the inverse transposed, but for its size: the minors, with the side of the determinant
            *n = mesh_store::unit(game(std::array::from_fn(|r| (0..3).map(|c| minor(r, c) * v[c]).sum::<f64>() * det.signum())));
        }
        if det < 0.0 {
            self.indices.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        }
    }

    /// Its triangles in pieces that hang together, each a list of triangle numbers. Corners at the same place are one.
    fn islands(&self) -> Vec<Vec<usize>> {
        let mut at: HashMap<[u32; 3], usize> = HashMap::new();
        let place: Vec<usize> = self.positions.iter().map(|p| { let n = at.len(); *at.entry(p.map(|x| (x + 0.0).to_bits())).or_insert(n) }).collect();
        let mut up: Vec<usize> = (0..at.len()).collect();
        fn top(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        for t in self.indices.chunks_exact(3) {
            let a = top(&mut up, place[t[0] as usize]);
            for &v in &t[1..] {
                let b = top(&mut up, place[v as usize]);
                up[b] = a;
            }
        }
        let mut number: HashMap<usize, usize> = HashMap::new();
        let mut out: Vec<Vec<usize>> = Vec::new();
        for (k, t) in self.indices.chunks_exact(3).enumerate() {
            let root = top(&mut up, place[t[0] as usize]);
            let i = *number.entry(root).or_insert_with(|| {
                out.push(Vec::new());
                out.len() - 1
            });
            out[i].push(k);
        }
        out
    }
}

/// A UV as a picture's KHR_texture_transform (null: none) moves it: sized, then turned, then moved. Blender writes a
/// Mapping node this way. The turn is Blender's and the Khronos viewer's; the sample in the extension's text turns the
/// other way round.
fn picture_uv(uv: [f32; 2], moved: &serde_json::Value) -> [f32; 2] {
    if moved.is_null() {
        return uv;
    }
    let n = |key: &str, k: usize, or: f64| moved[key][k].as_f64().unwrap_or(or);
    let (sin, cos) = moved["rotation"].as_f64().unwrap_or(0.0).sin_cos();
    let (u, v) = (uv[0] as f64 * n("scale", 0, 1.0), uv[1] as f64 * n("scale", 1, 1.0));
    [(cos * u + sin * v + n("offset", 0, 0.0)) as f32, (cos * v - sin * u + n("offset", 1, 0.0)) as f32]
}

/// The primitives of a glTF binary (`.glb`), where its nodes put them. Float accessors only, as vicerpf and Blender
/// write them.
pub(crate) fn read_glb(bytes: &[u8]) -> Result<Vec<Prim>> {
    ensure!(bytes.len() >= 20 && &bytes[0..4] == b"glTF", "not a glTF binary (.glb)");
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap()) as usize;
    let json_len = u32_at(12);
    ensure!(&bytes[16..20] == b"JSON", "glb: no JSON chunk first");
    let json: serde_json::Value = serde_json::from_slice(bytes.get(20..20 + json_len).context("glb: cut short")?).context("glb: JSON")?;
    let bin_at = 20 + json_len;
    let bin: &[u8] = if bin_at + 8 <= bytes.len() && &bytes[bin_at + 4..bin_at + 8] == b"BIN\0" { bytes.get(bin_at + 8..bin_at + 8 + u32_at(bin_at)).context("glb: cut short")? } else { &[] };
    let accessor = |i: u64, width: usize| -> Result<Vec<Vec<f32>>> {
        let a = &json["accessors"][i as usize];
        ensure!(a["componentType"] == 5126, "accessor {i}: only float accessors are read");
        ensure!(a.get("sparse").is_none(), "accessor {i}: sparse accessors are not read");
        let count = a["count"].as_u64().context("accessor count")? as usize;
        let v = &json["bufferViews"][a["bufferView"].as_u64().context("accessor without a buffer view")? as usize];
        ensure!(v["buffer"].as_u64().unwrap_or(0) == 0, "only the glb's own buffer is read");
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = v["byteStride"].as_u64().map_or(4 * width, |s| s as usize);
        (0..count)
            .map(|k| {
                let at = start + stride * k;
                ensure!(at + 4 * width <= bin.len(), "accessor {i} past the end of the buffer");
                Ok((0..width).map(|c| f32::from_le_bytes(bin[at + 4 * c..at + 4 * c + 4].try_into().unwrap())).collect())
            })
            .collect()
    };
    let indices = |i: u64| -> Result<Vec<u32>> {
        let a = &json["accessors"][i as usize];
        let width = match a["componentType"].as_u64() {
            Some(5121) => 1,
            Some(5123) => 2,
            Some(5125) => 4,
            t => bail!("accessor {i}: indices of component type {t:?}"),
        };
        let count = a["count"].as_u64().context("accessor count")? as usize;
        let v = &json["bufferViews"][a["bufferView"].as_u64().context("accessor without a buffer view")? as usize];
        let start = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
        ensure!(start + width * count <= bin.len(), "accessor {i} past the end of the buffer");
        Ok((0..count)
            .map(|k| {
                let at = start + width * k;
                match width {
                    1 => bin[at] as u32,
                    2 => u16::from_le_bytes([bin[at], bin[at + 1]]) as u32,
                    _ => u32::from_le_bytes(bin[at..at + 4].try_into().unwrap()),
                }
            })
            .collect())
    };
    // glTF's y up to the game's z up: vicerpf writes (x, z, -y)
    let game = |v: &Vec<f32>| [v[0], -v[2], v[1]];
    let null = serde_json::Value::Null;
    let mut out = Vec::new();
    for (mesh, place) in placed_meshes(&json)? {
        for (number, p) in json["meshes"][mesh]["primitives"].as_array().into_iter().flatten().enumerate() {
            let attrs = &p["attributes"];
            let Some(pi) = attrs["POSITION"].as_u64() else { continue };
            if p["mode"].as_u64().is_some_and(|m| m != 4) {
                continue;
            }
            let positions: Vec<[f32; 3]> = accessor(pi, 3)?.iter().map(game).collect();
            let indices = match p["indices"].as_u64() {
                Some(i) => indices(i)?,
                None => (0..positions.len() as u32).collect(),
            };
            ensure!(indices.iter().all(|&i| (i as usize) < positions.len()), "glb: a triangle's corner is no vertex");
            // a list that isn't one for each vertex is no use
            let whole = |i: &u64| json["accessors"][*i as usize]["count"].as_u64() == Some(positions.len() as u64);
            // the UVs its picture is put on with: a set of their own, and moved, sized and turned on top of it
            let picture = p["material"].as_u64().map_or(&null, |m| &json["materials"][m as usize]["pbrMetallicRoughness"]["baseColorTexture"]);
            let moved = &picture["extensions"]["KHR_texture_transform"];
            let set = moved["texCoord"].as_u64().or(picture["texCoord"].as_u64()).unwrap_or(0);
            let (normals_at, uvs_in) = (attrs["NORMAL"].as_u64().filter(whole), attrs[format!("TEXCOORD_{set}")].as_u64().filter(whole));
            let mut prim = Prim {
                from: (mesh, number),
                piece: p["material"].as_u64().and_then(|m| json["materials"][m as usize]["name"].as_str()).and_then(piece_named),
                material: p["material"].as_u64().and_then(|m| json["materials"][m as usize]["name"].as_str()).map(String::from),
                material_index: p["material"].as_u64().map(|m| m as usize),
                colour: p["material"].as_u64().and_then(|m| {
                    let m = &json["materials"][m as usize];
                    let of = |c: &serde_json::Value| serde_json::from_value::<[f32; 4]>(c.clone()).ok();
                    of(&m["extras"]["colour"]).or_else(|| picture.is_null().then(|| of(&m["pbrMetallicRoughness"]["baseColorFactor"]))?)
                }),
                mesh: json["meshes"][mesh]["name"].as_str().map(String::from),
                positions,
                indices,
                normals: normals_at.map(|i| accessor(i, 3)).transpose()?.map(|n| n.iter().map(game).collect()),
                uvs: uvs_in.map(|i| accessor(i, 2)).transpose()?.map(|t| t.iter().map(|v| picture_uv([v[0], v[1]], moved)).collect()),
                uvs_at: uvs_in.map(|i| {
                    let a = &json["accessors"][i as usize];
                    let v = &json["bufferViews"][a["bufferView"].as_u64().unwrap_or(0) as usize];
                    let start = v["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
                    (bin_at + 8 + start, v["byteStride"].as_u64().map_or(8, |s| s as usize))
                }),
            };
            if let Some(m) = &place {
                prim.place(m);
            }
            out.push(prim);
        }
    }
    Ok(out)
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    pub primitives: usize,
    /// high-detail geometries whose vertices were matched to a primitive in order
    pub by_order: usize,
    /// high-detail geometries matched vertex by vertex (UV and nearness)
    pub by_uv: usize,
    pub vertices: usize,
    pub matched: usize,
    /// high-detail vertices no vertex of the glTF stands for
    pub lost: usize,
    /// vertices that moved as their nearest matched vertex moved (lower detail levels, unmatched ones)
    pub followed: usize,
    pub moved: usize,
    pub max_move: f32,
    pub normals: usize,
    pub buffers: usize,
    pub skipped: usize,
}

/// Cell size of the grid for nearest-vertex searches.
const CELL: f32 = 0.02;

pub(crate) struct Grid {
    cells: HashMap<[i32; 3], Vec<usize>>,
}

impl Grid {
    pub(crate) fn new(ps: &[[f32; 3]]) -> Self {
        let mut cells: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
        for (i, p) in ps.iter().enumerate() {
            cells.entry(Self::key(p)).or_default().push(i);
        }
        Self { cells }
    }
    fn key(p: &[f32; 3]) -> [i32; 3] {
        std::array::from_fn(|a| (p[a] / CELL).floor() as i32)
    }
    /// What lies in the cell of `p`.
    fn around(&self, p: &[f32; 3]) -> impl Iterator<Item = usize> + '_ {
        self.cells.get(&Self::key(p)).into_iter().flatten().copied()
    }
    /// The nearest of `ps` to `q`, looking out to `rings` cells.
    pub(crate) fn nearest(&self, ps: &[[f32; 3]], q: &[f32; 3], rings: i32) -> Option<usize> {
        let k = Self::key(q);
        let mut best: Option<(f32, usize)> = None;
        for r in 0..=rings {
            for dx in -r..=r {
                for dy in -r..=r {
                    for dz in -r..=r {
                        if dx.abs().max(dy.abs()).max(dz.abs()) != r {
                            continue;
                        }
                        let Some(c) = self.cells.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) else { continue };
                        for &i in c {
                            let d2: f32 = (0..3).map(|a| (ps[i][a] - q[a]).powi(2)).sum();
                            if best.is_none_or(|b| d2 < b.0) {
                                best = Some((d2, i));
                            }
                        }
                    }
                }
            }
            // anything in a further ring is at least r cells away
            if let Some((d2, _)) = best {
                if d2.sqrt() <= r as f32 * CELL {
                    break;
                }
            }
        }
        best.map(|b| b.1)
    }
}

fn uv_key(uv: [f32; 2]) -> (i32, i32) {
    ((uv[0] * 8192.0).round() as i32, (uv[1] * 8192.0).round() as i32)
}

/// Writes the vertex positions of `glb` (vicerpf's glTF of this entry, edited) into the entry `d`.
pub fn import(d: &mut [u8], virt: usize, glb: &[u8]) -> Result<ImportReport> {
    let l = layout(d, virt)?;
    let prims: Vec<Prim> = read_glb(glb)?.into_iter().filter(|p| l.holds(p.piece)).collect();
    let mut report = ImportReport { primitives: prims.len(), skipped: l.skipped, buffers: l.buffers.len(), ..Default::default() };
    ensure!(!prims.is_empty(), "the glTF has no triangle primitives");

    // per buffer: the new position of each vertex where it was matched, and its normal
    let mut new_pos: Vec<Vec<Option<[f32; 3]>>> = l.buffers.iter().map(|b| vec![None; b.n]).collect();
    let mut new_nrm: Vec<Vec<Option<[f32; 3]>>> = l.buffers.iter().map(|b| vec![None; b.n]).collect();
    let high: Vec<usize> = {
        let mut v: Vec<usize> = l.models.iter().filter(|(lod, _)| *lod == 0).flat_map(|(_, m)| m.geoms.iter().copied()).collect();
        v.dedup();
        v
    };

    if std::env::var_os("GTS_DEBUG").is_some() {
        for (bi, b) in l.buffers.iter().enumerate() {
            let uv = (d[b.decl + 0xD0 + 28], d[b.decl + 0x104 + 28]);
            eprintln!("buffer {bi}: n {} used {} uv {uv:?} high {}", b.n, b.used, high.contains(&bi));
        }
        for p in &prims {
            eprintln!("prim: {} vertices, uvs {}", p.positions.len(), p.uvs.is_some());
        }
    }
    // 1. by order: a primitive with exactly the geometry's used vertices and their UVs, in order
    let mut taken = vec![false; prims.len()];
    let mut unmatched_high = Vec::new();
    for &bi in &high {
        let b = &l.buffers[bi];
        let uvs = b.uvs(d, b.used);
        let hit = prims.iter().enumerate().position(|(pi, p)| {
            !taken[pi]
                && b.used > 0
                && p.positions.len() == b.used
                && match (&uvs, &p.uvs) {
                    (Some(a), Some(c)) => a.iter().zip(c).all(|(x, y)| uv_key(*x) == uv_key(*y)),
                    (None, None) => true,
                    _ => false,
                }
        });
        match hit {
            Some(pi) => {
                taken[pi] = true;
                let p = &prims[pi];
                for i in 0..b.used {
                    new_pos[bi][i] = Some(p.positions[i]);
                    new_nrm[bi][i] = p.normals.as_ref().map(|n| n[i]);
                }
                report.by_order += 1;
            }
            None => unmatched_high.push(bi),
        }
    }

    // 2. by UV and nearness, for the rest of the high-detail geometries, from the primitives not taken in order
    if !unmatched_high.is_empty() {
        let mut by_uv: HashMap<(i32, i32), Vec<(usize, usize)>> = HashMap::new();
        for (pi, p) in prims.iter().enumerate().filter(|(pi, _)| !taken[*pi]) {
            if let Some(uvs) = &p.uvs {
                for (i, uv) in uvs.iter().enumerate() {
                    by_uv.entry(uv_key(*uv)).or_default().push((pi, i));
                }
            }
        }
        for bi in unmatched_high {
            let b = &l.buffers[bi];
            let n = if b.used > 0 { b.used } else { b.n };
            let (Some(uvs), old) = (b.uvs(d, n), b.positions(d, n)) else { continue };
            let mut any = false;
            for i in 0..n {
                let Some(c) = by_uv.get(&uv_key(uvs[i])) else { continue };
                let best = c
                    .iter()
                    .min_by(|x, y| {
                        let dist = |&(pi, k): &(usize, usize)| (0..3).map(|a| (prims[pi].positions[k][a] - old[i][a]).powi(2)).sum::<f32>();
                        dist(x).total_cmp(&dist(y))
                    })
                    .copied();
                if let Some((pi, k)) = best {
                    new_pos[bi][i] = Some(prims[pi].positions[k]);
                    new_nrm[bi][i] = prims[pi].normals.as_ref().map(|nr| nr[k]);
                    any = true;
                }
            }
            if any {
                report.by_uv += 1;
            }
        }
    }

    report.lost = pieces(&l, 0).iter().map(|&(bi, _)| new_pos[bi][..l.buffers[bi].used].iter().filter(|p| p.is_none()).count()).sum();

    // 3. every vertex left: moves as the nearest matched vertex (by its old place) moved
    let mut anchors_old: Vec<[f32; 3]> = Vec::new();
    let mut anchors_move: Vec<[f32; 3]> = Vec::new();
    let olds: Vec<Vec<[f32; 3]>> = l.buffers.iter().map(|b| b.positions(d, b.n)).collect();
    for (bi, np) in new_pos.iter().enumerate() {
        for (i, p) in np.iter().enumerate() {
            if let Some(p) = p {
                anchors_old.push(olds[bi][i]);
                anchors_move.push(std::array::from_fn(|a| p[a] - olds[bi][i][a]));
            }
        }
    }
    ensure!(!anchors_old.is_empty(), "no vertex of the glTF matched the entry: was it converted from this entry?");
    let grid = Grid::new(&anchors_old);
    for (bi, b) in l.buffers.iter().enumerate() {
        let mut out: Vec<[f32; 3]> = Vec::with_capacity(b.n);
        let mut changed = false;
        for i in 0..b.n {
            report.vertices += 1;
            let p = match new_pos[bi][i] {
                Some(p) => {
                    report.matched += 1;
                    p
                }
                None => {
                    let q = olds[bi][i];
                    let near = grid.nearest(&anchors_old, &q, 8).or_else(|| {
                        (0..anchors_old.len()).min_by(|&x, &y| {
                            let dist = |i: usize| (0..3).map(|a| (anchors_old[i][a] - q[a]).powi(2)).sum::<f32>();
                            dist(x).total_cmp(&dist(y))
                        })
                    });
                    match near {
                        Some(a) => {
                            report.followed += 1;
                            std::array::from_fn(|k| q[k] + anchors_move[a][k])
                        }
                        None => q,
                    }
                }
            };
            let m = (0..3).map(|a| (p[a] - olds[bi][i][a]).powi(2)).sum::<f32>().sqrt();
            if m > 1e-4 {
                report.moved += 1;
                changed = true;
            }
            report.max_move = report.max_move.max(m);
            out.push(p);
        }
        if changed {
            b.write_positions(d, &out);
            if new_nrm[bi].iter().any(Option::is_some) && b.write_normals(d, &new_nrm[bi]) {
                report.normals += new_nrm[bi].iter().filter(|n| n.is_some()).count();
            }
        }
    }

    // bounds: every model box and drawable grown to hold the new vertices (never shrunk)
    if report.moved == 0 {
        return Ok(report);
    }
    let mut all: Option<([f32; 3], [f32; 3])> = None;
    for (_, m) in &l.models {
        let ext: Vec<_> = m.geoms.iter().map(|&g| extent(&l.buffers[g].positions(d, l.buffers[g].n))).collect();
        let whole = ext.iter().fold(None, |acc, e| union(acc, *e));
        all = union(all, whole);
        let Some(b) = m.boxes else { continue };
        grow_boxes(d, b, &ext);
    }
    if let Some(all) = all {
        for &o in &l.drawables {
            let bx = union(Some(read_box(d, o + 0x30)), Some(all)).unwrap();
            write_box(d, o + 0x30, bx);
            let c: [f32; 3] = std::array::from_fn(|a| f32_at(d, o + 0x20 + 4 * a));
            let need = (0..3).map(|a| (c[a] - bx.0[a]).abs().max((bx.1[a] - c[a]).abs()).powi(2)).sum::<f32>().sqrt();
            if need > f32_at(d, o + 0x2C) {
                put_f32(d, o + 0x2C, need);
            }
        }
    }
    Ok(report)
}

#[derive(Serialize, Default, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UvReport {
    /// vertices whose UVs are others now
    pub changed: usize,
    /// geometries that have the glTF's vertices in order
    pub by_order: usize,
    /// geometries whose vertices took what the nearest vertex of the glTF got
    pub by_nearness: usize,
}

/// What a vertex of another detail level may be away from the glTF's vertex it follows, in metres and in UV.
const FOLLOWS: (f32, f32) = (0.08, 0.04);

/// Puts the UVs of `after` into the entry: `before` is vicerpf's glTF of this entry or of another detail level of it,
/// `after` the same with other UVs. Nothing but UVs changes. Geometries that aren't the glTF's own (other detail
/// levels) move each UV as that of the nearest vertex moved which had nearly the same UV.
pub fn set_uvs(d: &mut [u8], virt: usize, before: &[u8], after: &[u8]) -> Result<UvReport> {
    let l = layout(d, virt)?;
    let (old, new) = (read_glb(before)?, read_glb(after)?);
    ensure!(old.len() == new.len() && old.iter().zip(&new).all(|(a, b)| a.positions.len() == b.positions.len()), "the two glTF files are not of the same model");
    // every vertex with UVs: its place, its UV, and how that moved
    let (mut at, mut uv, mut moved, mut of) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (pi, (a, b)) in old.iter().zip(&new).enumerate() {
        let (Some(was), Some(is)) = (&a.uvs, &b.uvs) else { continue };
        for i in 0..was.len() {
            at.push(a.positions[i]);
            uv.push(was[i]);
            moved.push([is[i][0] - was[i][0], is[i][1] - was[i][1]]);
            of.push(pi);
        }
    }
    let grid = Grid::new(&at);
    let own = own_prims(d, &l, &old, true);
    let mut report = UvReport::default();
    for (bi, b) in l.buffers.iter().enumerate() {
        let Some(was) = b.uvs(d, b.n) else { continue };
        let places = b.positions(d, b.n);
        let mut is = was.clone();
        let by_order = own[bi];
        if let Some(pi) = by_order {
            let (a, u) = (old[pi].uvs.as_ref().unwrap(), new[pi].uvs.as_ref().unwrap());
            // what wasn't touched keeps its very bits
            (0..b.used).filter(|&i| a[i] != u[i]).for_each(|i| is[i] = u[i]);
        } else {
            let nearest = |i: usize, only: Option<usize>| {
                let k = Grid::key(&places[i]);
                let mut best: Option<(f32, usize)> = None;
                let rings = (FOLLOWS.0 / CELL).ceil() as i32;
                for r in 0..=rings {
                    // a further ring can't beat what is found nearer than it begins
                    if best.is_some_and(|b| b.0 <= ((r - 1).max(0) as f32 * CELL / FOLLOWS.0).powi(2)) {
                        break;
                    }
                    for c in ring(k, r).filter_map(|c| grid.cells.get(&c)).flatten().copied().filter(|&c| only.is_none_or(|o| of[c] == o)) {
                        let far = (0..3).map(|a| (at[c][a] - places[i][a]).powi(2)).sum::<f32>() / FOLLOWS.0.powi(2);
                        let off = (0..2).map(|a| (uv[c][a] - was[i][a]).powi(2)).sum::<f32>() / FOLLOWS.1.powi(2);
                        if far <= 1.0 && off <= 1.0 && best.is_none_or(|b| far + off < b.0) {
                            best = Some((far + off, c));
                        }
                    }
                }
                best.map(|b| b.1)
            };
            let all: Vec<Option<usize>> = (0..b.n).map(|i| nearest(i, None)).collect();
            // a geometry that is one of the glTF's, simplified, follows that one alone: its neighbours touch it
            let mut votes = vec![0usize; old.len()];
            all.iter().flatten().for_each(|&c| votes[of[c]] += 1);
            let (one, most) = votes.iter().copied().enumerate().max_by_key(|v| v.1).unwrap_or((0, 0));
            let alone = most * 10 >= votes.iter().sum::<usize>() * 9;
            for i in 0..b.n {
                let c = match all[i] {
                    Some(c) if alone && of[c] != one => nearest(i, Some(one)),
                    c => c,
                };
                if let Some(c) = c {
                    is[i] = [was[i][0] + moved[c][0], was[i][1] + moved[c][1]];
                }
            }
        }
        let changed = was.iter().zip(&is).filter(|(a, b)| a != b).count();
        if changed == 0 {
            continue;
        }
        ensure!(b.write_uvs(d, &is), "UVs can only go up to 4 in each direction here: move them nearer to the texture");
        report.changed += changed;
        if by_order.is_some() { report.by_order += 1 } else { report.by_nearness += 1 }
    }
    Ok(report)
}

/// Which primitive of vicerpf's glTF each high-detail geometry is: the same vertices in order, the same UVs too with
/// `uvs`. Several can have the same places (a car's paint and the dirt over it): the one with its name first.
fn own_prims(d: &[u8], l: &Layout, prims: &[Prim], uvs: bool) -> Vec<Option<usize>> {
    let mut out = vec![None; l.buffers.len()];
    let mut taken = vec![false; prims.len()];
    for named in [true, false] {
        for (_, m) in l.models.iter().filter(|(lod, _)| *lod == 0) {
            for (&bi, &shader) in m.geoms.iter().zip(&m.shaders) {
                let b = &l.buffers[bi];
                if out[bi].is_some() || b.used == 0 {
                    continue;
                }
                let name = l.numbers[m.drawable].map(|n| (n, shader));
                let (places, was) = (b.positions(d, b.used), if uvs { b.uvs(d, b.used) } else { None });
                out[bi] = prims.iter().enumerate().position(|(pi, p)| {
                    !taken[pi] && p.positions.len() == b.used && (!named || (name.is_some() && p.piece == name))
                        && p.positions.iter().zip(&places).all(|(x, y)| (0..3).all(|a| (x[a] - y[a]).abs() < 1e-3))
                        && was.as_ref().is_none_or(|was| p.uvs.as_ref().is_some_and(|u| u.iter().zip(was).all(|(x, y)| uv_key(*x) == uv_key(*y))))
                });
                if let Some(pi) = out[bi] {
                    taken[pi] = true;
                }
            }
        }
    }
    out
}

/// The glTF with the UVs the entry has: `glb` is vicerpf's of the same entry as the game has it. Also how many
/// vertices have others than in it, and which primitives (mesh, number) are the entry's and have UVs.
pub fn read_uvs(d: &[u8], virt: usize, glb: &[u8]) -> Result<(Vec<u8>, usize, Vec<(usize, usize)>)> {
    let l = layout(d, virt)?;
    let prims = read_glb(glb)?;
    let (mut out, mut changed, mut pieces) = (glb.to_vec(), 0, Vec::new());
    let own = own_prims(d, &l, &prims, false);
    ensure!(own.iter().any(|o| o.is_some()), "the glTF is not of this model, or its shape was changed");
    for (b, pi) in l.buffers.iter().zip(own) {
        let (Some(pi), Some(is)) = (pi, b.uvs(d, b.used)) else { continue };
        let (Some(was), Some((at, stride))) = (&prims[pi].uvs, prims[pi].uvs_at) else { continue };
        pieces.push(prims[pi].from);
        for (i, uv) in is.iter().enumerate().filter(|(i, uv)| uv_key(was[*i]) != uv_key(**uv)) {
            changed += 1;
            out[at + i * stride..at + i * stride + 4].copy_from_slice(&uv[0].to_le_bytes());
            out[at + i * stride + 4..at + i * stride + 8].copy_from_slice(&uv[1].to_le_bytes());
        }
    }
    Ok((out, changed, pieces))
}

/// The cells `r` away from `k`.
fn ring(k: [i32; 3], r: i32) -> impl Iterator<Item = [i32; 3]> {
    (-r..=r).flat_map(move |x| (-r..=r).flat_map(move |y| (-r..=r).map(move |z| [x, y, z])))
        .filter(move |c| c.iter().map(|v| v.abs()).max() == Some(r))
        .map(move |c| std::array::from_fn(|a| k[a] + c[a]))
}

// ---- new topology ----
//
// Meshlets (read here from 4,108 meshlets of cars and ped clothing; vicerpf's notes give the layout, not these
// fields): the buffer starts { u16 count, u16 flags, u32 triangles, u32 references }, then 16 bytes a meshlet:
// u16 (triangles - 1) << 7 | (vertices - 1); u16 the radius of its bounding sphere as a half float; u16 its first
// reference and u16 its first triangle (both wrap at 65,536); u32 the sphere's centre x | y << 12 and u16 its z in
// the low 12 bits (each 12-bit value `metres * 16 + 2047`); the 4 bits above that z and the u16 after it a normal
// cone, all 0 when there is none (2,079 of the 2,120 meshlets whose faces span more than ~107 degrees). Then the
// triangles, u32 each: three 7-bit local indices and the meshlet's number from bit 21. Then the references, u16 each:
// the meshlet's vertices in the buffer. Up to 128 vertices and 128 triangles a meshlet. The geometry itself keeps
// no counts of these (its +0x58 is the vertex buffer's size), so a new mesh can take the place of the old one inside
// the buffers' room.

/// f32 to IEEE half, rounded up (a radius that must not shrink).
fn half_ceil(x: f32) -> u16 {
    let x = x.max(0.0);
    if x >= 65504.0 {
        return 0x7BFF;
    }
    let bits = x.to_bits();
    let exp = ((bits >> 23) & 0xFF) as i32 - 127;
    let man = bits & 0x7F_FFFF;
    let (mut h, lost) = if exp < -14 {
        // subnormal half: units of 2^-24
        let v = x * 16_777_216.0;
        (v.floor() as u32, v.fract() > 0.0)
    } else {
        (((exp + 15) as u32) << 10 | man >> 13, man & 0x1FFF != 0)
    };
    if lost {
        h += 1;
    }
    h.min(0x7BFF) as u16
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ReplaceReport {
    pub primitives: usize,
    /// high-detail geometries given a new mesh
    pub replaced: usize,
    pub vertices: usize,
    pub triangles: usize,
    pub meshlets: usize,
    /// high-detail geometries no primitive went to, left as they were
    pub kept: usize,
    /// geometries of other detail levels, left as they were
    pub lower_lods: usize,
    /// geometries of this level no primitive went to, left drawing nothing (`--clear`)
    pub cleared: usize,
    /// primitives whose material isn't one of the entry's: they went to the geometry nearest to them
    pub unnamed: usize,
    /// primitives of other entries: a vehicle's wheels
    pub elsewhere: usize,
    /// for clothes and other parts of a person: the vertices the new mesh had, when it was made lighter to fit
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lightened: Option<usize>,
    /// for those too: how many of the new vertices lie far from the old mesh, whose bones they follow all the same
    pub far: usize,
    /// why a geometry could not take its mesh
    pub refused: Vec<String>,
    /// native readback for each geometry that took a new mesh
    #[serde(skip_serializing_if = "Vec::is_empty")]
    mesh_quality: Vec<quality::GeometryQuality>,
    /// input primitives that had no matching material on the selected level
    #[serde(skip_serializing_if = "Vec::is_empty")]
    unmatched_primitives: Vec<quality::UnmatchedPrimitive>,
}

impl ReplaceReport {
    fn unmatched(&mut self, lod: usize, p: &Prim, action: quality::UnmatchedAction, target_geometry: Option<usize>) {
        self.unmatched_primitives.push(quality::UnmatchedPrimitive {
            lod, mesh: p.from.0, primitive: p.from.1, material: p.material.clone(),
            triangles: p.indices.len() / 3, target_geometry, action,
        });
    }
}

fn mesh_quality(d: &[u8], virt: usize, offset: usize) -> Option<quality::MeshQuality> {
    let mesh = mesh_store::read(d, virt, offset).ok()?;
    Some(quality::measure(&mesh.pos, &mesh.idx))
}

fn quality_row(l: &Layout, lod: usize, geometry: usize, materials: &[(usize, usize)], before: Option<quality::MeshQuality>, d: &[u8], virt: usize) -> quality::GeometryQuality {
    let materials = materials.iter().map(|(d, s)| format!("drawable{d}_shader{s}")).collect();
    quality::GeometryQuality { lod, geometry, materials, before, after: mesh_quality(d, virt, l.buffers[geometry].g) }
}

/// One geometry's new mesh: positions in the game's axes, a normal and UV a vertex where known, triangles.
#[derive(Default, Clone)]
pub(crate) struct GeomMesh {
    pub(crate) pos: Vec<[f32; 3]>,
    pub(crate) nrm: Vec<Option<[f32; 3]>>,
    pub(crate) uv: Vec<Option<[f32; 2]>>,
    pub(crate) idx: Vec<u32>,
    /// a vertex's number for the vehicle's paints (the last byte of its first colour), where it is not the nearest
    /// old vertex's; may be shorter than `pos`
    pub(crate) paint: Vec<Option<u8>>,
    /// its place on UV set 29, the grain of a vehicle's materials, where it is not the nearest old vertex's; none, or one for each of `pos`
    pub(crate) grain: Vec<[f32; 2]>,
}

impl Layout {
    /// Whether a piece with this name lies in the entry. vicerpf's glTF of a vehicle also has its wheels, as
    /// drawables after the entry's own: they are entries of their own (vehicles_wheels.rpf).
    fn holds(&self, piece: Option<(usize, usize)>) -> bool {
        piece.is_none_or(|p| p.0 < self.numbers.iter().flatten().count())
    }

    /// Reads geometry `bi` again after `mesh_store::write` moved or resized its buffers.
    fn refresh(&mut self, d: &[u8], virt: usize, bi: usize) {
        let r = R { d, virt };
        let b = &mut self.buffers[bi];
        let Some(vd) = r.v(b.g + 8).and_then(|vb| r.p(vb + 0x18)) else { return };
        b.vd = vd;
        let at = |s: usize| r.u32(b.decl + 4 * s).unwrap_or(0) as usize;
        if let Some(next) = (1..52).filter(|&s| d[b.decl + 0xD0 + s] != 0).map(at).filter(|&o| o > at(0)).min() {
            b.n = (next - at(0)) / 8;
        }
        b.used = used_vertices(&r, b.g).unwrap_or(0).min(b.n);
        self.meshlets[bi] = (|| {
            let ml = r.v(r.v(b.g + 0x40)?)?;
            Some((ml, r.p(ml + 0x18)?))
        })();
    }

}

/// A meshlet's centre (three 12-bit `metres * 16 + 2047`) and a radius about that centre that holds all of `vs`
/// (half float, rounded up).
pub(crate) fn meshlet_sphere(vs: &[[f32; 3]]) -> ([u32; 3], u16) {
    let (lo, hi) = extent(vs).unwrap();
    let q: [u32; 3] = std::array::from_fn(|a| (((lo[a] + hi[a]) / 2.0 * 16.0).round() + 2047.0).clamp(0.0, 4095.0) as u32);
    let c: [f32; 3] = std::array::from_fn(|a| (q[a] as f32 - 2047.0) / 16.0);
    let radius = vs.iter().map(|v| (0..3).map(|a| (v[a] - c[a]).powi(2)).sum::<f32>().sqrt()).fold(0f32, f32::max) * 1.01 + 0.001;
    (q, half_ceil(radius))
}

/// Puts `m` into geometry `bi` (an index into `l.buffers`), whatever its size (mesh_store.rs: `d` grows when it has
/// to, and `l` follows). Each new vertex starts as a copy of the nearest old vertex of the geometry, every stream
/// (skin, tangents, colours, ...), then gets its own position, and its normal and UV where `m` has them. Returns the
/// number of meshlets, or why it can't be. Bounds are not touched (`grow_bounds`).
pub(crate) fn write_mesh(d: &mut Vec<u8>, virt: usize, l: &mut Layout, bi: usize, m: &GeomMesh) -> std::result::Result<usize, String> {
    if m.idx.iter().any(|&i| i as usize >= m.pos.len()) {
        return Err("a triangle's indices go past its vertices".into());
    }
    let g = l.buffers[bi].g;
    let mut new = mesh_store::read(d, virt, g).map_err(|e| format!("{e:#}"))?;
    let old = new.pos.len();
    let og = Grid::new(&new.pos);
    let old_uv = new.uvs();
    // the vertices that aren't an old one as it was: their tangents have to be found anew
    let mut fresh: Vec<usize> = Vec::new();
    for (i, q) in m.pos.iter().enumerate() {
        let near = og.nearest(&new.pos[..old], q, 8).or_else(|| {
            (0..old).min_by(|&x, &y| {
                let dist = |i: usize| (0..3).map(|a| (new.pos[i][a] - q[a]).powi(2)).sum::<f32>();
                dist(x).total_cmp(&dist(y))
            })
        });
        // where several lie in one place (a seam, the edge of a door), the one that also has its UV
        let uv_off = |v: usize| match (&old_uv, m.uv.get(i)) {
            (Some(old), Some(Some(t))) => (old[v][0] - t[0]).abs() + (old[v][1] - t[1]).abs(),
            _ => 0.0,
        };
        let near = near.unwrap_or(0);
        let near = og.around(&new.pos[near]).filter(|&v| (0..3).all(|a| (new.pos[v][a] - new.pos[near][a]).abs() < 1e-4)).min_by(|&x, &y| uv_off(x).total_cmp(&uv_off(y))).unwrap_or(near);
        let same = (0..3).all(|a| (new.pos[near][a] - q[a]).abs() < 1e-3) && uv_off(near) < 1e-3;
        let v = new.push_copy(near, *q) as usize;
        if !same {
            fresh.push(v);
        }
        if let Some(Some(n)) = m.nrm.get(i) {
            new.set_normal(v, *n);
        }
        if let Some(Some(t)) = m.uv.get(i) {
            new.set_uv(v, *t, 28..=28);
        }
        if let Some(Some(p)) = m.paint.get(i) {
            new.set_paint(v, *p);
        }
        if let Some(t) = m.grain.get(i) {
            new.set_uv(v, *t, 29..=29);
        }
    }
    new.idx = m.idx.iter().map(|i| i + old as u32).collect();
    if !m.grain.is_empty() {
        // the thinnest triangles can still be less than a step wide there
        new.open_flat(29, 2.0 / 8192.0);
        new.remake_tangents(old..new.pos.len());
    } else if !fresh.is_empty() {
        // also where the file has no UVs: with a normal of its own, the tangent of the point it was copied from can lie along it, and the
        // game's light goes black all around where that is drawn (0.7.0: the pitch-black shade of cars with rims of their own)
        let mut made = new.clone();
        made.remake_tangents(old..new.pos.len());
        for v in fresh {
            new.copy_tangent(v, &made);
        }
    }
    new.compact();
    let w = mesh_store::write(d, virt, g, &new).map_err(|e| format!("{e:#}"))?;
    l.refresh(d, virt, bi);
    Ok(w.meshlets)
}

/// The bones a model of a person's part lists at +0x28, by the hashes of their names in order (count +0x14); None for a model with them
/// in another form (`bone_sets`: vehicles).
fn listed_bones(d: &[u8], virt: usize, m: &Model) -> Option<usize> {
    let r = R { d, virt };
    let (n, at) = (r.u16(m.at + 0x14)? as usize, r.v(m.at + 0x28)?);
    let list: Vec<u32> = (0..n).map(|k| r.u32(at + 4 * k)).collect::<Option<_>>()?;
    (n > 0 && (list[0] == 0 || list[0] > 0xFFFF) && list.windows(2).all(|w| w[0] < w[1])).then_some(n)
}

/// `m` cut into a piece for each of `caps` (triangles, vertices), none larger than its own; None when they don't hold it. A piece
/// grows from triangle to triangle, those that need the fewest new vertices first, so that few are in two pieces.
fn share(m: &GeomMesh, caps: &[(usize, usize)]) -> Option<Vec<GeomMesh>> {
    let tris: Vec<[usize; 3]> = m.idx.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect();
    let mut at: Vec<Vec<usize>> = vec![Vec::new(); m.pos.len()];
    for (t, v) in tris.iter().enumerate() {
        v.iter().for_each(|&v| at[v].push(t));
    }
    let (mut gone, mut left, mut first) = (vec![false; tris.len()], tris.len(), 0);
    let mut out = Vec::new();
    for &(most_triangles, most_vertices) in caps {
        let mut piece = GeomMesh::default();
        let mut to: HashMap<usize, u32> = HashMap::new();
        // triangles beside the piece, by the new vertices they would bring when they were found
        let mut beside: [std::collections::VecDeque<usize>; 3] = Default::default();
        while left > 0 && piece.idx.len() / 3 < most_triangles {
            let next = (0..3).find_map(|k| {
                while let Some(t) = beside[k].pop_front() {
                    if !gone[t] {
                        return Some(t);
                    }
                }
                None
            });
            let t = next.unwrap_or_else(|| {
                while gone[first] {
                    first += 1;
                }
                first
            });
            let fresh = tris[t].iter().enumerate().filter(|(k, v)| !to.contains_key(v) && !tris[t][..*k].contains(v)).count();
            if to.len() + fresh > most_vertices {
                // one that only closes a gap may still fit
                if fresh > 1 && beside.iter().any(|b| !b.is_empty()) {
                    continue;
                }
                break;
            }
            (gone[t], left) = (true, left - 1);
            for &v in &tris[t] {
                let i = *to.entry(v).or_insert_with(|| {
                    piece.pos.push(m.pos[v]);
                    piece.nrm.push(m.nrm.get(v).copied().flatten());
                    piece.uv.push(m.uv.get(v).copied().flatten());
                    piece.pos.len() as u32 - 1
                });
                piece.idx.push(i);
            }
            for &n in tris[t].iter().flat_map(|&v| &at[v]).filter(|&&n| !gone[n]) {
                let new = tris[n].iter().filter(|v| !to.contains_key(v)).count();
                beside[new.min(2)].push_back(n);
            }
        }
        out.push(piece);
    }
    (left == 0).then_some(out)
}

/// `m` with no more than about `vertices` vertices and `triangles` triangles.
fn lighter(m: &GeomMesh, triangles: usize, vertices: usize) -> GeomMesh {
    let (keep, idx) = crate::parts::lighten_mesh(&m.pos, &m.idx, triangles, vertices, triangles);
    GeomMesh {
        pos: keep.iter().map(|v| m.pos[*v]).collect(),
        nrm: keep.iter().map(|&v| m.nrm.get(v).copied().flatten()).collect(),
        uv: keep.iter().map(|&v| m.uv.get(v).copied().flatten()).collect(),
        idx,
        grain: Vec::new(),
        paint: Vec::new(),
    }
}

/// `write_mesh` for the parts of a person: vertices start as copies of the nearest of all of `olds`, the geometries drawn with the same
/// shader and bone list as they were (`own` is this one's place among them), as their places say nothing of which one takes them.
fn write_worn(d: &mut Vec<u8>, virt: usize, l: &mut Layout, bi: usize, m: &GeomMesh, olds: &[mesh_store::Mesh], own: usize) -> std::result::Result<usize, String> {
    use rayon::prelude::*;
    let all: Vec<(usize, usize)> = olds.iter().enumerate().flat_map(|(k, o)| (0..o.pos.len()).map(move |v| (k, v))).collect();
    let uvs: Vec<_> = olds.iter().map(|o| o.uvs()).collect();
    let far = |q: &[f32; 3], (k, v): (usize, usize)| (0..3).map(|a| (olds[k].pos[v][a] - q[a]).powi(2)).sum::<f32>();
    let nearest: Vec<((usize, usize), usize)> = m
        .pos
        .par_iter()
        .enumerate()
        .map(|(i, q)| {
            let uv = |(k, v): (usize, usize)| match (&uvs[k], m.uv.get(i)) {
                (Some(old), Some(Some(t))) => (old[v][0] - t[0]).abs() + (old[v][1] - t[1]).abs(),
                _ => 0.0,
            };
            // to a tenth of a millimetre: where several lie in one place (a seam), the one that has its UV too
            let near = |x: &(usize, usize)| ((far(q, *x).sqrt() * 1e4) as u32, uv(*x));
            let any = all.iter().copied().min_by(|x, y| { let (x, y) = (near(x), near(y)); x.0.cmp(&y.0).then(x.1.total_cmp(&y.1)) }).unwrap_or((own, 0));
            let own = (0..olds[own].pos.len()).min_by(|&x, &y| far(q, (own, x)).total_cmp(&far(q, (own, y)))).unwrap_or(0);
            (any, own)
        })
        .collect();
    let mut new = mesh_store::Mesh { pos: m.pos.clone(), streams: Vec::new(), idx: m.idx.clone(), follows: olds[own].follows };
    for s in &olds[own].streams {
        let of = |&((k, v), mine): &((usize, usize), usize)| {
            let (from, v) = olds[k].stream(s.slot).filter(|o| o.size == s.size).map_or((s, mine), |o| (o, v));
            from.data[s.size * v..s.size * (v + 1)].iter().copied()
        };
        new.streams.push(mesh_store::Stream { data: nearest.iter().flat_map(of).collect(), ..s.clone() });
    }
    // a set of UVs that is of another size there
    for slot in 29..=31 {
        for (i, &((k, v), _)) in nearest.iter().enumerate() {
            if olds[k].stream(slot).map(|s| s.size) != olds[own].stream(slot).map(|s| s.size)
                && let Some(uv) = olds[k].uv_at(v, slot)
            {
                new.set_uv(i, uv, slot..=slot);
            }
        }
    }
    // the bone numbers carry more on some vertices, which is about the old mesh (garment.rs, `formed`)
    for s in new.streams.iter_mut().filter(|s| matches!(s.slot, 20 | 21) && s.size == 16) {
        for w in s.data.chunks_exact_mut(4) {
            let b = u32::from_le_bytes(w.try_into().unwrap()) & 0xFFF;
            w.copy_from_slice(&b.to_le_bytes());
        }
    }
    for i in 0..m.pos.len() {
        if let Some(Some(n)) = m.nrm.get(i) {
            new.set_normal(i, *n);
        }
        if let Some(Some(t)) = m.uv.get(i) {
            new.set_uv(i, *t, 28..=28);
        }
    }
    if m.uv.iter().any(Option::is_some) {
        new.remake_tangents(0..m.pos.len());
    }
    let w = mesh_store::write(d, virt, l.buffers[bi].g, &new).map_err(|e| format!("{e:#}"))?;
    l.refresh(d, virt, bi);
    Ok(w.meshlets)
}

/// Leaves geometry `bi` drawing nothing to see: one meshlet with one tiny triangle at its first vertex.
pub(crate) fn clear_geometry(d: &mut Vec<u8>, virt: usize, l: &mut Layout, bi: usize) -> std::result::Result<(), String> {
    let g = l.buffers[bi].g;
    let mut m = mesh_store::read(d, virt, g).map_err(|e| format!("{e:#}"))?;
    m.empty();
    mesh_store::write(d, virt, g, &m).map_err(|e| format!("{e:#}"))?;
    l.refresh(d, virt, bi);
    Ok(())
}

/// Every model box and drawable grown to hold the vertices the buffers have now (never shrunk).
///
/// A drawable's box need not be in its models' space: ped clothing (shirtpajama_mr1_000) has it 1 m higher than its
/// models' boxes and vertices. The shift is the one between the drawable's box and its models' boxes as they were;
/// where their two corners don't agree on one (to 5 cm), there is none. Grown without it, a garment's box and sphere took in
/// a metre below its feet.
pub(crate) fn grow_bounds(d: &mut [u8], l: &Layout) {
    // the models' own boxes as they were, and the vertices now, by drawable
    let mut was: Vec<Option<([f32; 3], [f32; 3])>> = vec![None; l.drawables.len()];
    let mut now: Vec<Option<([f32; 3], [f32; 3])>> = vec![None; l.drawables.len()];
    for (_, m) in &l.models {
        let ext: Vec<_> = m.geoms.iter().map(|&g| extent(&l.buffers[g].positions(d, l.buffers[g].n))).collect();
        let whole = ext.iter().fold(None, |acc, e| union(acc, *e));
        now[m.drawable] = union(now[m.drawable], whole);
        let Some(b) = m.boxes else { continue };
        // every box of the model, as it was
        for i in 0..if m.geoms.len() <= 1 { 1 } else { m.geoms.len() + 1 } {
            was[m.drawable] = union(was[m.drawable], Some(read_box(d, b + 32 * i)));
        }
        grow_boxes(d, b, &ext);
    }
    for (di, &o) in l.drawables.iter().enumerate() {
        let Some(all) = now[di] else { continue };
        let old = read_box(d, o + 0x30);
        let shift: [f32; 3] = match was[di] {
            Some(w) if (0..3).all(|a| ((old.0[a] - w.0[a]) - (old.1[a] - w.1[a])).abs() < 0.05) => std::array::from_fn(|a| ((old.0[a] - w.0[a]) + (old.1[a] - w.1[a])) / 2.0),
            _ => [0.0; 3],
        };
        let moved = (std::array::from_fn(|a| all.0[a] + shift[a]), std::array::from_fn(|a| all.1[a] + shift[a]));
        let bx = union(Some(old), Some(moved)).unwrap();
        write_box(d, o + 0x30, bx);
        let c: [f32; 3] = std::array::from_fn(|a| f32_at(d, o + 0x20 + 4 * a));
        let need = (0..3).map(|a| (c[a] - bx.0[a]).abs().max((bx.1[a] - c[a]).abs()).powi(2)).sum::<f32>().sqrt();
        if need > f32_at(d, o + 0x2C) {
            put_f32(d, o + 0x2C, need);
        }
    }
}

/// The box (min, max) a drawable says it has (+0x30, +0x40).
pub(crate) fn drawable_box(d: &[u8], l: &Layout, di: usize) -> ([f32; 3], [f32; 3]) {
    read_box(d, l.drawables[di] + 0x30)
}

/// Puts the meshes of `glb` (any topology, in the entry's own place: vicerpf's glTF of the entry, remodelled) into
/// the entry's geometries of detail level `lod` (0 = high, the list at +0x50; 1 to 3 the lists at +0x58 to +0x68).
/// A primitive whose material has the name of one of the entry's goes to the geometries of that material. Where there
/// are several (Blender makes them one), each piece that hangs together goes to the one whose vertices are nearest. A
/// primitive with another material goes to the geometry nearest to it. A geometry takes all it is given, however much
/// (`write_mesh`). With `clear`, the geometries of that level nothing went to draw nothing. The bounds grow to fit.
pub fn replace(d: &mut Vec<u8>, virt: usize, glb: &[u8], lod: usize, clear: bool) -> Result<ReplaceReport> {
    replace_prims_inner(d, virt, &read_glb(glb)?, lod, clear, true)
}

/// [`replace`] in the high detail; clothes and other parts of a person get the mesh in every level of detail, each as light as it has room
/// for. The report is the high detail's, with what the others refused.
pub fn replace_all(d: &mut Vec<u8>, virt: usize, glb: &[u8]) -> Result<ReplaceReport> {
    let clear = names_pieces(glb)?;
    let person: std::collections::BTreeSet<usize> = layout(d, virt)?.models.iter().filter(|(lod, m)| *lod > 0 && listed_bones(d, virt, m).is_some()).map(|m| m.0).collect();
    let mut report = replace(d, virt, glb, 0, clear)?;
    for lod in person {
        let far = replace(d, virt, glb, lod, clear)?;
        report.lower_lods -= (far.replaced + far.cleared).min(report.lower_lods);
        report.refused.extend(far.refused.into_iter().map(|why| format!("detail level {lod}: {why}")));
        report.mesh_quality.extend(far.mesh_quality);
        report.unmatched_primitives.extend(far.unmatched_primitives);
    }
    Ok(report)
}

/// [`replace`] with primitives already read (and chosen) from a glb.
pub(crate) fn replace_prims(d: &mut Vec<u8>, virt: usize, prims: &[Prim], lod: usize, clear: bool) -> Result<ReplaceReport> {
    replace_prims_inner(d, virt, prims, lod, clear, false)
}

fn replace_prims_inner(d: &mut Vec<u8>, virt: usize, prims: &[Prim], lod: usize, clear: bool, diagnostics: bool) -> Result<ReplaceReport> {
    let mut l = layout(d, virt)?;
    let mut report = ReplaceReport { primitives: prims.len(), ..Default::default() };
    ensure!(prims.iter().any(|p| l.holds(p.piece)), "the glTF has nothing of this entry's mesh");
    let names = pieces(&l, lod);
    let level: Vec<usize> = names.iter().map(|n| n.0).collect();
    report.lower_lods = l.buffers.len() - level.len();

    // the old vertices of the level's geometries, and which geometry each is
    let olds: Vec<Vec<[f32; 3]>> = level.iter().map(|&b| l.buffers[b].positions(d, if l.buffers[b].used > 0 { l.buffers[b].used } else { l.buffers[b].n })).collect();
    ensure!(olds.iter().any(|o| !o.is_empty()), "the entry has no geometry with quantized positions at detail level {lod}");
    /// The vertices of some geometries, to ask which of them lies nearest to others.
    struct Near {
        of: Vec<usize>,
        all: Vec<[f32; 3]>,
        owner: Vec<usize>,
        grid: Grid,
    }
    impl Near {
        fn new(of: Vec<usize>, olds: &[Vec<[f32; 3]>]) -> Self {
            let all: Vec<[f32; 3]> = of.iter().flat_map(|&k| olds[k].iter().copied()).collect();
            let owner = of.iter().flat_map(|&k| std::iter::repeat_n(k, olds[k].len())).collect();
            Self { of, grid: Grid::new(&all), all, owner }
        }
        /// The geometry most of `ps` are nearest to.
        fn most<'a>(&self, ps: impl Iterator<Item = &'a [f32; 3]>) -> usize {
            if self.of.len() == 1 || self.all.is_empty() {
                return self.of[0];
            }
            let mut votes: HashMap<usize, usize> = HashMap::new();
            for q in ps {
                let near = self.grid.nearest(&self.all, q, 8).or_else(|| {
                    (0..self.all.len()).min_by(|&x, &y| {
                        let dist = |i: usize| (0..3).map(|a| (self.all[i][a] - q[a]).powi(2)).sum::<f32>();
                        dist(x).total_cmp(&dist(y))
                    })
                });
                *votes.entry(self.owner[near.unwrap()]).or_default() += 1;
            }
            votes.into_iter().max_by_key(|v| (v.1, std::cmp::Reverse(v.0))).map_or(self.of[0], |v| v.0)
        }
    }

    // (primitive, its triangles) of each geometry
    let mut given: Vec<Vec<(usize, Vec<usize>)>> = vec![Vec::new(); level.len()];
    let mut by_piece: HashMap<(usize, usize), Near> = HashMap::new();
    let mut any: Option<Near> = None;
    for (pi, p) in prims.iter().enumerate() {
        if !l.holds(p.piece) {
            report.elsewhere += 1;
            if diagnostics {
                report.unmatched(lod, p, quality::UnmatchedAction::OtherDrawable, None);
            }
            continue;
        }
        let own: Vec<usize> = p.piece.map_or(Vec::new(), |piece| (0..level.len()).filter(|&k| names[k].1.contains(&piece)).collect());
        if own.is_empty() {
            report.unnamed += 1;
            let near = any.get_or_insert_with(|| Near::new((0..level.len()).collect(), &olds));
            let k = near.most(p.positions.iter());
            given[k].push((pi, (0..p.indices.len() / 3).collect()));
            if diagnostics {
                let action = if p.piece.is_some() { quality::UnmatchedAction::MissingMaterialAtLevel } else { quality::UnmatchedAction::UnnamedMaterial };
                report.unmatched(lod, p, action, Some(level[k]));
            }
            continue;
        }
        let near = by_piece.entry(p.piece.unwrap()).or_insert_with(|| Near::new(own, &olds));
        if near.of.len() == 1 {
            given[near.of[0]].push((pi, (0..p.indices.len() / 3).collect()));
            continue;
        }
        let mut parts: HashMap<usize, Vec<usize>> = HashMap::new();
        for island in p.islands() {
            let k = near.most(island.iter().flat_map(|&t| &p.indices[3 * t..3 * t + 3]).map(|&i| &p.positions[i as usize]));
            parts.entry(k).or_default().extend(island);
        }
        for (k, triangles) in parts {
            given[k].push((pi, triangles));
        }
    }

    // Clothes, heads and hair: the game makes room for the vertices each geometry of theirs has, and draws one with more as planes
    // through the whole world (garment.rs, runs g5 to g12 and conv g3). So what goes to the geometries of one shader is shared
    // among all of them, and made lighter when they have no room for it.
    let mut taken = vec![false; level.len()];
    let worn: Vec<(usize, usize)> = l.models.iter().enumerate().filter(|(_, (lv, m))| *lv == lod && listed_bones(d, virt, m).is_some())
        .flat_map(|(mi, (_, m))| m.shaders.iter().map(move |&s| (mi, s))).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    for (mi, shader) in worn {
        let m = &l.models[mi].1;
        let ks: Vec<usize> = m.geoms.iter().zip(&m.shaders).filter(|g| *g.1 == shader).filter_map(|(g, _)| level.iter().position(|b| b == g)).filter(|&k| !taken[k]).collect();
        let whole: Vec<GeomMesh> = ks.iter().map(|&k| gathered(prims, &given[k])).collect();
        if whole.iter().all(|m| m.idx.is_empty()) {
            continue;
        }
        let olds = ks.iter().map(|&k| mesh_store::read(d, virt, l.buffers[level[k]].g)).collect::<Result<Vec<_>>>()?;
        let caps: Vec<(usize, usize)> = olds.iter().map(|o| (o.idx.len() / 3, o.pos.len())).collect();
        let fits = |ms: &[GeomMesh]| ms.iter().zip(&caps).all(|(m, c)| m.idx.len() / 3 <= c.0 && m.pos.len() <= c.1);
        let pieces = if fits(&whole) {
            whole
        } else {
            let mut one = GeomMesh::default();
            for m in &whole {
                let from = one.pos.len() as u32;
                one.pos.extend(&m.pos);
                one.nrm.extend(&m.nrm);
                one.uv.extend(&m.uv);
                one.idx.extend(m.idx.iter().map(|i| i + from));
            }
            let (triangles, vertices) = caps.iter().fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
            let mut shared = share(&one, &caps);
            for part in (8..=19).rev() {
                if shared.is_some() {
                    break;
                }
                let less = lighter(&one, triangles * part / 20, vertices * part / 20);
                shared = share(&less, &caps);
                if shared.is_some() {
                    *report.lightened.get_or_insert(0) += one.pos.len();
                }
            }
            let Some(shared) = shared else {
                report.refused.push(format!("shader{shader}: it has room for {vertices} points and {triangles} triangles, and the new mesh can't be made that light"));
                ks.iter().for_each(|&k| taken[k] = true);
                continue;
            };
            shared
        };
        // a sleeve longer than the old one's, say
        let here: Vec<[f32; 3]> = olds.iter().flat_map(|o| o.pos.iter().copied()).collect();
        let grid = Grid::new(&here);
        let near_any = |q: &[f32; 3]| grid.nearest(&here, q, 8).is_some_and(|i| (0..3).map(|a| (here[i][a] - q[a]).powi(2)).sum::<f32>() < FAR * FAR);
        for (own, (&k, piece)) in ks.iter().zip(&pieces).enumerate() {
            taken[k] = true;
            if piece.idx.is_empty() {
                match clear && clear_geometry(d, virt, &mut l, level[k]).is_ok() {
                    true => report.cleared += 1,
                    false => report.kept += 1,
                }
                continue;
            }
            match write_worn(d, virt, &mut l, level[k], piece, &olds, own) {
                Ok(meshlets) => {
                    report.replaced += 1;
                    report.vertices += piece.pos.len();
                    report.triangles += piece.idx.len() / 3;
                    report.meshlets += meshlets;
                    report.far += piece.pos.iter().filter(|q| !near_any(q)).count();
                    if diagnostics {
                        let before = Some(quality::measure(&olds[own].pos, &olds[own].idx));
                        report.mesh_quality.push(quality_row(&l, lod, level[k], &names[k].1, before, d, virt));
                    }
                }
                Err(why) => report.refused.push(format!("shader{shader}: {why}")),
            }
        }
    }

    for (k, &bi) in level.iter().enumerate() {
        if taken[k] {
            continue;
        }
        if given[k].iter().all(|g| g.1.is_empty()) {
            if clear && clear_geometry(d, virt, &mut l, bi).is_ok() {
                report.cleared += 1;
            } else {
                report.kept += 1;
            }
            continue;
        }
        let m = gathered(prims, &given[k]);
        let before = diagnostics.then(|| mesh_quality(d, virt, l.buffers[bi].g)).flatten();
        match write_mesh(d, virt, &mut l, bi, &m) {
            Ok(meshlets) => {
                report.replaced += 1;
                report.vertices += m.pos.len();
                report.triangles += m.idx.len() / 3;
                report.meshlets += meshlets;
                if diagnostics {
                    report.mesh_quality.push(quality_row(&l, lod, bi, &names[k].1, before, d, virt));
                }
            }
            Err(why) => report.refused.push(match names[k].1.first() {
                Some((drawable, shader)) => format!("drawable{drawable}_shader{shader}: {why}"),
                None => format!("geometry {k}: {why}"),
            }),
        }
    }
    if report.replaced + report.cleared > 0 {
        grow_bounds(d, &l);
    }
    Ok(report)
}

/// Farther than this from the old mesh, in metres, a vertex of a person's part takes its bones from another place of the body.
const FAR: f32 = 0.08;

/// The mesh a geometry is given: triangles of the primitives, one primitive after another.
fn gathered(prims: &[Prim], given: &[(usize, Vec<usize>)]) -> GeomMesh {
    let mut m = GeomMesh::default();
    for (pi, triangles) in given {
        let p = &prims[*pi];
        let mut to = vec![u32::MAX; p.positions.len()];
        for i in triangles.iter().flat_map(|&t| &p.indices[3 * t..3 * t + 3]).map(|&i| i as usize) {
            if to[i] == u32::MAX {
                to[i] = m.pos.len() as u32;
                m.pos.push(p.positions[i]);
                m.nrm.push(p.normals.as_ref().map(|n| n[i]));
                m.uv.push(p.uvs.as_ref().map(|u| u[i]));
            }
            m.idx.push(to[i]);
        }
    }
    m
}

/// The geometries of a detail level (indices into `Layout::buffers`), each with the (drawable, shader) it draws with.
/// A place 16 bytes into a drawable looks like one whose high detail is the true one's low: vicerpf's glTF doesn't
/// have those, so they aren't in here either.
fn pieces(l: &Layout, lod: usize) -> Vec<(usize, Vec<(usize, usize)>)> {
    let mut out: std::collections::BTreeMap<usize, Vec<(usize, usize)>> = Default::default();
    for (_, m) in l.models.iter().filter(|(lv, _)| *lv == lod) {
        for (&g, &s) in m.geoms.iter().zip(&m.shaders) {
            if let Some(d) = l.numbers[m.drawable] {
                out.entry(g).or_default().push((d, s));
            }
        }
    }
    out.into_iter().collect()
}

/// The box about the meshes of `glb`, in the game's space (z up), where its nodes put them.
pub fn glb_box(glb: &[u8]) -> Result<([f32; 3], [f32; 3])> {
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in read_glb(glb)? {
        for v in &p.positions {
            for a in 0..3 {
                lo[a] = lo[a].min(v[a]);
                hi[a] = hi[a].max(v[a]);
            }
        }
    }
    ensure!(lo[0] <= hi[0], "the glTF has no mesh");
    Ok((lo, hi))
}

/// Whether `glb` (vicerpf's glTF of this entry, edited) still has the entry's own mesh: the same number of triangles
/// in every material. Then `import` can write what was moved; else the mesh was rebuilt, and `replace` has to.
pub fn same_mesh(d: &[u8], virt: usize, glb: &[u8]) -> Result<bool> {
    let l = layout(d, virt)?;
    let prims: Vec<Prim> = read_glb(glb)?.into_iter().filter(|p| l.holds(p.piece)).collect();
    let named = prims.iter().all(|p| p.piece.is_some());
    let mut left: HashMap<Option<(usize, usize)>, i64> = HashMap::new();
    for (_, m) in l.models.iter().filter(|(lv, _)| *lv == 0) {
        let Some(number) = l.numbers[m.drawable] else { continue };
        for (&g, &s) in m.geoms.iter().zip(&m.shaders) {
            let triangles = mesh_store::triangles(d, virt, l.buffers[g].g)?;
            *left.entry(named.then_some((number, s))).or_default() += triangles as i64;
        }
    }
    for p in &prims {
        let key = p.piece.filter(|_| named);
        // a piece with positions of another form: neither way can write it
        if l.skipped == 0 || left.contains_key(&key) {
            *left.entry(key).or_default() -= p.indices.len() as i64 / 3;
        }
    }
    Ok(left.values().all(|&n| n == 0))
}

/// Has what an edit moved in a vehicle's model `d` stay where it is once a door opens or the car is hit (mesh_store.rs `bind`): `before` is the
/// model as it was. Nothing in other models. Returns how many vertices were tied to their bones.
pub fn keep_shape(d: &mut [u8], virt: usize, before: &[u8]) -> Result<usize> {
    let (l, was) = (layout(d, virt)?, layout(before, virt)?);
    let old: Vec<_> = was.buffers.iter().map(|b| mesh_store::read(before, virt, b.g).ok()).collect();
    if l.buffers.len() != old.len() || !old.iter().flatten().any(|m| m.bends()) {
        return Ok(0);
    }
    let mut tied = 0;
    for (b, old) in l.buffers.iter().zip(&old) {
        let Some(old) = old else { continue };
        let mut m = mesh_store::read(d, virt, b.g)?;
        let n = m.rebind(old);
        if let Some(s) = m.stream(33).filter(|_| n > 0) {
            mesh_store::put_stream(d, virt, b.g, s)?;
            tied += n;
        }
    }
    Ok(tied)
}

/// Whether the glTF's materials are named as vicerpf names those of an entry.
pub fn names_pieces(glb: &[u8]) -> Result<bool> {
    Ok(read_glb(glb)?.iter().any(|p| p.piece.is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacement_reports_native_topology_and_unmatched_primitives() {
        let (virt, geometry, vb, object, meshlets, decl) = (0x800, 0x120, 0x1a0, 0x210, 0x240, 0x300);
        let mut stock = vec![0u8; virt + 0x600];
        let write = |d: &mut [u8], at, bytes: &[u8]| d[at..at + bytes.len()].copy_from_slice(bytes);
        // One drawable with one model, one geometry, and one writable normal stream.
        for (at, offset) in [(0x50, 0x90), (0x90, 0xa0), (0xa0, 0xb0), (0xb8, 0xf0), (0xf0, geometry), (geometry + 8, vb),
            (geometry + 0x40, object), (object, meshlets), (vb + 0x40, decl)] {
            write(&mut stock, at, &(0x5000_0000 + offset as u64).to_le_bytes());
        }
        for at in [0x98, 0xe6] {
            write(&mut stock, at, &1u16.to_le_bytes());
        }
        for at in [vb + 0xc, meshlets + 0xc] {
            write(&mut stock, at, &4u16.to_le_bytes());
        }
        for (at, offset) in [(vb + 0x18, 0), (meshlets + 0x18, 0x300)] {
            write(&mut stock, at, &(0x6000_0000u64 + offset).to_le_bytes());
        }
        for at in [vb + 8, meshlets + 8] {
            write(&mut stock, at, &192u32.to_le_bytes());
        }
        write(&mut stock, decl, &128u32.to_le_bytes());
        write(&mut stock, decl + 16, &152u32.to_le_bytes());
        stock[decl + 0xd0] = 8;
        stock[decl + 0xd4] = 4;
        stock[decl + 0x104] = 0x10;
        stock[decl + 0x108] = 0x29;
        write(&mut stock, virt + 0x6c, &2u32.to_le_bytes());
        let a = [[0.,0.,0.], [1.,0.,0.], [0.,1.,0.]];
        let b = [[1.,0.,0.], [1.,1.,0.], [0.,1.,0.]];
        let c = [[2.,0.,0.], [3.,0.,0.], [2.,1.,0.]];
        let seed = mesh_store::Mesh { pos: a.to_vec(), idx: vec![0,1,2], follows: None,
            streams: vec![mesh_store::Stream { slot: 4, size: 4, format: 0x29, data: vec![0; 12] }] };
        mesh_store::write(&mut stock, virt, geometry, &seed).unwrap();
        assert_eq!(mesh_store::read(&stock, virt, geometry).unwrap().idx.len(), 3);

        let prim = |number, material: &str, points: [[f32; 3]; 3]| Prim {
            from: (0, number), material: Some(material.into()), piece: piece_named(material), mesh: None, material_index: None,
            colour: None, positions: points.to_vec(), normals: None, uvs: None, indices: vec![0,1,2], uvs_at: None,
        };
        let input = [prim(0, "drawable0_shader0", a), prim(1, "drawable0_shader2", b),
            prim(2, "drawable1_shader0", a), prim(3, "paint", c)];
        let mut plain = stock.clone();
        replace_prims(&mut plain, virt, &input, 0, false).unwrap();
        let result = replace_prims_inner(&mut stock, virt, &input, 0, false, true).unwrap();
        assert_eq!(stock, plain, "the report must not affect native writeout");
        let json = serde_json::to_value(result).unwrap();
        assert_eq!(json["replaced"], 1, "{json}");
        let row = &json["meshQuality"][0];
        assert_eq!(row["geometry"], 0);
        assert_eq!(row["before"]["triangles"], 1);
        assert_eq!(row["before"]["boundaryEdges"], 3);
        assert_eq!(row["after"]["triangles"], 3);
        assert_eq!(row["after"]["boundaryEdges"], 7);
        assert_eq!(json["unmatchedPrimitives"][0]["action"], "missingMaterialAtLevel");
        assert_eq!(json["unmatchedPrimitives"][0]["targetGeometry"], 0);
        assert_eq!(json["unmatchedPrimitives"][1]["action"], "otherDrawable");
        assert!(json["unmatchedPrimitives"][1]["targetGeometry"].is_null());
        assert_eq!(json["unmatchedPrimitives"][2]["action"], "unnamedMaterial");
        assert_eq!(json["unmatchedPrimitives"][2]["primitive"], 3);
    }

    #[test]
    fn a_picture_is_put_on_as_its_material_says() {
        // the second set of UVs, twice as often, a quarter turn, moved by half
        let json = |material: serde_json::Value| {
            let mut bin = Vec::new();
            for v in [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 9.0, 9.0, 9.0, 9.0, 9.0, 9.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0] {
                bin.extend_from_slice(&v.to_le_bytes());
            }
            let view = |from: usize, n: usize| serde_json::json!({ "buffer": 0, "byteOffset": from, "byteLength": n });
            let list = |view: usize, kind: &str| serde_json::json!({ "bufferView": view, "componentType": 5126, "count": 3, "type": kind });
            let mut json = serde_json::to_vec(&serde_json::json!({
                "asset": { "version": "2.0" }, "buffers": [{ "byteLength": bin.len() }],
                "bufferViews": [view(0, 36), view(36, 24), view(60, 24)], "accessors": [list(0, "VEC3"), list(1, "VEC2"), list(2, "VEC2")],
                "materials": [{ "pbrMetallicRoughness": { "baseColorTexture": material } }],
                "meshes": [{ "primitives": [{ "attributes": { "POSITION": 0, "TEXCOORD_0": 1, "TEXCOORD_1": 2 }, "material": 0 }] }], "nodes": [{ "mesh": 0 }],
            }))
            .unwrap();
            json.resize(json.len().next_multiple_of(4), b' ');
            let mut glb = b"glTF".to_vec();
            for n in [2, (28 + json.len() + bin.len()) as u32, json.len() as u32] {
                glb.extend_from_slice(&n.to_le_bytes());
            }
            glb.extend_from_slice(b"JSON");
            glb.extend_from_slice(&json);
            glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
            glb.extend_from_slice(b"BIN\0");
            glb.extend_from_slice(&bin);
            read_glb(&glb).unwrap()[0].uvs.clone().unwrap()
        };
        assert_eq!(json(serde_json::json!({ "index": 0 })), [[9.0; 2]; 3]);
        assert_eq!(json(serde_json::json!({ "index": 0, "texCoord": 1 })), [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]);
        let turned = json(serde_json::json!({ "index": 0, "extensions": { "KHR_texture_transform": { "texCoord": 1, "offset": [0.5, 0.0], "scale": [2.0, 2.0], "rotation": std::f64::consts::FRAC_PI_2 } } }));
        for (is, should) in turned.iter().zip([[0.5, 0.0], [0.5, -2.0], [2.5, 0.0]]) {
            assert!((0..2).all(|k| (is[k] - should[k]).abs() < 1e-5), "{turned:?}");
        }
    }

    #[test]
    fn a_mesh_grows_its_own_box() {
        let cube = |r: f32| ([-r; 3], [r; 3]);
        // the whole, then two meshes; the second one gets a part a long way off
        let mut d = vec![0u8; 96];
        [cube(2.0), cube(1.0), cube(2.0)].into_iter().enumerate().for_each(|(i, b)| write_box(&mut d, 32 * i, b));
        let far = ([-0.5, -5.0, 0.0], [0.5, -4.0, 1.0]);
        grow_boxes(&mut d, 0, &[Some(cube(0.5)), Some(far)]);
        assert_eq!(read_box(&d, 0), ([-2.0, -5.0, -2.0], [2.0; 3]), "the whole model");
        assert_eq!(read_box(&d, 32), cube(1.0), "the mesh nothing happened to");
        assert_eq!(read_box(&d, 64), ([-2.0, -5.0, -2.0], [2.0; 3]), "the mesh that grew");
        // a model of one mesh has one box, and one without points leaves it alone
        let mut one = vec![0u8; 64];
        write_box(&mut one, 0, cube(1.0));
        grow_boxes(&mut one, 0, &[Some(far)]);
        assert_eq!((read_box(&one, 0), &one[32..]), (([-1.0, -5.0, -1.0], [1.0; 3]), &[0u8; 32][..]));
        grow_boxes(&mut one, 0, &[None]);
        assert_eq!(read_box(&one, 0).0[1], -5.0);
    }

    /// In how many of the models of the entries in the file VCS_LIST (one a line) the bone sets are those of the meshes (VCS_GAME,
    /// VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn the_bones_of_the_meshes() {
        use rayon::prelude::*;
        let game = std::path::PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = crate::toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(std::path::PathBuf::from)).unwrap();
        let list = std::fs::read_to_string(std::env::var("VCS_LIST").unwrap()).unwrap();
        let found: Vec<(bool, usize, usize, usize)> = list
            .lines()
            .collect::<Vec<_>>()
            .par_iter()
            .filter_map(|e| {
                let (d, virt, _) = crate::parts::resource(&reader, &game, e, None).ok()?;
                let l = layout(&d, virt).ok()?;
                let r = R { d: &d, virt };
                let with: Vec<bool> = l.models.iter().map(|(_, m)| r.v(m.at + 0x28).is_some()).collect();
                let sets = bone_sets(&d, virt, &l);
                // written again from the meshes nothing is another than it was, but for the odd ones
                let mut again = d.clone();
                set_bones(&mut again, virt, &l, &sets, |_| true).unwrap();
                Some((e.contains("/vehicles/"), with.iter().filter(|w| **w).count(), sets.iter().flatten().count(), (again != d) as usize))
            })
            .collect();
        for vehicles in [true, false] {
            let of = |f: fn(&(bool, usize, usize, usize)) -> usize| found.iter().filter(|x| x.0 == vehicles).map(f).sum::<usize>();
            println!("{}: {} files, {} models with sets, {} of them by their meshes, {} files other when written again", if vehicles { "vehicles" } else { "others" }, of(|_| 1), of(|x| x.1), of(|x| x.2), of(|x| x.3));
        }
    }

    #[test]
    fn a_mesh_tells_its_bones() {
        let mesh = |follows: Option<u16>, bones: &[u8]| mesh_store::Mesh {
            pos: vec![[0.0; 3]; bones.len()],
            streams: vec![mesh_store::Stream { slot: 20, size: 1, format: 62, data: bones.to_vec() }],
            idx: (0..bones.len() as u32).collect(),
            follows,
        };
        let set = |bones: &[usize]| {
            let mut s = [0u8; BONE_SET];
            bones.iter().for_each(|b| s[b / 8] |= 1 << (b % 8));
            s
        };
        assert_eq!(followed(&mesh(None, &[21, 21, 3])), set(&[0, 3, 21]));
        assert_eq!(followed(&mesh(Some(300), &[])), set(&[0, 300]));
        // a corner no triangle uses tells nothing
        let mut m = mesh(None, &[5, 5, 5, 9]);
        m.idx = vec![0, 1, 2];
        assert_eq!(followed(&m), set(&[0, 5]));
    }

    /// Which of a model's boxes is the whole model's: over the entries in the file VCS_LIST (one a line), how many models
    /// with several meshes fit their boxes with the whole one first, and how many with it last (VCS_GAME, VCS_NAMES).
    #[test]
    #[ignore = "needs the game"]
    fn the_order_of_the_boxes() {
        use rayon::prelude::*;
        let game = std::path::PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = crate::toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(std::path::PathBuf::from)).unwrap();
        let list = std::fs::read_to_string(std::env::var("VCS_LIST").unwrap()).unwrap();
        let found: Vec<(String, [usize; 4])> = list
            .lines()
            .collect::<Vec<_>>()
            .par_iter()
            .filter_map(|e| {
                let (d, virt, _) = crate::parts::resource(&reader, &game, e, None).ok()?;
                let l = layout(&d, virt).ok()?;
                let mut n = [0; 4];
                for (_, m) in &l.models {
                    let Some(b) = m.boxes.filter(|_| m.geoms.len() > 1) else { continue };
                    let ext: Vec<_> = m.geoms.iter().map(|&g| extent(&l.buffers[g].positions(&d, l.buffers[g].n)).unwrap()).collect();
                    let fits = |o: usize| ext.iter().enumerate().all(|(i, e)| {
                        let w = read_box(&d, b + 32 * (i + o));
                        (0..3).all(|a| w.0[a] <= e.0[a] + 0.01 && w.1[a] >= e.1[a] - 0.01)
                    });
                    n[match (fits(1), fits(0)) { (true, false) => 0, (false, true) => 1, (true, true) => 2, _ => 3 }] += 1;
                }
                Some((e.rsplit('.').next().unwrap_or("").to_string(), n))
            })
            .collect();
        let mut by: std::collections::BTreeMap<String, (usize, [usize; 4])> = Default::default();
        for (k, n) in found {
            let e = by.entry(k).or_default();
            e.0 += 1;
            (0..4).for_each(|i| e.1[i] += n[i]);
        }
        println!("kind: files, models [whole first, whole last, either, neither]\n{by:#?}");
    }

    #[test]
    fn a_mesh_is_shared_within_the_room_there_is() {
        // 20 by 20 squares: 441 vertices, 800 triangles
        let mut m = GeomMesh::default();
        for i in 0..441 {
            m.pos.push([(i % 21) as f32, (i / 21) as f32, 0.0]);
            m.nrm.push(None);
            m.uv.push(Some([i as f32, 0.0]));
        }
        for i in (0..420u32).filter(|i| i % 21 != 20) {
            m.idx.extend([i, i + 1, i + 21, i + 1, i + 22, i + 21]);
        }
        let caps = [(300, 160), (300, 200), (400, 250)];
        let pieces = share(&m, &caps).expect("it fits");
        assert_eq!(pieces.iter().map(|p| p.idx.len() / 3).sum::<usize>(), 800, "every triangle is in one of them");
        for (p, c) in pieces.iter().zip(caps) {
            assert!(p.idx.len() / 3 <= c.0 && p.pos.len() <= c.1);
            assert!(p.idx.iter().all(|&i| (i as usize) < p.pos.len()));
            assert!(p.pos.iter().zip(&p.uv).all(|(q, uv)| uv.unwrap()[0] == q[0] + 21.0 * q[1]), "a vertex keeps its own UV");
        }
        assert!(share(&m, &[(300, 160), (300, 160)]).is_none(), "too little room");
        let less = lighter(&m, 200, 120);
        assert!(less.pos.len() <= 120 && less.idx.len() / 3 <= 200 && !less.idx.is_empty());
    }

    #[test]
    fn halves_round_up() {
        for x in [0.0f32, 0.001, 0.29, 0.5, 1.0, 3.3, 100.7] {
            let h = half_ceil(x);
            let back = f32::from_bits(((h as u32 >> 10) + 112) << 23 | (h as u32 & 0x3FF) << 13);
            assert!(h == 0 || back >= x, "{x} -> {h:#x} = {back}");
        }
    }

    #[test]
    fn pieces_are_named() {
        assert_eq!(piece_named("drawable0_shader12"), Some((0, 12)));
        assert_eq!(piece_named("drawable3_shader1.001"), Some((3, 1)));
        assert_eq!(piece_named("Material.001"), None);
        assert_eq!(piece_named("drawable_shader"), None);
    }

    #[test]
    fn nodes_place_meshes() {
        // a quarter turn about y, twice the size, a metre up; its parent a metre along x
        let json = serde_json::json!({ "meshes": [{}], "nodes": [
            { "mesh": 0, "rotation": [0.0, 0.5f64.sqrt(), 0.0, 0.5f64.sqrt()], "scale": [2.0, 2.0, 2.0], "translation": [0.0, 1.0, 0.0] },
            { "children": [0], "translation": [1.0, 0.0, 0.0] } ] });
        let placed = placed_meshes(&json).unwrap();
        assert_eq!(placed.len(), 1);
        let mut p = Prim { from: (0, 0), piece: None, material: None, material_index: None, colour: None, mesh: None, positions: vec![[1.0, 0.0, 0.0]], normals: Some(vec![[1.0, 0.0, 0.0]]), uvs: None, uvs_at: None, indices: vec![] };
        p.place(&placed[0].1.unwrap());
        // the glTF's (1, 0, 0) turns to (0, 0, -1), in the game's axes (0, 1, 0)
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-5);
        assert!(near(p.positions[0], [1.0, 2.0, 1.0]), "{:?}", p.positions[0]);
        assert!(near(p.normals.unwrap()[0], [0.0, 1.0, 0.0]));
    }

    #[test]
    fn mirrored_meshes_keep_their_outside() {
        let json = serde_json::json!({ "nodes": [{ "mesh": 0, "scale": [-1.0, 1.0, 1.0] }] });
        let mut p = Prim { from: (0, 0), piece: None, material: None, material_index: None, colour: None, mesh: None, positions: vec![[1.0, 0.0, 0.0]], normals: Some(vec![[1.0, 0.0, 0.0]]), uvs: None, uvs_at: None, indices: vec![0, 1, 2] };
        p.place(&placed_meshes(&json).unwrap()[0].1.unwrap());
        assert_eq!((p.positions[0], p.normals.unwrap()[0], p.indices), ([-1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], vec![0, 2, 1]));
    }

    #[test]
    fn islands_weld_seams() {
        let p = |x: f32| [x, 0.0, 0.0];
        let p = Prim { from: (0, 0), piece: None, material: None, material_index: None, colour: None, mesh: None, positions: vec![p(0.0), p(1.0), p(2.0), p(2.0), p(3.0), p(4.0), p(7.0), p(8.0), p(9.0)], normals: None, uvs: None, uvs_at: None, indices: (0..9).collect() };
        assert_eq!(p.islands(), vec![vec![0, 1], vec![2]]);
    }

    #[test]
    fn fields_pack_back() {
        for q in [0u64, u64::MAX, 0x0123_4567_89AB_CDEF, 0xFEDC_BA98_7654_3210] {
            assert_eq!(pack(unpack(q)), q);
        }
    }

    /// Which of the entries in the file VCS_LIST (one a line) have models that list their bones, as persons' parts do (VCS_GAME,
    /// VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn who_lists_bones() {
        use rayon::prelude::*;
        let game = std::path::PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = crate::toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(std::path::PathBuf::from)).unwrap();
        let list = std::fs::read_to_string(std::env::var("VCS_LIST").unwrap()).unwrap();
        let found: Vec<(String, usize, usize)> = list.lines().collect::<Vec<_>>().par_iter().filter_map(|e| {
            let (d, virt, _) = crate::parts::resource(&reader, &game, e, None).ok()?;
            let l = layout(&d, virt).ok()?;
            Some((format!("{} {}", e.rsplit('/').nth(1)?, e.rsplit('.').next()?), l.models.len(), l.models.iter().filter(|m| listed_bones(&d, virt, &m.1).is_some()).count()))
        }).collect();
        let mut by: std::collections::BTreeMap<String, (usize, usize, usize)> = Default::default();
        for (k, all, with) in found {
            let b = by.entry(k).or_default();
            *b = (b.0 + 1, b.1 + all, b.2 + with);
        }
        by.iter().for_each(|(k, b)| println!("{k}: {} files, {} models, {} list their bones", b.0, b.1, b.2));
    }

    /// Each piece of the ped part VCS_ENTRY: level, model, shader, vertices, triangles, streams, bones (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn the_pieces_of_a_part() {
        let game = std::path::PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = crate::toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(std::path::PathBuf::from)).unwrap();
        for e in std::env::var("VCS_ENTRY").unwrap().split(';') {
            println!("{e}");
            let (d, virt, _) = crate::parts::resource(&reader, &game, e, None).unwrap();
            let l = layout(&d, virt).unwrap();
            for (lod, m) in &l.models {
                let bones = u16::from_le_bytes(d[m.at + 0x14..m.at + 0x16].try_into().unwrap());
                for (&g, &s) in m.geoms.iter().zip(&m.shaders) {
                    let mesh = mesh_store::read(&d, virt, l.buffers[g].g).unwrap();
                    let (lo, hi) = extent(&mesh.pos).unwrap();
                    let high = mesh.streams.iter().filter(|s| matches!(s.slot, 20 | 21) && s.size == 16).flat_map(|s| s.data.chunks_exact(4)).filter(|w| w[1] > 15 || w[2] + w[3] > 0).count();
                    println!("  lod {lod} drawable {:?} model {:x} bones {bones} geometry {g} shader {s}: {} vertices (n {} used {}), {} triangles, x {:.2}..{:.2} z {:.2}..{:.2}, high {high}, streams {:?}", l.numbers[m.drawable], m.at, mesh.pos.len(), l.buffers[g].n, l.buffers[g].used, mesh.idx.len() / 3, lo[0], hi[0], lo[2], hi[2], mesh.streams.iter().map(|s| (s.slot, s.size)).collect::<Vec<_>>());
                }
            }
        }
    }
}
