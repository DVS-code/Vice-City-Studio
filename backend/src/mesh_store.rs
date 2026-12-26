//! One geometry of a model resource, read whole and written back at any size.
//!
//! A geometry's vertices and meshlets lie in the resource's physical block. The game takes the size of that block
//! from the archive's location word alone and every buffer says its own length, so a mesh that outgrows its old
//! buffers gets new ones at the end of the block and the pointers move. vicerpf's writer takes such a file when its
//! last 16 bytes say where the virtual block ends (`finish`; third_party/vicerpf/VCS-CHANGES.md).
//!
//! Layout, beyond vicerpf's docs/FORMAT.md ("Models"), read from the 273 geometries of the Vitello, the Tempesta and
//! their exhausts; every rule below holds for all of them:
//! - geometry +0x08 vertex buffer (inside the geometry, at +0x50), +0x40 meshlet object `{ u64 meshlet buffer, u16
//!   meshlets, u16 triangles, u32 vertex references << 8 | triangles' 17th bit | flag bits 1 to 7 and 31 }`: the same counts as the
//!   meshlet data's header;
//! - a buffer's length (+0x08) counts 4-byte units: streams in the declaration's order of offsets, each starting on 4
//!   bytes, after a header of 128 bytes;
//! - that header starts with 23 u32, `format | (stream's declaration offset / 2) << 8`, 0 for none;
//! - the meshlet data's u16 at +2: bit 13: the geometry has no bone numbers and follows the bone in bits 1 to 12; bit 14:
//!   after the references comes a u16 a meshlet, the bone all its vertices follow, 0xFFFF when they follow several;
//!   neither for 16-bit bone lists with weights of clothes. The game culls by it;
//! - a meshlet's first u16: vertices - 1 in bits 0 to 6, triangles - 1 in bits 7 to 13; bits 14 and 15 are the 17th bits
//!   of the offsets of its references and of its triangles, whose other 16 follow (blast_hi, mambagt_hi).

use std::collections::HashMap;

use anyhow::{Context, Result, bail, ensure};

const VIRT: u64 = 0x5000_0000;
const PHYS: u64 = 0x6000_0000;
const HEADER: usize = 128;
/// Where a declaration has its count of vertices, in bits 10 and up: the same as the streams have in all 2,944 geometries of the
/// game's wheels and of eleven cars' models.
const COUNT: usize = 0x138;
/// A meshlet's number has 11 bits in its triangles' words.
pub(crate) const MAX_MESHLETS: usize = 2048;
pub(crate) const MAX_VERTICES: usize = 65_535;
pub(crate) const MAX_TRIANGLES: usize = 65_535;
/// The counts and offsets of references and triangles have 17 bits. Only the game's largest pieces need the last one,
/// so new parts are kept to `MAX_TRIANGLES`.
const COUNTED: usize = (1 << 17) - 1;

#[derive(Clone)]
pub(crate) struct Stream {
    pub slot: usize,
    pub size: usize,
    pub format: u8,
    pub data: Vec<u8>,
}

/// A geometry's contents. `streams` are in the buffer's order and hold every stream but the positions.
#[derive(Clone)]
pub(crate) struct Mesh {
    pub pos: Vec<[f32; 3]>,
    pub streams: Vec<Stream>,
    pub idx: Vec<u32>,
    /// the bone all of it follows, for a geometry without bone numbers of its own
    pub follows: Option<u16>,
}

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("read past the end")?.try_into()?))
}
fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("read past the end")?.try_into()?))
}
fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("read past the end")?.try_into()?))
}
fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}
fn put(d: &mut [u8], o: usize, v: &[u8]) {
    d[o..o + v.len()].copy_from_slice(v);
}
fn virt_ptr(d: &[u8], virt: usize, o: usize) -> Result<usize> {
    let p = u64_at(d, o)?;
    ensure!((VIRT..VIRT + virt as u64).contains(&p), "no pointer at 0x{o:x}");
    Ok((p - VIRT) as usize)
}
fn phys_ptr(d: &[u8], virt: usize, o: usize) -> Result<usize> {
    let p = u64_at(d, o)?;
    ensure!((PHYS..PHYS + (d.len() - virt) as u64).contains(&p), "no buffer at 0x{o:x}");
    Ok(virt + (p - PHYS) as usize)
}

/// Where a geometry's parts are.
struct Places {
    vb: usize,
    vd: usize,
    decl: usize,
    object: usize,
    ml: usize,
    md: usize,
}

fn places(d: &[u8], virt: usize, g: usize) -> Result<Places> {
    let vb = virt_ptr(d, virt, g + 8)?;
    let object = virt_ptr(d, virt, g + 0x40)?;
    let ml = virt_ptr(d, virt, object)?;
    Ok(Places { vb, vd: phys_ptr(d, virt, vb + 0x18)?, decl: virt_ptr(d, virt, vb + 0x40)?, object, ml, md: phys_ptr(d, virt, ml + 0x18)? })
}

fn buffer_len(d: &[u8], b: usize) -> Result<usize> {
    Ok(u32_at(d, b + 8)? as usize * (u16_at(d, b + 0xC)? & 0xFFF) as usize)
}

/// The declaration's streams as (offset, slot, size, format), by offset.
fn declared(d: &[u8], decl: usize) -> Result<Vec<(usize, usize, usize, u8)>> {
    let mut v = Vec::new();
    for s in 0..52 {
        let size = *d.get(decl + 0xD0 + s).context("declaration past the end")? as usize;
        if size != 0 {
            v.push((u32_at(d, decl + 4 * s)? as usize, s, size, d[decl + 0x104 + s]));
        }
    }
    v.sort_unstable();
    Ok(v)
}

const FIELD_BITS: [u32; 3] = [24, 24, 16];

fn axis_fields(order: u32) -> Result<[usize; 3]> {
    Ok(match order {
        0 => [2, 1, 0],
        1 => [1, 2, 0],
        2 => [0, 1, 2],
        o => bail!("axis order {o} is not known"),
    })
}

/// How many triangles the geometry at `g` has.
pub(crate) fn triangles(d: &[u8], virt: usize, g: usize) -> Result<usize> {
    Ok(u32_at(d, places(d, virt, g)?.md + 4)? as usize)
}

/// Reads the geometry at `g` (an offset in the virtual block).
pub(crate) fn read(d: &[u8], virt: usize, g: usize) -> Result<Mesh> {
    let p = places(d, virt, g)?;
    let decl = declared(d, p.decl)?;
    ensure!(decl.len() >= 2 && decl[0].0 == HEADER && decl[0].1 == 0 && (decl[0].2, decl[0].3) == (8, 0x10), "its positions have another form");
    let n = (decl[1].0 - HEADER) / 8;
    let end = p.vd + buffer_len(d, p.vb)?;
    let axes = axis_fields(u32_at(d, p.vd + 0x6C)?)?;
    let field = |base: usize, k: usize| f32_at(d, p.vd + base + 4 * k);
    let off = [field(0x60, 0)?, field(0x60, 1)?, field(0x60, 2)?];
    let sc = [field(0x70, 0)?, field(0x70, 1)?, field(0x70, 2)?];
    let pos = (0..n)
        .map(|i| {
            let q = u64_at(d, p.vd + HEADER + 8 * i)?;
            let f = [(q >> 8) & 0xFF_FFFF, ((q >> 32) & 0xFFFF) << 8 | (q & 0xFF), q >> 48];
            let v: [f32; 3] = std::array::from_fn(|k| f[k] as f32 * sc[k] + off[k]);
            Ok([v[axes[0]], v[axes[1]], v[axes[2]]])
        })
        .collect::<Result<Vec<_>>>()?;
    let mut streams = Vec::new();
    for &(o, slot, size, format) in &decl[1..] {
        let at = p.vd + o;
        ensure!(at + size * n <= end, "stream {slot} goes past its buffer");
        streams.push(Stream { slot, size, format, data: d[at..at + size * n].to_vec() });
    }
    // meshlets, one after another
    let (count, triangles, refs) = (u16_at(d, p.md)? as usize, u32_at(d, p.md + 4)? as usize, u32_at(d, p.md + 8)? as usize);
    let tri_at = p.md + 12 + 16 * count;
    let ref_at = tri_at + 4 * triangles;
    ensure!(12 + 16 * count + 4 * triangles + 2 * refs <= buffer_len(d, p.ml)?, "its meshlets have another form");
    let mut idx = Vec::with_capacity(3 * triangles);
    let (mut r0, mut t0) = (0, 0);
    for m in 0..count {
        let f = u16_at(d, p.md + 12 + 16 * m)? as usize;
        let (nv, nt) = ((f & 0x7F) + 1, ((f >> 7) & 0x7F) + 1);
        ensure!(r0 + nv <= refs && t0 + nt <= triangles, "meshlet {m} goes past the geometry");
        for t in 0..nt {
            let w = u32_at(d, tri_at + 4 * (t0 + t))?;
            for k in 0..3 {
                let v = u16_at(d, ref_at + 2 * (r0 + (((w >> (7 * k)) & 0x7F) as usize).min(nv - 1)))? as u32;
                ensure!((v as usize) < n, "vertex {v} of {n}");
                idx.push(v);
            }
        }
        r0 += nv;
        t0 += nt;
    }
    let flags = u16_at(d, p.md + 2)?;
    let follows = (flags & 0x2000 != 0).then_some((flags >> 1) & 0xFFF);
    Ok(Mesh { pos, streams, idx, follows })
}

/// Writes one stream of the geometry at `g`, as long as it is, over the one it has.
pub(crate) fn put_stream(d: &mut [u8], virt: usize, g: usize, s: &Stream) -> Result<()> {
    let p = places(d, virt, g)?;
    let &(o, ..) = declared(d, p.decl)?.iter().find(|x| (x.1, x.2) == (s.slot, s.size)).context("the geometry hasn't that stream")?;
    put(d, p.vd + o, &s.data);
    Ok(())
}

/// Two ways across `n` that the game's shaders make of it alone (Duff and others, 2017): what a packed tangent's angle is told from.
fn basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let s = 1f32.copysign(n[2]);
    let a = -1.0 / (s + n[2]);
    let b = n[0] * n[1] * a;
    ([1.0 + s * n[0] * n[0] * a, s * b, -s * n[0]], [b, s + n[1] * n[1] * a, -n[1]])
}

impl Mesh {
    pub(crate) fn stream(&self, slot: usize) -> Option<&Stream> {
        self.streams.iter().find(|s| s.slot == slot)
    }

    /// The bones a vertex follows, with weights (of 255); empty for a geometry without bone numbers.
    pub(crate) fn bones(&self, v: usize) -> Vec<(u16, u8)> {
        let mut out = Vec::new();
        for (js, ws) in [(20, 16), (21, 17)] {
            let Some(j) = self.stream(js) else { continue };
            let at = j.size * v;
            let (width, count) = match j.size {
                1 => (1, 1),
                2 => (2, 1),
                4 => (1, 4),
                8 => (2, 4),
                16 => (4, 4),
                _ => continue,
            };
            for k in 0..count {
                let w = match self.stream(ws) {
                    Some(w) => w.data[4 * v + k],
                    None if k == 0 => 255,
                    None => 0,
                };
                if w == 0 {
                    continue;
                }
                let o = at + width * k;
                let b = match width {
                    1 => j.data[o] as u16,
                    2 => u16::from_le_bytes([j.data[o], j.data[o + 1]]),
                    _ => u16::from_le_bytes([j.data[o], j.data[o + 1]]) & 0xFFF,
                };
                out.push((b, w));
            }
        }
        out
    }

    /// The bone that carries most of a vertex.
    pub(crate) fn bone(&self, v: usize) -> Option<u16> {
        self.follows.or_else(|| self.bones(v).into_iter().max_by_key(|b| b.1).map(|b| b.0))
    }

    /// The bone that carries most of a triangle.
    pub(crate) fn triangle_bone(&self, t: &[u32]) -> Option<u16> {
        if self.follows.is_some() {
            return self.follows;
        }
        let mut votes: Vec<(u16, u32)> = Vec::new();
        for &v in t {
            for (b, w) in self.bones(v as usize) {
                match votes.iter_mut().find(|x| x.0 == b) {
                    Some(x) => x.1 += w as u32,
                    None => votes.push((b, w as u32)),
                }
            }
        }
        votes.iter().max_by_key(|x| (x.1, std::cmp::Reverse(x.0))).map(|x| x.0)
    }

    /// Ties vertex `v` to `bone` alone. False when the stream's numbers are too small for it.
    pub(crate) fn tie(&mut self, v: usize, bone: u16) -> bool {
        for s in self.streams.iter_mut() {
            let at = s.size * v;
            match (s.slot, s.size) {
                (20, 1 | 4) if bone > 255 => return false,
                (20 | 21, _) => {
                    s.data[at..at + s.size].fill(0);
                    if s.slot == 20 {
                        s.data[at] = bone as u8;
                        if s.size != 1 && s.size != 4 {
                            s.data[at + 1] = (bone >> 8) as u8;
                        }
                    }
                }
                (16 | 17, _) => {
                    s.data[at..at + s.size].fill(0);
                    if s.slot == 16 {
                        s.data[at] = 255;
                    }
                }
                _ => {}
            }
        }
        true
    }

    /// Makes vertex `v` go with `bone` when the vehicle moves or bends.
    ///
    /// Stream 33 of a vehicle says what a vertex follows once a door opens or the body is dented, whatever its bone
    /// numbers say: either a cell of the cage the body bends with and the place in it, or, with bit 15 set, a bone's
    /// number and the vertex's own place, in 1/8192 m from -4 m on. In the game's vehicles the second kind always
    /// names the vertex's bone and its place.
    pub(crate) fn bind(&mut self, v: usize, bone: u16) {
        let pos = self.pos[v];
        if let Some(s) = self.streams.iter_mut().find(|s| s.slot == 33 && s.size == 8) {
            put(&mut s.data, 8 * v, &(bone | 0x8000).to_le_bytes());
            for (k, x) in pos.iter().enumerate() {
                let q = (x * 8192.0 + 32768.0).round().clamp(0.0, 65535.0) as u16;
                put(&mut s.data, 8 * v + 2 + 2 * k, &q.to_le_bytes());
            }
        }
    }

    /// The bone that stream 33 ties vertex `v` to (see `bind`).
    pub(crate) fn bound(&self, v: usize) -> Option<u16> {
        let s = self.stream(33).filter(|s| s.size == 8)?;
        let w = u16::from_le_bytes([s.data[8 * v], s.data[8 * v + 1]]);
        (w & 0x8000 != 0).then_some(w & 0x7FFF)
    }

    /// The place stream 33 has vertex `v` at on its bone; None for one in a cell of the cage.
    fn bound_at(&self, v: usize) -> Option<[f32; 3]> {
        self.bound(v)?;
        let s = self.stream(33)?;
        Some(std::array::from_fn(|k| (u16::from_le_bytes([s.data[8 * v + 2 + 2 * k], s.data[8 * v + 3 + 2 * k]]) as f32 - 32768.0) / 8192.0))
    }

    /// Whether this is a vehicle's mesh with something on a bone (`bind`): in other models stream 33 is something else.
    pub(crate) fn bends(&self) -> bool {
        (0..self.pos.len()).any(|v| self.bound_at(v).is_some_and(|p| (0..3).all(|a| (p[a] - self.pos[v][a]).abs() < 5e-4)))
    }

    /// Ties what `was` had elsewhere to its bone (`bind`), with all that hangs together with it: a vertex keeps its place in the cage only
    /// where a vertex of the mesh before lies in the same place with the same one. Returns how many vertices were tied.
    pub(crate) fn rebind(&mut self, was: &Mesh) -> usize {
        let (Some(new), Some(old)) = (self.stream(33).filter(|s| s.size == 8), was.stream(33).filter(|s| s.size == 8)) else { return 0 };
        let mut at: HashMap<&[u8], Vec<usize>> = HashMap::new();
        for (v, c) in old.data.chunks_exact(8).enumerate() {
            at.entry(c).or_default().push(v);
        }
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1.5e-3);
        let off: Vec<bool> = (0..self.pos.len())
            .map(|v| !self.bound_at(v).map_or_else(|| at.get(&new.data[8 * v..8 * v + 8]).is_some_and(|l| l.iter().any(|&o| near(was.pos[o], self.pos[v]))), |p| near(p, self.pos[v])))
            .collect();
        let mut up: Vec<u32> = (0..self.pos.len() as u32).collect();
        fn top(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        for t in self.idx.chunks_exact(3) {
            let a = top(&mut up, t[0]);
            for &v in &t[1..] {
                let b = top(&mut up, v);
                up[b as usize] = a;
            }
        }
        let gone: std::collections::HashSet<u32> = (0..off.len()).filter(|&v| off[v]).map(|v| top(&mut up, v as u32)).collect();
        let tied: Vec<(usize, u16)> = (0..off.len()).filter(|&v| gone.contains(&top(&mut up, v as u32))).filter_map(|v| Some((v, self.bone(v)?))).collect();
        for &(v, b) in &tied {
            self.bind(v, b);
        }
        tied.len()
    }

    pub(crate) fn uvs(&self) -> Option<Vec<[f32; 2]>> {
        self.uv_set(28)
    }

    pub(crate) fn uv_set(&self, slot: usize) -> Option<Vec<[f32; 2]>> {
        let s = self.stream(slot)?;
        let n = self.pos.len();
        match (s.size, s.format) {
            (4, 0x26) => Some(
                (0..n)
                    .map(|i| std::array::from_fn(|k| i16::from_le_bytes([s.data[4 * i + 2 * k], s.data[4 * i + 2 * k + 1]]) as f32 / 8192.0))
                    .collect(),
            ),
            (8, 0x10) => Some((0..n).map(|i| std::array::from_fn(|k| f32::from_le_bytes(s.data[8 * i + 4 * k..8 * i + 4 * k + 4].try_into().unwrap()))).collect()),
            _ => None,
        }
    }

    /// The UV of vertex `v` in set `slot`.
    pub(crate) fn uv_at(&self, v: usize, slot: usize) -> Option<[f32; 2]> {
        let s = self.stream(slot)?;
        match (s.size, s.format) {
            (4, 0x26) => Some(std::array::from_fn(|k| i16::from_le_bytes([s.data[4 * v + 2 * k], s.data[4 * v + 2 * k + 1]]) as f32 / 8192.0)),
            (8, 0x10) => Some(std::array::from_fn(|k| f32::from_le_bytes(s.data[8 * v + 4 * k..8 * v + 4 * k + 4].try_into().unwrap()))),
            _ => None,
        }
    }

    /// Gives the triangles that have no size in UV set `slot` one, and says how many. Their corners move onto a ring `reach` around where
    /// they are, no two of a triangle's to the same place of it, so a part that keeps to one spot of a sheet still does. For UV set 29,
    /// where all of the game's own triangles have a size. (Not the cause of the dark patches on converted cars: tried on 28 and 29.)
    pub(crate) fn open_flat(&mut self, slot: usize, reach: f32) -> usize {
        const RING: usize = 16;
        let Some(uv) = self.uv_set(slot) else { return 0 };
        let step = |uv: &[f32; 2]| uv.map(|c| (c * 8192.0).round() as i64);
        let sized = |a: [i64; 2], b: [i64; 2], c: [i64; 2]| (b[0] - a[0]) * (c[1] - a[1]) != (c[0] - a[0]) * (b[1] - a[1]);
        let flat: Vec<[u32; 3]> = self.idx.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).filter(|t| {
            let [a, b, c] = t.map(|v| step(&uv[v as usize]));
            !sized(a, b, c) && t[0] != t[1] && t[1] != t[2] && t[0] != t[2]
        }).collect();
        let place = |v: u32, k: usize| {
            let (s, c) = (k as f32 / RING as f32 * std::f32::consts::TAU).sin_cos();
            [uv[v as usize][0] + reach * c, uv[v as usize][1] + reach * s]
        };
        let mut beside: std::collections::HashMap<u32, Vec<usize>> = std::collections::HashMap::new();
        for (i, t) in flat.iter().enumerate() {
            t.iter().for_each(|&v| beside.entry(v).or_default().push(i));
        }
        let mut order: Vec<u32> = beside.keys().copied().collect();
        // those with the most neighbours first: they have the least choice
        order.sort_by_key(|v| (std::cmp::Reverse(beside[v].len()), *v));
        let mut at: std::collections::HashMap<u32, usize> = std::collections::HashMap::new();
        for v in order {
            // how many triangles would stay flat with it there; where two are as good, the one farthest round from what is placed
            let cost = |k: usize| {
                let (mut lost, mut near) = (0, 0);
                for &i in &beside[&v] {
                    let others: Vec<(u32, usize)> = flat[i].iter().filter(|&&o| o != v).filter_map(|o| Some((*o, *at.get(o)?))).collect();
                    let here = place(v, k);
                    for &(o, n) in &others {
                        lost += (step(&place(o, n)) == step(&here)) as usize;
                        let away = k.abs_diff(n);
                        near += RING / 2 - away.min(RING - away);
                    }
                    if let [(a, i), (b, j)] = others[..] {
                        lost += !sized(step(&here), step(&place(a, i)), step(&place(b, j))) as usize;
                    }
                }
                (lost, near)
            };
            let best = (0..RING).min_by_key(|&k| (cost(k), k)).unwrap();
            at.insert(v, best);
        }
        for (&v, &k) in &at {
            self.set_uv(v as usize, place(v, k), slot..=slot);
        }
        flat.len()
    }

    /// The UV of vertex `v` in sets `from` to 31 (the sets that repeat it).
    pub(crate) fn set_uv(&mut self, v: usize, uv: [f32; 2], sets: std::ops::RangeInclusive<usize>) {
        for s in self.streams.iter_mut().filter(|s| sets.contains(&s.slot)) {
            match (s.size, s.format) {
                (4, 0x26) => {
                    for k in 0..2 {
                        let q = (uv[k] * 8192.0).round().clamp(-32768.0, 32767.0) as i16;
                        put(&mut s.data, 4 * v + 2 * k, &q.to_le_bytes());
                    }
                }
                (8, 0x10) => {
                    for k in 0..2 {
                        put(&mut s.data, 8 * v + 4 * k, &uv[k].to_le_bytes());
                    }
                }
                _ => {}
            }
        }
    }

    pub(crate) fn normal(&self, v: usize) -> Option<[f32; 3]> {
        let s = self.stream(4).filter(|s| (s.size, s.format) == (4, 0x29))?;
        let w = u32::from_le_bytes(s.data[4 * v..4 * v + 4].try_into().ok()?);
        let f = |v: u32, max: f32| v as f32 / max * 2.0 - 1.0;
        let (x, y) = if w >> 31 == 1 { (f(w & 0x3FF, 1023.0), f((w >> 10) & 0x3FF, 1023.0)) } else { (f(w & 0xFF, 255.0), f((w >> 8) & 0xFF, 255.0)) };
        let z = 1.0 - x.abs() - y.abs();
        let (x, y) = if z >= 0.0 { (x, y) } else { ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)) };
        Some(unit([x, y, z]))
    }

    pub(crate) fn set_normal(&mut self, v: usize, n: [f32; 3]) {
        let Some(s) = self.streams.iter_mut().find(|s| s.slot == 4 && (s.size, s.format) == (4, 0x29)) else { return };
        let sum = n[0].abs() + n[1].abs() + n[2].abs();
        if !(sum > 0.0) {
            return;
        }
        let (px, py, pz) = (n[0] / sum, n[1] / sum, n[2] / sum);
        let (x, y) = if pz >= 0.0 { (px, py) } else { ((1.0 - py.abs()).copysign(px), (1.0 - px.abs()).copysign(py)) };
        let w = u32::from_le_bytes(s.data[4 * v..4 * v + 4].try_into().unwrap());
        let q = |v: f32, max: f32| ((v.clamp(-1.0, 1.0) + 1.0) / 2.0 * max).round() as u32;
        let w = if w >> 31 == 1 { (w & !0xF_FFFF) | q(x, 1023.0) | q(y, 1023.0) << 10 } else { (w & !0xFFFF) | q(x, 255.0) | q(y, 255.0) << 8 };
        put(&mut s.data, 4 * v, &w.to_le_bytes());
    }

    /// The second tangent a vehicle's vertex has, along UV set 28, and whether the bitangent is on its left. It is packed beside a normal of
    /// ten bits: bits 20 to 29 are its angle from [`basis`], the other way round, bit 30 is the side.
    pub(crate) fn spin(&self, v: usize) -> Option<([f32; 3], bool)> {
        let s = self.stream(4).filter(|s| (s.size, s.format) == (4, 0x29))?;
        let w = u32::from_le_bytes(s.data[4 * v..4 * v + 4].try_into().ok()?);
        if w >> 31 != 1 {
            return None;
        }
        let (x, y) = basis(self.normal(v)?);
        let (sin, cos) = (-((w >> 20 & 0x3FF) as f32 / 1023.0) * std::f32::consts::TAU).sin_cos();
        Some((std::array::from_fn(|k| x[k] * cos + y[k] * sin), w >> 30 & 1 == 1))
    }

    /// Sets it, for the normal the vertex has now.
    pub(crate) fn set_spin(&mut self, v: usize, t: [f32; 3], left: bool) {
        let Some(n) = self.normal(v) else { return };
        let (x, y) = basis(n);
        let (a, b) = (dot(t, x), dot(t, y));
        if !(a * a + b * b > 1e-12) {
            return;
        }
        let Some(s) = self.streams.iter_mut().find(|s| s.slot == 4 && (s.size, s.format) == (4, 0x29)) else { return };
        let w = u32::from_le_bytes(s.data[4 * v..4 * v + 4].try_into().unwrap());
        if w >> 31 == 1 {
            let turn = ((-b.atan2(a)).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * 1023.0).round() as u32 & 0x3FF;
            put(&mut s.data, 4 * v, &(w & !0x7FF0_0000 | turn << 20 | (left as u32) << 30).to_le_bytes());
        }
    }

    fn tangent_slot(&mut self) -> Option<&mut Stream> {
        self.streams.iter_mut().find(|s| matches!(s.slot, 9 | 11) && (s.size, s.format) == (4, 0x18))
    }

    /// Turns the tangent of `v` by `m` (rows).
    pub(crate) fn turn_tangent(&mut self, v: usize, m: &[[f32; 3]; 3], mirrored: bool) {
        let Some(s) = self.tangent_slot() else { return };
        let w = u32::from_le_bytes(s.data[4 * v..4 * v + 4].try_into().unwrap());
        let t: [f32; 3] = std::array::from_fn(|k| ((w >> (10 * k)) & 0x3FF) as f32 / 1023.0 * 2.0 - 1.0);
        let t = unit(std::array::from_fn(|r| dot(m[r], t)));
        let side = if mirrored { !(w >> 30) & 3 } else { w >> 30 };
        let w = (0..3).fold(side << 30, |w, k| w | (((t[k] + 1.0) / 2.0 * 1023.0).round() as u32).min(1023) << (10 * k));
        put(&mut s.data, 4 * v, &w.to_le_bytes());
    }

    /// Makes the two tangents of `vertices` anew from the triangles' UVs, as all of the game's models have them (cars, rims, clothes and
    /// props: `the_sides_of_stock_tangents`). The plain one (three 10-bit fields, `v / 1023 * 2 - 1`) runs along UV set 29, and its top two
    /// bits are 3 where the bitangent is on its *right*. The one packed beside the normal ([`Mesh::spin`]) runs along UV set 28.
    pub(crate) fn remake_tangents(&mut self, vertices: std::ops::Range<usize>) {
        let of = |slot| Some(self.tangents(&self.uv_set(slot)?, vertices.clone()));
        let (first, second) = (of(28).or_else(|| Some(self.tangents(&self.uvs()?, vertices.clone()))), of(29));
        // without any UVs still square to the normals
        let none = if first.is_none() && second.is_none() { self.tangents(&vec![[0.0; 2]; self.pos.len()], vertices.clone()) } else { Vec::new() };
        for (i, v) in vertices.enumerate() {
            let (a, b) = (first.as_ref().and_then(|l| l.get(i)), second.as_ref().and_then(|l| l.get(i)));
            // what has one place on 29 takes 28's way
            if let Some(&(t, _, left)) = b.filter(|x| x.1).or(a.filter(|x| x.1)).or(b).or(a).or(none.get(i))
                && let Some(s) = self.tangent_slot()
            {
                let w = (0..3).fold(if left { 0u32 } else { 3 << 30 }, |w, k| w | (((t[k] + 1.0) / 2.0 * 1023.0).round() as u32).min(1023) << (10 * k));
                put(&mut s.data, 4 * v, &w.to_le_bytes());
            }
            // and what has one place on 28 needs no packed one
            if let Some(&(t, _, left)) = a.filter(|x| x.1) {
                self.set_spin(v, t, left);
            }
        }
    }

    /// The tangent of each of `vertices` along `uv`, whether the UVs say one, and whether the bitangent is on its left.
    fn tangents(&self, uv: &[[f32; 2]], vertices: std::ops::Range<usize>) -> Vec<([f32; 3], bool, bool)> {
        let n = self.pos.len();
        let (mut tan, mut bit) = (vec![[0f32; 3]; n], vec![[0f32; 3]; n]);
        for t in self.idx.chunks_exact(3) {
            let [a, b, c] = [t[0] as usize, t[1] as usize, t[2] as usize];
            if !(vertices.contains(&a) || vertices.contains(&b) || vertices.contains(&c)) {
                continue;
            }
            let e1: [f32; 3] = std::array::from_fn(|k| self.pos[b][k] - self.pos[a][k]);
            let e2: [f32; 3] = std::array::from_fn(|k| self.pos[c][k] - self.pos[a][k]);
            let (d1, d2) = ([uv[b][0] - uv[a][0], uv[b][1] - uv[a][1]], [uv[c][0] - uv[a][0], uv[c][1] - uv[a][1]]);
            let det = d1[0] * d2[1] - d2[0] * d1[1];
            if det.abs() < 1e-14 {
                continue;
            }
            for k in 0..3 {
                let (u, v) = ((e1[k] * d2[1] - e2[k] * d1[1]) / det, (e2[k] * d1[0] - e1[k] * d2[0]) / det);
                for i in [a, b, c] {
                    tan[i][k] += u;
                    bit[i][k] += v;
                }
            }
        }
        let of = |v: usize| {
            let nr = self.normal(v)?;
            let along = dot(nr, tan[v]);
            let mut t: [f32; 3] = std::array::from_fn(|k| tan[v][k] - nr[k] * along);
            let known = dot(t, t) >= 1e-12;
            if !known {
                t = cross(nr, if nr[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] });
            }
            let t = unit(t);
            Some((t, known, dot(cross(nr, t), bit[v]) >= 0.0))
        };
        vertices.map_while(of).collect()
    }

    /// Takes the tangents of vertex `v` from `other`, a mesh with the same vertices.
    pub(crate) fn copy_tangent(&mut self, v: usize, other: &Mesh) {
        if let Some((t, left)) = other.spin(v) {
            self.set_spin(v, t, left);
        }
        let Some(from) = other.streams.iter().find(|s| matches!(s.slot, 9 | 11) && (s.size, s.format) == (4, 0x18)) else { return };
        if let Some(s) = self.tangent_slot() {
            put(&mut s.data, 4 * v, &from.data[4 * v..4 * v + 4]);
        }
    }

    /// Sets a vertex's number for the vehicle's paints, the last byte of its first colour (stream 24), where it has one.
    pub(crate) fn set_paint(&mut self, v: usize, paint: u8) {
        if let Some(s) = self.streams.iter_mut().find(|s| s.slot == 24 && s.size == 4) {
            if let Some(b) = s.data.get_mut(4 * v + 3) {
                *b = paint;
            }
        }
    }

    /// Adds a copy of vertex `v` (every stream) at `pos`.
    pub(crate) fn push_copy(&mut self, v: usize, pos: [f32; 3]) -> u32 {
        self.pos.push(pos);
        for s in self.streams.iter_mut() {
            s.data.extend_from_within(s.size * v..s.size * (v + 1));
        }
        (self.pos.len() - 1) as u32
    }

    /// Adds a copy of vertex `v` (every stream) of `other`, the same geometry at another time, at `pos`.
    pub(crate) fn push_from(&mut self, other: &Mesh, v: usize, pos: [f32; 3]) -> u32 {
        self.pos.push(pos);
        for (s, o) in self.streams.iter_mut().zip(&other.streams) {
            s.data.extend_from_slice(&o.data[o.size * v..o.size * (v + 1)]);
        }
        (self.pos.len() - 1) as u32
    }

    /// Leaves nothing to see: one triangle a millimetre across where the first vertex is, all of it like that one. It has a size, as
    /// all of the game's own have: the light round a model is worked out from its triangles.
    pub(crate) fn empty(&mut self) {
        self.idx = vec![0];
        self.compact();
        for k in 0..2 {
            let mut p = self.pos[0];
            p[k] += 0.001;
            self.pos.push(p);
        }
        for s in &mut self.streams {
            let one = s.data[..s.size].to_vec();
            s.data.extend(one.repeat(2));
        }
        self.idx = vec![0, 1, 2];
    }

    /// Leaves out the vertices no triangle uses. At least one vertex stays.
    pub(crate) fn compact(&mut self) {
        self.compact_but(&[]);
    }

    /// The same, but the vertices `stay` stay too; returns each vertex's new number (`u32::MAX`: gone).
    pub(crate) fn compact_but(&mut self, stay: &[usize]) -> Vec<u32> {
        let mut to = vec![u32::MAX; self.pos.len()];
        for &v in stay {
            to[v] = 0;
        }
        let mut keep: Vec<usize> = Vec::new();
        for &i in &self.idx {
            if to[i as usize] == u32::MAX {
                to[i as usize] = 0;
            }
        }
        for (i, t) in to.iter_mut().enumerate() {
            if *t != u32::MAX {
                *t = keep.len() as u32;
                keep.push(i);
            }
        }
        if keep.is_empty() {
            keep.push(0);
        }
        self.pos = keep.iter().map(|&i| self.pos[i]).collect();
        for s in self.streams.iter_mut() {
            s.data = keep.iter().flat_map(|&i| s.data[s.size * i..s.size * (i + 1)].iter().copied()).collect();
        }
        for i in self.idx.iter_mut() {
            *i = to[*i as usize];
        }
        to
    }
}

pub(crate) fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub(crate) fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub(crate) fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-20 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}

struct Meshlet {
    verts: Vec<u32>,
    tris: Vec<[u8; 3]>,
    /// the bone all its vertices follow alone
    bone: Option<u16>,
}

/// Meshlets of up to 128 vertices and triangles, none across two bones where a triangle follows one.
fn meshlets(m: &Mesh) -> Vec<Meshlet> {
    let skinned = m.stream(20).is_some();
    let alone = |v: u32| match m.bones(v as usize)[..] {
        [(b, _)] => Some(b),
        _ => None,
    };
    // triangles by the bone they follow alone; those across bones last
    let mut tris: Vec<(Option<u16>, [u32; 3])> = m
        .idx
        .chunks_exact(3)
        .map(|t| {
            let t = [t[0], t[1], t[2]];
            let b = if skinned { alone(t[0]).filter(|_| alone(t[0]) == alone(t[1]) && alone(t[1]) == alone(t[2])) } else { None };
            (b, t)
        })
        .collect();
    if skinned {
        tris.sort_by_key(|t| t.0.map_or(u32::MAX, u32::from));
    }
    let mut out: Vec<Meshlet> = Vec::new();
    let mut local: std::collections::HashMap<u32, u8> = std::collections::HashMap::new();
    for (bone, t) in tris {
        let fresh = (0..3).filter(|&k| !local.contains_key(&t[k]) && !t[..k].contains(&t[k])).count();
        if out.last().is_none_or(|m| m.bone != bone || m.tris.len() == 128 || m.verts.len() + fresh > 128) {
            out.push(Meshlet { verts: Vec::new(), tris: Vec::new(), bone });
            local.clear();
        }
        let m = out.last_mut().unwrap();
        m.tris.push(t.map(|v| {
            *local.entry(v).or_insert_with(|| {
                m.verts.push(v);
                (m.verts.len() - 1) as u8
            })
        }));
    }
    out
}

/// What a geometry came to, for reports.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Written {
    pub meshlets: usize,
    /// its buffers had to move to the end of the block
    pub moved: bool,
}

/// Puts `m` in geometry `g`, in its old buffers where it fits and else in new ones at the end of the physical block
/// (`d` then grows). A mesh without triangles draws nothing. Bounds are left to the caller.
pub(crate) fn write(d: &mut Vec<u8>, virt: usize, g: usize, m: &Mesh) -> Result<Written> {
    let p = places(d, virt, g)?;
    let decl = declared(d, p.decl)?;
    ensure!(decl.len() == m.streams.len() + 1 && decl[1..].iter().zip(&m.streams).all(|(a, s)| (a.1, a.2, a.3) == (s.slot, s.size, s.format)), "the mesh has other streams than the geometry");
    let n = m.pos.len();
    ensure!(n > 0 && n <= MAX_VERTICES, "{n} vertices; a piece of one material holds up to {MAX_VERTICES}");
    ensure!(m.idx.len() / 3 <= COUNTED, "{} triangles; a piece of one material holds up to {COUNTED}", m.idx.len() / 3);
    ensure!(m.idx.iter().all(|&i| (i as usize) < n), "a triangle's corner is no vertex");
    ensure!(m.streams.iter().all(|s| s.data.len() == s.size * n), "a stream of another length than the positions");
    let mut lets = meshlets(m);
    if lets.is_empty() {
        lets.push(Meshlet { verts: vec![0], tris: vec![[0, 0, 0]], bone: m.stream(20).and_then(|_| m.bones(0).first().map(|b| b.0)) });
    }
    ensure!(lets.len() <= MAX_MESHLETS, "{} meshlets; a piece of one material holds up to {MAX_MESHLETS}", lets.len());

    // ---- vertices ----
    let mut offsets = vec![HEADER];
    let mut at = HEADER + 8 * n;
    for s in &m.streams {
        at = at.next_multiple_of(4);
        offsets.push(at);
        at += s.data.len();
    }
    let mut v = vec![0u8; at.next_multiple_of(4)];
    v[..HEADER].copy_from_slice(&d[p.vd..p.vd + HEADER]);
    for i in 0..23 {
        let w = u32_at(&v, 4 * i)?;
        if let Some(k) = decl.iter().position(|s| w != 0 && s.0 / 2 == (w >> 8) as usize) {
            put(&mut v, 4 * i, &((w & 0xFF) | ((offsets[k] / 2) as u32) << 8).to_le_bytes());
        } else {
            ensure!(w == 0, "its vertex header has another form");
        }
    }
    let axes = axis_fields(u32_at(&v, 0x6C)?)?;
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for q in &m.pos {
        ensure!(q.iter().all(|x| x.is_finite()), "a vertex without a place");
        for a in 0..3 {
            (lo[a], hi[a]) = (lo[a].min(q[a]), hi[a].max(q[a]));
        }
    }
    let (mut off, mut sc) = ([0f32; 3], [0f32; 3]);
    for a in 0..3 {
        let max = ((1u64 << FIELD_BITS[axes[a]]) - 1) as f32;
        off[axes[a]] = lo[a];
        sc[axes[a]] = if hi[a] > lo[a] { (hi[a] - lo[a]) / max } else { 1.0 / max };
    }
    for k in 0..3 {
        put(&mut v, 0x60 + 4 * k, &off[k].to_le_bytes());
        put(&mut v, 0x70 + 4 * k, &sc[k].to_le_bytes());
    }
    for (i, q) in m.pos.iter().enumerate() {
        let mut f = [0u64; 3];
        for a in 0..3 {
            let k = axes[a];
            f[k] = (((q[a] - off[k]) / sc[k]).round().max(0.0) as u64).min((1u64 << FIELD_BITS[k]) - 1);
        }
        let w = f[0] << 8 | (f[1] & 0xFF) | (f[1] >> 8) << 32 | f[2] << 48;
        put(&mut v, HEADER + 8 * i, &w.to_le_bytes());
    }
    for (s, &o) in m.streams.iter().zip(&offsets[1..]) {
        put(&mut v, o, &s.data);
    }

    // ---- meshlets ----
    let triangles: usize = lets.iter().map(|m| m.tris.len()).sum();
    let refs: usize = lets.iter().map(|m| m.verts.len()).sum();
    ensure!(refs <= COUNTED, "{refs} vertex references; a piece of one material holds up to {COUNTED}");
    let mut flags = u16_at(d, p.md + 2)?;
    let listed = flags & 0x4000 != 0 && flags & 0x2000 == 0;
    if flags & 0x2000 == 0 {
        flags &= 0xE003;
    }
    let mut b = Vec::with_capacity(12 + 18 * lets.len() + 4 * triangles + 2 * refs);
    b.extend((lets.len() as u16).to_le_bytes());
    b.extend(flags.to_le_bytes());
    b.extend((triangles as u32).to_le_bytes());
    b.extend((refs as u32).to_le_bytes());
    let (mut r0, mut t0) = (0usize, 0usize);
    for l in &lets {
        let vs: Vec<[f32; 3]> = l.verts.iter().map(|&v| m.pos[v as usize]).collect();
        let (c, radius) = crate::geometry_edit::meshlet_sphere(&vs);
        // what its offsets have beyond 16 bits
        let over = ((r0 >> 16) << 14 | (t0 >> 16) << 15) as u16;
        b.extend((((l.tris.len() - 1) << 7 | (l.verts.len() - 1)) as u16 | over).to_le_bytes());
        b.extend(radius.to_le_bytes());
        b.extend((r0 as u16).to_le_bytes());
        b.extend((t0 as u16).to_le_bytes());
        b.extend((c[0] | c[1] << 12).to_le_bytes());
        b.extend((c[2] as u16).to_le_bytes());
        b.extend([0, 0]);
        r0 += l.verts.len();
        t0 += l.tris.len();
    }
    for (i, l) in lets.iter().enumerate() {
        for t in &l.tris {
            b.extend((t[0] as u32 | (t[1] as u32) << 7 | (t[2] as u32) << 14 | (i as u32) << 21).to_le_bytes());
        }
    }
    for l in &lets {
        for &v in &l.verts {
            b.extend((v as u16).to_le_bytes());
        }
    }
    if listed {
        for l in &lets {
            b.extend(l.bone.unwrap_or(0xFFFF).to_le_bytes());
        }
    } else {
        b.extend(vec![0; 2 * lets.len()]);
    }
    b.resize((b.len() + 4).next_multiple_of(4), 0);

    // ---- into the resource ----
    let mut moved = false;
    for (buffer, old, bytes) in [(p.vb, p.vd, &v), (p.ml, p.md, &b)] {
        let room = buffer_len(d, buffer)?;
        let at = if bytes.len() <= room {
            d[old..old + room].fill(0);
            old
        } else {
            moved = true;
            // nothing of the old mesh stays behind, unless another buffer still reads there
            let here = PHYS + (old - virt) as u64;
            let others = d[..virt].chunks_exact(8).map(|w| u64::from_le_bytes(w.try_into().unwrap())).filter(|w| (here..here + room as u64).contains(w)).count();
            if others == 1 {
                d[old..old + room].fill(0);
            }
            let start = virt + (d.len() - virt).next_multiple_of(16);
            d.resize((start + bytes.len()).next_multiple_of(16), 0);
            start
        };
        put(d, at, bytes);
        put(d, buffer + 8, &((bytes.len() / 4) as u32).to_le_bytes());
        put(d, buffer + 0x18, &(PHYS + (at - virt) as u64).to_le_bytes());
    }
    for (s, &o) in decl.iter().zip(&offsets) {
        put(d, p.decl + 4 * s.1, &(o as u32).to_le_bytes());
    }
    // the declaration has the count of vertices too. The game's light goes by it: with the old mesh's there, a finer one turned all
    // that is in the shade around it black or yellow (0.7.0's cars with rims of their own)
    let w = u32_at(d, p.decl + COUNT)?;
    put(d, p.decl + COUNT, &(w & 0x3FF | (n as u32) << 10).to_le_bytes());
    put(d, p.object + 8, &(lets.len() as u16).to_le_bytes());
    put(d, p.object + 10, &(triangles as u16).to_le_bytes());
    let w = u32_at(d, p.object + 12)?;
    put(d, p.object + 12, &((w & 0x8000_00FE) | (triangles >> 16) as u32 | (refs as u32) << 8).to_le_bytes());
    Ok(Written { meshlets: lets.len(), moved })
}

/// The file to put in a mod: `d` as it is while it keeps the entry's length, else with the tag that says where its
/// virtual block ends. The game loads the physical block as two pieces of memory, its whole 64 KiB parts and the rest
/// (vicerpf's docs/FORMAT.md, "Memory map of a resource"), and they need not be neighbours: a buffer across the two is
/// drawn as shards. A block of whole 64 KiB parts has no second piece.
pub(crate) fn finish(mut d: Vec<u8>, virt: usize, entry_len: usize) -> Vec<u8> {
    if d.len() != entry_len {
        d.resize(virt + (d.len() - virt).next_multiple_of(0x1_0000), 0);
        d.extend_from_slice(b"VCSVIRT\0");
        d.extend_from_slice(&(virt as u64).to_le_bytes());
    }
    d
}

/// The other way: a file as `finish` writes it, and the virtual size it says.
pub(crate) fn open(mut d: Vec<u8>) -> (Vec<u8>, Option<usize>) {
    let n = d.len();
    if n < 32 || &d[n - 16..n - 8] != b"VCSVIRT\0" {
        return (d, None);
    }
    let virt = u64::from_le_bytes(d[n - 8..].try_into().unwrap()) as usize;
    d.truncate(n - 16);
    (d, Some(virt))
}

/// Where the virtual block of a file ends: where it says so (`finish`), else `entry`, that of the game's own.
pub(crate) fn virt_of(d: &[u8], entry: usize) -> usize {
    match d.len().checked_sub(16) {
        Some(at) if d.len() >= 32 && &d[at..at + 8] == b"VCSVIRT\0" => u64::from_le_bytes(d[at + 8..].try_into().unwrap()) as usize,
        _ => entry,
    }
}

/// A file of a mod as `finish` and the livery write it: its contents, the virtual size it says, and the textures it
/// says it uses (`VCSDEP`, in their order).
pub(crate) fn modded(d: Vec<u8>) -> (Vec<u8>, Option<usize>, Vec<u64>) {
    let (mut d, virt) = open(d);
    let mut uses = Vec::new();
    while let Some(at) = d.len().checked_sub(16).filter(|&at| &d[at..at + 8] == b"VCSDEP\0\0") {
        uses.push(u64::from_le_bytes(d[at + 8..].try_into().unwrap()));
        d.truncate(at);
    }
    uses.reverse();
    (d, virt, uses)
}

/// Writes every geometry of `d` back over itself, then once more with its mesh twice over (so that it must move), and
/// compares what is read back.
pub(crate) fn check(d: &[u8], virt: usize) -> Result<serde_json::Value> {
    let l = crate::geometry_edit::layout(d, virt)?;
    let key = |m: &Mesh| {
        // a triangle by its corners' places and streams, whatever the order
        let corner = |&v: &u32| {
            let v = v as usize;
            let mut k: Vec<i32> = m.pos[v].iter().map(|x| (x * 2000.0).round() as i32).collect();
            k.extend(m.streams.iter().flat_map(|s| s.data[s.size * v..s.size * (v + 1)].iter().map(|&b| b as i32)));
            k
        };
        let mut t: Vec<Vec<i32>> = m.idx.chunks_exact(3).map(|t| t.iter().flat_map(corner).collect()).collect();
        t.sort_unstable();
        t
    };
    let (mut same, mut bad, mut meshlets, mut stock_meshlets) = (0, Vec::new(), 0, 0);
    let mut grown = d.to_vec();
    for (i, b) in l.buffers.iter().enumerate() {
        let r = (|| -> Result<()> {
            let m = read(d, virt, b.g)?;
            let counted = |d: &[u8]| -> Result<usize> { Ok((u32_at(d, places(d, virt, b.g)?.decl + COUNT)? >> 10) as usize) };
            ensure!(counted(d)? == m.pos.len(), "its declaration counts {} vertices of {}", counted(d)?, m.pos.len());
            stock_meshlets += u16_at(d, places(d, virt, b.g)?.object + 8)? as usize;
            let mut one = d.to_vec();
            let w = write(&mut one, virt, b.g, &m)?;
            meshlets += w.meshlets;
            let back = read(&one, virt, b.g)?;
            // the positions are quantized over the same range: a step off at most
            ensure!(back.pos.iter().zip(&m.pos).all(|(a, b)| (0..3).all(|k| (a[k] - b[k]).abs() < 2e-4)), "positions differ");
            ensure!(back.streams.iter().zip(&m.streams).all(|(a, b)| a.data == b.data), "streams differ");
            ensure!(back.idx.len() == m.idx.len(), "{} triangles of {}", back.idx.len() / 3, m.idx.len() / 3);
            let mut same_places = back.clone();
            same_places.pos = m.pos.clone();
            ensure!(key(&same_places) == key(&m), "triangles differ");
            if m.pos.len() * 2 <= MAX_VERTICES && m.idx.len() / 3 * 2 <= MAX_TRIANGLES {
                let mut two = m.clone();
                let n = two.pos.len();
                for v in 0..n {
                    two.push_copy(v, m.pos[v]);
                }
                two.idx.extend(m.idx.iter().map(|i| i + n as u32));
                let w = write(&mut grown, virt, b.g, &two)?;
                ensure!(w.moved, "twice the mesh fitted the old buffers");
                let back = read(&grown, virt, b.g)?;
                ensure!(back.pos.len() == 2 * n && back.idx.len() == two.idx.len() && counted(&grown)? == 2 * n, "the grown mesh reads back otherwise");
            }
            Ok(())
        })();
        match r {
            Ok(()) => same += 1,
            Err(e) => bad.push(format!("geometry {i}: {e:#}")),
        }
    }
    Ok(serde_json::json!({ "geometries": l.buffers.len(), "same": same, "bad": bad, "meshlets": meshlets, "stockMeshlets": stock_meshlets, "bytes": d.len(), "grownBytes": grown.len() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packed_tangent_survives_its_normal_turning() {
        let mut m = Mesh { pos: vec![[0.0; 3]], streams: vec![Stream { slot: 4, size: 4, format: 0x29, data: (1u32 << 31).to_le_bytes().to_vec() }], idx: vec![0, 0, 0], follows: None };
        for (n, t) in [([0.0, 0.6, 0.8], [1.0, 0.0, 0.0]), ([0.6, 0.0, -0.8], [0.8, 0.0, 0.6]), ([-1.0, 0.0, 0.0], [0.0, 0.6, 0.8])] {
            for left in [true, false] {
                m.set_normal(0, n);
                m.set_spin(0, t, left);
                let (is, side) = m.spin(0).unwrap();
                assert!(dot(is, t) > 0.9999 && side == left, "{n:?} {t:?}: {is:?}");
                assert!(dot(m.normal(0).unwrap(), n) > 0.9999);
            }
        }
    }

    #[test]
    fn a_file_says_where_its_virtual_block_ends() {
        let stock = vec![7u8; 0x3000];
        assert_eq!(virt_of(&stock, 0x1000), 0x1000);
        assert_eq!(finish(stock.clone(), 0x1000, 0x3000), stock);
        let grown = finish(stock, 0x2000, 0x2800);
        assert_eq!(virt_of(&grown, 0x1000), 0x2000);
        assert_eq!(open(grown).1, Some(0x2000));
    }

    #[test]
    fn binds_as_the_game_does() {
        // a vertex of comet7_hi's left window, as the game has it
        let stock = [0x5a, 0x80, 0x2f, 0x6d, 0x21, 0x79, 0xb3, 0x98];
        let pos: [f32; 3] = std::array::from_fn(|k| (u16::from_le_bytes([stock[2 + 2 * k], stock[3 + 2 * k]]) as f32 - 32768.0) / 8192.0);
        assert!((pos[0] + 0.588).abs() < 1e-3 && (pos[1] + 0.215).abs() < 1e-3 && (pos[2] - 0.772).abs() < 1e-3);
        // bound to a cell of the cage before
        let mut m = Mesh { pos: vec![pos], streams: vec![Stream { slot: 33, size: 8, format: 0x10, data: vec![0x17, 0, 1, 2, 3, 4, 5, 6] }], idx: vec![0, 0, 0], follows: None };
        assert_eq!(m.bound(0), None);
        m.bind(0, 0x5a);
        assert_eq!(m.streams[0].data, stock);
        assert_eq!(m.bound(0), Some(0x5a));
    }

    #[test]
    fn an_empty_mesh_has_a_triangle_with_a_size() {
        let mut m = Mesh { pos: vec![[5.0; 3], [1.0, 2.0, 3.0]], streams: vec![Stream { slot: 20, size: 1, format: 62, data: vec![4, 9] }], idx: vec![1, 1, 0], follows: None };
        m.empty();
        assert_eq!((m.pos.len(), m.idx.len(), &m.streams[0].data), (3, 3, &vec![4; 3]));
        let [a, b, c] = [0, 1, 2].map(|k| m.pos[k]);
        let n = cross(std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        assert!(dot(n, n).sqrt() > 5e-7);
    }

    /// How often the tangents and their sides that we would write are the game's own, over the entries in the file VCS_LIST (one a line;
    /// VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn the_sides_of_stock_tangents() {
        let game = std::path::PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = crate::toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(std::path::PathBuf::from)).unwrap();
        for e in std::fs::read_to_string(std::env::var("VCS_LIST").unwrap()).unwrap().lines().filter(|l| !l.trim().is_empty()) {
            let Ok((d, virt, _)) = crate::parts::resource(&reader, &game, e.trim(), None) else { println!("{e}: not read"); continue };
            let l = crate::geometry_edit::layout(&d, virt).unwrap();
            let mut told = std::collections::BTreeMap::<(&str, usize), [usize; 4]>::new();
            for b in &l.buffers {
                let Ok(m) = read(&d, virt, b.g) else { continue };
                let own: Option<Vec<u32>> = m.streams.iter().find(|s| matches!(s.slot, 9 | 11) && (s.size, s.format) == (4, 0x18)).map(|s| s.data.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect());
                for slot in [28, 29] {
                    let Some(uv) = m.uv_set(slot) else { continue };
                    for (v, (t, known, left)) in m.tangents(&uv, 0..m.pos.len()).into_iter().enumerate().filter(|x| x.1.1) {
                        let mut count = |what, is: [f32; 3], side: bool| {
                            let c = told.entry((what, slot)).or_default();
                            c[0] += 1;
                            c[1] += (dot(is, t) > 0.9 && known) as usize;
                            if dot(is, t) > 0.9 {
                                c[2 + (side == left) as usize] += 1;
                            }
                        };
                        if let Some(w) = own.as_ref().map(|o| o[v]) {
                            count("tangent", std::array::from_fn(|k| ((w >> (10 * k)) & 0x3FF) as f32 / 1023.0 * 2.0 - 1.0), w >> 30 == 3);
                        }
                        if let Some((s, side)) = m.spin(v) {
                            count("spin", s, side);
                        }
                    }
                }
            }
            println!("{e}");
            for ((what, slot), c) in told {
                println!("    {what:8} along UV set {slot}: {:.2} of {}; side as ours {} other {}", c[1] as f32 / c[0].max(1) as f32, c[0], c[3], c[2]);
            }
        }
    }

    /// A point copied from the stock mesh and turned another way: its tangent is square to its new normal, whatever UVs there are.
    #[test]
    fn a_remade_tangent_is_square_to_its_normal() {
        for uvs in [None, Some(vec![0u8; 12])] {
            let mut m = Mesh {
                pos: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                // the tangent lies along z, and so does the normal from now on
                streams: vec![Stream { slot: 4, size: 4, format: 0x29, data: vec![0; 12] }, Stream { slot: 9, size: 4, format: 0x18, data: (0..3).flat_map(|_| (512u32 | 512 << 10 | 1023 << 20).to_le_bytes()).collect() }],
                idx: vec![0, 1, 2],
                follows: None,
            };
            m.streams.extend(uvs.map(|data| Stream { slot: 28, size: 4, format: 0x26, data }));
            (0..3).for_each(|v| m.set_normal(v, [0.0, 0.0, 1.0]));
            m.remake_tangents(0..3);
            for w in m.stream(9).unwrap().data.chunks_exact(4) {
                let w = u32::from_le_bytes(w.try_into().unwrap());
                let t: [f32; 3] = std::array::from_fn(|k| ((w >> (10 * k)) & 1023) as f32 / 1023.0 * 2.0 - 1.0);
                assert!(t[2].abs() < 0.01 && (dot(t, t) - 1.0).abs() < 0.01, "{t:?}");
            }
        }
    }

    /// A sheet of 8 x 8 squares that keeps to one place of a UV set, and one more triangle that has its size already.
    #[test]
    fn what_is_flat_in_a_uv_set_gets_a_size() {
        let uv = |u: i16, v: i16| [u.to_le_bytes(), v.to_le_bytes()].concat();
        let pos: Vec<[f32; 3]> = (0..81).map(|i| [(i % 9) as f32, (i / 9) as f32, 0.0]).chain([[20.0, 0.0, 0.0], [21.0, 0.0, 0.0], [20.0, 1.0, 0.0]]).collect();
        let quads = (0..64u32).flat_map(|q| { let a = q / 8 * 9 + q % 8; [a, a + 1, a + 9, a + 1, a + 10, a + 9] });
        let data = (0..81).flat_map(|_| uv(4000, 5000)).chain(uv(0, 0)).chain(uv(100, 0)).chain(uv(0, 100)).collect();
        let mut m = Mesh { idx: quads.chain([81, 82, 83]).collect(), pos, streams: vec![Stream { slot: 28, size: 4, format: 0x26, data }], follows: None };
        let was = m.uv_set(28).unwrap();
        assert_eq!(m.open_flat(28, 32.0 / 8192.0), 128);
        let now = m.uv_set(28).unwrap();
        assert!(was.iter().zip(&now).all(|(a, b)| (0..2).all(|k| (a[k] - b[k]).abs() < 33.0 / 8192.0)));
        assert_eq!(was[81..], now[81..]);
        for t in m.idx.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|v| now[v as usize].map(|x| x * 8192.0));
            assert!(((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() > 50.0);
        }
        assert_eq!(m.open_flat(28, 32.0 / 8192.0), 0);
    }

    /// What is moved goes with its bone, with all that hangs together with it; what stays keeps its cell.
    #[test]
    fn a_moved_piece_leaves_the_cage() {
        let cell = |n: u16, k: u16| [n.to_le_bytes(), (k * 1000).to_le_bytes(), [0, 0], [0, 0]].concat();
        // two triangles apart, all in cells, and a point on bone 7 that says it is a vehicle's
        let was = Mesh {
            pos: (0..7).map(|v| [v as f32 * 0.1, 0.0, 0.0]).collect(),
            streams: vec![Stream { slot: 20, size: 1, format: 62, data: vec![5, 5, 5, 6, 6, 6, 7] }, Stream { slot: 33, size: 8, format: 0x10, data: (0..7).flat_map(|v| cell(3, v)).collect() }],
            idx: vec![0, 1, 2, 3, 4, 5],
            follows: None,
        };
        let mut was = was;
        was.bind(6, 7);
        assert!(was.bends());
        let mut now = was.clone();
        now.pos[4][2] = 0.2;
        assert_eq!(now.rebind(&was), 3);
        assert_eq!((0..7).map(|v| now.bound(v)).collect::<Vec<_>>(), [None, None, None, Some(6), Some(6), Some(6), Some(7)]);
        assert!((now.bound_at(4).unwrap()[2] - 0.2).abs() < 1e-3);
        assert_eq!(now.clone().rebind(&now), 0);
    }
}
