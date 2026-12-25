//! An own model's mesh made to go into the game's vertices. Two things can stand in the way: a tiled picture (the game
//! keeps a UV in 16 bits of 1/8192, -4 to 4, so a surface that repeats its picture more often has to be cut at whole
//! repeats, each part then moved by whole repeats), and more points than one mesh holds (then it becomes several).

use std::collections::HashMap;

use crate::geometry_edit::Prim;
use crate::mesh_store::{self, MAX_MESHLETS, MAX_VERTICES};

/// A UV as the game keeps it.
const LEAST: f64 = -4.0;
const MOST: f64 = 32767.0 / 8192.0;
/// Repeats between two cuts. From -4 to 3: both ends are numbers the game's UVs have (4 is not).
const EVERY: f64 = 7.0;
/// Nearer to a cut than this (in repeats) a point is on it.
const ON: f64 = 1e-4;
/// The most triangles the cuts of one material may make.
const MADE: usize = 200_000;
/// The most triangles one mesh holds, as `mesh_store::write` counts them.
const MAX_TRIANGLES: usize = (1 << 17) - 1;

/// The meshes of one material, ready to be written.
#[derive(Default)]
pub(super) struct Ready {
    /// Each goes into a drawable of its own.
    pub parts: Vec<Vec<Prim>>,
    /// Its picture repeats so often that the cuts would make too many triangles: it is left whole, and stretched where
    /// the UVs end.
    pub stretched: bool,
}

/// Makes the meshes of one material ready.
pub(super) fn ready(mut prims: Vec<Prim>) -> Ready {
    let stretched = !fit_uvs(&mut prims);
    let all: Vec<(usize, usize)> = prims.iter().enumerate().flat_map(|(p, prim)| (0..prim.indices.len() / 3).map(move |t| (p, t))).collect();
    let mut parts = Vec::new();
    halve(&prims, all, &mut parts);
    Ready { parts: parts.iter().map(|part| taken(&prims, part)).collect(), stretched }
}

/// Brings the UVs into what the game holds, cutting triangles where it has to. False when that would make more than
/// [`MADE`] triangles: then the UVs that fit are moved, the others left.
pub(super) fn fit_uvs(prims: &mut [Prim]) -> bool {
    let mut room = MADE;
    let mut all = true;
    for p in prims {
        all &= fit(p, &mut room);
    }
    all
}

fn corners(p: &Prim, t: usize) -> [u32; 3] {
    [p.indices[3 * t], p.indices[3 * t + 1], p.indices[3 * t + 2]]
}

/// What a part of a mesh that hangs together (by its vertices) needs, on each axis of its UVs.
#[derive(Clone, Copy)]
struct Span {
    lo: [f64; 2],
    hi: [f64; 2],
}

impl Span {
    /// The whole repeats to take off, and whether it has to be cut after that.
    fn needs(&self, axis: usize) -> (f64, bool) {
        let (lo, hi) = (self.lo[axis], self.hi[axis]);
        if lo >= LEAST && hi <= MOST {
            return (0.0, false);
        }
        let by = lo.floor() - LEAST;
        // cut, the first cell starts at a whole repeat of its own
        if hi - by <= MOST { (by, false) } else { (lo.floor(), true) }
    }
}

fn fit(p: &mut Prim, room: &mut usize) -> bool {
    let Some(uvs) = p.uvs.as_mut() else { return true };
    for t in uvs.iter_mut().filter(|t| !t.iter().all(|v| v.is_finite())) {
        *t = [0.0; 2];
    }
    let n = uvs.len();
    let mut up: Vec<usize> = (0..n).collect();
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    for t in p.indices.chunks_exact(3) {
        let a = top(&mut up, t[0] as usize);
        for &v in &t[1..] {
            let b = top(&mut up, v as usize);
            up[b] = a;
        }
    }
    let mut spans: HashMap<usize, Span> = HashMap::new();
    for (i, uv) in uvs.iter().enumerate() {
        let s = spans.entry(top(&mut up, i)).or_insert(Span { lo: [f64::MAX; 2], hi: [f64::MIN; 2] });
        for k in 0..2 {
            s.lo[k] = s.lo[k].min(uv[k] as f64);
            s.hi[k] = s.hi[k].max(uv[k] as f64);
        }
    }
    let whole = |s: &Span| !s.needs(0).1 && !s.needs(1).1;
    if !spans.values().all(whole) {
        let of: Vec<Span> = (0..n).map(|i| spans[&top(&mut up, i)]).collect();
        if let Some(left) = Cutter::cut(p, &of, *room) {
            *room = left;
            return true;
        }
    }
    let uvs = p.uvs.as_mut().unwrap();
    for (i, uv) in uvs.iter_mut().enumerate() {
        let s = spans[&top(&mut up, i)];
        for k in 0..2 {
            let (by, cut) = s.needs(k);
            uv[k] = (uv[k] as f64 - by + if cut { LEAST } else { 0.0 }) as f32;
        }
    }
    spans.values().all(whole)
}

/// Cuts the triangles of a mesh along lines of its UVs. Triangles that share an edge share the points the cuts make on
/// it, so no gap opens between them.
struct Cutter {
    pos: Vec<[f32; 3]>,
    nrm: Option<Vec<[f32; 3]>>,
    uv: Vec<[f64; 2]>,
    /// Which axes the part a vertex is of is cut along.
    cut: Vec<[bool; 2]>,
    /// The point a line (axis, number) makes on the edge between two vertices.
    on: HashMap<(u32, u32, usize, i64), u32>,
}

/// A piece of a triangle, and the cell (between two lines on each axis) it lies in.
type Bit = (Vec<u32>, [i64; 2]);

impl Cutter {
    /// Cuts `p`; how many more triangles may be made after that, or None (and `p` as it was) when `room` is not enough.
    /// `spans`: of each vertex, its part's.
    fn cut(p: &mut Prim, spans: &[Span], room: usize) -> Option<usize> {
        // too many lines whatever the triangles are (and numbers that a line's place can't be told in)
        if spans.iter().any(|s| (0..2).any(|k| s.hi[k] - s.lo[k] > room as f64 * EVERY)) {
            return None;
        }
        let needs = |i: usize| [0, 1].map(|k| spans[i].needs(k));
        let uvs = p.uvs.as_ref()?;
        let mut c = Self {
            pos: p.positions.clone(),
            nrm: p.normals.clone(),
            uv: uvs.iter().enumerate().map(|(i, uv)| [0, 1].map(|k| uv[k] as f64 - needs(i)[k].0)).collect(),
            cut: (0..uvs.len()).map(|i| needs(i).map(|n| n.1)).collect(),
            on: HashMap::new(),
        };
        let (mut made, mut indices) = (0usize, Vec::new());
        // a vertex once for each cell it is a corner of, since its UV is another in each
        let mut to: HashMap<(u32, [i64; 2]), u32> = HashMap::new();
        let mut from: Vec<(u32, [i64; 2])> = Vec::new();
        for t in p.indices.chunks_exact(3) {
            let mut bits: Vec<Bit> = vec![(t.to_vec(), [0; 2])];
            for axis in 0..2 {
                if c.cut[t[0] as usize][axis] {
                    let mut next = Vec::new();
                    for bit in bits {
                        c.strips(bit, axis, &mut next, room - made)?;
                    }
                    bits = next;
                }
            }
            let more = bits.iter().map(|b| b.0.len() - 2).sum::<usize>();
            // one that stays whole isn't made
            made += if more > 1 { more } else { 0 };
            if made > room {
                return None;
            }
            for (corners, cell) in bits {
                let at: Vec<u32> = corners
                    .iter()
                    .map(|&v| {
                        *to.entry((v, cell)).or_insert_with(|| {
                            from.push((v, cell));
                            from.len() as u32 - 1
                        })
                    })
                    .collect();
                indices.extend((1..at.len() - 1).flat_map(|k| [at[0], at[k], at[k + 1]]));
            }
        }
        p.positions = from.iter().map(|f| c.pos[f.0 as usize]).collect();
        p.normals = c.nrm.as_ref().map(|n| from.iter().map(|f| n[f.0 as usize]).collect());
        let uv = |&(v, cell): &(u32, [i64; 2])| {
            let (uv, cut) = (c.uv[v as usize], c.cut[v as usize]);
            [0, 1].map(|k| (if cut[k] { uv[k] - cell[k] as f64 * EVERY + LEAST } else { uv[k] }) as f32)
        };
        p.uvs = Some(from.iter().map(uv).collect());
        p.indices = indices;
        Some(room - made)
    }

    /// Cuts a piece at every line of `axis` it crosses, from the lowest up: so the points on an edge are the same from
    /// both sides of it. None when it would come to more than `room`.
    fn strips(&mut self, (mut corners, mut cell): Bit, axis: usize, out: &mut Vec<Bit>, room: usize) -> Option<()> {
        loop {
            let (lo, hi) = corners.iter().map(|&v| self.uv[v as usize][axis]).fold((f64::MAX, f64::MIN), |(l, h), u| (l.min(u), h.max(u)));
            cell[axis] = ((lo + ON) / EVERY).floor() as i64;
            let number = cell[axis] + 1;
            let line = number as f64 * EVERY;
            if hi <= line + ON {
                out.push((corners, cell));
                return Some(());
            }
            if out.len() >= room {
                return None;
            }
            let (mut below, mut above) = (Vec::new(), Vec::new());
            for k in 0..corners.len() {
                let (a, b) = (corners[k], corners[(k + 1) % corners.len()]);
                let side = |v: u32| match self.uv[v as usize][axis] - line {
                    d if d.abs() <= ON => 0,
                    d if d < 0.0 => -1,
                    _ => 1,
                };
                let (from, to) = (side(a), side(b));
                if from <= 0 {
                    below.push(a);
                }
                if from >= 0 {
                    above.push(a);
                }
                if from * to < 0 {
                    let v = self.point(a, b, axis, number, line);
                    below.push(v);
                    above.push(v);
                }
            }
            out.push((below, cell));
            corners = above;
        }
    }

    /// Where the line crosses the edge between `a` and `b`.
    fn point(&mut self, a: u32, b: u32, axis: usize, number: i64, line: f64) -> u32 {
        let key = (a.min(b), a.max(b), axis, number);
        if let Some(&v) = self.on.get(&key) {
            return v;
        }
        // the same way round for every pair at these places, also where a seam has vertices of its own for each side
        let of = |v: u32| (self.uv[v as usize][axis], self.pos[v as usize].map(f64::from));
        let (a, b) = if of(a) <= of(b) { (a as usize, b as usize) } else { (b as usize, a as usize) };
        let t = (line - self.uv[a][axis]) / (self.uv[b][axis] - self.uv[a][axis]);
        let mix = |x: f32, y: f32| (x as f64 + (y as f64 - x as f64) * t) as f32;
        self.pos.push(std::array::from_fn(|k| mix(self.pos[a][k], self.pos[b][k])));
        if let Some(n) = &mut self.nrm {
            n.push(mesh_store::unit(std::array::from_fn(|k| mix(n[a][k], n[b][k]))));
        }
        let mut uv = [0, 1].map(|k| self.uv[a][k] + (self.uv[b][k] - self.uv[a][k]) * t);
        uv[axis] = line;
        self.uv.push(uv);
        self.cut.push(self.cut[a]);
        let v = self.pos.len() as u32 - 1;
        self.on.insert(key, v);
        v
    }
}

/// Halves a mesh (triangles of `prims`: which, and the triangle's number) across its longest side until each part is
/// one the game's mesh holds.
fn halve(prims: &[Prim], part: Vec<(usize, usize)>, out: &mut Vec<Vec<(usize, usize)>>) {
    if holds(prims, &part) {
        out.push(part);
        return;
    }
    let middle = |&(p, t): &(usize, usize)| -> [f32; 3] {
        let at = corners(&prims[p], t).map(|v| prims[p].positions[v as usize]);
        std::array::from_fn(|k| (at[0][k] + at[1][k] + at[2][k]) / 3.0)
    };
    let (lo, hi) = part.iter().map(middle).fold(([f32::MAX; 3], [f32::MIN; 3]), |(l, h), m| (std::array::from_fn(|k| l[k].min(m[k])), std::array::from_fn(|k| h[k].max(m[k]))));
    let axis = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
    let mut order: Vec<usize> = (0..part.len()).collect();
    let half = part.len() / 2;
    order.select_nth_unstable_by(half, |&a, &b| middle(&part[a])[axis].total_cmp(&middle(&part[b])[axis]).then(a.cmp(&b)));
    // the triangles of each half in the order they had
    for side in [&mut order[..half].to_vec(), &mut order[half..].to_vec()] {
        side.sort_unstable();
        halve(prims, side.iter().map(|&i| part[i]).collect(), out);
    }
}

/// Whether one mesh of the game holds these triangles, as `mesh_store::write` puts them into meshlets.
fn holds(prims: &[Prim], part: &[(usize, usize)]) -> bool {
    let mut seen: Vec<Vec<u32>> = prims.iter().map(|p| vec![0; p.positions.len()]).collect();
    // the vertices, the meshlets, and what the last meshlet has
    let (mut vertices, mut meshlets, mut verts, mut tris) = (0usize, 1u32, 0usize, 0usize);
    for &(p, t) in part {
        let c = corners(&prims[p], t);
        let fresh = |seen: &[u32], now: u32| (0..3).filter(|&k| seen[c[k] as usize] != now && !c[..k].contains(&c[k])).count();
        if tris == 128 || verts + fresh(&seen[p], meshlets) > 128 {
            (meshlets, verts, tris) = (meshlets + 1, 0, 0);
        }
        verts += fresh(&seen[p], meshlets);
        tris += 1;
        for v in c {
            vertices += usize::from(seen[p][v as usize] == 0);
            seen[p][v as usize] = meshlets;
        }
        if vertices > MAX_VERTICES || meshlets as usize > MAX_MESHLETS || part.len() > MAX_TRIANGLES {
            return false;
        }
    }
    true
}

/// These triangles alone, with the vertices they use.
fn taken(prims: &[Prim], part: &[(usize, usize)]) -> Vec<Prim> {
    let mut out = Vec::new();
    for of in part.chunk_by(|a, b| a.0 == b.0) {
        let p = &prims[of[0].0];
        let mut to = vec![u32::MAX; p.positions.len()];
        let mut from = Vec::new();
        let indices = of
            .iter()
            .flat_map(|&(_, t)| corners(p, t))
            .map(|v| {
                if to[v as usize] == u32::MAX {
                    to[v as usize] = from.len() as u32;
                    from.push(v as usize);
                }
                to[v as usize]
            })
            .collect();
        let mut one = Prim::plain(from.iter().map(|&v| p.positions[v]).collect(), indices);
        one.normals = p.normals.as_ref().map(|n| from.iter().map(|&v| n[v]).collect());
        one.uvs = p.uvs.as_ref().map(|t| from.iter().map(|&v| t[v]).collect());
        one.material_index = p.material_index;
        out.push(one);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square of `side` metres, `cells` squares along each side, its picture `times` over it each way.
    fn plane(side: f32, cells: u32, times: f32) -> Prim {
        let (n, step) = (cells + 1, 1.0 / cells as f32);
        let at = |k: u32| ((k % n) as f32 * step, (k / n) as f32 * step);
        let indices = (0..cells * cells).flat_map(|k| { let a = k / cells * n + k % cells; [a, a + 1, a + n + 1, a, a + n + 1, a + n] }).collect();
        let mut p = Prim::plain((0..n * n).map(at).map(|(x, y)| [x * side, y * side, 0.0]).collect(), indices);
        p.uvs = Some((0..n * n).map(at).map(|(x, y)| [x * times + 100.25, y * times]).collect());
        p.normals = Some(vec![[0.0, 0.0, 1.0]; (n * n) as usize]);
        p
    }

    fn area(p: &Prim) -> f64 {
        (0..p.indices.len() / 3)
            .map(|t| {
                let [a, b, c] = corners(p, t).map(|v| p.positions[v as usize].map(f64::from));
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
            })
            .sum()
    }

    /// The picture at every corner is the one it was, and all UVs are the game's.
    fn check(p: &Prim, side: f32, times: f32) {
        for (at, uv) in p.positions.iter().zip(p.uvs.as_ref().unwrap()) {
            for (k, first) in [(0, 100.25), (1, 0.0)] {
                assert!((LEAST..=MOST).contains(&(uv[k] as f64)), "{uv:?}");
                let off = uv[k] - (at[k] / side * times + first);
                assert!((off - off.round()).abs() < 2e-3, "{at:?} {uv:?}");
            }
        }
        for t in 0..p.indices.len() / 3 {
            // one whole number of repeats for the whole triangle
            let shift = corners(p, t).map(|v| (p.uvs.as_ref().unwrap()[v as usize][0] - p.positions[v as usize][0] / side * times - 100.25).round());
            assert!(shift[0] == shift[1] && shift[1] == shift[2]);
        }
    }

    #[test]
    fn a_tiled_plane_is_cut_at_whole_repeats() {
        let mut p = [plane(100.0, 1, 50.0)];
        assert!(fit_uvs(&mut p));
        check(&p[0], 100.0, 50.0);
        assert!((area(&p[0]) - 10_000.0).abs() < 0.01);
        // 8 by 8 cells of two triangles; the diagonal, a quarter repeat beside their corners, goes through 15, which come
        // to 58 (3 in the first and the last, 4 in the others)
        assert_eq!(p[0].indices.len() / 3, 49 * 2 + 58);
        // no edge inside the square belongs to one triangle alone: its points are shared from both sides
        let mut edges: HashMap<[[u32; 3]; 2], i32> = HashMap::new();
        for t in 0..p[0].indices.len() / 3 {
            let c = corners(&p[0], t).map(|v| p[0].positions[v as usize].map(f32::to_bits));
            for k in 0..3 {
                let mut e = [c[k], c[(k + 1) % 3]];
                e.sort();
                *edges.entry(e).or_default() += 1;
            }
        }
        let rim = |e: &[[u32; 3]; 2]| (0..2).any(|k| [0.0f32, 100.0].iter().any(|v| e.iter().all(|c| f32::from_bits(c[k]) == *v)));
        assert!(edges.iter().all(|(e, n)| *n == if rim(e) { 1 } else { 2 }));
    }

    #[test]
    fn what_fits_is_only_moved() {
        // 7.7 repeats from 100.25 fit when moved; within the game's own numbers nothing changes
        let mut p = [plane(10.0, 3, 7.7)];
        let (points, triangles) = (p[0].positions.len(), p[0].indices.clone());
        assert!(fit_uvs(&mut p));
        check(&p[0], 10.0, 7.7);
        assert_eq!((p[0].positions.len(), &p[0].indices), (points, &triangles));
        let mut small = [plane(10.0, 1, 1.0)];
        small[0].uvs = Some(vec![[-3.5, 3.5]; 4]);
        assert!(fit_uvs(&mut small));
        assert_eq!(small[0].uvs, Some(vec![[-3.5, 3.5]; 4]));
    }

    #[test]
    fn a_picture_that_repeats_too_often_is_said() {
        let ready = ready(vec![plane(100.0, 1, 100_000.0)]);
        assert!(ready.stretched);
        assert_eq!(ready.parts[0][0].indices.len(), 6);
    }

    #[test]
    fn a_heavy_mesh_becomes_several() {
        // 90,000 points and 178,802 triangles
        let ready = ready(vec![plane(100.0, 299, 1.0)]);
        assert!(!ready.stretched && ready.parts.len() > 1);
        assert!(ready.parts.iter().all(|p| p[0].positions.len() <= MAX_VERTICES));
        assert_eq!(ready.parts.iter().map(|p| p[0].indices.len() / 3).sum::<usize>(), 299 * 299 * 2);
        assert!((ready.parts.iter().map(|p| area(&p[0])).sum::<f64>() - 10_000.0).abs() < 0.1);
    }
}
