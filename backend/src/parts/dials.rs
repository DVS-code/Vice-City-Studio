//! Working gauges: the dials of a new dashboard put where the game draws the vehicle's own.
//!
//! A vehicle has two sheets for its gauges, both on the shader `DIALS` and up close only: one with the faces printed on
//! it, and just in front of it one with the stand-in picture `LIVE`, into which the game draws the moving needles. They
//! share their UVs, so that a needle falls on its face. A new part with the look `gauges` says where its gauges are (its
//! UVs say which each is, `Kind`); here they are cut out of the vehicle's own picture and put there, on both sheets.

use super::*;

/// The look of a part that only says where the gauges are.
pub(super) const GAUGES: &str = "gauges";
/// The shader of both sheets.
const DIALS: u32 = 0x5a69_3bbe;
/// The picture the game draws the needles into.
const LIVE: u64 = 0xa800_afcc_f01a_a36b;
/// How far in front of the faces the needles are, in metres (the game's: 1 to 1.5 mm).
const APART: f32 = 0.0012;
/// The corners of a round dial.
const ROUND: usize = 40;

/// What a gauge of a part shows: its UVs are from `2 * kind` to `2 * kind + 1` across and from 0 (top) to 1 down.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub(crate) enum Kind {
    Speed,
    Revs,
    Fuel,
    Heat,
    /// a screen with all of them
    Whole,
}

impl Kind {
    const ALL: [Kind; 5] = [Kind::Speed, Kind::Revs, Kind::Fuel, Kind::Heat, Kind::Whole];
    pub(crate) fn u(self) -> f32 {
        2.0 * self as usize as f32
    }
    fn of(u: f32) -> Option<Kind> {
        let k = (u / 2.0).floor();
        (k >= 0.0 && u - 2.0 * k <= 1.01).then(|| Kind::ALL.get(k as usize).copied())?
    }
}

/// Where a round dial is on its picture: the UV of its middle and its radius (0: there is none).
type Dial = [f32; 3];
const NONE: Dial = [0.0; 3];

/// The dials of one kind of dashboard on a picture (a picture can have several, one above the other).
struct Style {
    speed: Dial,
    revs: Dial,
    fuel: Dial,
    heat: Dial,
    /// the middle and the size of a screen with all of it
    whole: Option<[f32; 4]>,
}

const fn round(speed: Dial, revs: Dial, fuel: Dial, heat: Dial) -> Style {
    Style { speed, revs, fuel, heat, whole: None }
}
const fn screen(whole: [f32; 4], speed: Dial, revs: Dial, fuel: Dial, heat: Dial) -> Style {
    Style { speed, revs, fuel, heat, whole: Some(whole) }
}

/// The pictures with faces, and where each dial is: as the game's vehicles have it in their own UVs.
const SHEETS: &[(u64, &[Style])] = &[
    (
        0x39a1_bf42_2390_2dc0,
        &[
            round([0.165, 0.187, 0.163], [0.498, 0.187, 0.164], [0.865, 0.073, 0.066], [0.732, 0.073, 0.066]),
            round([0.167, 0.515, 0.164], [0.498, 0.515, 0.164], [0.951, 0.540, 0.050], [0.911, 0.403, 0.050]),
            round([0.170, 0.834, 0.164], [0.503, 0.834, 0.164], NONE, NONE),
        ],
    ),
    (0x9ed2_618d_dbdc_1571, &[round([0.166, 0.511, 0.163], [0.500, 0.511, 0.163], [0.867, 0.401, 0.066], [0.733, 0.401, 0.066])]),
    (0x2a05_7af0_285a_8fbe, &[round([0.166, 0.511, 0.163], [0.500, 0.511, 0.163], [0.867, 0.401, 0.066], [0.733, 0.401, 0.066])]),
    (0x2c38_d4c6_2936_7649, &[round([0.167, 0.503, 0.164], [0.500, 0.503, 0.164], [0.733, 0.401, 0.066], [0.867, 0.401, 0.066])]),
    (0x52df_cfd1_5ba5_1afe, &[round([0.142, 0.139, 0.134], [0.410, 0.139, 0.134], [0.792, 0.089, 0.082], [0.626, 0.089, 0.082])]),
    (0xbe13_fa1e_d9b9_e90d, &[round([0.246, 0.757, 0.243], [0.251, 0.257, 0.244], NONE, NONE)]),
    (0x0f25_be4e_ef27_6b7e, &[round([0.167, 0.501, 0.166], [0.500, 0.501, 0.155], NONE, NONE)]),
    (0x1dba_a976_be27_5edb, &[round([0.166, 0.522, 0.164], [0.501, 0.525, 0.164], NONE, NONE)]),
    (0xa194_a0b0_8510_0b99, &[round([0.167, 0.513, 0.160], [0.500, 0.513, 0.160], NONE, NONE)]),
    (0xc9cb_0525_727c_8106, &[round([0.167, 0.182, 0.164], [0.500, 0.180, 0.164], NONE, NONE)]),
    (0xd000_dfb1_5acf_428a, &[round([0.167, 0.183, 0.164], [0.500, 0.180, 0.164], NONE, NONE)]),
    (0x94e6_7614_7e5f_e739, &[screen([0.500, 0.166, 0.990, 0.326], [0.219, 0.167, 0.162], [0.791, 0.167, 0.162], NONE, NONE)]),
    (0x198a_e605_b7a6_ac2d, &[screen([0.500, 0.173, 0.983, 0.345], [0.182, 0.187, 0.160], [0.818, 0.187, 0.160], NONE, NONE)]),
    (0x8954_c2d0_8f14_bf12, &[screen([0.500, 0.173, 0.990, 0.345], [0.182, 0.187, 0.160], [0.818, 0.187, 0.160], NONE, NONE)]),
    (0x9298_c786_ecaf_1aa2, &[screen([0.500, 0.160, 0.990, 0.326], NONE, NONE, NONE, NONE)]),
    (0xa636_be23_9578_1aba, &[screen([0.500, 0.168, 0.990, 0.330], NONE, NONE, NONE, NONE)]),
    (0x0518_afb0_ba11_edbb, &[screen([0.500, 0.176, 0.990, 0.326], NONE, NONE, NONE, NONE)]),
    (0x8e9c_b150_91a4_ff36, &[screen([0.497, 0.185, 0.941, 0.365], NONE, NONE, NONE, NONE)]),
    (0x0328_9339_3165_908b, &[screen([0.500, 0.170, 0.990, 0.336], NONE, NONE, NONE, NONE)]),
];

/// Where a vehicle's gauges are drawn, read before any edit.
pub(super) struct Dials {
    /// the sheet with the faces and the one with the needles: a geometry, as the vehicle has it
    print: (usize, Mesh),
    live: (usize, Mesh),
    style: &'static Style,
}

/// A gauge's place: the middle, and from there to its right edge and to its lower edge.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    mid: [f32; 3],
    right: [f32; 3],
    down: [f32; 3],
}

fn plus(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + b[i] * k)
}
fn length(a: [f32; 3]) -> f32 {
    ms::dot(a, a).sqrt()
}

impl Place {
    /// A part of it: its middle and half its size, in halves of this one's width and height.
    fn part(&self, x: f32, y: f32, w: f32, h: f32) -> Place {
        Place { mid: plus(plus(self.mid, self.right, x), self.down, y), right: self.right.map(|v| v * w), down: self.down.map(|v| v * h) }
    }
    /// The direction it is seen from.
    fn normal(&self) -> [f32; 3] {
        ms::unit(ms::cross(self.down, self.right))
    }
    /// The largest of `aspect` (width by height) that fits.
    fn fit(&self, aspect: f32) -> Place {
        let (w, h) = (length(self.right), length(self.down));
        if w > h * aspect { self.part(0.0, 0.0, h * aspect / w, 1.0) } else { self.part(0.0, 0.0, 1.0, w / aspect / h) }
    }
}

/// The places a part's UVs say.
fn places(pos: &[[f32; 3]], uv: &[[f32; 2]], idx: &[u32]) -> Vec<(Kind, Place)> {
    let mut out: Vec<(Kind, Place)> = Vec::new();
    for kind in Kind::ALL {
        // the plane of its largest triangle (by UV) says where the middle and the edges are
        let largest = idx
            .chunks_exact(3)
            .map(|t| [t[0] as usize, t[1] as usize, t[2] as usize])
            .filter(|t| Kind::of((uv[t[0]][0] + uv[t[1]][0] + uv[t[2]][0]) / 3.0) == Some(kind))
            .map(|t| {
                let d = |k: usize| [uv[t[k]][0] - uv[t[0]][0], uv[t[k]][1] - uv[t[0]][1]];
                let (a, b) = (d(1), d(2));
                (a[0] * b[1] - b[0] * a[1], t, a, b)
            })
            .max_by(|x, y| x.0.abs().total_cmp(&y.0.abs()));
        let Some((det, t, a, b)) = largest.filter(|x| x.0.abs() > 1e-7) else { continue };
        let e = |k: usize| -> [f32; 3] { std::array::from_fn(|i| pos[t[k]][i] - pos[t[0]][i]) };
        let (p, q) = (e(1), e(2));
        // what a step of 1 in u and in v is
        let du: [f32; 3] = std::array::from_fn(|i| (p[i] * b[1] - q[i] * a[1]) / det);
        let dv: [f32; 3] = std::array::from_fn(|i| (q[i] * a[0] - p[i] * b[0]) / det);
        let mid = plus(plus(pos[t[0]], du, kind.u() + 0.5 - uv[t[0]][0]), dv, 0.5 - uv[t[0]][1]);
        out.push((kind, Place { mid, right: du.map(|v| v / 2.0), down: dv.map(|v| v / 2.0) }));
    }
    out
}

/// What goes where: cuts from the picture (the UV of the middle, half the width and height; round or not) and their places.
fn cuts(places: &[(Kind, Place)], style: &Style) -> Vec<([f32; 4], bool, Place)> {
    let at = |k: Kind| places.iter().find(|p| p.0 == k).map(|p| p.1);
    let disc = |d: Dial, p: Place| (d[2] > 0.0).then_some(([d[0], d[1], d[2], d[2]], true, p));
    let whole = |w: [f32; 4], p: Place| ([w[0], w[1], w[2] / 2.0, w[3] / 2.0], false, p.fit(w[2] / w[3]));
    let mut out = Vec::new();
    if let Some(p) = at(Kind::Whole) {
        match style.whole {
            Some(w) => out.push(whole(w, p)),
            None => {
                // round dials on a screen: the revs left and the speed right, what is small between them
                let (w, h) = (length(p.right), length(p.down));
                let r = h.min(w / 2.0) * 0.96;
                let side = 1.0 - r / w;
                out.extend(disc(style.revs, p.part(-side, 0.0, r / w, r / h)));
                out.extend(disc(style.speed, p.part(side, 0.0, r / w, r / h)));
                let small = (w - 2.0 * r).min(h / 2.0) * 0.9;
                if small > 0.25 * r {
                    out.extend(disc(style.heat, p.part(0.0, -0.5, small / w, small / h)));
                    out.extend(disc(style.fuel, p.part(0.0, 0.5, small / w, small / h)));
                }
            }
        }
        return out;
    }
    let (speed, revs) = (at(Kind::Speed), at(Kind::Revs));
    if let (Some(w), true) = (style.whole, style.speed[2] == 0.0) {
        // a picture that is one screen: over both dials
        let p = match (speed, revs) {
            (Some(a), Some(b)) => {
                let (l, r) = if ms::dot(std::array::from_fn(|k| b.mid[k] - a.mid[k]), a.right) > 0.0 { (a, b) } else { (b, a) };
                let (from, to) = (plus(l.mid, l.right, -1.0), plus(r.mid, r.right, 1.0));
                let mid: [f32; 3] = std::array::from_fn(|k| (from[k] + to[k]) / 2.0);
                Some(Place { mid, right: std::array::from_fn(|k| (to[k] - from[k]) / 2.0), down: if length(l.down) > length(r.down) { l.down } else { r.down } })
            }
            (a, b) => a.or(b).map(|p| p.part(0.0, 0.0, 2.0, 1.0)),
        };
        out.extend(p.map(|p| whole(w, p)));
        return out;
    }
    for (p, d) in [(speed, style.speed), (revs, style.revs), (at(Kind::Fuel), style.fuel), (at(Kind::Heat), style.heat)] {
        out.extend(p.and_then(|p| disc(d, p)));
    }
    out
}

/// Where the gauges of a vehicle are drawn; None: not as most vehicles' are, or not at this distance.
pub(super) fn of(geoms: &[(usize, u32)], meshes: &HashMap<usize, Mesh>, skins: &HashMap<usize, Skin>) -> Option<Dials> {
    let with = |is: &dyn Fn(u64) -> bool| {
        let g = geoms.iter().filter(|g| g.1 == DIALS && skins.get(&g.0).is_some_and(|s| is(s.0)) && !meshes[&g.0].idx.is_empty()).max_by_key(|g| meshes[&g.0].idx.len())?;
        Some((g.0, meshes[&g.0].clone()))
    };
    let live = with(&|s| s == LIVE)?;
    let print = with(&|s| SHEETS.iter().any(|x| x.0 == s))?;
    let styles = SHEETS.iter().find(|x| x.0 == skins[&print.0].0)?.1;
    // the dashboard whose dials the vehicle has itself: the one its needles' sheet is cut from
    let uv = live.1.uvs()?;
    let off = |s: &Style| {
        let near = |d: Dial| uv.iter().filter(|u| ((u[0] - d[0]).powi(2) + (u[1] - d[1]).powi(2)).sqrt() < d[2] * 1.1).count();
        near(s.speed) + near(s.revs)
    };
    let style = styles.iter().max_by_key(|s| off(s))?;
    Some(Dials { print, live, style })
}

impl Level<'_> {
    /// Puts the gauges a part says onto the sheets the game draws them on. A level without those has none.
    pub(super) fn gauges(&mut self, a: &Add, parts: &[Piece], r: &mut EntryDone) -> Result<()> {
        let Some(d) = self.dials else {
            if self.nearest {
                r.notes.push("this vehicle's own gauges are drawn in another way: the new ones don't work".into());
            }
            return Ok(());
        };
        let t = to_model(&matrix(&a.matrix)?);
        for p in parts {
            let Some(uv) = &p.uv else { continue };
            let pos: Vec<[f32; 3]> = p.pos.iter().map(|v| cc::apply(&t, *v)).collect();
            let cuts = cuts(&places(&pos, uv, &p.idx), d.style);
            for ((g, stock), lift) in [(&d.print, 0.0), (&d.live, APART)] {
                let m = self.meshes.get_mut(g).unwrap();
                let like = stock.idx[0] as usize;
                // the same side of its triangles is the front as on the vehicle's own
                let along = stock.idx.chunks_exact(3).filter(|t| t[0] != t[1] && t[1] != t[2]).map(|t| stock.normal(t[0] as usize).map_or(1.0, |n| ms::dot(across(&stock.pos, t), n))).sum::<f32>();
                let from = m.pos.len();
                for &(cut, round, place) in &cuts {
                    let normal = place.normal();
                    let rim: Vec<[f32; 2]> = if round {
                        (0..ROUND).map(|i| (i as f32 / ROUND as f32 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| [c, s]).collect()
                    } else {
                        vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
                    };
                    if m.pos.len() + rim.len() >= ms::MAX_VERTICES {
                        continue;
                    }
                    let first = m.pos.len() as u32;
                    for q in std::iter::once([0.0, 0.0]).chain(rim.iter().copied()) {
                        let spot = plus(plus(plus(place.mid, place.right, q[0]), place.down, q[1]), normal, lift);
                        let v = m.push_from(stock, like, spot) as usize;
                        m.set_normal(v, normal);
                        m.set_uv(v, [cut[0] + cut[2] * q[0], cut[1] + cut[3] * q[1]], 28..=28);
                        if let Some(b) = m.bone(v) {
                            m.bind(v, b);
                        }
                    }
                    let n = rim.len() as u32;
                    for i in 0..n {
                        let (b, c) = (first + 1 + i, first + 1 + (i + 1) % n);
                        let mut t = [first, b, c];
                        if ms::dot(across(&m.pos, &t), normal) * along < 0.0 {
                            t.swap(1, 2);
                        }
                        m.idx.extend(t);
                    }
                    r.added += rim.len();
                }
                let end = m.pos.len();
                if end > from {
                    m.remake_tangents(from..end);
                    self.changed.insert(*g);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square part of `kind` at `mid`, `w` by `h`, seen from behind the car (its normal is -y).
    fn square(kind: Kind, mid: [f32; 3], w: f32, h: f32) -> (Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<u32>) {
        let c = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0f32]];
        let pos = c.iter().map(|q| [mid[0] + q[0] * w / 2.0, mid[1], mid[2] - q[1] * h / 2.0]).collect();
        (pos, c.iter().map(|q| [kind.u() + (q[0] + 1.0) / 2.0, (q[1] + 1.0) / 2.0]).collect(), vec![0, 1, 2, 0, 2, 3])
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4)
    }

    #[test]
    fn a_gauges_place_is_told_by_its_uvs() {
        for kind in Kind::ALL {
            let (pos, uv, idx) = square(kind, [-0.4, 0.5, 0.8], 0.08, 0.06);
            let p = places(&pos, &uv, &idx);
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].0, kind);
            assert!(near(p[0].1.mid, [-0.4, 0.5, 0.8]) && near(p[0].1.right, [0.04, 0.0, 0.0]) && near(p[0].1.down, [0.0, 0.0, -0.03]));
            // seen by the driver, who sits behind it
            assert!(near(p[0].1.normal(), [0.0, -1.0, 0.0]));
        }
    }

    #[test]
    fn round_gauges_take_their_dials() {
        let style = &SHEETS[1].1[0];
        let p = |k, x: f32| (k, places_of(k, x));
        fn places_of(k: Kind, x: f32) -> Place {
            let (pos, uv, idx) = square(k, [x, 0.5, 0.8], 0.07, 0.07);
            places(&pos, &uv, &idx)[0].1
        }
        let c = cuts(&[p(Kind::Speed, -0.45), p(Kind::Revs, -0.36)], style);
        assert_eq!(c.len(), 2);
        assert!(c.iter().all(|c| c.1));
        assert_eq!(c[0].0[..2], style.speed[..2]);
        assert!(near(c[0].2.mid, [-0.45, 0.5, 0.8]));
        // a screen's picture goes over both
        let c = cuts(&[p(Kind::Speed, -0.45), p(Kind::Revs, -0.36)], &SHEETS.iter().find(|s| s.0 == 0x9298_c786_ecaf_1aa2).unwrap().1[0]);
        assert_eq!(c.len(), 1);
        assert!(!c[0].1 && near(c[0].2.mid, [-0.405, 0.5, 0.8]));
        assert!(length(c[0].2.right) <= 0.0801 && length(c[0].2.down) <= 0.0351);
    }

    #[test]
    fn a_screen_shows_round_dials_side_by_side() {
        let (pos, uv, idx) = square(Kind::Whole, [-0.4, 0.5, 0.8], 0.27, 0.09);
        let c = cuts(&places(&pos, &uv, &idx), &SHEETS[1].1[0]);
        assert_eq!(c.len(), 4);
        let x = |i: usize| c[i].2.mid[0];
        assert!(x(0) < -0.45 && x(1) > -0.35, "the revs are left, the speed right");
        // round, and apart
        assert!(c.iter().all(|c| (length(c.2.right) - length(c.2.down)).abs() < 1e-4));
        assert!(x(1) - x(0) > 2.0 * length(c[0].2.right));
        assert!(length(c[2].2.right) + length(c[0].2.right) < x(2) - x(0));
        // a screen's picture fills it
        let c = cuts(&places(&pos, &uv, &idx), &SHEETS.iter().find(|s| s.0 == 0x94e6_7614_7e5f_e739).unwrap().1[0]);
        assert_eq!(c.len(), 1);
        assert!(length(c[0].2.right) > 0.13);
    }
}
