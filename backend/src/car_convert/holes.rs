//! Looks at a converted car from all round for places where the back of a panel is the first thing there is to see: the
//! game draws a panel from its front only, so one looks through the car there.

use std::f32::consts::{PI, TAU};

use rayon::prelude::*;
use serde::Serialize;

use super::{Kind, Options, Part, Tag, is_lamp};

/// One look takes this much of the car, metres.
const CELL: f32 = 0.015;
/// So many cells side by side are a hole: fewer are the gap of a door or the edge of a trim.
const LEAST: usize = 12;
/// What lies this close behind a front is that one's own back, metres.
const THICK: f32 = 0.006;
/// Holes nearer to each other than this are one, seen from two sides.
const SAME: f32 = 0.2;

/// A place one sees through: its middle, in the car's space, and how large it is, square centimetres.
#[derive(Serialize, Clone, Debug)]
pub struct Hole {
    pub at: [f32; 3],
    pub size: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Seen {
    Front,
    Back,
    Clear,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

/// The places of `parts` one sees through, the largest first. Glass hides nothing and is no hole; what is behind it is the cabin's business.
pub(super) fn find(parts: &[Part], opt: &Options) -> Vec<Hole> {
    let of = |p: &&Part| !p.idx.is_empty() && !matches!(p.tag, Some(Tag::Upgrade(..))) && (p.kind == Kind::Wheel || opt.finish_of(p) != "none");
    let shapes: Vec<(&Part, bool)> = parts.iter().filter(of).map(|p| (p, p.kind != Kind::Wheel && (opt.finish_of(p) == "glass" || is_lamp(opt.finish_of(p))))).collect();
    // from the height of a person's eyes and from above, eight ways round each
    let ways: Vec<[f32; 3]> = [0.1f32, 0.6].iter().flat_map(|&up| (0..8).map(move |i| (i as f32 * TAU / 8.0 + PI / 16.0, up))).map(|(a, up)| [a.sin() * up.cos(), a.cos() * up.cos(), up.sin()]).collect();
    let mut all: Vec<Hole> = ways.par_iter().flat_map_iter(|&to| from(&shapes, to)).collect();
    all.sort_by(|a, b| b.size.total_cmp(&a.size));
    let mut out: Vec<Hole> = Vec::new();
    for h in all {
        if out.iter().all(|o| (0..3).map(|k| (o.at[k] - h.at[k]).powi(2)).sum::<f32>().sqrt() > SAME) {
            out.push(h);
        }
    }
    out
}

/// What there is to see looking at the car from the side `to` is on.
fn from(shapes: &[(&Part, bool)], to: [f32; 3]) -> Vec<Hole> {
    let long = (to[0] * to[0] + to[1] * to[1]).sqrt();
    let right = [-to[1] / long, to[0] / long, 0.0];
    let up = [to[1] * right[2] - to[2] * right[1], to[2] * right[0] - to[0] * right[2], to[0] * right[1] - to[1] * right[0]];
    let flat = |v: &[f32; 3]| [dot(*v, right) / CELL, dot(*v, up) / CELL, dot(*v, to)];
    let Some((lo, hi)) = super::bbox(shapes.iter().flat_map(|s| &s.0.pos).map(flat).collect::<Vec<_>>().iter()) else { return Vec::new() };
    let (w, h) = ((hi[0] - lo[0]) as usize + 3, (hi[1] - lo[1]) as usize + 3);
    if w * h > 4_000_000 {
        return Vec::new();
    }
    let mut seen = vec![(f32::MIN, Seen::Clear); w * h];
    for (p, clear) in shapes {
        let at: Vec<[f32; 3]> = p.pos.iter().map(|v| { let f = flat(v); [f[0] - lo[0] + 1.0, f[1] - lo[1] + 1.0, f[2]] }).collect();
        for t in p.idx.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| at[t[k] as usize]);
            let area = (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1]);
            if area.abs() < 1e-6 {
                continue;
            }
            // the triangle's corners go round to the left where it looks here; what a wheel's look like doesn't matter
            let kind = if *clear { Seen::Clear } else if area > 0.0 || p.kind == Kind::Wheel { Seen::Front } else { Seen::Back };
            let back = if kind == Seen::Back { THICK } else { 0.0 };
            let span = |k: usize, most: usize| (a[k].min(b[k]).min(c[k]).ceil() as usize, (a[k].max(b[k]).max(c[k]).floor() as usize).min(most - 1));
            let ((x0, x1), (y0, y1)) = (span(0, w), span(1, h));
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (px, py) = (x as f32, y as f32);
                    let u = ((b[0] - px) * (c[1] - py) - (c[0] - px) * (b[1] - py)) / area;
                    let v = ((c[0] - px) * (a[1] - py) - (a[0] - px) * (c[1] - py)) / area;
                    let q = 1.0 - u - v;
                    if u < -1e-4 || v < -1e-4 || q < -1e-4 {
                        continue;
                    }
                    let near = u * a[2] + v * b[2] + q * c[2] - back;
                    let s = &mut seen[y * w + x];
                    if near > s.0 {
                        *s = (near, kind);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut todo = Vec::new();
    for start in 0..seen.len() {
        if seen[start].1 != Seen::Back {
            continue;
        }
        let (mut n, mut sum) = (0usize, [0f32; 3]);
        todo.push(start);
        while let Some(i) = todo.pop() {
            if seen[i].1 != Seen::Back {
                continue;
            }
            n += 1;
            let (x, y, z) = ((i % w) as f32 + lo[0] - 1.0, (i / w) as f32 + lo[1] - 1.0, seen[i].0);
            for k in 0..3 {
                sum[k] += right[k] * x * CELL + up[k] * y * CELL + to[k] * z;
            }
            seen[i].1 = Seen::Clear;
            // the picture has an empty edge all round
            todo.extend([i - 1, i + 1, i - w, i + w].into_iter().filter(|&j| seen.get(j).is_some_and(|s| s.1 == Seen::Back)));
        }
        if n >= LEAST {
            out.push(Hole { at: sum.map(|s| s / n as f32), size: n as f32 * CELL * CELL * 1e4 });
        }
    }
    out
}

/// Where a hole is, in words: "front left, low".
pub(super) fn place(at: [f32; 3], (lo, hi): ([f32; 3], [f32; 3])) -> String {
    let of = |k: usize| (at[k] - lo[k]) / (hi[k] - lo[k]).max(1e-3);
    let along = if of(1) > 0.67 { "front" } else if of(1) < 0.33 { "rear" } else { "middle" };
    let side = if of(0) < 0.35 { " left" } else if of(0) > 0.65 { " right" } else { "" };
    let high = if of(2) < 0.35 { ", low" } else if of(2) > 0.75 { ", high" } else { "" };
    format!("{along}{side}{high}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed box 4 x 2 x 1 m; `open`: without its left side.
    fn boxy(open: bool) -> Part {
        let pos: Vec<[f32; 3]> = (0..8).map(|i| [if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -2.0 } else { 2.0 }, if i & 4 == 0 { 0.0 } else { 1.0 }]).collect();
        let quads: [[u32; 4]; 6] = [[1, 3, 7, 5], [2, 0, 4, 6], [0, 1, 5, 4], [3, 2, 6, 7], [4, 5, 7, 6], [2, 3, 1, 0]];
        let idx = quads.iter().enumerate().filter(|(i, _)| !(open && *i == 1)).flat_map(|(_, q)| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect();
        Part { name: "body".into(), kind: Kind::Paint, material: "paint".into(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
    }

    #[test]
    fn a_missing_side_is_a_hole_and_a_closed_body_has_none() {
        let opt = Options { fit: None, yaw: None, plain: false, finishes: Default::default() };
        assert!(find(&[boxy(false)], &opt).is_empty());
        let holes = find(&[boxy(true)], &opt);
        assert!(holes.first().is_some_and(|h| h.size > 5000.0), "{holes:?}");
        assert_eq!(place([-1.0, 1.9, 0.1], ([-1.0, -2.0, 0.0], [1.0, 2.0, 1.0])), "front left, low");
    }
}
