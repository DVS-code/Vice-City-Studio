//! The world's collision (`.zbn`, sixng's bounds.rs has the layout): finding the surface a ray meets and what hangs
//! together with it, and taking surfaces out.
//!
//! A file is a few large parts (merged by what they stop), each with up to some 19,000 surfaces in a tree of boxes. A
//! surface that is taken out becomes a copy of one that stays. So nothing changes its size or place, the tree included:
//! where the surface was the game finds one that lies elsewhere, and meets nothing.
//!
//! The copies must be spread. The game (1.0.2.1, at 0x5508380) sorts a part's triangles by the block of 256 corners they
//! lie in, and writes 6 numbers for each into a list of 8,192 that it never checks: with more than 1,365 in one block it
//! crashes (seen by the owner's Iron Man mod, with 3,000 copies of one). The game's own files have less than 500.
//!
//! The +10 of a triangle, 3 u16, are the triangles across its edges v0 v1, v1 v2, v2 v0 (0xFFFF none); checked on
//! 1.3 million edges of stock files, all there both ways.

use std::collections::BTreeSet;

use anyhow::{Context, Result, ensure};

use crate::navmesh::Triangle;

type P3 = [f64; 3];
const NONE: u16 = 0xFFFF;
/// The most triangles of one block a change may lead to: well under the 1,365 the game can take.
const FULL: usize = 1000;
/// The block of triangles whose corners lie in several.
const MIXED: usize = 256;

/// The block of 256 corners a surface is sorted into; none for what isn't a triangle.
fn block(record: &[u8]) -> Option<usize> {
    let of = |at: usize| record[at + 1] as usize;
    (record[3] & 7 == 0).then(|| if of(4) == of(6) && of(4) == of(8) { of(4) } else { MIXED })
}

/// How many triangles the fullest block of these surfaces has, as the game counts them.
fn fullest(records: &[u8]) -> usize {
    let mut each = [0; 256];
    let (mut mixed, mut most) = (0, 0);
    let mut corners = BTreeSet::new();
    for r in records.chunks_exact(16) {
        match block(r) {
            Some(MIXED) => {
                mixed += 1;
                most = most.max(mixed);
                corners.extend([4, 6, 8].map(|at| [r[at], r[at + 1]]));
                // the game empties this one when it has as many corners as a block
                if corners.len() >= 254 {
                    corners.clear();
                    mixed = 0;
                }
            }
            Some(k) => each[k] += 1,
            None => {}
        }
    }
    each.into_iter().max().unwrap_or(0).max(most)
}

/// A part of a file: where its header is, and its surfaces.
struct Part {
    surfaces: usize,
    count: usize,
    corners: Vec<P3>,
    /// where each surface's material is
    materials: Option<usize>,
    records: Vec<u16>,
}

pub struct Collision {
    raw: Vec<u8>,
    parts: Vec<Option<Part>>,
    /// where the parts' flags are, 16 bytes each
    flags: Option<usize>,
}

/// A surface: the part of the file it is in, and its number there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Found {
    pub part: usize,
    pub surface: usize,
    pub away: f64,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}
fn f32_at(b: &[u8], at: usize) -> Option<f64> {
    Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as f64)
}
fn ptr(b: &[u8], at: usize) -> Option<usize> {
    let v = u32_at(b, at)?;
    (v >> 28 == 5 && u32_at(b, at + 4)? == 0).then_some(v & 0x0FFF_FFFF)
}
fn three(b: &[u8], at: usize) -> Option<P3> {
    Some([f32_at(b, at)?, f32_at(b, at + 4)?, f32_at(b, at + 8)?])
}

fn part(b: &[u8], o: usize, m: &[f64; 16]) -> Option<Part> {
    if *b.get(o + 0x10)? != 5 {
        return None;
    }
    let (corners, count) = (u32_at(b, o + 0xD0)?, u32_at(b, o + 0xD4)?);
    let (step, middle) = (three(b, o + 0x90)?, three(b, o + 0xA0)?);
    let (at, surfaces) = (ptr(b, o + 0xB0)?, ptr(b, o + 0x88)?);
    b.get(surfaces..surfaces + 16 * count)?;
    let corners = b
        .get(at..at + 6 * corners)?
        .chunks_exact(6)
        .map(|c| {
            let p: P3 = std::array::from_fn(|k| i16::from_le_bytes([c[2 * k], c[2 * k + 1]]) as f64 * step[k] + middle[k]);
            std::array::from_fn(|k| m[k] * p[0] + m[4 + k] * p[1] + m[8 + k] * p[2] + m[12 + k])
        })
        .collect();
    let materials = ptr(b, o + 0x118).filter(|at| at + count <= b.len());
    let n = *b.get(o + 0x120)? as usize;
    let records = ptr(b, o + 0xF0).and_then(|at| b.get(at..at + 8 * n)).unwrap_or_default().chunks_exact(8).map(|r| u16::from_le_bytes([r[0], r[1]])).collect();
    Some(Part { surfaces, count, corners, materials, records })
}

impl Collision {
    pub fn read(raw: Vec<u8>) -> Result<Collision> {
        let b = raw.as_slice();
        let mut same = [0.0; 16];
        (0..4).for_each(|k| same[5 * k] = 1.0);
        match b.get(0x10) {
            Some(5) => {
                let one = part(b, 0, &same);
                ensure!(one.is_some(), "its surfaces can't be read");
                Ok(Collision { parts: vec![one], flags: None, raw })
            }
            Some(6) => {
                let n = u16_at(b, 0x98).context("cut off")? as usize;
                let (list, places) = (ptr(b, 0x70).context("it has no parts")?, ptr(b, 0x78));
                let flags = ptr(b, 0x88).filter(|at| at + 16 * n <= b.len());
                let parts = (0..n)
                    .map(|i| {
                        let mut m = same;
                        if let Some(at) = places {
                            for k in (0..16).filter(|k| k % 4 != 3) {
                                m[k] = f32_at(b, at + 64 * i + 4 * k)?;
                            }
                        }
                        part(b, ptr(b, list + 8 * i)?, &m)
                    })
                    .collect();
                Ok(Collision { parts, flags, raw })
            }
            _ => anyhow::bail!("it isn't collision"),
        }
    }

    pub fn parts(&self) -> usize {
        self.parts.len()
    }
    pub fn surfaces(&self, part: usize) -> usize {
        self.parts.get(part).and_then(Option::as_ref).map_or(0, |p| p.count)
    }

    fn record(&self, p: &Part, i: usize) -> &[u8] {
        &self.raw[p.surfaces + 16 * i..p.surfaces + 16 * i + 16]
    }

    pub fn kind(&self, part: usize, i: usize) -> &'static str {
        let Some(p) = self.parts.get(part).and_then(Option::as_ref).filter(|p| i < p.count) else { return "" };
        match self.record(p, i)[3] {
            0 => "Surface",
            1 => "Ball",
            2 => "Capsule",
            3 => "Box",
            4 => "Cylinder",
            _ => "Other",
        }
    }

    /// What a surface is made of, as the files have it: a hash.
    pub fn material(&self, part: usize, i: usize) -> u16 {
        let of = |p: &Part| p.records.get(p.materials.map_or(0, |at| self.raw[at + i] as usize)).or(p.records.first()).copied();
        self.parts.get(part).and_then(Option::as_ref).filter(|p| i < p.count).and_then(of).unwrap_or(0)
    }

    /// The surface as triangles, in the world's place (round ones roughly).
    pub fn triangles(&self, part: usize, i: usize) -> Vec<Triangle> {
        let Some(p) = self.parts.get(part).and_then(Option::as_ref).filter(|p| i < p.count) else { return Vec::new() };
        let r = self.record(p, i);
        let corner = |at: usize| p.corners.get((u16::from_le_bytes([r[at], r[at + 1]]) & 0x7FFF) as usize).copied();
        let radius = f32::from_le_bytes([r[4], r[5], r[6], r[7]]) as f64;
        let all = || -> Option<Vec<Triangle>> {
            Some(match r[3] {
                0 => vec![[corner(4)?, corner(6)?, corner(8)?]],
                1 => tube(corner(0)?, corner(0)?, radius, true),
                2 => tube(corner(0)?, corner(8)?, radius, true),
                3 => brick([corner(4)?, corner(6)?, corner(8)?, corner(10)?]),
                4 => tube(corner(0)?, corner(8)?, radius, false),
                _ => return None,
            })
        };
        all().unwrap_or_default()
    }

    /// The first surface of each part that a ray meets, nearer than `within`.
    pub fn hits(&self, from: P3, along: P3, within: f64) -> Vec<Found> {
        let first = |part: usize| {
            let all = (0..self.surfaces(part)).flat_map(|surface| self.triangles(part, surface).into_iter().filter_map(move |t| Some(Found { part, surface, away: meets(&t, from, along)? })));
            all.filter(|f| f.away < within).min_by(|a, b| a.away.total_cmp(&b.away))
        };
        (0..self.parts()).filter_map(first).collect()
    }

    /// What hangs together with a surface over the triangles' edges: all of it, or while it faces the same way.
    pub fn together(&self, part: usize, surface: usize, level: bool) -> BTreeSet<usize> {
        let mut all = BTreeSet::from([surface]);
        let Some(p) = self.parts.get(part).and_then(Option::as_ref).filter(|p| surface < p.count) else { return BTreeSet::new() };
        if self.record(p, surface)[3] != 0 {
            return all;
        }
        let faces = |i: usize| self.triangles(part, i).first().map(normal).unwrap_or_default();
        let way = faces(surface);
        let mut open = vec![surface];
        while let Some(i) = open.pop() {
            for k in 0..3 {
                let next = u16_at(self.record(p, i), 10 + 2 * k).unwrap();
                if next == NONE || next as usize >= p.count || all.contains(&(next as usize)) {
                    continue;
                }
                let n = faces(next as usize);
                if !level || (0..3).map(|k| n[k] * way[k]).sum::<f64>() > 0.985 {
                    all.insert(next as usize);
                    open.push(next as usize);
                }
            }
        }
        all
    }

    /// Takes surfaces out of a part. False when that is more than the game can take: then the part stays as it was.
    pub fn remove(&mut self, part: usize, these: &BTreeSet<usize>) -> Result<bool> {
        let p = self.parts.get(part).and_then(Option::as_ref).context("there is no such part in the collision file")?;
        ensure!(these.iter().all(|i| *i < p.count), "there is no such surface in the collision file");
        if these.is_empty() {
            return Ok(true);
        }
        let (surfaces, count, materials) = (p.surfaces, p.count, p.materials);
        let stays: Vec<usize> = (0..count).filter(|i| !these.contains(i)).collect();
        if stays.is_empty() {
            // nothing stays: the part stops nothing any more
            let at = self.flags.context("the only part of a collision file can't be taken out whole")? + 16 * part;
            self.raw[at..at + 16].fill(0);
            return Ok(true);
        }
        let stock = &self.raw[surfaces..surfaces + 16 * count];
        let copies = copies(stock, these, &stays);
        let mut now = stock.to_vec();
        copies.iter().for_each(|(i, like)| now[16 * i..16 * i + 16].copy_from_slice(&stock[16 * like..16 * like + 16]));
        // whether the game takes any number of boxes and the like isn't known: no more than that either
        let others = |records: &[u8]| records.chunks_exact(16).filter(|r| block(r).is_none()).count();
        if fullest(&now) > fullest(stock).max(FULL) || others(&now) > others(stock).max(FULL) {
            return Ok(false);
        }
        for &i in &stays {
            let at = surfaces + 16 * i;
            if self.raw[at + 3] != 0 {
                continue;
            }
            for k in 0..3 {
                let next = u16_at(&self.raw, at + 10 + 2 * k).unwrap();
                if next != NONE && these.contains(&(next as usize)) {
                    self.raw[at + 10 + 2 * k..at + 12 + 2 * k].copy_from_slice(&NONE.to_le_bytes());
                }
            }
        }
        for (i, like) in copies {
            self.raw.copy_within(surfaces + 16 * like..surfaces + 16 * like + 16, surfaces + 16 * i);
            if let Some(at) = materials {
                self.raw[at + i] = self.raw[at + like];
            }
        }
        Ok(true)
    }

    pub fn write(self) -> Vec<u8> {
        self.raw
    }
}

/// Which surface that stays each one that goes becomes a copy of, so that no block gets fuller than need be: one of its own
/// block, up to as many as that had, or else one of the block that has the fewest. Those of a block take turns.
fn copies(records: &[u8], go: &BTreeSet<usize>, stays: &[usize]) -> Vec<(usize, usize)> {
    let of = |i: usize| block(&records[16 * i..16 * i + 16]);
    let mut left: [Vec<usize>; 257] = std::array::from_fn(|_| Vec::new());
    let mut had = [0; 257];
    (0..records.len() / 16).filter_map(of).for_each(|k| had[k] += 1);
    stays.iter().for_each(|i| if let Some(k) = of(*i) { left[k].push(*i) });
    let mut now: [usize; 257] = std::array::from_fn(|k| left[k].len());
    // how full the mixed one gets isn't only its number: it is for want of others alone
    let whole: Vec<usize> = (0..MIXED).filter(|k| !left[*k].is_empty()).collect();
    let one = |i: usize| {
        let own = of(i).filter(|k| *k != MIXED && !left[*k].is_empty() && now[*k] < had[*k]);
        let k = own.or_else(|| whole.iter().copied().min_by_key(|k| now[*k])).or((!left[MIXED].is_empty()).then_some(MIXED));
        // no triangle stays: any of the others does
        let Some(k) = k else { return (i, stays[i % stays.len()]) };
        now[k] += 1;
        (i, left[k][now[k] % left[k].len()])
    };
    go.iter().copied().map(one).collect()
}

fn sub(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: P3) -> P3 {
    let l = dot(a, a).sqrt().max(1e-12);
    a.map(|v| v / l)
}
fn normal(t: &Triangle) -> P3 {
    unit(cross(sub(t[1], t[0]), sub(t[2], t[0])))
}

/// How far along a ray it meets a triangle, from either side.
pub fn meets(t: &Triangle, from: P3, along: P3) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let h = cross(along, e2);
    let det = dot(e1, h);
    if det.abs() < 1e-12 {
        return None;
    }
    let s = sub(from, t[0]);
    let u = dot(s, h) / det;
    let q = cross(s, e1);
    let v = dot(along, q) / det;
    let away = dot(e2, q) / det;
    (u >= 0.0 && v >= 0.0 && u + v <= 1.0 && away > 1e-3).then_some(away)
}

/// A box from four of its corners, every other one.
fn brick(v: [P3; 4]) -> Vec<Triangle> {
    let m: P3 = std::array::from_fn(|k| v.iter().map(|v| v[k]).sum::<f64>() / 4.0);
    let w = v.map(|x| std::array::from_fn::<f64, 3, _>(|k| 2.0 * m[k] - x[k]));
    let mut out = Vec::new();
    for i in 0..4 {
        for j in i + 1..4 {
            let rest: Vec<usize> = (0..4).filter(|k| *k != i && *k != j).collect();
            out.push([v[i], w[rest[0]], v[j]]);
            out.push([v[i], v[j], w[rest[1]]]);
        }
    }
    out
}

/// Eight sides between two places, its ends flat or round.
fn tube(a: P3, b: P3, r: f64, round: bool) -> Vec<Triangle> {
    let way = if dot(sub(b, a), sub(b, a)) < 1e-12 { [0.0, 0.0, 1.0] } else { unit(sub(b, a)) };
    let u = unit(cross(way, if way[2].abs() < 0.9 { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }));
    let v = cross(way, u);
    let ring = |c: P3| -> Vec<P3> {
        (0..8).map(|i| (i as f64 * std::f64::consts::TAU / 8.0).sin_cos()).map(|(s, o)| std::array::from_fn(|k| c[k] + r * (o * u[k] + s * v[k]))).collect()
    };
    let (ra, rb) = (ring(a), ring(b));
    let end = |c: P3, by: f64| -> P3 { std::array::from_fn(|k| c[k] + if round { by * r * way[k] } else { 0.0 }) };
    let (ta, tb) = (end(a, -1.0), end(b, 1.0));
    (0..8).map(|i| (i, (i + 1) % 8)).flat_map(|(i, j)| [[ra[i], ra[j], rb[j]], [ra[i], rb[j], rb[i]], [ta, ra[j], ra[i]], [tb, rb[i], rb[j]]]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One part: two triangles side by side on the ground, one upright beside them, and a box.
    fn file() -> Vec<u8> {
        let mut b = vec![0u8; 0x600];
        let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        b[0x10] = 6;
        put(&mut b, 0x70, 0x5000_0100);
        put(&mut b, 0x88, 0x5000_0110);
        put(&mut b, 0x98, 0x0001_0001);
        put(&mut b, 0x100, 0x5000_0200);
        b[0x110..0x120].fill(7);
        let o = 0x200;
        b[o + 0x10] = 5;
        for k in 0..3 {
            put(&mut b, o + 0x90 + 4 * k, 0.5f32.to_bits());
        }
        put(&mut b, o + 0x88, 0x5000_0400);
        put(&mut b, o + 0xB0, 0x5000_0500);
        put(&mut b, o + 0xD0, 9);
        put(&mut b, o + 0xD4, 4);
        put(&mut b, o + 0xF0, 0x5000_0580);
        put(&mut b, o + 0x118, 0x5000_05A0);
        b[o + 0x120] = 2;
        let corners: [[i16; 3]; 9] = [[0, 0, 0], [8, 0, 0], [8, 8, 0], [0, 8, 0], [8, 8, 8], [20, 20, 0], [24, 24, 0], [24, 20, 4], [20, 24, 4]];
        for (i, v) in corners.iter().flatten().enumerate() {
            b[0x500 + 2 * i..0x502 + 2 * i].copy_from_slice(&v.to_le_bytes());
        }
        let surfaces: [(u8, [u16; 6]); 4] = [(0, [0, 1, 2, NONE, 2, 1]), (0, [0, 2, 3, 0, NONE, NONE]), (0, [1, 2, 4, 0, NONE, NONE]), (3, [5, 6, 7, 8, 0, 0])];
        for (i, (kind, v)) in surfaces.iter().enumerate() {
            b[0x403 + 16 * i] = *kind;
            v.iter().enumerate().for_each(|(k, v)| b[0x404 + 16 * i + 2 * k..0x406 + 16 * i + 2 * k].copy_from_slice(&v.to_le_bytes()));
        }
        b[0x580..0x582].copy_from_slice(&0x1234u16.to_le_bytes());
        b[0x588..0x58A].copy_from_slice(&0x5678u16.to_le_bytes());
        b[0x5A0..0x5A4].copy_from_slice(&[0, 0, 0, 1]);
        b
    }

    const DOWN: P3 = [0.0, 0.0, -1.0];

    #[test]
    fn a_ray_finds_what_it_meets() {
        let c = Collision::read(file()).unwrap();
        assert_eq!(c.hits([3.0, 1.0, 10.0], DOWN, 100.0), [Found { part: 0, surface: 0, away: 10.0 }]);
        assert_eq!(c.hits([3.0, 1.0, 10.0], DOWN, 5.0), []);
        let brick = c.hits([11.0, 11.0, 10.0], DOWN, 100.0)[0];
        assert_eq!((brick.surface, brick.away, c.kind(0, 3), c.material(0, 3)), (3, 8.0, "Box", 0x5678));
        assert!(Collision::read(vec![0; 64]).is_err());
    }

    #[test]
    fn what_hangs_together() {
        let c = Collision::read(file()).unwrap();
        assert_eq!(c.together(0, 0, true), BTreeSet::from([0, 1]));
        assert_eq!(c.together(0, 0, false), BTreeSet::from([0, 1, 2]));
        assert_eq!(c.together(0, 3, false), BTreeSet::from([3]));
    }

    #[test]
    fn what_is_taken_out_is_met_by_nothing() {
        let raw = file();
        let mut c = Collision::read(raw.clone()).unwrap();
        c.remove(0, &BTreeSet::from([0, 3])).unwrap();
        let out = c.write();
        assert_eq!(out.len(), raw.len());
        let c = Collision::read(out).unwrap();
        assert!(c.hits([3.0, 1.0, 10.0], DOWN, 100.0).is_empty() && c.hits([11.0, 11.0, 10.0], DOWN, 100.0).is_empty());
        // the other half stays, and knows it has no neighbour now
        assert_eq!(c.hits([1.0, 3.0, 10.0], DOWN, 100.0)[0].away, 10.0);
        assert_eq!(c.together(0, 1, false), BTreeSet::from([1]));
        assert_eq!(c.material(0, 3), 0x1234);
    }

    /// Triangles of three corners each, `each` of them in every one of `blocks` blocks, and as many again across two.
    fn records(blocks: usize, each: usize) -> Vec<u8> {
        let one = |c: [usize; 3]| {
            let mut r = [0u8; 16];
            (0..3).for_each(|k| r[4 + 2 * k..6 + 2 * k].copy_from_slice(&(c[k] as u16).to_le_bytes()));
            r
        };
        let inside = (0..blocks * each).map(|i| (i / each * 256, i % 250)).map(|(b, i)| one([b + i, b + i + 1, b + i + 2]));
        let across = (0..each).map(|i| one([i % 250, 256 + i % 250, 512 + i % 7]));
        inside.chain(across).flatten().collect()
    }

    /// Ours, as they come out.
    fn without(records: &[u8], go: &BTreeSet<usize>) -> Vec<u8> {
        let stays: Vec<usize> = (0..records.len() / 16).filter(|i| !go.contains(i)).collect();
        let mut now = records.to_vec();
        for (i, like) in copies(records, go, &stays) {
            assert!(go.contains(&i) && !go.contains(&like));
            now[16 * i..16 * i + 16].copy_from_slice(&records[16 * like..16 * like + 16]);
        }
        now
    }

    #[test]
    fn copies_are_spread() {
        // 20 blocks of 300, and 300 across
        let stock = records(20, 300);
        assert_eq!(fullest(&stock), 300);
        // one long run, most of 12 blocks: 3,000 copies of its neighbour would be too many for the game
        let run: BTreeSet<usize> = (1000..4000).collect();
        let mut one = stock.clone();
        run.iter().for_each(|i| one[16 * i..16 * i + 16].copy_from_slice(&stock[16 * 999..16 * 1000]));
        assert!(fullest(&one) > 1365);
        assert!(fullest(&without(&stock, &run)) <= 600);
        // what goes from everywhere fills nothing
        assert!(fullest(&without(&stock, &(0..6300).filter(|i| i % 3 != 0).collect())) <= 330);
        // a box among them becomes something as well
        let mut boxed = stock.clone();
        boxed[16 * 5 + 3] = 3;
        assert_eq!(without(&boxed, &BTreeSet::from([5]))[16 * 5 + 3], 0);
    }

    #[test]
    fn too_much_is_not_taken_out() {
        let small = file();
        let mut b = small.clone();
        let put = |b: &mut Vec<u8>, at: usize, v: u32| b[at..at + 4].copy_from_slice(&v.to_le_bytes());
        let rows = records(20, 300);
        put(&mut b, 0x200 + 0x88, 0x5000_0600);
        put(&mut b, 0x200 + 0xD4, (rows.len() / 16) as u32);
        put(&mut b, 0x200 + 0x118, 0);
        b.extend(rows);
        let mut c = Collision::read(b.clone()).unwrap();
        assert_eq!(c.surfaces(0), 6300);
        // but three of them
        assert!(!c.remove(0, &(3..6300).collect()).unwrap() && c.raw == b);
        assert!(c.remove(0, &(1000..4000).collect()).unwrap());
        // nor all but a box: thousands of those are nothing the game was seen to take
        b[0x603] = 3;
        assert!(!Collision::read(b).unwrap().remove(0, &(1..6300).collect()).unwrap());
        assert!(fullest(&c.raw[0x600..]) <= 600);
    }

    #[test]
    fn a_whole_part_stops_nothing() {
        let mut c = Collision::read(file()).unwrap();
        c.remove(0, &(0..4).collect()).unwrap();
        let out = c.write();
        assert!(out[0x110..0x120].iter().all(|b| *b == 0) && out[0x400..0x600] == file()[0x400..0x600]);
        assert!(Collision::read(out).unwrap().remove(0, &BTreeSet::from([9])).is_err());
    }

    /// The game's own: VCS_BOUNDS is a folder of `.zbn` files.
    #[test]
    #[ignore]
    fn real_files() {
        let Ok(folder) = std::env::var("VCS_BOUNDS") else { return };
        let mut open = vec![std::path::PathBuf::from(folder)];
        let (mut files, mut parts, mut taken, mut unread) = (0, 0, 0, 0);
        let (mut fullest_stock, mut fullest_now, mut left) = (0, 0, 0);
        while let Some(dir) = open.pop() {
            for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
                if f.is_dir() {
                    open.push(f);
                    continue;
                }
                let raw = std::fs::read(&f).unwrap();
                files += 1;
                if files % 25 != 0 {
                    continue;
                }
                let c = Collision::read(raw.clone()).unwrap();
                unread += c.parts.iter().filter(|p| p.is_none()).count();
                for part in 0..c.parts() {
                    parts += 1;
                    let n = c.surfaces(part);
                    let mut now = Collision::read(raw.clone()).unwrap();
                    let these = now.together(part, n / 2, false);
                    if these.len() == n {
                        continue;
                    }
                    let all = |c: &Collision| (0..n).filter(|i| !these.contains(i)).map(|i| c.triangles(part, i)).collect::<Vec<_>>();
                    let before = all(&c);
                    now.remove(part, &these).unwrap();
                    taken += these.len();
                    assert!(all(&now) == before, "{}", f.display());
                    let gone: Vec<_> = these.iter().map(|i| c.triangles(part, *i)).collect();
                    let stays: BTreeSet<usize> = (0..n).filter(|i| !these.contains(i)).collect();
                    assert!(these.iter().all(|i| { let t = now.triangles(part, *i); stays.iter().any(|s| c.triangles(part, *s) == t) }) || gone.is_empty());
                    let out = now.write();
                    assert_eq!(out.len(), raw.len());
                    // most of a part at once, all but a tenth in the middle: spread, or left alone
                    let most: BTreeSet<usize> = (0..n).filter(|i| i * 10 / n != 4).collect();
                    let mut now = Collision::read(raw.clone()).unwrap();
                    let at = now.parts[part].as_ref().unwrap().surfaces;
                    let before = fullest(&raw[at..at + 16 * n]);
                    fullest_stock = fullest_stock.max(before);
                    if most.len() < n && now.remove(part, &most).unwrap() {
                        let after = fullest(&now.write()[at..at + 16 * n]);
                        assert!(after <= before.max(FULL), "{}", f.display());
                        fullest_now = fullest_now.max(after);
                    } else {
                        left += 1;
                    }
                }
            }
        }
        println!("{files} files, {parts} parts of every 25th, {unread} not read, {taken} surfaces taken out; the fullest block has {fullest_stock}, with nine tenths of a part gone {fullest_now}; {left} parts left alone");
    }
}
