//! Where people walk: the game's navigation meshes (`navmeshes.rpf/.../navmesh[x][y].znv`), read without losing
//! anything, fitted to what a mod adds to the world or takes out of it, and written again.
//!
//! One file is a tile of 128 x 128 m. Everything in it names its own polygons only: at the tile's border stand strips of
//! 4 m, polygons without a surface, and the game joins the strips of two tiles by their place. So one tile can be
//! changed alone.
//!
//! ```text
//! +0x14 u32 0x00010015      +0x60 vec3 the size of the box        +0x90 u32 indices
//! +0x70 vertices, 3 u16 in the box      +0x80 indices, u16        +0x88 edges, 12 bytes, one an index
//! +0x98 polygons, 44 bytes  +0xA0 the tree of sectors             +0xA8 links (ladders, climbs), 32 bytes
//! +0xB0 the polygons' list of links, u16                          +0xC0 u32 vertices, polygons, area, bytes
//! list:  +0x08 u32 items, +0x10 parts {ptr, u32 items}, +0x18 u32 the first item of each, +0x20 u32 parts
//! edge:  u32 area, u16 polygon across it (0xFFFF none), u8 room beyond it, u8 room about its corner, u32 flags
//! polygon: +0x00 u32 area, +0x04 u32 first index << 4 | corners, +0x08 u32 bit 0: 2 m² or less,
//!        +0x0C i16 the box in metres: x, x, y, y, z, z (outwards), +0x18 u32 flags, +0x1C u8 its middle in the box: x, y,
//!        +0x20 u32 first link << 6 | links, +0x24 u8 the part of the list it is in, u8 ?, +0x28 u32 ?
//! sector: vec3 min, +0x10 vec3 max, +0x20 i16 the same in quarter..., +0x2C ptr its polygons (in a leaf), +0x34 4 ptr sectors
//! a leaf's polygons: +0x08 ptr u16, +0x18 u32 how many; every polygon whose box reaches into the leaf's, no strips
//! ```
//! Checked on all 24,480 tiles: read and written unchanged they are the same bytes. Nearly all links are there both
//! ways; some tiles have a few that go one way, which stay as they are. The files beside them (`spatial*.rpf`, `.zsp`: a table of
//! filled cells) name no polygon. What a polygon's second byte at +0x24 says isn't known; new ones have their parent's.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

type P2 = [f64; 2];
type P3 = [f64; 3];
/// In the game's space: metres, Z up.
pub type Triangle = [P3; 3];

/// The side of a tile, metres; tile [256][256] starts at 0, 0.
const SIDE: f64 = 128.0;
const NONE: u32 = 0xFFFF_FFFF;
/// A polygon has at most this many corners: four bits say how many.
const MOST: usize = 15;
/// What people step onto, and how high they are.
const STEP: f64 = 0.35;
const HEAD: f64 = 1.8;
/// What is kept free around a thing.
const ROOM: f64 = 0.1;
/// A corner this close to where something is cut is on the cut: no slivers are left.
const NEAR: f64 = 0.02;

pub const PAVEMENT: u32 = 0x1000;
pub const ROAD: u32 = 0x2000;

const VERTICES: (usize, usize) = (0x70, 6);
const INDICES: (usize, usize) = (0x80, 2);
const EDGES: (usize, usize) = (0x88, 12);
const POLYGONS: (usize, usize) = (0x98, 44);
/// A part of a list is a page of this many bytes.
const PAGE: usize = 0x4000;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Edge {
    area: u32,
    poly: u16,
    room: u16,
    flags: u32,
}

impl Edge {
    fn wall(flags: u32) -> Edge {
        Edge { area: NONE, poly: 0xFFFF, room: 0xFF00, flags: flags & 0x10 }
    }
    fn linked(&self) -> Option<usize> {
        (self.area != NONE && self.poly != 0xFFFF).then_some(self.poly as usize)
    }
    /// Of a strip at the border, or on its whole side.
    fn border(&self) -> bool {
        self.flags > 0xFFFF
    }
}

#[derive(Clone)]
struct Poly {
    raw: [u32; 11],
    ids: Vec<u16>,
    edges: Vec<Edge>,
    strip: bool,
    /// nobody finds it any more
    dead: bool,
    changed: bool,
}

#[derive(Clone)]
struct Leaf {
    at: usize,
    lo: P2,
    hi: P2,
    ids: Vec<u16>,
}

#[derive(Clone)]
pub struct Tile {
    raw: Vec<u8>,
    lo: P3,
    size: P3,
    area: u32,
    verts: Vec<[u16; 3]>,
    polys: Vec<Poly>,
    leaves: Vec<Leaf>,
}

/// What an edit did.
#[derive(Default, Clone, Copy, PartialEq, Debug)]
pub struct Done {
    /// polygons cut, or filled in
    pub polygons: usize,
    /// square metres taken away (or put in)
    pub area: f64,
}

// ---- reading ----

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn f32_at(b: &[u8], at: usize) -> Option<f64> {
    Some(f32::from_bits(u32_at(b, at)?) as f64)
}
fn ptr(b: &[u8], at: usize) -> Option<usize> {
    let v = u32_at(b, at)?;
    (v >> 28 == 5 && u32_at(b, at + 4)? == 0).then_some((v & 0x0FFF_FFFF) as usize)
}
fn put(b: &mut [u8], at: usize, v: u32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The parts of a list: where each is, and its items.
fn parts(b: &[u8], (at, _): (usize, usize)) -> Option<(usize, Vec<(usize, usize)>)> {
    let l = ptr(b, at)?;
    let (n, table) = (u32_at(b, l + 0x20)? as usize, ptr(b, l + 0x10)?);
    if n > 0xFFFF {
        return None;
    }
    let all: Option<Vec<_>> = (0..n).map(|i| Some((ptr(b, table + 16 * i)?, u32_at(b, table + 16 * i + 8)? as usize))).collect();
    let all = all?;
    (all.iter().map(|p| p.1).sum::<usize>() == u32_at(b, l + 8)? as usize).then_some((l, all))
}

fn items(b: &[u8], list: (usize, usize)) -> Result<Vec<u8>> {
    let (_, all) = parts(b, list).context("one of its lists is broken")?;
    let mut out = Vec::new();
    for (at, n) in all {
        out.extend_from_slice(b.get(at..at + n * list.1).context("one of its lists is cut off")?);
    }
    Ok(out)
}

fn cross(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn xy(p: P3) -> P2 {
    [p[0], p[1]]
}
/// The surface inside, counter-clockwise positive.
fn surface(p: &[P2]) -> f64 {
    (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a[0] * b[1] - a[1] * b[0]).sum::<f64>() / 2.0
}
fn box_of(p: &[P2]) -> (P2, P2) {
    p.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))))
}
fn inside(hull: &[P2], p: P2) -> bool {
    (0..hull.len()).all(|i| cross(hull[i], hull[(i + 1) % hull.len()], p) >= 0.0)
}

/// The tile a place is on.
pub fn tile_at(x: f64, y: f64) -> (i32, i32) {
    ((x / SIDE).floor() as i32 + 256, (y / SIDE).floor() as i32 + 256)
}

impl Tile {
    pub fn read(raw: Vec<u8>) -> Result<Tile> {
        let b = raw.as_slice();
        ensure!(u32_at(b, 0x14) == Some(0x0001_0015), "it isn't a navigation mesh");
        let root = ptr(b, 0xA0).context("it has no tree")?;
        let triple = |at: usize| -> Option<P3> { Some([f32_at(b, at)?, f32_at(b, at + 4)?, f32_at(b, at + 8)?]) };
        let (lo, size) = (triple(root).context("cut off")?, triple(0x60).context("cut off")?);
        let area = u32_at(b, 0xC8).context("cut off")?;
        let two = |b: &[u8]| -> Vec<u16> { b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect() };
        let verts: Vec<[u16; 3]> = two(&items(b, VERTICES)?).chunks_exact(3).map(|v| [v[0], v[1], v[2]]).collect();
        let idx = two(&items(b, INDICES)?);
        let edges: Vec<Edge> = items(b, EDGES)?
            .chunks_exact(12)
            .map(|e| Edge { area: u32_at(e, 0).unwrap(), poly: u16_at(e, 4).unwrap(), room: u16_at(e, 6).unwrap(), flags: u32_at(e, 8).unwrap() })
            .collect();
        ensure!(edges.len() == idx.len(), "it has {} edges for {} corners", edges.len(), idx.len());
        let mut polys = Vec::new();
        let mut next = 0;
        for p in items(b, POLYGONS)?.chunks_exact(44) {
            let raw: [u32; 11] = std::array::from_fn(|k| u32_at(p, 4 * k).unwrap());
            let (first, n) = ((raw[1] >> 4) as usize, (raw[1] & 15) as usize);
            ensure!(first == next && first + n <= idx.len(), "its polygons aren't in order");
            next += n;
            let ids = idx[first..first + n].to_vec();
            ensure!(ids.iter().all(|&i| (i as usize) < verts.len()), "a polygon asks for a corner that isn't there");
            let edges = edges[first..first + n].to_vec();
            polys.push(Poly { raw, strip: n < 3 || edges.iter().any(Edge::border), ids, edges, dead: false, changed: false });
        }
        ensure!(next == idx.len(), "corners without a polygon");
        ensure!(polys.iter().flat_map(|p| &p.edges).filter_map(Edge::linked).all(|p| p < polys.len()), "a link to a polygon that isn't there");
        let mut leaves = Vec::new();
        let mut open = vec![root];
        while let Some(at) = open.pop() {
            ensure!(leaves.len() + open.len() < 100_000, "its tree has no end");
            let below: Vec<usize> = (0..4).filter_map(|k| ptr(b, at + 0x34 + 8 * k)).collect();
            if !below.is_empty() {
                open.extend(below);
                continue;
            }
            let Some(list) = ptr(b, at + 0x2C) else { continue };
            let (lo, hi) = (triple(at).context("cut off")?, triple(at + 0x10).context("cut off")?);
            let n = u32_at(b, list + 0x18).context("cut off")? as usize;
            let ids = if n == 0 { Vec::new() } else { two(b.get(ptr(b, list + 8).context("a leaf without its list")?..).and_then(|b| b.get(..2 * n)).context("cut off")?) };
            leaves.push(Leaf { at: list, lo: xy(lo), hi: xy(hi), ids });
        }
        // what no leaf lists nobody finds: that is how a polygon is taken away
        let mut listed = vec![false; polys.len()];
        for &i in leaves.iter().flat_map(|l| &l.ids) {
            *listed.get_mut(i as usize).context("a leaf names a polygon that isn't there")? = true;
        }
        polys.iter_mut().zip(listed).for_each(|(p, listed)| p.dead = !p.strip && !listed);
        Ok(Tile { raw, lo, size, area, verts, polys, leaves })
    }

    /// A corner, from the tile's own corner.
    fn at(&self, i: u16) -> P3 {
        std::array::from_fn(|k| self.verts[i as usize][k] as f64 / 65535.0 * self.size[k])
    }
    fn corners(&self, p: usize) -> Vec<P3> {
        self.polys[p].ids.iter().map(|&i| self.at(i)).collect()
    }
    fn flat(&self, p: usize) -> Vec<P2> {
        self.polys[p].ids.iter().map(|&i| xy(self.at(i))).collect()
    }
    fn walked(&self, p: usize) -> bool {
        !self.polys[p].dead && !self.polys[p].strip
    }

    /// The height of a polygon at a place: its plane's, within the heights of its corners.
    fn height(&self, p: usize, at: P2) -> f64 {
        let c = self.corners(p);
        let (lo, hi) = c.iter().fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(c[2]), h.max(c[2])));
        plane(&c).map_or((lo + hi) / 2.0, |q| q[0] * at[0] + q[1] * at[1] + q[2]).clamp(lo, hi)
    }

    /// The polygon at a place of the world: the one under or over it that is nearest in height.
    pub fn find(&self, place: P3) -> Option<usize> {
        let p = [place[0] - self.lo[0], place[1] - self.lo[1]];
        let away = |i: usize| (self.height(i, p) + self.lo[2] - place[2]).abs();
        (0..self.polys.len()).filter(|&i| self.walked(i) && inside(&self.flat(i), p)).map(|i| (i, away(i))).filter(|a| a.1 < 2.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|a| a.0)
    }

    /// What there is to say about a polygon.
    pub fn describe(&self, p: usize) -> Value {
        let c: Vec<P3> = self.corners(p).iter().map(|c| std::array::from_fn(|k| c[k] + self.lo[k])).collect();
        let middle: P3 = std::array::from_fn(|k| c.iter().map(|c| c[k]).sum::<f64>() / c.len() as f64);
        let flags = self.polys[p].raw[6];
        let links = self.polys[p].edges.iter().filter(|e| e.linked().is_some()).count();
        json!({ "polygon": p, "corners": c, "middle": middle, "area": surface(&self.flat(p)), "flags": flags, "kind": kind(flags), "links": links })
    }

    /// The surface people can walk on, as triangles in the world's place: the polygon of each, and its flags.
    pub fn triangles(&self) -> Vec<(usize, Triangle, u32)> {
        let mut out = Vec::new();
        for p in (0..self.polys.len()).filter(|&p| self.walked(p)) {
            let c: Vec<P3> = self.corners(p).iter().map(|c| std::array::from_fn(|k| c[k] + self.lo[k])).collect();
            out.extend((2..c.len()).map(|k| (p, [c[0], c[k - 1], c[k]], self.polys[p].raw[6])));
        }
        out
    }
}

pub fn kind(flags: u32) -> &'static str {
    match flags {
        f if f & ROAD != 0 => "Road",
        f if f & PAVEMENT != 0 => "Pavement",
        _ => "Other ground",
    }
}

/// z = a x + b y + c through corners, by least squares.
fn plane(c: &[P3]) -> Option<P3> {
    let n = c.len() as f64;
    let m: P3 = std::array::from_fn(|k| c.iter().map(|c| c[k]).sum::<f64>() / n);
    let (mut xx, mut xy, mut yy, mut xz, mut yz) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for c in c {
        let d: P3 = std::array::from_fn(|k| c[k] - m[k]);
        xx += d[0] * d[0];
        xy += d[0] * d[1];
        yy += d[1] * d[1];
        xz += d[0] * d[2];
        yz += d[1] * d[2];
    }
    let det = xx * yy - xy * xy;
    (det > 1e-9 * (xx + yy).powi(2).max(1e-12)).then(|| {
        let (a, b) = ((xz * yy - yz * xy) / det, (yz * xx - xz * xy) / det);
        [a, b, m[2] - a * m[0] - b * m[1]]
    })
}

// ---- cutting ----

/// A corner of a piece, and the edge that starts there: one of the polygon's own, or a new one.
type Corner = (u16, Option<usize>);

/// Where edges were cut: by the two corners of one, the corner that is between them now. Polygons that share an edge all
/// take it from here, so they keep the same corners, by number: nothing has to be found by its place.
#[derive(Clone, Default)]
struct Cuts(HashMap<(u16, u16), u16>);

impl Cuts {
    fn key(a: u16, b: u16) -> (u16, u16) {
        (a.min(b), a.max(b))
    }
    /// The corners from a up to b, without b.
    fn along(&self, a: u16, b: u16, out: &mut Vec<u16>) {
        match self.0.get(&Cuts::key(a, b)) {
            Some(&v) if v != a && v != b => {
                self.along(a, v, out);
                self.along(v, b, out);
            }
            _ => out.push(a),
        }
    }
    fn refine(&self, p: &[Corner]) -> Vec<Corner> {
        let mut out = Vec::new();
        for (k, c) in p.iter().enumerate() {
            let mut on = Vec::new();
            self.along(c.0, p[(k + 1) % p.len()].0, &mut on);
            out.extend(on.into_iter().map(|i| (i, c.1)));
        }
        out
    }
}

/// The hull of points, counter-clockwise, without corners that hardly matter.
fn hull(mut pts: Vec<P2>) -> Vec<P2> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6);
    if pts.len() < 3 {
        return pts;
    }
    let half = |pts: &mut dyn Iterator<Item = &P2>| {
        let mut h: Vec<P2> = Vec::new();
        for p in pts {
            while h.len() > 1 && cross(h[h.len() - 2], h[h.len() - 1], *p) <= 1e-9 {
                h.pop();
            }
            h.push(*p);
        }
        h.pop();
        h
    };
    let mut h = half(&mut pts.iter());
    h.extend(half(&mut pts.iter().rev()));
    h
}

/// A hull made larger by `by` on every side, with at most ten corners.
fn larger(h: &[P2], by: f64) -> Vec<P2> {
    let round = 8;
    let all = h.iter().flat_map(|p| (0..round).map(move |k| (k as f64 + 0.5) * std::f64::consts::TAU / round as f64).map(move |a| [p[0] + by * a.cos() / (std::f64::consts::PI / 8.0).cos(), p[1] + by * a.sin() / (std::f64::consts::PI / 8.0).cos()]));
    let mut h = hull(all.collect());
    // the corner whose loss costs least goes, the two beside it meet further out: nothing of the thing sticks out
    while h.len() > 10 {
        let n = h.len();
        let cost = |i: usize| -> Option<(f64, P2)> {
            let (a, b, c, d) = (h[(i + n - 1) % n], h[i], h[(i + 1) % n], h[(i + 2) % n]);
            let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - d[0], c[1] - d[1]]);
            let det = u[0] * -v[1] + v[0] * u[1];
            let t = ((d[0] - a[0]) * -v[1] + v[0] * (d[1] - a[1])) / det;
            let x = [a[0] + u[0] * t, a[1] + u[1] * t];
            (det.abs() > 1e-9 && t >= 1.0 && cross(b, x, c) > 0.0).then(|| (cross(b, x, c), x))
        };
        let Some((i, (_, x))) = (0..n).filter_map(|i| Some((i, cost(i)?))).min_by(|a, b| a.1.0.total_cmp(&b.1.0)) else { break };
        h[i] = x;
        h.remove((i + 1) % n);
    }
    h
}

/// What of the triangles is between two heights above a plane, seen from above: a hull for each piece that hangs together.
fn footprints(of: &[Triangle], ground: P3, from: f64, to: f64) -> Vec<Vec<P2>> {
    fn root(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    let mut seen: HashMap<[i64; 3], usize> = HashMap::new();
    let mut to_: Vec<usize> = (0..of.len()).collect();
    for (t, tri) in of.iter().enumerate() {
        for c in tri {
            let first = *seen.entry(c.map(|v| (v * 1000.0).round() as i64)).or_insert(t);
            let (a, b) = (root(&mut to_, first), root(&mut to_, t));
            to_[b] = a;
        }
    }
    let mut pieces: BTreeMap<usize, Vec<P2>> = BTreeMap::new();
    for (t, tri) in of.iter().enumerate() {
        let mut p: Vec<P3> = tri.iter().map(|c| [c[0], c[1], c[2] - (ground[0] * c[0] + ground[1] * c[1] + ground[2])]).collect();
        for (limit, up) in [(from, 1.0), (to, -1.0)] {
            let d = |c: &P3| (c[2] - limit) * up;
            let mut kept = Vec::new();
            for k in 0..p.len() {
                let (a, b) = (p[k], p[(k + 1) % p.len()]);
                if d(&a) >= 0.0 {
                    kept.push(a);
                }
                if d(&a) * d(&b) < 0.0 {
                    let f = d(&a) / (d(&a) - d(&b));
                    kept.push(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f));
                }
            }
            p = kept;
        }
        if !p.is_empty() {
            pieces.entry(root(&mut to_, t)).or_default().extend(p.into_iter().map(xy));
        }
    }
    let mut all: Vec<Vec<P2>> = pieces.into_values().map(|p| larger(&hull(p), ROOM)).filter(|h| h.len() > 2).collect();
    // a piece within another says nothing new, and of very many only the whole is taken
    all.sort_by(|a, b| surface(b).total_cmp(&surface(a)));
    let mut out: Vec<Vec<P2>> = Vec::new();
    for h in all {
        if !out.iter().any(|o| h.iter().all(|p| inside(o, *p))) {
            out.push(h);
        }
    }
    if out.len() > 48 {
        out = vec![larger(&hull(out.concat()), 0.0)];
    }
    out
}

impl Tile {
    /// A new corner.
    fn corner(&mut self, p: P3) -> Result<u16> {
        ensure!(self.verts.len() < 0xFFFF, "the tile has no room for more corners");
        self.verts.push(std::array::from_fn(|k| (p[k] / self.size[k].max(1e-9) * 65535.0).round().clamp(0.0, 65535.0) as u16));
        Ok((self.verts.len() - 1) as u16)
    }

    fn flat_of(&self, p: &[Corner]) -> Vec<P2> {
        p.iter().map(|c| xy(self.at(c.0))).collect()
    }

    /// The piece right of the line a to b, and the one left of it. A corner within `NEAR` of the line is on it, so a cut
    /// is never closer than that to a corner.
    fn split(&mut self, p: &[Corner], a: P2, b: P2, cuts: &mut Cuts) -> Result<(Vec<Corner>, Vec<Corner>)> {
        let p = cuts.refine(p);
        let long = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(1e-9);
        let off: Vec<f64> = p.iter().map(|c| cross(a, b, xy(self.at(c.0))) / long).map(|d| if d.abs() < NEAR { 0.0 } else { d }).collect();
        if off.iter().all(|d| *d >= 0.0) {
            return Ok((Vec::new(), p));
        }
        if off.iter().all(|d| *d <= 0.0) {
            return Ok((p, Vec::new()));
        }
        let (mut right, mut left) = (Vec::new(), Vec::new());
        for k in 0..p.len() {
            let (c, d, n) = (p[k], off[k], off[(k + 1) % p.len()]);
            if d <= 0.0 {
                right.push((c.0, if d < 0.0 || n < 0.0 { c.1 } else { None }));
            }
            if d >= 0.0 {
                left.push((c.0, if d > 0.0 || n > 0.0 { c.1 } else { None }));
            }
            if d * n < 0.0 {
                let next = p[(k + 1) % p.len()].0;
                let (from, to, f) = (self.at(c.0), self.at(next), d / (d - n));
                let x = self.corner(std::array::from_fn(|i| from[i] + (to[i] - from[i]) * f))?;
                cuts.0.insert(Cuts::key(c.0, next), x);
                right.push((x, if d < 0.0 { None } else { c.1 }));
                left.push((x, if d < 0.0 { c.1 } else { None }));
            }
        }
        Ok((right, left))
    }

    /// A polygon of a piece, like `like`.
    fn piece(&self, piece: &[Corner], like: usize) -> Poly {
        let own = &self.polys[like];
        let edges = piece.iter().map(|(_, e)| e.map_or(Edge::wall(own.edges[0].flags), |e| own.edges[e])).collect();
        Poly { raw: own.raw, ids: piece.iter().map(|c| c.0).collect(), edges, strip: false, dead: false, changed: true }
    }

    fn links(&self) -> u32 {
        self.polys.iter().map(|p| p.raw[8] >> 6 & 0x3F_FFFF).max().unwrap_or(0).max(self.polys.last().map_or(0, |p| (p.raw[8] >> 6 & 0x3F_FFFF) + (p.raw[8] & 63)))
    }

    fn append(&mut self, mut p: Poly) -> Result<usize> {
        ensure!(self.polys.len() < 0xFFFE, "the tile has no room for more polygons");
        p.raw[8] = self.links() << 6;
        p.changed = true;
        self.polys.push(p);
        Ok(self.polys.len() - 1)
    }

    /// Nobody goes there any more. The polygon keeps its number, since the links of the tile go by it.
    fn kill(&mut self, p: usize) {
        let p = &mut self.polys[p];
        (p.dead, p.changed, p.raw[6]) = (true, true, 0);
        p.edges.iter_mut().for_each(|e| *e = Edge::wall(e.flags));
    }

    /// The polygons with a link to one of these, or from one: a few links of the game's go one way only.
    fn beside(&self, these: &BTreeSet<usize>) -> BTreeSet<usize> {
        let to = these.iter().flat_map(|&p| self.polys[p].edges.iter().filter_map(Edge::linked));
        let from = (0..self.polys.len()).filter(|&p| self.polys[p].edges.iter().filter_map(Edge::linked).any(|q| these.contains(&q)));
        to.chain(from).filter(|p| !these.contains(p)).collect()
    }

    /// Takes the shape out of the ground that lies on `level`, a plane.
    fn cut(&mut self, shape: &[P2], level: P3) -> Result<Done> {
        let (lo, hi) = box_of(shape);
        let mut done = Done::default();
        let mut affected: BTreeMap<usize, Vec<Vec<Corner>>> = BTreeMap::new();
        let mut cuts = Cuts::default();
        for i in 0..self.polys.len() {
            if !self.walked(i) {
                continue;
            }
            let own = self.corners(i);
            let p: Vec<P2> = own.iter().copied().map(xy).collect();
            let (a, b) = box_of(&p);
            if a[0] >= hi[0] || b[0] <= lo[0] || a[1] >= hi[1] || b[1] <= lo[1] {
                continue;
            }
            let m: P2 = std::array::from_fn(|k| (a[k].max(lo[k]) + b[k].min(hi[k])) / 2.0);
            if (self.height(i, m) - (level[0] * m[0] + level[1] * m[1] + level[2])).abs() > 1.0 {
                continue;
            }
            let (before, corners) = (cuts.clone(), self.verts.len());
            let mut left: Vec<Corner> = self.polys[i].ids.iter().enumerate().map(|(k, &c)| (c, Some(k))).collect();
            let mut pieces = Vec::new();
            for k in 0..shape.len() {
                let (out, rest) = self.split(&left, shape[k], shape[(k + 1) % shape.len()], &mut cuts)?;
                if !out.is_empty() {
                    pieces.push(out);
                }
                left = rest;
                if left.is_empty() {
                    break;
                }
            }
            let gone = if left.len() > 2 { surface(&self.flat_of(&left)) } else { 0.0 };
            if gone > 0.002 {
                done.polygons += 1;
                done.area += gone;
                affected.insert(i, pieces);
            } else {
                self.verts.truncate(corners);
                cuts = before;
            }
        }
        if affected.is_empty() {
            return Ok(done);
        }
        let old: BTreeSet<usize> = affected.keys().copied().collect();
        let beside = self.beside(&old);
        let mut new = BTreeSet::new();
        for (i, mut pieces) in affected {
            pieces.iter_mut().for_each(|p| *p = cuts.refine(p));
            pieces.sort_by(|a, b| surface(&self.flat_of(b)).total_cmp(&surface(&self.flat_of(a))));
            let made: Vec<Poly> = pieces.iter().map(|p| self.piece(p, i)).collect();
            let mut made = made.into_iter();
            match made.next() {
                Some(p) => {
                    self.polys[i] = p;
                    new.insert(i);
                }
                None => self.kill(i),
            }
            for p in made {
                new.insert(self.append(p)?);
            }
        }
        self.knit(new, beside, &old, &cuts)?;
        Ok(done)
    }

    /// Joins new polygons with each other and with those beside them: edges that were cut are parted on both sides, and
    /// edges that have the same two corners are linked. `old`: the numbers the links of
    /// `beside` that are to be looked at anew go to; links that go nowhere are too when it is empty.
    fn knit(&mut self, mut new: BTreeSet<usize>, beside: BTreeSet<usize>, old: &BTreeSet<usize>, cuts: &Cuts) -> Result<()> {
        let again = |e: &Edge| e.linked().map_or(old.is_empty() && !e.border(), |p| old.contains(&p));
        // which edges to link: by polygon, one for each of its edges
        let mut look: BTreeMap<usize, Vec<bool>> = BTreeMap::new();
        for &p in new.iter().chain(&beside) {
            let own = &self.polys[p];
            let parts: Vec<Corner> = own.ids.iter().enumerate().map(|(k, &i)| (i, Some(k))).collect();
            let mut parts = cuts.refine(&parts);
            if own.strip {
                // its whole side stays whole: that is what the next tile knows
                let side = parts.iter().filter(|c| c.1 == Some(0)).count();
                parts.drain(1..side);
            }
            look.insert(p, parts.iter().map(|c| new.contains(&p) || again(&own.edges[c.1.unwrap()])).collect());
            if parts.len() > own.ids.len() {
                let edges = parts.iter().map(|c| own.edges[c.1.unwrap()]).collect();
                let p = &mut self.polys[p];
                (p.ids, p.edges, p.changed) = (parts.iter().map(|c| c.0).collect(), edges, true);
            }
        }
        // more corners than a polygon can have: in two, along the line that shares it most evenly
        let mut open: Vec<usize> = look.keys().copied().collect();
        while let Some(p) = open.pop() {
            let n = self.polys[p].ids.len();
            if n <= MOST || self.polys[p].strip {
                continue;
            }
            let c = self.flat(p);
            let part = |a: usize, b: usize| surface(&c[a..=b]);
            let whole = surface(&c);
            let (a, b) = (0..n).flat_map(|a| (a + 2..n).map(move |b| (a, b))).filter(|(a, b)| n - (b - a) > 2).max_by(|x, y| part(x.0, x.1).min(whole - part(x.0, x.1)).total_cmp(&part(y.0, y.1).min(whole - part(y.0, y.1)))).context("a polygon that can't be parted")?;
            let own = self.polys[p].clone();
            let was = look[&p].clone();
            let side = |keep: &dyn Fn(usize) -> bool, last: usize| -> (Vec<u16>, Vec<Edge>, Vec<bool>) {
                (0..n).filter(|&k| keep(k)).map(|k| if k == last { (own.ids[k], Edge::wall(own.edges[k].flags), true) } else { (own.ids[k], own.edges[k], was[k]) }).fold(Default::default(), |mut s: (Vec<u16>, Vec<Edge>, Vec<bool>), x| {
                    s.0.push(x.0);
                    s.1.push(x.1);
                    s.2.push(x.2);
                    s
                })
            };
            let (one, two) = (side(&|k| k <= a || k >= b, a), side(&|k| k >= a && k <= b, b));
            let q = self.append(Poly { raw: own.raw, ids: two.0, edges: two.1, strip: false, dead: false, changed: true })?;
            {
                let p = &mut self.polys[p];
                (p.ids, p.edges, p.changed) = (one.0, one.1, true);
            }
            // those that aren't looked at below still name the old one
            for k in (0..two.2.len()).filter(|&k| !two.2[k]) {
                let (from, to) = (self.polys[q].ids[k], self.polys[q].ids[(k + 1) % two.2.len()]);
                let Some(other) = self.polys[q].edges[k].linked() else { continue };
                let same = self.polys[other].strip;
                let o = &mut self.polys[other];
                let m = o.ids.len();
                for j in 0..m {
                    let ends = (o.ids[j], o.ids[(j + 1) % m]);
                    if o.edges[j].linked() == Some(p) && ends == if same { (from, to) } else { (to, from) } {
                        (o.edges[j].poly, o.changed) = (q as u16, true);
                    }
                }
            }
            look.insert(p, one.2);
            look.insert(q, two.2);
            new.insert(q);
            open.extend([p, q]);
        }
        // the links. A strip goes along its polygons in their own direction, after its whole side.
        // By a sharp corner two pieces can have the same two corners: the larger ones go together, and each edge has one
        // neighbour.
        let (mut ground, mut strips): (HashMap<(u16, u16), Vec<usize>>, HashMap<(u16, u16), usize>) = Default::default();
        for (&p, open) in &look {
            let own = &self.polys[p];
            // an edge that keeps its link isn't there for another
            for k in (0..own.ids.len()).filter(|&k| open[k]) {
                let ends = (own.ids[k], own.ids[(k + 1) % own.ids.len()]);
                match own.strip {
                    false => ground.entry(ends).or_default().push(p),
                    true if k > 0 => _ = strips.insert(ends, p),
                    true => {}
                }
            }
        }
        for beside in ground.values_mut().filter(|b| b.len() > 1) {
            beside.sort_by(|a, b| surface(&self.flat(*b)).total_cmp(&surface(&self.flat(*a))));
        }
        for (&p, open) in &look {
            let (n, strip) = (self.polys[p].ids.len(), self.polys[p].strip);
            for k in (0..n).filter(|&k| open[k] && !(strip && k == 0)) {
                let (a, b) = (self.polys[p].ids[k], self.polys[p].ids[(k + 1) % n]);
                let (own, across) = (ground.get(&(a, b)), ground.get(&(b, a)));
                let rank = own.and_then(|o| o.iter().position(|q| *q == p)).unwrap_or(0);
                let to = match (strip, across) {
                    (true, None) => own.map(|o| o[0]),
                    (true, _) => None,
                    (false, Some(across)) => across.get(rank).copied(),
                    (false, None) => (rank == 0).then(|| strips.get(&(a, b)).copied()).flatten(),
                };
                let was = self.polys[p].edges[k];
                let now = match to {
                    Some(q) => Edge { area: self.area, poly: q as u16, room: if was.linked().is_some() { was.room } else { 0xFFFF }, flags: was.flags },
                    None if strip => Edge { area: NONE, poly: 0xFFFF, ..was },
                    // one that goes one way only stays
                    None if was.linked().is_some_and(|q| !old.contains(&q) && !self.polys[q].edges.iter().any(|e| e.linked() == Some(p) || e.linked().is_some_and(|b| old.contains(&b)))) => was,
                    None => Edge::wall(was.flags),
                };
                if now != was {
                    (self.polys[p].edges[k], self.polys[p].changed) = (now, true);
                }
            }
        }
        // a strip with too many corners: the shortest piece along it loses its link, its neighbour on the strip grows
        let strips: Vec<usize> = look.keys().copied().filter(|&p| self.polys[p].strip).collect();
        for p in strips {
            while self.polys[p].ids.len() > MOST {
                let (c, n) = (self.flat(p), self.polys[p].ids.len());
                let long = |k: usize| (0..2).map(|i| (c[k][i] - c[(k + 1) % n][i]).powi(2)).sum::<f64>();
                let k = (1..n).min_by(|a, b| long(*a).total_cmp(&long(*b))).unwrap();
                if let Some(q) = self.polys[p].edges[k].linked() {
                    let (a, b) = (self.polys[p].ids[k], self.polys[p].ids[(k + 1) % n]);
                    let q = &mut self.polys[q];
                    let m = q.ids.len();
                    for j in (0..m).filter(|&j| (q.ids[j], q.ids[(j + 1) % m]) == (a, b)) {
                        q.edges[j] = Edge::wall(q.edges[j].flags);
                    }
                }
                let strip = &mut self.polys[p];
                strip.edges.remove(k);
                strip.ids.remove(if k > 1 { k } else { 2 });
            }
        }
        Ok(())
    }

    fn own(&self, of: &[Triangle]) -> Vec<Triangle> {
        of.iter().map(|t| t.map(|c| std::array::from_fn(|k| c[k] - self.lo[k]))).collect()
    }

    /// The floors a thing stands on or reaches through: the plane of the ground on each.
    fn floors(&self, of: &[Triangle], around: f64) -> Vec<P3> {
        let all: Vec<P2> = of.iter().flatten().map(|c| xy(*c)).collect();
        let (lo, hi) = box_of(&all);
        let (low, high) = of.iter().flatten().fold((f64::MAX, f64::MIN), |(l, h), c| (l.min(c[2]), h.max(c[2])));
        let mut found: Vec<(f64, usize)> = Vec::new();
        for i in (0..self.polys.len()).filter(|&i| self.walked(i)) {
            let (a, b) = box_of(&self.flat(i));
            if a[0] >= hi[0] + around || b[0] <= lo[0] - around || a[1] >= hi[1] + around || b[1] <= lo[1] - around {
                continue;
            }
            let z = self.height(i, std::array::from_fn(|k| (a[k].max(lo[k]) + b[k].min(hi[k])) / 2.0));
            if z > low - HEAD && z < high {
                found.push((z, i));
            }
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut floors: Vec<Vec<usize>> = Vec::new();
        let mut last = f64::MIN;
        for (z, i) in found {
            if z - last > 1.5 {
                floors.push(Vec::new());
            }
            last = z;
            floors.last_mut().unwrap().push(i);
        }
        floors
            .iter()
            .filter_map(|f| {
                let c: Vec<P3> = f.iter().flat_map(|&i| self.corners(i)).collect();
                plane(&c)
            })
            .collect()
    }

    /// Something solid stands here now: people walk around it. What they can step onto or walk under doesn't change
    /// where they go. Nothing is changed when it fails.
    pub fn add(&mut self, solid: &[Triangle]) -> Result<Done> {
        let before = self.clone();
        let of = self.own(solid);
        let mut done = Done::default();
        if of.is_empty() {
            return Ok(done);
        }
        for ground in self.floors(&of, 0.0) {
            for shape in footprints(&of, ground, STEP, HEAD) {
                match self.cut(&shape, ground) {
                    Ok(d) => {
                        done.polygons += d.polygons;
                        done.area += d.area;
                    }
                    Err(e) => {
                        *self = before;
                        return Err(e);
                    }
                }
            }
        }
        Ok(done)
    }

    /// Something solid isn't here any more: holes in the ground that lie within its outline are closed. A hole that goes on
    /// beyond it, along a wall for example, stays.
    pub fn remove(&mut self, solid: &[Triangle]) -> Result<Done> {
        let before = self.clone();
        let of = self.own(solid);
        let mut done = Done::default();
        if of.is_empty() {
            return Ok(done);
        }
        for ground in self.floors(&of, 1.0) {
            let outline = larger(&hull(footprints(&of, ground, -0.5, 3.0).concat()), 0.8);
            if outline.len() < 3 {
                continue;
            }
            match self.close(&outline, ground) {
                Ok(d) => {
                    done.polygons += d.polygons;
                    done.area += d.area;
                }
                Err(e) => {
                    *self = before;
                    return Err(e);
                }
            }
        }
        Ok(done)
    }

    fn close(&mut self, outline: &[P2], level: P3) -> Result<Done> {
        // the walls of a hole, the other way round: what goes around the new ground
        let mut next: HashMap<u16, Vec<(u16, usize)>> = HashMap::new();
        let near = |p: P3| inside(outline, xy(p)) && (p[2] - level[0] * p[0] - level[1] * p[1] - level[2]).abs() < 1.0;
        for p in (0..self.polys.len()).filter(|&p| self.walked(p)) {
            let own = &self.polys[p];
            for k in 0..own.ids.len() {
                let (a, b) = (own.ids[k], own.ids[(k + 1) % own.ids.len()]);
                if own.edges[k].linked().is_none() && near(self.at(a)) && near(self.at(b)) {
                    next.entry(b).or_default().push((a, p));
                }
            }
        }
        let mut done = Done::default();
        let starts: BTreeSet<u16> = next.keys().copied().collect();
        let mut used: HashSet<u16> = HashSet::new();
        for start in starts {
            let (mut ring, mut beside, mut at) = (Vec::new(), BTreeSet::new(), start);
            let closed = loop {
                // a corner two holes meet at is left alone
                let Some([(to, p)]) = next.get(&at).map(Vec::as_slice) else { break false };
                if !used.insert(at) {
                    break false;
                }
                ring.push(at);
                beside.insert(*p);
                at = *to;
                if at == start {
                    break true;
                }
            };
            let c: Vec<P3> = ring.iter().map(|&i| self.at(i)).collect();
            let f: Vec<P2> = c.iter().copied().map(xy).collect();
            if !closed || ring.len() < 3 || surface(&f) <= 0.0 {
                continue;
            }
            let Some(triangles) = ears(&f) else { continue };
            // like the ground around it
            let like = *beside.iter().max_by(|a, b| surface(&self.flat(**a)).total_cmp(&surface(&self.flat(**b)))).unwrap();
            let (mut new, mut cuts) = (BTreeSet::new(), Cuts::default());
            let mut made = Vec::new();
            for t in triangles {
                let mut pieces = vec![t.iter().map(|&k| (ring[k], None)).collect::<Vec<Corner>>()];
                // no polygon of the game's is longer than 5 m
                for axis in 0..2 {
                    let (lo, hi) = box_of(&t.map(|k| f[k]));
                    if hi[axis] - lo[axis] <= 5.0 {
                        continue;
                    }
                    for line in (lo[axis] / 4.0).floor() as i64 + 1..(hi[axis] / 4.0).ceil() as i64 {
                        let v = line as f64 * 4.0;
                        let (a, b) = if axis == 0 { ([v, 0.0], [v, 1.0]) } else { ([0.0, v], [1.0, v]) };
                        let mut parted = Vec::new();
                        for p in pieces {
                            let (right, left) = self.split(&p, a, b, &mut cuts)?;
                            parted.extend([right, left].into_iter().filter(|p| p.len() > 2));
                        }
                        pieces = parted;
                    }
                }
                made.extend(pieces);
            }
            for p in made {
                let p = cuts.refine(&p);
                done.area += surface(&self.flat_of(&p));
                let p = self.piece(&p, like);
                new.insert(self.append(p)?);
            }
            done.polygons += new.len();
            self.knit(new, beside, &BTreeSet::new(), &cuts)?;
        }
        Ok(done)
    }

    /// Nobody walks here any more: the polygon at a place of the world.
    pub fn block(&mut self, place: P3) -> Option<Value> {
        let p = self.find(place)?;
        let told = self.describe(p);
        let these = BTreeSet::from([p]);
        for q in self.beside(&these) {
            let strip = self.polys[q].strip;
            for e in self.polys[q].edges.iter_mut().filter(|e| e.linked() == Some(p)) {
                *e = if strip { Edge { area: NONE, poly: 0xFFFF, ..*e } } else { Edge::wall(e.flags) };
            }
            self.polys[q].changed = true;
        }
        self.kill(p);
        Some(told)
    }

    /// Says what is wrong with the tile, if anything.
    pub fn check(&self) -> Result<()> {
        for (i, p) in self.polys.iter().enumerate() {
            ensure!((2..=MOST).contains(&p.ids.len()) && p.ids.len() == p.edges.len(), "polygon {i} has {} corners", p.ids.len());
            ensure!(p.ids.iter().all(|&v| (v as usize) < self.verts.len()), "polygon {i} asks for a corner that isn't there");
            for e in &p.edges {
                let Some(q) = e.linked() else { continue };
                ensure!(e.area == self.area && q < self.polys.len() && q != i, "polygon {i} has a link to nowhere");
                ensure!(!self.polys[q].dead && !p.dead, "polygon {i} has a link to a place nobody goes to");
            }
        }
        Ok(())
    }

    /// Links that go one way only, those between polygons that don't share that edge, and polygons that are the wrong way
    /// round.
    #[cfg(test)]
    pub fn odd(&self) -> (usize, usize, usize) {
        let turned = (0..self.polys.len()).filter(|&p| self.walked(p) && surface(&self.flat(p)) < -1e-4).count();
        let (mut one_way, mut apart) = (0, 0);
        for (i, p) in self.polys.iter().enumerate().filter(|p| !p.1.strip) {
            for (k, q) in p.edges.iter().enumerate().filter_map(|(k, e)| Some((k, &self.polys[e.linked()?]))) {
                let (a, b) = (p.ids[k], p.ids[(k + 1) % p.ids.len()]);
                let back = |j: &usize| q.edges[*j].linked() == Some(i);
                one_way += !(0..q.ids.len()).any(|j| back(&j)) as usize;
                apart += (!q.strip && (0..q.ids.len()).any(|j| back(&j)) && !(0..q.ids.len()).filter(back).any(|j| (q.ids[j], q.ids[(j + 1) % q.ids.len()]) == (b, a))) as usize;
            }
        }
        (one_way, apart, turned)
    }

    /// The square metres people can walk on.
    pub fn ground(&self) -> f64 {
        (0..self.polys.len()).filter(|&p| self.walked(p)).map(|p| surface(&self.flat(p))).sum()
    }

    // ---- writing ----

    /// The tile's file. What isn't changed stays where it is and as it is; lists that grow go on at the end.
    pub fn write(mut self) -> Result<Vec<u8>> {
        self.check()?;
        let same = self.polys.iter().all(|p| !p.changed);
        if same {
            return Ok(self.raw);
        }
        let per = PAGE / POLYGONS.1;
        let mut first = 0;
        for i in 0..self.polys.len() {
            let n = self.polys[i].ids.len();
            if self.polys[i].changed && !self.polys[i].strip {
                let c = self.corners(i);
                let world = |k: usize| c.iter().map(|c| c[k] + self.lo[k]).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
                // a grid's step over a whole metre is that metre
                let out = |(l, h): (f64, f64)| ((l + 0.002).floor() as i16, (h - 0.002).ceil() as i16);
                let (x, y, z) = (out(world(0)), out(world(1)), out(world(2)));
                let two = |p: (i16, i16)| p.0 as u16 as u32 | (p.1 as u16 as u32) << 16;
                let f = self.flat(i);
                let whole = surface(&f);
                let mut m = [0.0; 2];
                for k in 0..n {
                    let (a, b) = (f[k], f[(k + 1) % n]);
                    let w = (a[0] * b[1] - a[1] * b[0]) / (6.0 * whole.max(1e-9));
                    m = [m[0] + (a[0] + b[0]) * w, m[1] + (a[1] + b[1]) * w];
                }
                let share = |v: f64, lo: f64, r: (i16, i16)| ((v + lo - r.0 as f64) / (r.1 - r.0).max(1) as f64 * 256.0).clamp(0.0, 255.0) as u32;
                let raw = &mut self.polys[i].raw;
                raw[0] = self.area;
                raw[2] = raw[2] & !1 | (whole <= 2.0) as u32;
                (raw[3], raw[4], raw[5]) = (two(x), two(y), two(z));
                raw[7] = share(m[0], self.lo[0], x) | share(m[1], self.lo[1], y) << 8;
            }
            let raw = &mut self.polys[i].raw;
            raw[1] = (first as u32) << 4 | n as u32;
            raw[9] = raw[9] & !0xFF | ((i / per) & 0xFF) as u32;
            first += n;
        }
        let mut b = std::mem::take(&mut self.raw);
        let verts: Vec<u8> = self.verts.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let idx: Vec<u8> = self.polys.iter().flat_map(|p| &p.ids).flat_map(|v| v.to_le_bytes()).collect();
        let edges: Vec<u8> = self.polys.iter().flat_map(|p| &p.edges).flat_map(|e| [&e.area.to_le_bytes()[..], &e.poly.to_le_bytes(), &e.room.to_le_bytes(), &e.flags.to_le_bytes()].concat()).collect();
        let polys: Vec<u8> = self.polys.iter().flat_map(|p| p.raw).flat_map(|v| v.to_le_bytes()).collect();
        for (list, data) in [(VERTICES, &verts), (INDICES, &idx), (EDGES, &edges), (POLYGONS, &polys)] {
            put_list(&mut b, list, data)?;
        }
        let old: usize = [0xC0, 0xC4, 0x90].iter().zip([6, 44, 14]).map(|(&at, size)| u32_at(&b, at).unwrap() as usize * size).sum();
        let bytes = u32_at(&b, 0xCC).unwrap() as usize + verts.len() + idx.len() + edges.len() + polys.len();
        put(&mut b, 0x90, first as u32);
        put(&mut b, 0xC0, self.verts.len() as u32);
        put(&mut b, 0xC4, self.polys.len() as u32);
        put(&mut b, 0xCC, bytes.saturating_sub(old) as u32);
        // the leaves
        let boxes: Vec<Option<(P2, P2)>> = (0..self.polys.len()).map(|p| (self.polys[p].changed && self.walked(p)).then(|| box_of(&self.flat(p)))).collect();
        for leaf in &self.leaves {
            let (lo, hi): (P2, P2) = (std::array::from_fn(|k| leaf.lo[k] - self.lo[k]), std::array::from_fn(|k| leaf.hi[k] - self.lo[k]));
            let mut ids: Vec<u16> = leaf.ids.iter().copied().filter(|&p| !self.polys[p as usize].changed).collect();
            ids.extend(boxes.iter().enumerate().filter_map(|(p, b)| b.filter(|(a, b)| a[0] < hi[0] && b[0] > lo[0] && a[1] < hi[1] && b[1] > lo[1]).map(|_| p as u16)));
            ids.sort_unstable();
            if ids == leaf.ids {
                continue;
            }
            let data: Vec<u8> = ids.iter().flat_map(|v| v.to_le_bytes()).collect();
            let at = match ptr(&b, leaf.at + 8) {
                Some(at) if ids.len() <= leaf.ids.len() => at,
                _ => {
                    let at = room(&mut b, data.len().max(2))?;
                    put(&mut b, leaf.at + 8, 0x5000_0000 | at as u32);
                    put(&mut b, leaf.at + 12, 0);
                    at
                }
            };
            b[at..at + data.len()].copy_from_slice(&data);
            put(&mut b, leaf.at + 0x18, ids.len() as u32);
        }
        let len = b.len().next_multiple_of(16);
        b.resize(len, 0);
        Ok(b)
    }
}

/// Room at the end of the file, on 16 bytes.
fn room(b: &mut Vec<u8>, len: usize) -> Result<usize> {
    let at = b.len().next_multiple_of(16);
    ensure!(at + len < 0x0800_0000, "the tile would be too large");
    b.resize((at + len).next_multiple_of(16), 0);
    Ok(at)
}

/// Writes a list: into its own parts as far as they go, then into new ones.
fn put_list(b: &mut Vec<u8>, list: (usize, usize), data: &[u8]) -> Result<()> {
    let (head, old) = parts(b, list).context("one of its lists is broken")?;
    let per = PAGE / list.1;
    let count = data.len() / list.1;
    let mut now: Vec<(usize, usize)> = Vec::new();
    let mut from = 0;
    while from < count {
        let n = per.min(count - from);
        let at = match old.get(now.len()) {
            Some(&(at, had)) if had >= n => at,
            _ => room(b, n * list.1)?,
        };
        b[at..at + n * list.1].copy_from_slice(&data[from * list.1..(from + n) * list.1]);
        now.push((at, n));
        from += n;
    }
    let (mut table, mut firsts) = (ptr(b, head + 0x10).context("a list without parts")?, ptr(b, head + 0x18).context("a list without parts")?);
    if now.len() > old.len() {
        table = room(b, now.len() * 16)?;
        firsts = room(b, now.len() * 4)?;
        put(b, head + 0x10, 0x5000_0000 | table as u32);
        put(b, head + 0x18, 0x5000_0000 | firsts as u32);
    }
    let mut first = 0;
    for (k, &(at, n)) in now.iter().enumerate() {
        put(b, table + 16 * k, 0x5000_0000 | at as u32);
        put(b, table + 16 * k + 4, 0);
        put(b, table + 16 * k + 8, n as u32);
        put(b, firsts + 4 * k, first as u32);
        first += n;
    }
    put(b, head + 8, count as u32);
    put(b, head + 0x20, now.len() as u32);
    Ok(())
}

/// A ring of corners, counter-clockwise, as triangles; None when it crosses itself.
fn ears(p: &[P2]) -> Option<Vec<[usize; 3]>> {
    let mut left: Vec<usize> = (0..p.len()).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n)
            .filter_map(|k| {
                let t = [left[(k + n - 1) % n], left[k], left[(k + 1) % n]];
                let c = t.map(|i| p[i]);
                let size = cross(c[0], c[1], c[2]);
                let free = || left.iter().all(|&i| t.contains(&i) || (0..3).any(|j| cross(c[j], c[(j + 1) % 3], p[i]) < -1e-9));
                // the least slim one first
                let long = (0..3).map(|j| (c[j][0] - c[(j + 1) % 3][0]).powi(2) + (c[j][1] - c[(j + 1) % 3][1]).powi(2)).fold(0.0, f64::max);
                (size > 1e-9 && free()).then(|| (k, size / long.max(1e-12)))
            })
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        out.push([left[(ear.0 + n - 1) % n], left[ear.0], left[(ear.0 + 1) % n]]);
        left.remove(ear.0);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile of squares of 4 m, `n` on a side, flat at 10 m, with a strip along its south side.
    fn tile(n: usize) -> Vec<u8> {
        let q = |v: f64| (v / 128.0 * 65535.0).round() as u16;
        let verts: Vec<u8> = (0..=n).flat_map(|y| (0..=n).map(move |x| (x, y))).flat_map(|(x, y)| [q(4.0 * x as f64), q(4.0 * y as f64), 32768]).flat_map(u16::to_le_bytes).collect();
        let (mut idx, mut edges, mut polys) = (Vec::new(), Vec::new(), Vec::new());
        let area = 256 * 512 + 256u32;
        let link = |p: Option<usize>, flags: u32| [&p.map_or(NONE, |_| area).to_le_bytes()[..], &p.map_or(0xFFFF, |p| p as u16).to_le_bytes(), &[0, 0xFF], &flags.to_le_bytes()].concat();
        let mut first = 0u32;
        let mut poly = |ids: &[usize], flags: u32| {
            idx.extend(ids.iter().flat_map(|&i| (i as u16).to_le_bytes()));
            let raw = [area, first << 4 | ids.len() as u32, 0, 0, 0, 0, flags, 0, 0, 0, 0];
            first += ids.len() as u32;
            polys.extend(raw.iter().flat_map(|v| v.to_le_bytes()));
        };
        for y in 0..n {
            for x in 0..n {
                let i = y * (n + 1) + x;
                poly(&[i, i + 1, i + n + 2, i + n + 1], PAVEMENT);
                let p = y * n + x;
                edges.extend(link(Some(if y > 0 { p - n } else { n * n + x }), 0x10));
                edges.extend(link((x + 1 < n).then_some(p + 1), 0x10));
                edges.extend(link((y + 1 < n).then_some(p + n), 0x10));
                edges.extend(link((x > 0).then(|| p.wrapping_sub(1)), 0x10));
            }
        }
        for x in 0..n {
            poly(&[x + 1, x], 0x8800);
            edges.extend(link(None, 0x7FFF_1258));
            edges.extend(link(Some(x), 0x7FFF_12B0));
        }
        let mut b = vec![0u8; 0x200];
        put(&mut b, 0x14, 0x0001_0015);
        for (k, v) in [128.0f32, 128.0, 20.0].into_iter().enumerate() {
            put(&mut b, 0x60 + 4 * k, v.to_bits());
        }
        let count = [(0xC0, verts.len() / 6), (0xC4, polys.len() / 44), (0x90, idx.len() / 2), (0xC8, area as usize), (0xCC, verts.len() + idx.len() + edges.len() + polys.len())];
        count.iter().for_each(|&(at, v)| put(&mut b, at, v as u32));
        for (list, data) in [(VERTICES, &verts), (INDICES, &idx), (EDGES, &edges), (POLYGONS, &polys)] {
            let (head, table, firsts) = (room(&mut b, 0x30).unwrap(), room(&mut b, 16).unwrap(), room(&mut b, 16).unwrap());
            put(&mut b, list.0, 0x5000_0000 | head as u32);
            put(&mut b, head + 0x10, 0x5000_0000 | table as u32);
            put(&mut b, head + 0x18, 0x5000_0000 | firsts as u32);
            put_list(&mut b, list, data).unwrap();
        }
        let (node, leaf) = (room(&mut b, 0x60).unwrap(), room(&mut b, 0x20).unwrap());
        put(&mut b, 0xA0, 0x5000_0000 | node as u32);
        for (k, v) in [0.0f32, 0.0, 0.0, 0.0, 128.0, 128.0, 20.0].into_iter().enumerate() {
            put(&mut b, node + 4 * k, v.to_bits());
        }
        put(&mut b, node + 0x2C, 0x5000_0000 | leaf as u32);
        let ids = room(&mut b, 2 * n * n).unwrap();
        (0..n * n).for_each(|i| b[ids + 2 * i..ids + 2 * i + 2].copy_from_slice(&(i as u16).to_le_bytes()));
        put(&mut b, leaf + 8, 0x5000_0000 | ids as u32);
        put(&mut b, leaf + 0x18, (n * n) as u32);
        b
    }

    /// A box standing on the ground at 10 m.
    fn block(x: f64, y: f64, w: f64, d: f64, from: f64, to: f64) -> Vec<Triangle> {
        let c: Vec<P3> = (0..8).map(|i| [x + if i & 1 > 0 { w } else { 0.0 }, y + if i & 2 > 0 { d } else { 0.0 }, 10.0 + if i & 4 > 0 { to } else { from }]).collect();
        [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]].iter().flat_map(|f| [[c[f[0]], c[f[1]], c[f[2]]], [c[f[0]], c[f[2]], c[f[3]]]]).collect()
    }

    /// How many metres of wall have ground right behind them, at the same height: links that are missing.
    fn leaks(t: &Tile, only: impl Fn(usize) -> bool) -> f64 {
        let boxes: Vec<_> = (0..t.polys.len()).map(|p| t.walked(p).then(|| box_of(&t.flat(p)))).collect();
        let mut sum = 0.0;
        for p in (0..t.polys.len()).filter(|&p| t.walked(p) && only(p)) {
            let c = t.corners(p);
            for k in (0..c.len()).filter(|&k| t.polys[p].edges[k].linked().is_none()) {
                let (a, b) = (c[k], c[(k + 1) % c.len()]);
                let long = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
                let m = [(a[0] + b[0]) / 2.0 + (b[1] - a[1]) / long * 0.02, (a[1] + b[1]) / 2.0 - (b[0] - a[0]) / long * 0.02];
                let z = (a[2] + b[2]) / 2.0;
                let behind = |q: usize| q != p && boxes[q].is_some_and(|(l, h)| (0..2).all(|k| l[k] <= m[k] && m[k] <= h[k])) && inside(&t.flat(q), m) && (t.height(q, m) - z).abs() < 0.2;
                if let Some(q) = (0..t.polys.len()).find(|&q| behind(q)) {
                    if std::env::var("VCS_TELL").is_ok() && long > 0.05 {
                        println!("  {p} edge {k} {long:.3} m at {:.3?} {:.3?}, behind it {q}: {:.3?} its links {:?}", a, b, t.corners(q), t.polys[q].edges.iter().map(Edge::linked).collect::<Vec<_>>());
                    }
                    sum += long;
                }
            }
        }
        sum
    }

    /// Written and read again it is sound, and says the same.
    fn again(t: &Tile) -> Tile {
        t.check().unwrap();
        assert_eq!(t.odd(), (0, 0, 0));
        let back = Tile::read(t.clone().write().unwrap()).unwrap();
        back.check().unwrap();
        assert_eq!(back.polys.len(), t.polys.len());
        assert!((0..t.polys.len()).all(|p| back.polys[p].ids == t.polys[p].ids && back.polys[p].edges == t.polys[p].edges));
        for leaf in &back.leaves {
            let lost = |p: usize| t.walked(p) != leaf.ids.contains(&(p as u16));
            assert!(!(0..t.polys.len()).any(lost), "the leaf doesn't list what is walked on");
        }
        back
    }

    #[test]
    fn unchanged_is_the_same_file() {
        let raw = tile(4);
        assert!(Tile::read(raw.clone()).unwrap().write().unwrap() == raw);
        assert!(Tile::read(vec![0; 64]).is_err());
        assert!(Tile::read(raw[..raw.len() / 2].to_vec()).is_err());
    }

    #[test]
    fn a_crate_is_walked_around() {
        let mut t = Tile::read(tile(4)).unwrap();
        let before = t.ground();
        let done = t.add(&block(3.0, 5.0, 2.0, 2.0, 0.0, 1.0)).unwrap();
        // its own 4 m², and the room around it
        assert!(done.area > 4.0 && done.area < 5.2, "{done:?}");
        assert!((before - t.ground() - done.area).abs() < 0.05);
        let back = again(&t);
        assert!(back.find([4.0, 6.0, 10.0]).is_none());
        assert!(back.find([2.0, 6.0, 10.0]).is_some() && back.find([6.0, 6.0, 10.0]).is_some());
    }

    #[test]
    fn one_that_is_taken_away_again_leaves_whole_ground() {
        let mut t = Tile::read(tile(4)).unwrap();
        let (before, thing) = (t.ground(), block(3.0, 5.0, 2.0, 2.0, 0.0, 1.0));
        t.add(&thing).unwrap();
        let mut t = again(&t);
        t.remove(&thing).unwrap();
        assert!((before - t.ground()).abs() < 0.05, "{} of {before}", t.ground());
        assert!(again(&t).find([4.0, 6.0, 10.0]).is_some());
    }

    #[test]
    fn what_is_low_or_overhead_changes_nothing() {
        let raw = tile(4);
        let mut t = Tile::read(raw.clone()).unwrap();
        assert_eq!(t.add(&block(3.0, 5.0, 2.0, 2.0, 0.0, 0.2)).unwrap(), Done::default());
        assert_eq!(t.add(&block(3.0, 5.0, 2.0, 2.0, 2.5, 3.0)).unwrap(), Done::default());
        assert!(t.write().unwrap() == raw);
    }

    #[test]
    fn at_the_border_the_strip_keeps_its_place() {
        let mut t = Tile::read(tile(4)).unwrap();
        let strips = |t: &Tile| t.polys.iter().filter(|p| p.strip).map(|p| (p.ids[0], p.ids[1])).collect::<Vec<_>>();
        let before = strips(&t);
        t.add(&block(5.0, -1.0, 2.0, 2.0, 0.0, 1.0)).unwrap();
        assert_eq!(strips(&again(&t)), before);
    }

    #[test]
    fn a_strip_has_no_more_corners_than_it_can_say() {
        let mut t = Tile::read(tile(4)).unwrap();
        for i in 0..12 {
            t.add(&block(4.25 + 0.3 * i as f64, -0.2, 0.02, 0.5, 0.0, 1.0)).unwrap();
        }
        let back = again(&t);
        let strip = back.polys.iter().filter(|p| p.strip).max_by_key(|p| p.ids.len()).unwrap();
        assert_eq!(strip.ids.len(), MOST);
        // each of its links comes back, from an edge with the same corners
        let p = back.polys.iter().position(|q| std::ptr::eq(q, strip)).unwrap();
        for k in 1..MOST {
            let Some(q) = strip.edges[k].linked().map(|q| &back.polys[q]) else { continue };
            assert!((0..q.ids.len()).any(|j| q.edges[j].linked() == Some(p)));
        }
    }

    #[test]
    fn a_blocked_polygon_is_found_by_nobody() {
        let mut t = Tile::read(tile(4)).unwrap();
        let told = t.block([6.0, 6.0, 10.0]).unwrap();
        assert_eq!((told["polygon"].as_u64(), told["kind"].as_str(), told["links"].as_u64()), (Some(5), Some("Pavement"), Some(4)));
        let back = again(&t);
        assert!(back.find([6.0, 6.0, 10.0]).is_none());
        assert!(!back.polys.iter().flat_map(|p| &p.edges).any(|e| e.linked() == Some(5)));
    }

    #[test]
    fn many_things_make_lists_that_grow() {
        let mut t = Tile::read(tile(20)).unwrap();
        let before = t.ground();
        let mut gone = 0.0;
        for i in 0..100 {
            gone += t.add(&block((i % 10) as f64 * 7.3 + 2.1, (i / 10) as f64 * 7.1 + 2.3, 1.0, 1.4, 0.0, 2.0)).unwrap().area;
        }
        assert!(t.polys.len() > 372 * 2 && (before - t.ground() - gone).abs() < 0.5);
        again(&t);
    }

    /// The game's own tiles: VCS_TILES is a folder of `.znv` files.
    #[test]
    #[ignore]
    fn real_tiles() {
        let Ok(folder) = std::env::var("VCS_TILES") else { return };
        let (mut n, mut cut, mut refused, mut worst, mut unlisted, mut of) = (0, 0, 0, 0.0f64, 0, 0);
        for f in std::fs::read_dir(folder).unwrap().flatten().map(|f| f.path()).filter(|p| p.extension().is_some_and(|e| e == "znv")) {
            let raw = std::fs::read(&f).unwrap();
            let t = Tile::read(raw.clone()).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            assert!(t.clone().write().unwrap() == raw, "{}", f.display());
            t.check().unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            n += 1;
            unlisted += t.polys.iter().filter(|p| p.dead).count();
            of += t.polys.len();
            // forty crates at middles of polygons all over it, one after another, then away again
            let walked: Vec<usize> = (0..t.polys.len()).filter(|&p| t.walked(p)).collect();
            let mut now = t.clone();
            for k in 0..40.min(walked.len()) {
                let at = t.describe(walked[k * walked.len() / 40.min(walked.len())])["middle"].clone();
                let m: P3 = std::array::from_fn(|i| at[i].as_f64().unwrap());
                let turn = k as f64 * 0.37;
                let thing: Vec<Triangle> = block(-0.9, -0.6, 1.8, 1.2, -10.5, -8.5).iter().map(|t| t.map(|c| [m[0] + c[0] * turn.cos() - c[1] * turn.sin(), m[1] + c[0] * turn.sin() + c[1] * turn.cos(), m[2] + c[2]])).collect();
                let before = now.ground();
                match now.add(&thing) {
                    Ok(d) => {
                        cut += 1;
                        worst = worst.max((before - now.ground() - d.area).abs());
                        now.check().unwrap_or_else(|e| panic!("{} crate {k}: {e}", f.display()));
                        assert_eq!(now.odd(), t.odd(), "{} crate {k}", f.display());
                    }
                    Err(e) => {
                        refused += 1;
                        println!("{} crate {k}: {e}", f.display());
                    }
                }
                if k % 2 == 1 {
                    now.remove(&thing).unwrap();
                    now.check().unwrap_or_else(|e| panic!("{} crate {k} away: {e}", f.display()));
                    assert_eq!(now.odd(), t.odd(), "{} crate {k} away", f.display());
                }
            }
            let (stock, new) = (leaks(&t, |_| true), leaks(&now, |p| now.polys[p].changed));
            println!("{}: {} polygons, {} now; links missing {stock:.2} m in stock, {new:.2} m in what is new", f.file_name().unwrap().to_string_lossy(), t.polys.len(), now.polys.len());
            let back = Tile::read(now.clone().write().unwrap()).unwrap();
            back.check().unwrap();
            assert!((back.ground() - now.ground()).abs() < 1e-6);
        }
        println!("{n} tiles the same, {cut} crates cut, {refused} refused, areas within {worst:.3} m²; {unlisted} of {of} stock polygons in no leaf");
    }
}
