//! What is left to put right once a car is on its donor: heads that would come through a lower roof, and dark layers a
//! hair's breadth behind the paint.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::{Kind, Options, Part, is_lamp, normalize, sub};

/// From a seat to the roof's outside, metres: the lowest that upright people sit under in the game's own cars.
const UPRIGHT: f32 = 0.81;
/// No seat goes further down than this: the people in it would sit in the floor.
const MOST_DOWN: f32 = 0.10;

/// A seat of the donor, and how far above it the donor's roof is (none: it is open).
pub struct Seat {
    pub at: [f32; 3],
    pub room: Option<f32>,
    /// where its own back rest is, along the car
    pub back: Option<f32>,
}

/// How far the seats go down, and what is missing after that.
#[derive(Serialize, Default, Clone, Copy, Debug, PartialEq)]
pub struct Seats {
    pub down: f32,
    pub missing: f32,
}

/// How far above `seat` the highest of `triangles` over a head is: the lowest over some places of it, a little behind the seat.
pub fn room<'a>(seat: [f32; 3], triangles: impl Iterator<Item = [&'a [f32; 3]; 3]>) -> Option<f32> {
    let over = [(0.0, -0.05), (0.0, -0.18), (-0.07, -0.12), (0.07, -0.12)].map(|(x, y)| [seat[0] + x, seat[1] + y]);
    let mut top = [f32::MIN; 4];
    for [a, b, c] in triangles {
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
        if area.abs() < 1e-9 {
            continue;
        }
        for (p, top) in over.iter().zip(&mut top) {
            let u = ((b[0] - p[0]) * (c[1] - p[1]) - (c[0] - p[0]) * (b[1] - p[1])) / area;
            let v = ((c[0] - p[0]) * (a[1] - p[1]) - (a[0] - p[0]) * (c[1] - p[1])) / area;
            let w = 1.0 - u - v;
            if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                *top = top.max(u * a[2] + v * b[2] + w * c[2] - seat[2]);
            }
        }
    }
    let least = top.into_iter().fold(f32::MAX, f32::min);
    // a seat's back or a head rest is no roof
    (least > 0.5).then_some(least)
}

/// How far down the donor's seats have to go for the people in them to be under the roof of `parts`.
pub(super) fn seats(parts: &[Part], seats: &[Seat]) -> Seats {
    let all = || parts.iter().filter(|p| p.kind != Kind::Wheel && !matches!(p.tag, Some(super::Tag::Upgrade(..)))).flat_map(|p| p.idx.chunks_exact(3).map(|t| [&p.pos[t[0] as usize], &p.pos[t[1] as usize], &p.pos[t[2] as usize]]));
    // the front ones: at the back they are often lower than anybody fits
    let missing = seats.iter().filter_map(|s| Some(s.room.unwrap_or(UPRIGHT).min(UPRIGHT) - room(s.at, all())?)).fold(0.0, f32::max);
    // less than what one sees
    if missing < 0.01 {
        return Seats::default();
    }
    let down = missing.min(MOST_DOWN);
    Seats { down, missing: missing - down }
}

/// Turns round the panes whose vertices say they face into the car (some exporters turn all glass): the game lights a window by them and
/// such a one is black. A pane behind another that faces out, the inside of thick glass, is as it should be. Returns how many.
pub(super) fn glass_out(parts: &mut [Part], opt: &Options) -> usize {
    const CELL: f32 = 0.03;
    let is = |p: &Part| p.kind != Kind::Wheel && (opt.finish_of(p) == "glass" || is_lamp(opt.finish_of(p)));
    let Some((lo, hi)) = super::bbox(parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| &p.pos)) else { return 0 };
    let (long, low) = ((hi[1] - lo[1]) * 0.2, lo[2] + (hi[2] - lo[2]) * 0.35);
    let mid = (lo[1] + hi[1]) / 2.0;
    let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
    // how a triangle looks at the car's middle line: its place, its size, and how much of that faces out by its vertices and by its corners' order
    let face = |p: &Part, t: &[u32]| {
        let q = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
        let at: [f32; 3] = std::array::from_fn(|k| (q[0][k] + q[1][k] + q[2][k]) / 3.0);
        let (u, v) = (sub(q[1], q[0]), sub(q[2], q[0]));
        let c = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let area = dot(c, c).sqrt();
        let n = normalize(std::array::from_fn(|k| t.iter().map(|&i| p.nrm[i as usize][k]).sum()));
        let away = normalize(sub(at, [0.0, at[1].clamp(mid - long, mid + long), low]));
        (at, area, area * dot(n, away), dot(c, away))
    };
    let cell = |p: [f32; 3]| p.map(|c| (c / CELL).floor() as i32);
    let mut out: HashSet<[i32; 3]> = HashSet::new();
    // the part, the triangles of a pane that faces in, and whether their corners go round that way too
    let mut wrong: Vec<(usize, Vec<usize>, bool)> = Vec::new();
    for (k, p) in parts.iter().enumerate().filter(|(_, p)| is(p)) {
        for piece in super::islands(&p.pos, &p.idx) {
            let faces: Vec<_> = piece.iter().map(|&t| face(p, &p.idx[3 * t..3 * t + 3])).collect();
            let (area, facing, round) = faces.iter().fold((0.0, 0.0, 0.0), |a, f| (a.0 + f.1, a.1 + f.2, a.2 + f.3));
            if facing < -0.3 * area {
                wrong.push((k, piece, round < 0.0));
            } else {
                out.extend(faces.iter().map(|f| cell(f.0)));
            }
        }
    }
    let behind = |at: [f32; 3]| {
        let c = cell(at);
        (0..27).any(|i| out.contains(&[c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]))
    };
    let mut turned = 0;
    for (k, piece, round) in wrong {
        let p = &mut parts[k];
        let hidden = piece.iter().filter(|&&t| behind(face(p, &p.idx[3 * t..3 * t + 3]).0)).count();
        if 2 * hidden > piece.len() {
            continue;
        }
        let mut seen = HashSet::new();
        for t in piece {
            if round {
                p.idx.swap(3 * t + 1, 3 * t + 2);
            }
            for i in p.idx[3 * t..3 * t + 3].iter().map(|&i| i as usize) {
                if seen.insert(i) {
                    p.nrm[i] = p.nrm[i].map(|v| -v);
                }
            }
        }
        turned += 1;
    }
    turned
}

/// Takes out what lies right behind the paint, all of it covered: a layer of another colour no more than 4 mm in. From afar the
/// two are too near for the game to tell which is in front, and dark pieces show through the paint. Returns how many triangles.
pub(super) fn backing(parts: &mut [Part], opt: &Options) -> usize {
    const BEHIND: f32 = 0.004;
    const CELL: f32 = 0.012;
    let paint = |p: &Part| p.kind != Kind::Wheel && opt.finish_of(p) == "paint";
    let cell = |p: [f32; 3]| p.map(|c| (c / CELL).floor() as i32);
    let normal = |a: [f32; 3], b: [f32; 3], c: [f32; 3]| {
        let (u, v) = (sub(b, a), sub(c, a));
        normalize([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]])
    };
    // the paint's triangles by the cells they go through
    let mut over: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    let mut tris: Vec<([[f32; 3]; 3], [f32; 3])> = Vec::new();
    for p in parts.iter().filter(|p| paint(p)) {
        for t in p.idx.chunks_exact(3) {
            let q = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
            // which side is out is the vertices' to say
            let mut n = normal(q[0], q[1], q[2]);
            let given: f32 = (0..3).map(|k| n[k] * t.iter().map(|&v| p.nrm[v as usize][k]).sum::<f32>()).sum();
            if given < 0.0 {
                n = n.map(|v| -v);
            }
            let id = tris.len() as u32;
            tris.push((q, n));
            let long = [(0, 1), (1, 2), (2, 0)].map(|(a, b)| sub(q[a], q[b]).iter().map(|v| v * v).sum::<f32>().sqrt()).into_iter().fold(0.0, f32::max);
            let steps = ((long / (CELL * 0.7)).ceil() as usize).clamp(1, 400);
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (a, b) = (i as f32 / steps as f32, j as f32 / steps as f32);
                    let c = over.entry(cell(std::array::from_fn(|k| q[0][k] + (q[1][k] - q[0][k]) * a + (q[2][k] - q[0][k]) * b))).or_default();
                    if c.last() != Some(&id) {
                        c.push(id);
                    }
                }
            }
        }
    }
    if tris.is_empty() {
        return 0;
    }
    // whether paint lies right in front of a place
    let covered = |p: [f32; 3], n: [f32; 3]| {
        let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
        let in_front = |t: u32| {
            let (q, out) = &tris[t as usize];
            let deep = dot(sub(q[0], p), *out);
            if !(0.0..=BEHIND).contains(&deep) || dot(*out, n).abs() < 0.9 {
                return false;
            }
            // straight out from it, inside the triangle
            let at: [f32; 3] = std::array::from_fn(|k| p[k] + out[k] * deep);
            let side = |a: [f32; 3], b: [f32; 3]| {
                let (u, v) = (sub(b, a), sub(at, a));
                dot([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]], *out)
            };
            let s = [side(q[0], q[1]), side(q[1], q[2]), side(q[2], q[0])];
            s.iter().all(|v| *v >= -1e-9) || s.iter().all(|v| *v <= 1e-9)
        };
        let c = cell(p);
        (0..27).any(|i| over.get(&[c[0] + i % 3 - 1, c[1] + i / 3 % 3 - 1, c[2] + i / 9 - 1]).is_some_and(|l| l.iter().any(|&t| in_front(t))))
    };
    let mut gone = 0;
    for p in parts.iter_mut().filter(|p| p.kind != Kind::Wheel) {
        let look = opt.finish_of(p);
        if matches!(look, "paint" | "glass" | "livery" | "gauges" | "none") || is_lamp(look) {
            continue;
        }
        let keep: Vec<usize> = (0..p.idx.len() / 3)
            .filter(|t| {
                let q = [0, 1, 2].map(|k| p.pos[p.idx[3 * t + k] as usize]);
                let n = normal(q[0], q[1], q[2]);
                let mid: [f32; 3] = std::array::from_fn(|k| (q[0][k] + q[1][k] + q[2][k]) / 3.0);
                // the corners a little in, for an edge may be the paint's too
                let hidden = covered(mid, n) && q.iter().all(|c| covered(std::array::from_fn(|k| c[k] + (mid[k] - c[k]) * 0.08), n));
                !hidden
            })
            .collect();
        let all = p.idx.len() / 3;
        if keep.len() < all {
            gone += all - keep.len();
            *p = p.some_of(&keep);
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(material: &str, z: f32, from: f32, to: f32) -> Part {
        let (mut pos, mut idx): (Vec<[f32; 3]>, Vec<u32>) = Default::default();
        let n = 10;
        for i in 0..n {
            for j in 0..n {
                let at = |a: usize, b: usize| [from + (to - from) * a as f32 / n as f32, from + (to - from) * b as f32 / n as f32, z];
                let k = pos.len() as u32;
                pos.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                idx.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
            }
        }
        Part { name: "x".into(), kind: if material == "paint" { Kind::Paint } else { Kind::Other }, material: material.into(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
    }

    #[test]
    fn a_layer_right_behind_the_paint_goes() {
        let opt = Options { fit: None, yaw: None, plain: false, finishes: HashMap::from([("paint".to_string(), "paint".to_string()), ("dark".to_string(), "plastic".to_string())]) };
        let left = |z: f32, from: f32, to: f32| {
            let mut p = [sheet("paint", 1.0, 0.0, 1.0), sheet("dark", z, from, to)];
            backing(&mut p, &opt);
            assert_eq!(p[0].idx.len(), 600);
            p[1].idx.len() / 3
        };
        // behind it, in front of it, too far behind, and half of it past the edge
        assert_eq!((left(0.998, 0.2, 0.8), left(1.002, 0.2, 0.8), left(0.99, 0.2, 0.8)), (0, 200, 200));
        assert!((100..190).contains(&left(0.998, 0.5, 1.5)));
    }

    #[test]
    fn glass_faces_out() {
        // a roof pane that says it faces down, one that does right, and one with its own inside 5 mm under it
        let down = |mut p: Part| {
            p.nrm.iter_mut().for_each(|n| *n = n.map(|v| -v));
            p
        };
        let body = sheet("paint", 0.0, -2.0, 2.0);
        let mut parts = vec![body, down(sheet("glass", 1.2, -0.5, 0.5)), sheet("glass", 1.0, 1.0, 1.6), down(sheet("glass", 0.995, 1.0, 1.6))];
        let was = parts[1].nrm[0][2];
        let opt = Options { fit: None, yaw: None, plain: false, finishes: HashMap::from([("glass".to_string(), "glass".to_string()), ("paint".to_string(), "paint".to_string())]) };
        assert_eq!(glass_out(&mut parts, &opt), 1);
        assert_eq!((parts[1].nrm[0][2], parts[2].nrm[0][2], parts[3].nrm[0][2]), (-was, -was, was));
    }

    #[test]
    fn seats_go_down_under_a_low_roof() {
        let seat = |room| Seat { at: [0.4, 0.4, 0.5], room, back: None };
        let under = |z: f32, room: Option<f32>| seats(&[sheet("paint", z, -2.0, 2.0)], &[seat(room)]);
        assert_eq!(under(1.4, Some(0.9)), Seats::default());
        let s = under(1.25, Some(0.9));
        assert!((s.down - 0.06).abs() < 1e-3 && s.missing.abs() < 1e-3, "{s:?}");
        let s = under(1.15, None);
        assert!((s.down - 0.1).abs() < 1e-3 && (s.missing - 0.06).abs() < 1e-3, "{s:?}");
        // a donor that is itself lower than that sits as it did
        assert_eq!(under(1.25, Some(0.75)), Seats::default());
        // no roof over them
        assert_eq!(seats(&[sheet("paint", 0.2, -2.0, 2.0)], &[seat(None)]), Seats::default());
    }
}
