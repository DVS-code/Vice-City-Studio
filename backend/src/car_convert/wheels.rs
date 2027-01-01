//! Finding a model's four wheels: by their names, else by their shape, else by the arches of its body.
//!
//! What names say is checked: a pack can have its brakes or hubs named as wheels and its tyres not, and fitting a car by
//! those stretches it (the Tahoe on a Walton of 2026-12-22: half as tall again, its arches 30 cm under the wheels).

use super::{Kind, Part, Wheel, Wheels, any_word, bbox, islands, words};

type Box3 = ([f32; 3], [f32; 3]);

/// How the wheels were told.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum By {
    /// parts named as wheels
    Names,
    /// round things, one at each corner: the size may be the rim's alone
    Shape,
    /// the arches of the body
    Arches,
}

/// The model's wheels, and how they were told. Wheel-named triangles above the middle of its height are taken as not wheels.
pub fn find(parts: &mut Vec<Part>) -> Option<(Wheels, By)> {
    let all = bbox(parts.iter().flat_map(|p| p.pos.iter()))?;
    if let Some(w) = named(parts, all) {
        return Some((even(w, all, middle_of(parts)), By::Names));
    }
    if let Some(w) = shaped(parts, all) {
        take_off(parts, &w);
        return Some((even(w, all, middle_of(parts)), By::Shape));
    }
    arches(parts, all).map(|w| (w, By::Arches))
}

/// Where the middle of the body is, across: what most of its wide parts have theirs at. None where they don't agree.
fn middle_of(parts: &[Part]) -> Option<f32> {
    let boxes: Vec<Box3> = parts.iter().filter(|p| p.kind != Kind::Wheel).filter_map(|p| bbox(p.pos.iter())).collect();
    let wide = boxes.iter().map(|b| b.1[0] - b.0[0]).fold(0.0, f32::max);
    let mut mids: Vec<f32> = boxes.iter().filter(|b| b.1[0] - b.0[0] > 0.7 * wide).map(|b| mid(b)[0]).collect();
    mids.sort_by(f32::total_cmp);
    let m = *mids.get(mids.len() / 2)?;
    let agree = mids.iter().filter(|x| (*x - m).abs() < 0.003 * wide).count();
    (agree >= 3 && 5 * agree >= 3 * mids.len()).then_some(m)
}

/// Puts the wheels of an axle as far out on the left as on the right, about the body's `middle`. Forza's cars often have them uneven (its
/// 350Z the left rear 10.6 cm further in than the right, its RS7 all four 6 cm to one side), and a car fitted by the middle of its four
/// wheels then had its body to one side (2027-01-01).
fn even(mut w: Wheels, all: Box3, middle: Option<f32>) -> Wheels {
    let Some(middle) = middle else { return w };
    let far = 0.001 * (all.1[1] - all.0[1]);
    let off = |w: &Wheels, l: usize| ((w[l].centre[0] + w[l + 1].centre[0]) / 2.0 - middle).abs();
    let was = w;
    for (l, other) in [(0, 2), (2, 0)] {
        if off(&was, l) <= far {
            continue;
        }
        let out = |k: usize| (was[k].centre[0] - middle).abs();
        // beside a good axle the one that stands out as those do is right; else half of what is between them
        let half = (was[l + 1].centre[0] - was[l].centre[0]) / 2.0;
        let like = (was[other + 1].centre[0] - was[other].centre[0]) / 2.0;
        let half = if off(&was, other) > far { half } else if (out(l) - like).abs() <= (out(l + 1) - like).abs() { out(l) } else { out(l + 1) };
        (w[l].centre[0], w[l + 1].centre[0]) = (middle - half, middle + half);
    }
    w
}

/// Whether the wheels were found with their tyres, and not the rims alone: no car's tyres are this small beside it.
pub fn with_tyres(w: &Wheels, by: By) -> bool {
    let base = (w[0].centre[1] + w[1].centre[1] - w[2].centre[1] - w[3].centre[1]) / 2.0;
    by != By::Arches && w.iter().all(|x| x.radius > 0.1 * base)
}

/// Makes wheels of what lies where `wheels` are, whatever it is called: the donor's own come there.
fn take_off(parts: &mut Vec<Part>, wheels: &Wheels) {
    let room = if with_tyres(wheels, By::Shape) { 1.05 } else { 1.6 };
    let mut off = Vec::new();
    for p in parts.iter_mut().filter(|p| p.kind != Kind::Wheel) {
        let near = |b: &Box3| wheels.iter().any(|w| {
            (b.0[0] - w.centre[0]).abs().max((b.1[0] - w.centre[0]).abs()) < 1.1 * w.radius && (1..3).all(|k| b.0[k] > w.centre[k] - room * w.radius && b.1[k] < w.centre[k] + room * w.radius)
        });
        let (gone, stay): (Vec<_>, Vec<_>) = islands(&p.pos, &p.idx).into_iter().partition(|tris| bbox(tris.iter().flat_map(|&t| &p.idx[3 * t..3 * t + 3]).map(|&v| &p.pos[v as usize])).is_some_and(|b| near(&b)));
        if stay.is_empty() {
            p.kind = Kind::Wheel;
        } else if !gone.is_empty() {
            let mut w = p.some_of(&gone.concat());
            w.kind = Kind::Wheel;
            off.push(w);
            *p = p.some_of(&stay.concat());
        }
    }
    parts.extend(off);
}

fn mid(b: &Box3) -> [f32; 3] {
    std::array::from_fn(|a| (b.0[a] + b.1[a]) / 2.0)
}

/// Left front, right front, left rear, right rear (left is -x, front +y).
fn corner(c: [f32; 3], mid: [f32; 3]) -> usize {
    (if c[0] < mid[0] { 0 } else { 1 }) + if c[1] >= mid[1] { 0 } else { 2 }
}

/// Whether four wheels are where a car has them, and all of a size. `all`: the model's box, mirrors and all.
fn plausible(w: &Wheels, all: Box3) -> bool {
    let size: [f32; 3] = std::array::from_fn(|a| all.1[a] - all.0[a]);
    let mirrored = |a: &Wheel, b: &Wheel| {
        let off = |k: usize| (a.centre[k] - b.centre[k]).abs();
        off(1) < 0.03 * size[1] && off(2) < 0.05 * size[2] && (a.radius / b.radius).max(b.radius / a.radius) < 1.2 && b.centre[0] - a.centre[0] > 0.5 * size[0] && b.centre[0] - a.centre[0] < size[0]
    };
    let base = (w[0].centre[1] + w[1].centre[1] - w[2].centre[1] - w[3].centre[1]) / 2.0;
    let ratio = w[0].radius / w[2].radius;
    mirrored(&w[0], &w[1])
        && mirrored(&w[2], &w[3])
        && (0.42..0.85).contains(&(base / size[1]))
        && (0.6..1.67).contains(&ratio)
        && (w[0].centre[2] - w[2].centre[2]).abs() < 0.12 * size[2]
        && w.iter().all(|x| (0.035..0.17).contains(&(x.radius / size[1])) && x.centre[2] - x.radius < all.0[2] + 0.25 * size[2])
}

/// A wheel's box is as long as it is high; a front one that is modelled steered is shorter.
fn round(b: &Box3) -> bool {
    let (y, z) = (b.1[1] - b.0[1], b.1[2] - b.0[2]);
    z > 0.0 && (0.75..1.15).contains(&(y / z))
}

/// The wheels of the parts named as such, by corner: the tyres' alone, where they are named. A corner without a good one gets the one across from
/// it: some games keep the wheels of one side only.
fn named(parts: &mut [Part], all: Box3) -> Option<Wheels> {
    let middle = mid(&all);
    let zcut = all.0[2] + 0.55 * (all.1[2] - all.0[2]);
    let grow = |slot: &mut Option<Box3>, tb: Box3| {
        *slot = Some(match *slot {
            Some(b) => (std::array::from_fn(|a| b.0[a].min(tb.0[a])), std::array::from_fn(|a| b.1[a].max(tb.1[a]))),
            None => tb,
        });
    };
    let (mut boxes, mut tyres): ([Option<Box3>; 4], [Option<Box3>; 4]) = Default::default();
    for p in parts.iter_mut().filter(|p| p.kind == Kind::Wheel) {
        let Some(pb) = bbox(p.pos.iter()) else { continue };
        if mid(&pb)[2] > zcut {
            p.kind = Kind::Other;
            continue;
        }
        let tyre = any_word(&words(&p.name), &["tire", "tyre"]);
        // a part may hold more than one wheel: by triangle
        for t in p.idx.chunks_exact(3) {
            let tri = [p.pos[t[0] as usize], p.pos[t[1] as usize], p.pos[t[2] as usize]];
            let k = corner(std::array::from_fn(|a| (tri[0][a] + tri[1][a] + tri[2][a]) / 3.0), middle);
            let tb = bbox(tri.iter())?;
            grow(&mut boxes[k], tb);
            if tyre {
                grow(&mut tyres[k], tb);
            }
        }
    }
    let of = |b: &Box3| Wheel { centre: mid(b), radius: (b.1[2] - b.0[2]) / 2.0 };
    let mut out: [Option<Wheel>; 4] = std::array::from_fn(|k| [&tyres[k], &boxes[k]].into_iter().flatten().find(|b| round(b)).map(of));
    for (a, b) in [(0, 1), (2, 3)] {
        let across = |w: Wheel| Wheel { centre: [2.0 * middle[0] - w.centre[0], w.centre[1], w.centre[2]], radius: w.radius };
        match (out[a], out[b]) {
            (Some(l), None) => out[b] = Some(across(l)),
            (None, Some(r)) => out[a] = Some(across(r)),
            // one side has the wheel and the other only its brake
            (Some(l), Some(r)) if l.radius > 1.2 * r.radius => out[b] = Some(across(l)),
            (Some(l), Some(r)) if r.radius > 1.2 * l.radius => out[a] = Some(across(r)),
            _ => {}
        }
    }
    let w = [out[0]?, out[1]?, out[2]?, out[3]?];
    plausible(&w, all).then_some(w)
}

/// Round things seen from the side, whatever they are called: a pair in front and a pair behind, the largest there are.
fn shaped(parts: &[Part], all: Box3) -> Option<Wheels> {
    let size: [f32; 3] = std::array::from_fn(|a| all.1[a] - all.0[a]);
    let middle = mid(&all);
    let mut found: Vec<Wheel> = Vec::new();
    for p in parts.iter().filter(|p| p.kind != Kind::Glass) {
        for tris in islands(&p.pos, &p.idx) {
            if tris.len() < 12 {
                continue;
            }
            let points = || tris.iter().flat_map(|&t| &p.idx[3 * t..3 * t + 3]).map(|&v| &p.pos[v as usize]);
            let Some(b) = bbox(points()) else { continue };
            let (y, z) = (b.1[1] - b.0[1], b.1[2] - b.0[2]);
            let (c, r) = (mid(&b), z / 2.0);
            let far = (c[0] - middle[0]).abs() / size[0];
            if !(0.96..1.04).contains(&(y / z.max(1e-6))) || !(0.035..0.13).contains(&(r / size[1])) || far < 0.25 || b.1[0] - b.0[0] > 1.6 * r || c[2] > all.0[2] + 0.45 * size[2] {
                continue;
            }
            // a square is as long as it is high too: nothing of a circle is past its radius, and it reaches it all the way round
            let mut reached = [false; 16];
            let mut past = false;
            for v in points() {
                let (dy, dz) = (v[1] - c[1], v[2] - c[2]);
                let d = dy.hypot(dz);
                past |= d > 1.05 * r;
                if d > 0.93 * r {
                    reached[((dz.atan2(dy) / std::f32::consts::TAU + 0.5) * 16.0) as usize % 16] = true;
                }
            }
            if !past && reached.iter().filter(|r| **r).count() >= 14 {
                found.push(Wheel { centre: c, radius: r });
            }
        }
    }
    // each with the one across from it
    let mut pairs: Vec<(Wheel, Wheel)> = Vec::new();
    for l in found.iter().filter(|w| w.centre[0] < middle[0]) {
        let across = found.iter().filter(|r| r.centre[0] > middle[0] && (r.radius / l.radius - 1.0).abs() < 0.06 && (1..3).all(|k| (r.centre[k] - l.centre[k]).abs() < 0.015 * size[1]));
        if let Some(r) = across.min_by(|a, b| (a.centre[0] + l.centre[0]).abs().total_cmp(&(b.centre[0] + l.centre[0]).abs())) {
            pairs.push((*l, *r));
        }
    }
    let mut best: Option<(f32, Wheels)> = None;
    for f in &pairs {
        for r in pairs.iter().filter(|r| r.0.centre[1] < f.0.centre[1]) {
            let w = [f.0, f.1, r.0, r.1];
            let rim = f.0.radius + r.0.radius;
            if (0.8..1.25).contains(&(f.0.radius / r.0.radius)) && plausible(&w, all) && best.as_ref().is_none_or(|b| rim > b.0) {
                best = Some((rim, w));
            }
        }
    }
    best.map(|b| b.1)
}

/// An arch of a body: its middle along the car, its top, and half its width at the bottom.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arch {
    pub(crate) at: f32,
    pub(crate) top: f32,
    pub(crate) half: f32,
}

impl Arch {
    /// The tyre it is for, which fills most of it.
    pub(crate) fn tyre(&self) -> f32 {
        0.88 * self.half
    }
}

/// The wheels its arches are for.
fn arches(parts: &[Part], all: Box3) -> Option<Wheels> {
    let meshes: Vec<(&[[f32; 3]], &[u32])> = parts.iter().filter(|p| p.kind == Kind::Paint).map(|p| (&p.pos[..], &p.idx[..])).collect();
    let (middle, half, [front, rear]) = arches_of(&meshes, all)?;
    let wheel = |side: f32, a: Arch| Wheel { centre: [middle + side * 0.85 * half, a.at, a.top - a.half], radius: a.tyre() };
    Some([wheel(-1.0, front), wheel(1.0, front), wheel(-1.0, rear), wheel(1.0, rear)])
}

/// The radius of the tyres a model whose rims alone are known had, by the width of its arches.
pub fn tyre_by_arches(parts: &[Part], w: &Wheels) -> Option<f32> {
    let all = bbox(parts.iter().flat_map(|p| p.pos.iter()))?;
    let a = arches(parts, all)?;
    let base = |w: &Wheels| w[0].centre[1] - w[2].centre[1];
    let r = a[0].radius.min(a[2].radius);
    // the arches of these wheels, and tyres that go round these rims
    ((0..4).all(|i| (a[i].centre[1] - w[i].centre[1]).abs() < 0.04 * base(w)) && (1.05..2.0).contains(&(r / w[0].radius)) && (0.1..0.16).contains(&(r / base(w)))).then_some(r)
}

/// The arches of a body's `meshes` (z up, y along the car): along its sides, seen from beside, the lower edge goes up over each wheel. The
/// middle of the car, half its width, and the arch at +y and the one at -y.
pub(crate) fn arches_of(meshes: &[(&[[f32; 3]], &[u32])], all: Box3) -> Option<(f32, f32, [Arch; 2])> {
    const STEPS: usize = 240;
    let body = bbox(meshes.iter().flat_map(|m| m.0.iter())).unwrap_or(all);
    let size: [f32; 3] = std::array::from_fn(|a| body.1[a] - body.0[a]);
    let middle = mid(&body);
    // the outer tenth of each side, without what stands out from it high up (mirrors): its lowest place at each step along the car
    let half = meshes.iter().flat_map(|m| m.0.iter()).filter(|v| v[2] < body.0[2] + 0.5 * size[2]).map(|v| (v[0] - middle[0]).abs()).fold(0.0, f32::max);
    let step = size[1] / STEPS as f32;
    let mut low = [f32::MAX; STEPS];
    for (pos, idx) in meshes {
        for t in idx.chunks_exact(3) {
            let v = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
            if v.iter().any(|v| (v[0] - middle[0]).abs() < 0.8 * half) {
                continue;
            }
            // along each edge
            for (a, b) in [(v[0], v[1]), (v[1], v[2]), (v[2], v[0])] {
                let (from, to) = (((a[1].min(b[1]) - body.0[1]) / step).ceil() as i32, ((a[1].max(b[1]) - body.0[1]) / step) as i32);
                for s in from.max(0)..=to.min(STEPS as i32 - 1) {
                    let y = body.0[1] + s as f32 * step;
                    let k = if (b[1] - a[1]).abs() < 1e-9 { 0.0 } else { (y - a[1]) / (b[1] - a[1]) };
                    low[s as usize] = low[s as usize].min(a[2] + k * (b[2] - a[2]));
                }
            }
        }
    }
    // the sill between the wheels
    let mut between: Vec<f32> = low[STEPS * 42 / 100..STEPS * 58 / 100].iter().copied().filter(|z| *z < f32::MAX).collect();
    between.sort_by(f32::total_cmp);
    let sill = *between.get(between.len() / 2)?;
    let raised = |s: usize| low[s] < f32::MAX && low[s] > sill + 0.02 * size[1];
    let arch = |range: std::ops::Range<usize>| -> Option<Arch> {
        // the longest stretch that is raised
        let (mut best, mut start) = ((0usize, 0usize), None);
        for s in range.clone().chain([range.end]) {
            match (s < range.end && raised(s), start) {
                (true, None) => start = Some(s),
                (false, Some(a)) => {
                    if s - a > best.1 - best.0 {
                        best = (a, s);
                    }
                    start = None;
                }
                _ => {}
            }
        }
        // an arch, and not a bumper that only sweeps up to the end of the car
        let width = (best.1 - best.0) as f32 * step;
        if !(0.1..0.27).contains(&(width / size[1])) || best.0 <= 2 || best.1 >= STEPS - 2 {
            return None;
        }
        let top = low[best.0..best.1].iter().copied().fold(f32::MIN, f32::max);
        Some(Arch { at: body.0[1] + (best.0 + best.1) as f32 / 2.0 * step, top, half: width / 2.0 })
    };
    let (rear, front) = (arch(0..STEPS / 2)?, arch(STEPS / 2..STEPS)?);
    // two of a kind, or one of them is something else
    let alike = (0.7..1.4).contains(&(front.half / rear.half)) && (front.top - rear.top).abs() < 0.05 * size[1];
    (alike && (0.42..0.85).contains(&((front.at - rear.at) / size[1]))).then_some((middle[0], half, [front, rear]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, kind: Kind, pos: Vec<[f32; 3]>, idx: Vec<u32>) -> Part {
        Part { name: name.into(), kind, material: String::new(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
    }

    /// A disc seen from the side.
    fn disc(name: &str, kind: Kind, c: [f32; 3], r: f32) -> Part {
        let mut pos = vec![c];
        pos.extend((0..32).map(|i| (i as f32 / 32.0 * std::f32::consts::TAU).sin_cos()).map(|(s, k)| [c[0], c[1] + r * k, c[2] + r * s]));
        part(name, kind, pos, (0..32).flat_map(|i| [0, i + 1, (i + 1) % 32 + 1]).collect())
    }

    fn slab(name: &str, kind: Kind, lo: [f32; 3], hi: [f32; 3]) -> Part {
        let pos = (0..8).map(|i| std::array::from_fn(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] })).collect();
        part(name, kind, pos, vec![0, 1, 2, 1, 3, 2, 4, 6, 5, 5, 6, 7, 0, 2, 4, 2, 6, 4, 1, 5, 3, 3, 5, 7])
    }

    const AT: [[f32; 3]; 4] = [[-0.86, 1.47, 0.4], [0.86, 1.47, 0.4], [-0.86, -1.47, 0.4], [0.86, -1.47, 0.4]];

    #[test]
    fn a_wheel_further_in_than_the_other_does_not_move_the_car() {
        let w = |x: f32, y: f32| Wheel { centre: [x, y, 0.3], radius: 0.33 };
        let all = ([-0.95, -2.1, 0.0], [0.95, 2.1, 1.3]);
        // Forza's 350Z
        let e = even([w(-0.759, 1.35), w(0.759, 1.35), w(-0.657, -1.3), w(0.763, -1.3)], all, Some(0.0));
        assert!((e[2].centre[0] + 0.763).abs() < 1e-5 && (e[3].centre[0] - 0.763).abs() < 1e-5);
        // its RS7: both axles to one side
        let side = [w(-0.86, 1.35), w(0.74, 1.35), w(-0.86, -1.3), w(0.74, -1.3)];
        let e = even(side, all, Some(0.0));
        assert!(e.iter().all(|w| (w.centre[0].abs() - 0.8).abs() < 1e-5));
        // where the body doesn't say where its middle is they stay
        assert!(even(side, all, None)[0].centre[0] == -0.86);
    }

    #[test]
    fn named_wheels_are_taken() {
        let mut car: Vec<Part> = AT.iter().map(|c| disc("wheel", Kind::Wheel, *c, 0.4)).collect();
        car.push(slab("body", Kind::Paint, [-1.0, -2.5, 0.3], [1.0, 2.6, 1.9]));
        let (w, by) = find(&mut car).unwrap();
        assert_eq!(by, By::Names);
        assert!(w.iter().zip(AT).all(|(w, c)| (0..3).all(|k| (w.centre[k] - c[k]).abs() < 0.01) && (w.radius - 0.4).abs() < 0.01));
        // the wheels of one side alone
        car.remove(1);
        car.remove(2);
        let (w, by) = find(&mut car).unwrap();
        assert!(by == By::Names && (w[1].centre[0] - 0.86).abs() < 0.05 && (w[3].radius - 0.4).abs() < 0.01);
    }

    /// The Tahoe of 2026-12-22: what was named as wheels were pieces of the suspension, and the real ones had other names.
    #[test]
    fn what_is_no_wheel_is_not_taken_for_one() {
        let mut car: Vec<Part> = AT.iter().map(|c| slab("hub", Kind::Wheel, [c[0] * 0.3, c[1] - 0.1, 0.4], [c[0] * 0.9, c[1] + 0.2, 0.9])).collect();
        car.extend(AT.iter().map(|c| disc("Object_12", Kind::Other, *c, 0.27)));
        car.push(slab("body", Kind::Paint, [-1.0, -2.5, 0.0], [1.0, 2.6, 1.9]));
        let (w, by) = find(&mut car).unwrap();
        assert_eq!(by, By::Shape);
        assert!(w.iter().zip(AT).all(|(w, c)| (w.centre[1] - c[1]).abs() < 0.01 && (w.centre[2] - c[2]).abs() < 0.01));
        // they don't stay on the car
        assert!(car.iter().filter(|p| p.name == "Object_12").all(|p| p.kind == Kind::Wheel) && !with_tyres(&w, by));
        // and with nothing round, there are none
        car.retain(|p| p.name != "Object_12");
        assert!(find(&mut car).is_none());
    }

    #[test]
    fn arches_tell_where_the_wheels_were() {
        // the sides of a body with two round openings
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        for x in [-1.0f32, 1.0] {
            for i in 0..=400 {
                let y = -2.5 + i as f32 * 5.1 / 400.0;
                let open = [1.47f32, -1.47].iter().map(|c| (0.45f32.powi(2) - (y - c).powi(2)).max(0.0).sqrt()).fold(0.0, f32::max);
                let n = pos.len() as u32;
                pos.extend([[x, y, if open > 0.1 { 0.4 + open } else { 0.3 }], [x, y, 1.9]]);
                if i > 0 {
                    idx.extend([n - 2, n - 1, n, n, n - 1, n + 1]);
                }
            }
        }
        let (w, by) = find(&mut vec![part("body", Kind::Paint, pos, idx)]).unwrap();
        assert_eq!(by, By::Arches);
        assert!(w.iter().zip(AT).all(|(w, c)| (w.centre[1] - c[1]).abs() < 0.04 && (w.centre[2] - 0.4).abs() < 0.06 && (w.radius - 0.4).abs() < 0.04), "{w:?}");
    }
}

#[cfg(test)]
mod research {
    use super::*;

    /// `VCS_CARS`: a folder of .glb cars whose wheels are named; how near the shapes and the arches come to them.
    #[test]
    #[ignore]
    fn wheels_of_real_cars() {
        let mut files: Vec<_> = std::fs::read_dir(std::env::var("VCS_CARS").unwrap()).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "glb")).collect();
        files.sort();
        for f in files {
            let read = || {
                let mut p = super::super::read_gltf(&f, &mut Vec::new()).unwrap();
                super::super::orient(&mut p, None);
                p
            };
            let name = f.file_stem().unwrap().to_string_lossy().into_owned();
            let mut p = read();
            let Some((true_, By::Names)) = find(&mut p) else { println!("{name}: NOT BY NAME {:?}", find(&mut read()).map(|w| w.1)); continue };
            let say = |w: Option<(Wheels, By)>| match w {
                None => "none".to_owned(),
                Some((w, by)) => {
                    let base = |w: &Wheels| w[0].centre[1] - w[2].centre[1];
                    let off = |k: usize| (0..4).map(|i| (w[i].centre[k] - true_[i].centre[k]).abs()).fold(0.0, f32::max);
                    format!("{by:?} base {:+.1}% y {:.3} z {:.3} r {:.2}", (base(&w) / base(&true_) - 1.0) * 100.0, off(1), off(2), w[0].radius / true_[0].radius)
                }
            };
            let mut hidden = read();
            hidden.iter_mut().for_each(|p| if p.kind == Kind::Wheel { p.kind = Kind::Other });
            let mut without = read();
            without.retain(|p| p.kind != Kind::Wheel);
            println!("{name}: r {:.3} | {} | {}", true_[0].radius, say(find(&mut hidden)), say(find(&mut without)));
        }
    }

    /// The wheels of the models VCS_FILES (.glb, `;` between) and the middle of their bodies. Only looks.
    #[test]
    #[ignore = "needs models"]
    fn wheels_of_models() {
        for f in std::env::var("VCS_FILES").unwrap().split(';') {
            let mut parts = super::super::read_gltf(std::path::Path::new(f), &mut Vec::new()).unwrap();
            super::super::orient(&mut parts, None);
            let found = find(&mut parts);
            println!("{f}: middle {:?}, {:?}", middle_of(&parts), found.map(|(w, by)| (by, w.map(|w| (w.centre[0] * 1000.0).round() / 1000.0))));
        }
    }
}
