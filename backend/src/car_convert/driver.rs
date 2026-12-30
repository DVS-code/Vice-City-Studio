//! What the driver of the donor holds and sits on: they stay where the game puts them, so a model's own steering wheel and
//! front seats go to them. Also the model's own wheel, for the Wheel Editor.

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;
use serde_json::{Value, json};

use super::{Group, Kind, Mat4, Part, Tag, Wheel, bbox, normalize, sub};

type V3 = [f32; 3];

/// The donor's steering wheel: its piece, its bone (whose y goes down the column) and the corners of its triangles.
pub struct Steering {
    pub piece: String,
    pub world: Mat4,
    pub corners: Vec<V3>,
}

/// How far the front seats go forward (negative: back), and what was done with the steering wheel.
#[derive(Serialize, Default, Clone, Debug)]
pub struct Driver {
    pub seats: f32,
    /// how far the driver goes forward, with what they sit on, hold and step on
    pub ahead: f32,
    /// how far the steering wheel was from the donor's, metres; null when the model has none that is known as one
    pub steering: Option<f32>,
}

fn dot(a: V3, b: V3) -> f32 {
    (0..3).map(|k| a[k] * b[k]).sum()
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The ring of a steering wheel: its middle, the way its axle goes (near `axle`) and its radius.
fn ring(ps: &[V3], axle: V3) -> Option<(V3, V3, f32)> {
    let mut n = normalize(axle);
    let mut found = None;
    for _ in 0..4 {
        let u = normalize(cross(n, if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let v = cross(n, u);
        let span = |a: V3| ps.iter().map(|p| dot(*p, a)).fold((f32::MAX, f32::MIN), |s, d| (s.0.min(d), s.1.max(d)));
        let (a, b) = (span(u), span(v));
        let (ca, cb) = ((a.0 + a.1) / 2.0, (b.0 + b.1) / 2.0);
        let r = ((a.1 - a.0) / 2.0).max((b.1 - b.0) / 2.0);
        // the plane of what is far out: a hub's middle stands behind or before it
        let rim: Vec<V3> = ps.iter().filter(|p| (dot(**p, u) - ca).hypot(dot(**p, v) - cb) > 0.82 * r).copied().collect();
        if rim.len() < 12 {
            return None;
        }
        // least squares: how high over the plane by u and v
        let mid: V3 = std::array::from_fn(|k| rim.iter().map(|p| p[k]).sum::<f32>() / rim.len() as f32);
        let mut s = [0f32; 5];
        for q in rim.iter().map(|p| sub(*p, mid)) {
            let (x, y, z) = (dot(q, u), dot(q, v), dot(q, n));
            for (to, add) in s.iter_mut().zip([x * x, x * y, y * y, x * z, y * z]) {
                *to += add;
            }
        }
        let den = s[0] * s[2] - s[1] * s[1];
        if den.abs() < 1e-12 {
            return None;
        }
        let (fx, fy) = ((s[3] * s[2] - s[4] * s[1]) / den, (s[4] * s[0] - s[3] * s[1]) / den);
        let high = dot(mid, n);
        found = Some((std::array::from_fn(|k| u[k] * ca + v[k] * cb + n[k] * high), n, r));
        n = normalize(std::array::from_fn(|k| n[k] - fx * u[k] - fy * v[k]));
    }
    found
}

/// Where a ray backwards from over a seat first meets its back, looked for at some places of it.
pub fn back<'a>(seat: V3, triangles: impl Iterator<Item = [&'a V3; 3]>) -> Option<f32> {
    let from = [(-0.08, 0.25), (0.08, 0.25), (0.0, 0.35), (-0.08, 0.42), (0.08, 0.42)].map(|(x, z)| [seat[0] + x, seat[2] + z]);
    let start = seat[1] + 0.2;
    let mut near = [f32::MIN; 5];
    for [a, b, c] in triangles {
        let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
        if area.abs() < 1e-9 {
            continue;
        }
        for (p, near) in from.iter().zip(&mut near) {
            let u = ((b[0] - p[0]) * (c[2] - p[1]) - (c[0] - p[0]) * (b[2] - p[1])) / area;
            let v = ((c[0] - p[0]) * (a[2] - p[1]) - (a[0] - p[0]) * (c[2] - p[1])) / area;
            let w = 1.0 - u - v;
            if u >= 0.0 && v >= 0.0 && w >= 0.0 {
                let y = u * a[1] + v * b[1] + w * c[1];
                if y < start && y > seat[1] - 0.6 {
                    *near = near.max(y);
                }
            }
        }
    }
    let mut hit: Vec<f32> = near.into_iter().filter(|y| *y > f32::MIN).collect();
    hit.sort_by(f32::total_cmp);
    (hit.len() >= 3).then(|| hit[hit.len() / 2])
}

/// How far a model's steering wheel may be from the donor's, and lean from it: more, and it isn't one or was read wrong.
const REACH: f32 = 0.3;
const LEAN: f32 = 0.75;
/// Cabins that differ by less along the car are left as they are.
const NEAR: f32 = 0.02;
/// The seats go no further than this.
const SLIDE: (f32, f32) = (-0.2, 0.1);

fn named(p: &Part, what: &str) -> bool {
    p.kind != Kind::Wheel && !matches!(p.tag, Some(Tag::Upgrade(..))) && p.name.split('|').chain([p.material.as_str()]).any(|n| {
        n.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase().contains(what)
    })
}

/// Puts the model's steering wheel on the donor's bone, to turn with it, and its front seats behind the driver's back. How far along the
/// car the two cabins differ is what the driver goes (`ahead`), and the donor's bones with them: a wheel moved into the dashboard of the
/// RX-7 is none. `seat`: the driver's, with the place of the donor's own back rest.
pub(super) fn fit(parts: &mut [Part], steering: Option<&Steering>, seat: Option<(V3, f32)>) -> Driver {
    let mut told = Driver::default();
    let ours = |p: &Part| named(p, "steeringwheel");
    let own: Vec<V3> = parts.iter().filter(|p| ours(p)).flat_map(|p| p.pos.iter().copied()).collect();
    let rings = steering.and_then(|s| {
        let axle = [s.world[1][0], s.world[1][1], s.world[1][2]];
        let to = ring(&s.corners, axle).filter(|r| (0.12..0.3).contains(&r.2)).unwrap_or(([s.world[3][0], s.world[3][1], s.world[3][2]], normalize(axle), 0.0));
        let (c, n, r) = ring(&own, to.1)?;
        let way = dot(sub(to.0, c), sub(to.0, c)).sqrt();
        ((0.1..0.35).contains(&r) && way <= REACH && dot(n, to.1) >= LEAN).then_some((s, to, c, n, r, way))
    });
    let is = |p: &Part| named(p, "seatfront");
    // where the model's own back rest is, looked for from over a seat that is so far ahead
    let rest = |parts: &[Part], ahead: f32| {
        let (at, own) = seat?;
        let tris = parts.iter().filter(|p| is(p)).flat_map(|p| p.idx.chunks_exact(3).map(|t| [&p.pos[t[0] as usize], &p.pos[t[1] as usize], &p.pos[t[2] as usize]]));
        back([at[0], at[1] + ahead, at[2]], tris).map(|y| own + ahead - y)
    };
    let far = match &rings {
        Some((_, to, c, ..)) => c[1] - to.0[1],
        None => rest(parts, 0.0).map_or(0.0, |by| -by),
    };
    if far.abs() > NEAR {
        told.ahead = far.clamp(-REACH, REACH);
    }
    if let Some(by) = rest(parts, told.ahead).filter(|by| by.abs() > 0.015) {
        told.seats = by.clamp(SLIDE.0, SLIDE.1);
        parts.iter_mut().filter(|p| is(p)).flat_map(|p| &mut p.pos).for_each(|v| v[1] += told.seats);
    }
    let Some((s, mut to, c, n, r, way)) = rings else { return told };
    to.0[1] += told.ahead;
    let is = ours;
    // the turn from the one axle to the other, about what stands on both
    let (k, cos) = (cross(n, to.1), dot(n, to.1));
    let turn = |v: V3| -> V3 {
        let (kv, d) = (cross(k, v), dot(k, v) / (1.0 + cos));
        std::array::from_fn(|i| v[i] * cos + kv[i] + k[i] * d)
    };
    let size = if to.2 > 0.0 { (to.2 / r).clamp(0.85, 1.25) } else { 1.0 };
    for p in parts.iter_mut().filter(|p| is(p)) {
        p.pos.iter_mut().for_each(|v| {
            let q = turn(sub(*v, c));
            *v = std::array::from_fn(|i| to.0[i] + q[i] * size);
        });
        p.nrm.iter_mut().for_each(|v| *v = normalize(turn(*v)));
        p.opens = Some(s.piece.clone());
    }
    told.steering = Some(way);
    told
}

/// The model's own wheel, for the Wheel Editor: a left one with its brakes and all, its face at the low end of its axle.
pub(super) fn wheel(parts: &[Part], wheels: &[Wheel; 4]) -> Option<Vec<Group>> {
    // the left ones first, the front one of them
    let mut at: Vec<&Wheel> = wheels.iter().collect();
    at.sort_by(|a, b| (a.centre[0] > 0.0).cmp(&(b.centre[0] > 0.0)).then(b.centre[1].total_cmp(&a.centre[1])));
    at.into_iter().find_map(|w| {
        let side = if w.centre[0] > 0.0 { -1.0 } else { 1.0 };
        let mut groups: BTreeMap<String, Group> = BTreeMap::new();
        let mut put: HashMap<(usize, u32), u32> = HashMap::new();
        for (k, p) in parts.iter().enumerate().filter(|(_, p)| p.kind == Kind::Wheel && !matches!(p.tag, Some(Tag::Upgrade(..)))) {
            let near = |i: &u32| {
                let d = sub(p.pos[*i as usize], w.centre);
                d[0].abs() < 0.9 * w.radius && d[1].hypot(d[2]) < 1.12 * w.radius
            };
            for t in p.idx.chunks_exact(3).filter(|t| t.iter().all(near)) {
                let name = if named(p, "tyre") || named(p, "tire") { format!("Tyre {}", p.material) } else { p.material.clone() };
                let g = groups.entry(name.clone()).or_insert_with(|| Group::new("WheelLF".into(), Some(name), p.colour.map_or([0.6, 0.6, 0.6, 1.0], |c| c.0)));
                for &i in t {
                    let v = *put.entry((k, i)).or_insert_with(|| {
                        let (d, n) = (sub(p.pos[i as usize], w.centre), p.nrm[i as usize]);
                        g.pos.push([d[0] * side, d[1] * side, d[2]]);
                        g.nrm.push([n[0] * side, n[1] * side, n[2]]);
                        g.pos.len() as u32 - 1
                    });
                    g.idx.push(v);
                }
            }
        }
        // a whole one: as round as it should be, and more than a disc
        let b = bbox(groups.values().flat_map(|g| &g.pos))?;
        let (long, high) = (b.1[1] - b.0[1], b.1[2] - b.0[2]);
        let many = groups.values().map(|g| g.idx.len() / 3).sum::<usize>();
        (many > 200 && long > 1.5 * w.radius && (0.85..1.18).contains(&(long / high.max(1e-6)))).then(|| groups.into_values().collect())
    })
}

pub(super) fn told(d: &Driver, wheel: Option<&std::path::Path>) -> Value {
    json!({ "seats": d.seats, "ahead": d.ahead, "steering": d.steering, "wheel": wheel })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, kind: Kind, pos: Vec<V3>, idx: Vec<u32>) -> Part {
        Part { name: name.into(), kind, material: "Plastic".into(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
    }

    /// A ring of radius `r` about `c` whose axle leans by `lean` from the car's length, with a hub behind it.
    fn steering(c: V3, r: f32, lean: f32) -> (Vec<V3>, V3) {
        let n = [0.0, lean.cos(), -lean.sin()];
        let v = [0.0, lean.sin(), lean.cos()];
        let mut ps: Vec<V3> = (0..64).map(|i| i as f32 / 64.0 * std::f32::consts::TAU).map(|a| std::array::from_fn(|k| c[k] + [1.0, 0.0, 0.0][k] * r * a.cos() + v[k] * r * a.sin())).collect();
        ps.extend((0..8).map(|i| std::array::from_fn(|k| c[k] + n[k] * 0.05 * i as f32 / 8.0)));
        (ps, n)
    }

    #[test]
    fn a_steering_wheel_goes_to_the_hands() {
        let (theirs, axle) = steering([-0.36, 0.5, 0.2], 0.18, 0.43);
        let donor = Steering { piece: "steeringwheel".into(), world: [[1.0, 0.0, 0.0, 0.0], [axle[0], axle[1], axle[2], 0.0], [0.0, 0.0, 1.0, 0.0], [-0.36, 0.5, 0.2, 1.0]], corners: theirs.clone() };
        let (ours, _) = steering([-0.40, 0.41, 0.26], 0.2, 0.25);
        let n = ours.len() as u32;
        let mut parts = vec![part("SteeringWheel | | |", Kind::Other, ours.clone(), (0..n / 3 * 3).collect()), part("Body | | |", Kind::Other, ours, (0..3).collect())];
        let was = parts[1].pos.clone();
        let told = fit(&mut parts, Some(&donor), None);
        assert!((told.steering.unwrap() - 0.115).abs() < 0.01, "{told:?}");
        // across and up it goes to the donor's, along the car the driver comes to it
        assert!((told.ahead + 0.09).abs() < 0.005, "{told:?}");
        let off = parts[0].pos[..64].iter().zip(&theirs).map(|(a, b)| [a[0], a[1] - told.ahead, a[2]].iter().zip(b).map(|(a, b)| (a - b).powi(2)).sum::<f32>().sqrt()).fold(0.0, f32::max);
        assert!(off < 0.004, "{off}");
        assert_eq!((parts[0].opens.as_deref(), parts[1].opens.is_none(), &parts[1].pos), (Some("steeringwheel"), true, &was));
        // one that is somewhere else stays there
        let (far, _) = steering([-0.36, 1.2, 0.2], 0.2, 0.43);
        let mut parts = vec![part("SteeringWheel | | |", Kind::Other, far.clone(), (0..9).collect())];
        assert!(fit(&mut parts, Some(&donor), None).steering.is_none() && parts[0].pos == far);
    }

    #[test]
    fn seats_go_behind_the_driver() {
        let rest = |y: f32| vec![[-0.7, y, 0.0], [0.7, y, 0.0], [0.7, y, 1.2], [-0.7, y, 1.2]];
        let idx = vec![0, 1, 2, 0, 2, 3];
        let (seat, own) = ([-0.4, 0.0, 0.3], -0.12);
        let mut parts = vec![part("SeatFront | | |", Kind::Other, rest(-0.02), idx.clone()), part("Body | | |", Kind::Other, rest(0.05), idx.clone())];
        // without a steering wheel to go by the driver goes to the seat
        let told = fit(&mut parts, None, Some((seat, own)));
        assert!((told.ahead - 0.1).abs() < 1e-4 && told.seats == 0.0 && parts[0].pos[0][1] == -0.02 && parts[1].pos[0][1] == 0.05, "{told:?}");
        // with one the seat goes behind the driver
        let (ring, _) = steering([-0.36, 0.5, 0.2], 0.18, 0.43);
        let donor = Steering { piece: "steeringwheel".into(), world: [[1.0, 0.0, 0.0, 0.0], [0.0, 0.91, -0.42, 0.0], [0.0, 0.0, 1.0, 0.0], [-0.36, 0.5, 0.2, 1.0]], corners: ring.clone() };
        let mut parts = vec![part("SeatFront | | |", Kind::Other, rest(-0.02), idx.clone()), part("SteeringWheel | | |", Kind::Other, ring, (0..9).collect())];
        let told = fit(&mut parts, Some(&donor), Some((seat, own)));
        assert!(told.ahead == 0.0 && (told.seats + 0.1).abs() < 1e-4 && (parts[0].pos[0][1] - own).abs() < 1e-4, "{told:?}");
        let mut parts = vec![part("SeatFront | | |", Kind::Other, rest(-0.12), idx)];
        assert_eq!(fit(&mut parts, None, Some((seat, own))).seats, 0.0);
    }

    #[test]
    fn a_model_gives_its_own_wheel() {
        let mut parts = Vec::new();
        for (x, y) in [(-0.8, 1.3), (0.8, 1.3), (-0.8, -1.3), (0.8, -1.3)] {
            let pos: Vec<V3> = (0..128).flat_map(|i| {
                let a = i as f32 / 128.0 * std::f32::consts::TAU;
                [[x - 0.1, y + 0.33 * a.cos(), 0.33 + 0.33 * a.sin()], [x + 0.1, y + 0.33 * a.cos(), 0.33 + 0.33 * a.sin()]]
            }).collect();
            let idx = (0..128u32).flat_map(|i| { let (a, b) = (2 * i, 2 * ((i + 1) % 128)); [a, a + 1, b, b, a + 1, b + 1] }).collect();
            parts.push(part("Wheel | | |", Kind::Wheel, pos, idx));
        }
        let at = |x: f32, y: f32| Wheel { centre: [x, y, 0.33], radius: 0.33 };
        let g = wheel(&parts, &[at(-0.8, 1.3), at(0.8, 1.3), at(-0.8, -1.3), at(0.8, -1.3)]).unwrap();
        assert_eq!((g.len(), g[0].idx.len() / 3, g[0].pos.len()), (1, 256, 256));
        let b = bbox(g[0].pos.iter()).unwrap();
        assert!((b.0[0] + 0.1).abs() < 1e-4 && (b.1[2] - 0.33).abs() < 1e-3);
        assert!(wheel(&parts[..0], &[at(-0.8, 1.3), at(0.8, 1.3), at(-0.8, -1.3), at(0.8, -1.3)]).is_none());
    }
}
