//! Where a Forza car's gauges are: the pivots of its needles, with the faces around them, or the screen that shows them.
//!
//! Forza turns the needles of `boneSpeed`, `boneTach`, `boneFuel` and `boneTemp` and draws on the meshes whose material
//! is `digitalscreen`. The game has gauges of its own (parts/dials.rs), so all that goes into the glTF is a flat part
//! with the look "Gauges" a little in front of the faces, whose UVs say what is where.

use super::*;
use crate::parts::Gauge;

type Triangle = [[f32; 3]; 3];

/// What a car has of gauges, in its own space: y up, the front towards z, the left at negative x.
#[derive(Default)]
pub(super) struct Cluster {
    /// the needles: what each shows, where it turns, and which way it is seen from
    pivots: Vec<(Gauge, [f32; 3], [f32; 3])>,
    faces: Vec<Triangle>,
    screens: Vec<Triangle>,
    /// what else there is to see of the cluster
    solid: Vec<Triangle>,
    /// where the steering wheel is across the car, to tell the driver's screen from the others
    wheel: Option<f32>,
}

/// A gauge: what it shows, its middle, the ways to the right and up, and half its width and height.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spot {
    pub kind: Gauge,
    pub mid: [f32; 3],
    pub right: [f32; 3],
    pub up: [f32; 3],
    pub half: [f32; 2],
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// What is seen from `to`: the ways to the right and up, upright on the car.
fn upright(to: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let up = normalize(std::array::from_fn(|k| [0.0, 1.0, 0.0][k] - to[k] * to[1]));
    // the driver looks along -to, towards the front (z): the right is x
    let right = cross(up, to);
    (if right[0] < 0.0 { right.map(|v| -v) } else { right }, up)
}

/// A box on a plane, with how far it comes out of it.
#[derive(Clone, Copy)]
struct Flat {
    lo: [f32; 2],
    hi: [f32; 2],
    area: f32,
}

impl Flat {
    fn size(&self) -> [f32; 2] {
        [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1]]
    }
    fn mid(&self) -> [f32; 2] {
        [(self.hi[0] + self.lo[0]) / 2.0, (self.hi[1] + self.lo[1]) / 2.0]
    }
    fn holds(&self, p: [f32; 2]) -> bool {
        (0..2).all(|k| p[k] > self.lo[k] && p[k] < self.hi[k])
    }
}

/// The triangles that hang together, by the places of their corners.
fn islands(tris: &[Triangle]) -> Vec<Vec<usize>> {
    let key = |p: [f32; 3]| p.map(|v| (v * 1e4).round() as i32);
    let mut number: HashMap<[i32; 3], usize> = HashMap::new();
    let mut up: Vec<usize> = Vec::new();
    fn top(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let of: Vec<[usize; 3]> = tris
        .iter()
        .map(|t| {
            t.map(|p| {
                *number.entry(key(p)).or_insert_with(|| {
                    up.push(up.len());
                    up.len() - 1
                })
            })
        })
        .collect();
    for t in &of {
        let a = top(&mut up, t[0]);
        for &v in &t[1..] {
            let b = top(&mut up, v);
            up[b] = a;
        }
    }
    let mut out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, t) in of.iter().enumerate() {
        out.entry(top(&mut up, t[0])).or_default().push(i);
    }
    out.into_values().collect()
}

impl Cluster {
    /// The same on the other side of the car (the dials themselves are not mirrored: they stay upright and readable).
    pub(super) fn swap_sides(&mut self) {
        let turn = |p: &mut [f32; 3]| p[0] = -p[0];
        for (_, at, to) in &mut self.pivots {
            turn(at);
            turn(to);
        }
        self.faces.iter_mut().chain(&mut self.screens).chain(&mut self.solid).flatten().for_each(turn);
        self.wheel = self.wheel.map(|x| -x);
    }

    /// Adds what one model has of them.
    pub(super) fn read(&mut self, bytes: &[u8], model: &Model, level: u16, assembly: &str) -> Result<()> {
        let blobs = bundle(bytes)?;
        let bones = blobs.iter().find(|b| &b.tag == b"Skel").map(skeleton).transpose()?.unwrap_or_default();
        if let Some(b) = bones.iter().find(|b| b.0.eq_ignore_ascii_case("boneSteeringWheelSpindle")) {
            self.wheel = Some(mul(&model.matrix, &b.2)[3][0]);
        }
        for (name, _, own) in &bones {
            let kind = match name.to_lowercase().as_str() {
                "bonespeed" => Gauge::Speed,
                "bonetach" => Gauge::Revs,
                "bonefuel" => Gauge::Fuel,
                "bonetemp" => Gauge::Heat,
                _ => continue,
            };
            let m = mul(&model.matrix, own);
            // its axis is the one that points along the car: which of the three it is differs from car to car
            let Some(to) = (0..3).map(|r| normalize([m[r][0], m[r][1], m[r][2]])).max_by(|a, b| a[2].abs().total_cmp(&b[2].abs())) else { continue };
            let to = if to[2] > 0.0 { to.map(|v| -v) } else { to };
            if to[2] < -0.5 && to.iter().all(|v| v.is_finite()) && !self.pivots.iter().any(|p| p.0 == kind) {
                self.pivots.push((kind, [m[3][0], m[3][1], m[3][2]], to));
            }
        }
        let materials = templates(&blobs);
        let meshes: Vec<Mesh> = blobs.iter().filter(|b| &b.tag == b"Mesh").map(Mesh::read).collect::<Result<_>>()?;
        let level = if meshes.iter().any(|m| m.detail & level != 0) { level } else { DETAIL };
        for mesh in &meshes {
            let Some(made_of) = materials.get(&mesh.material) else { continue };
            if mesh.detail & level == 0 || mesh.indices < 3 || mesh.nothing() || made_of.contains("gaugeneedle") {
                continue;
            }
            let to = if made_of.contains("gaugeface") {
                &mut self.faces
            } else if made_of.contains("digitalscreen") {
                &mut self.screens
            } else if look(made_of, mesh.bucket, true, assembly, true, false, &model.path).is_some() {
                &mut self.solid
            } else {
                continue;
            };
            let m = mul(&model.matrix, usize::try_from(mesh.bone).ok().and_then(|i| bones.get(i)).map_or(&IDENTITY, |b| &b.2));
            let shape = triangles(mesh, &blobs)?;
            to.extend(shape.idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| apply(&m, shape.pos[t[k] as usize]))));
        }
        Ok(())
    }

    /// How far in front of `mid` what there is to see inside a gauge comes: the new one has to lie over it.
    fn over(&self, mid: [f32; 3], right: [f32; 3], up: [f32; 3], to: [f32; 3], half: [f32; 2]) -> f32 {
        let (mut most, mut least) = (f32::MIN, f32::MAX);
        for t in self.faces.iter().chain(&self.screens).chain(&self.solid) {
            let c: [f32; 3] = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0 - mid[k]);
            let (x, y) = (dot(c, right) / half[0], dot(c, up) / half[1]);
            let d = t.map(|p| dot(sub(p, mid), to)).into_iter().fold(f32::MIN, f32::max);
            // a needle's hub may stand out, and what is farther off is the cowl or the wall behind
            if x * x + y * y < 0.85 && x * x + y * y > 0.06 && (-0.03..0.012).contains(&d) {
                most = most.max(d);
                least = least.min(d);
            }
        }
        if most > f32::MIN { most + 0.0006 } else { 0.0 }
    }

    /// The islands of `tris` as seen from `to`, around `mid`.
    fn flat(tris: &[Triangle], mid: [f32; 3], right: [f32; 3], up: [f32; 3], to: [f32; 3], deep: f32) -> Vec<Flat> {
        islands(tris)
            .into_iter()
            .filter_map(|i| {
                let mut f = Flat { lo: [f32::MAX; 2], hi: [f32::MIN; 2], area: 0.0 };
                let mut depth = 0.0;
                let n = 3 * i.len();
                for t in &i {
                    let t = tris[*t];
                    f.area += dot(cross(sub(t[1], t[0]), sub(t[2], t[0])), to).abs() / 2.0;
                    for p in t {
                        let d = sub(p, mid);
                        depth += dot(d, to) / n as f32;
                        for (k, v) in [dot(d, right), dot(d, up)].into_iter().enumerate() {
                            f.lo[k] = f.lo[k].min(v);
                            f.hi[k] = f.hi[k].max(v);
                        }
                    }
                }
                (depth.abs() < deep && f.area > 1e-5).then_some(f)
            })
            .collect()
    }

    /// The gauges.
    pub(super) fn spots(&self) -> Vec<Spot> {
        let at = |k: Gauge| self.pivots.iter().find(|p| p.0 == k).copied();
        let mut out: Vec<Spot> = Vec::new();
        let length = |a: [f32; 3]| dot(a, a).sqrt();
        let (speed, revs) = (at(Gauge::Speed), at(Gauge::Revs));
        let apart = speed.zip(revs).map(|(a, b)| length(sub(a.1, b.1))).filter(|d| *d > 0.025);
        for p in [speed, revs.filter(|_| apart.is_some() || speed.is_none()), at(Gauge::Fuel), at(Gauge::Heat)].into_iter().flatten() {
            let (kind, pivot, to) = p;
            let (right, up) = upright(to);
            let big = matches!(kind, Gauge::Speed | Gauge::Revs);
            let least = if big { 0.015 } else { 0.006 };
            // its face: the smallest there is around the needle
            let face = Self::flat(&self.faces, pivot, right, up, to, 0.02)
                .into_iter()
                .chain(Self::flat(&self.screens, pivot, right, up, to, 0.02))
                .filter(|f| f.holds([0.0; 2]) && f.size().iter().all(|s| *s > 2.0 * least))
                .min_by(|a, b| (a.size()[0] * a.size()[1]).total_cmp(&(b.size()[0] * b.size()[1])));
            let mut mid = pivot;
            let mut r = if big { apart.map_or(0.038, |d| d * 0.48) } else { 0.014 };
            if let Some(f) = face {
                let s = f.size();
                let half = s[0].min(s[1]) / 2.0;
                if s[0].max(s[1]) < 1.6 * s[0].min(s[1]) {
                    // a face of its own
                    let m = f.mid();
                    mid = std::array::from_fn(|k| pivot[k] + right[k] * m[0] + up[k] * m[1]);
                    r = half;
                } else {
                    r = r.min(half);
                }
            }
            let r = if big { r.clamp(0.018, 0.062) } else { r.clamp(0.008, 0.026) };
            out.push(Spot { kind, mid, right, up, half: [r, r] });
        }
        // none over another
        if let [a, b, ..] = &mut out[..]
            && a.kind == Gauge::Speed
            && b.kind == Gauge::Revs
        {
            let (d, r) = (length(sub(a.mid, b.mid)), a.half[0] + b.half[0]);
            if r > d {
                a.half = a.half.map(|v| v * 0.98 * d / r);
                b.half = b.half.map(|v| v * 0.98 * d / r);
            }
        }
        let big: Vec<Spot> = out.iter().filter(|s| matches!(s.kind, Gauge::Speed | Gauge::Revs)).copied().collect();
        out.retain_mut(|s| {
            if matches!(s.kind, Gauge::Speed | Gauge::Revs) {
                return true;
            }
            let room = big.iter().map(|b| length(sub(b.mid, s.mid)) - b.half[0]).fold(f32::MAX, f32::min);
            s.half = s.half.map(|v| v.min(room));
            s.half[0] >= 0.008
        });
        if let [a, b] = &mut out.iter_mut().filter(|s| matches!(s.kind, Gauge::Fuel | Gauge::Heat)).collect::<Vec<_>>()[..] {
            let d = length(sub(a.mid, b.mid));
            let r = a.half[0].min(b.half[0]).min(d * 0.49);
            (a.half, b.half) = ([r, r], [r, r]);
        }
        out.retain(|s| s.half[0] >= 0.006);

        // without needles: the driver's screen
        if speed.is_none()
            && let Some(s) = self.screen(&out)
        {
            if revs.is_none() {
                out = vec![s];
            } else {
                // beside a rev counter it shows the speed
                let r = s.half[0].min(s.half[1]).min(0.05);
                if r > 0.015 {
                    out.push(Spot { kind: Gauge::Speed, half: [r, r], ..s });
                }
            }
        }
        // over what is there
        for s in &mut out {
            let to = normalize(cross(s.right, s.up).map(|v| if cross(s.right, s.up)[2] > 0.0 { -v } else { v }));
            let lift = self.over(s.mid, s.right, s.up, to, s.half);
            s.mid = std::array::from_fn(|k| s.mid[k] + to[k] * lift);
        }
        out
    }

    /// The screen in front of the driver that none of `taken` is on.
    fn screen(&self, taken: &[Spot]) -> Option<Spot> {
        let length = |a: [f32; 3]| dot(a, a).sqrt();
        let mut best: Option<(f32, Spot)> = None;
        for i in islands(&self.screens) {
            let tris: Vec<Triangle> = i.iter().map(|&t| self.screens[t]).collect();
            // which way it looks, whatever way round its triangles are
            let mut to = [0.0f32; 3];
            let mut area = 0.0;
            for t in &tris {
                let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                let n = if n[2] > 0.0 { n.map(|v| -v) } else { n };
                area += length(n) / 2.0;
                to = std::array::from_fn(|k| to[k] + n[k]);
            }
            if length(to) < 1e-9 {
                continue;
            }
            let to = normalize(to);
            if to[2] > -0.6 {
                continue;
            }
            let (right, up) = upright(to);
            let b = bbox(tris.iter().flatten())?;
            let mid: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
            let Some(f) = Self::flat(&tris, mid, right, up, to, 1.0).first().copied() else { continue };
            let (s, m) = (f.size(), f.mid());
            let depth = tris.iter().flatten().map(|p| dot(sub(*p, mid), to)).sum::<f32>() / (3 * tris.len()) as f32;
            let mid: [f32; 3] = std::array::from_fn(|k| mid[k] + right[k] * m[0] + up[k] * m[1] + to[k] * depth);
            // as wide and high as a cluster is, in front of the wheel
            let off = self.wheel.map_or(0.0, |x| (mid[0] - x).abs());
            if s[0] < 0.05 || s[1] < 0.025 || off > 0.2 || taken.iter().any(|t| length(sub(t.mid, mid)) < t.half[0] + s[1] / 2.0) {
                continue;
            }
            let score = area * (1.0 - 3.0 * off);
            if best.as_ref().is_none_or(|b| score > b.0) {
                let half = [(s[0] / 2.0).min(0.2), (s[1] / 2.0).min(0.09)];
                best = Some((score, Spot { kind: Gauge::Whole, mid, right, up, half }));
            }
        }
        best.map(|b| b.1)
    }
}

/// The gauges as one flat part.
pub(super) fn part(spots: &[Spot]) -> Shape {
    const EDGE: usize = 32;
    let mut s = Shape::default();
    for p in spots {
        let round = p.kind != Gauge::Whole;
        let rim: Vec<[f32; 2]> = if round {
            (0..EDGE).map(|i| (i as f32 / EDGE as f32 * std::f32::consts::TAU).sin_cos()).map(|(a, b)| [b, a]).collect()
        } else {
            vec![[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
        };
        let n = cross(p.right, p.up);
        let n = if n[2] > 0.0 { n.map(|v| -v) } else { n };
        let first = s.pos.len() as u32;
        for q in std::iter::once([0.0, 0.0]).chain(rim.iter().copied()) {
            s.pos.push(std::array::from_fn(|k| p.mid[k] + p.right[k] * q[0] * p.half[0] + p.up[k] * q[1] * p.half[1]));
            s.nrm.push(n);
            s.uv.push([p.kind.u() + (q[0] + 1.0) / 2.0, (1.0 - q[1]) / 2.0]);
            s.pic.push(0);
        }
        let n = rim.len() as u32;
        s.idx.extend((0..n).flat_map(|i| [first, first + 1 + i, first + 1 + (i + 1) % n]));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A disc of `r` at `mid` that looks at the driver.
    fn disc(mid: [f32; 3], r: f32) -> Vec<Triangle> {
        let p = |i: usize| -> [f32; 3] {
            let (s, c) = (i as f32 / 24.0 * std::f32::consts::TAU).sin_cos();
            [mid[0] + c * r, mid[1] + s * r, mid[2]]
        };
        (0..24).map(|i| [mid, p(i), p(i + 1)]).collect()
    }
    const TO: [f32; 3] = [0.0, 0.0, -1.0];

    #[test]
    fn gauges_are_as_large_as_their_faces() {
        let mut c = Cluster { pivots: vec![(Gauge::Speed, [-0.45, 0.77, 0.47], TO), (Gauge::Revs, [-0.36, 0.77, 0.47], TO), (Gauge::Fuel, [-0.29, 0.75, 0.47], TO)], ..Default::default() };
        c.faces.extend(disc([-0.45, 0.77, 0.473], 0.03));
        c.faces.extend(disc([-0.36, 0.77, 0.473], 0.035));
        c.faces.extend(disc([-0.29, 0.75, 0.473], 0.012));
        let s = c.spots();
        assert_eq!(s.iter().map(|s| s.kind).collect::<Vec<_>>(), [Gauge::Speed, Gauge::Revs, Gauge::Fuel]);
        for (s, r) in s.iter().zip([0.03, 0.035, 0.012]) {
            assert!((s.half[0] - r).abs() < 1e-3, "{s:?}");
            // just in front of its face, towards the driver
            assert!(s.mid[2] < 0.473 && s.mid[2] > 0.471, "{s:?}");
            assert!(s.right[0] > 0.99 && s.up[1] > 0.99);
        }
        let p = part(&s);
        assert!(p.nrm.iter().all(|n| n[2] < -0.99));
        // what is right in the car is right on its picture, what is up is at its top
        let right = (0..p.pos.len()).filter(|&i| p.uv[i][0] < 1.5).max_by(|&a, &b| p.pos[a][0].total_cmp(&p.pos[b][0])).unwrap();
        assert!(p.uv[right][0] > 0.99);
        let top = (0..p.pos.len()).filter(|&i| p.uv[i][0] < 1.5).max_by(|&a, &b| p.pos[a][1].total_cmp(&p.pos[b][1])).unwrap();
        assert!(p.uv[top][1] < 0.01);
    }

    #[test]
    fn gauges_moved_to_the_other_side_stay_readable() {
        let mut c = Cluster { pivots: vec![(Gauge::Speed, [0.45, 0.77, 0.47], normalize([0.1, 0.2, -1.0]))], wheel: Some(0.4), ..Default::default() };
        c.faces.extend(disc([0.45, 0.77, 0.473], 0.03));
        c.swap_sides();
        let s = c.spots();
        assert!((s[0].mid[0] + 0.45).abs() < 0.01 && s[0].right[0] > 0.9 && s[0].up[1] > 0.9, "{s:?}");
        assert_eq!(c.wheel, Some(-0.4));
        let p = part(&s);
        let right = (0..p.pos.len()).max_by(|&a, &b| p.pos[a][0].total_cmp(&p.pos[b][0])).unwrap();
        assert!(p.uv[right][0] > 0.99);
    }

    #[test]
    fn a_car_without_needles_has_them_on_the_drivers_screen() {
        let quad = |x: f32, y: f32, w: f32, h: f32| {
            let c = |a: f32, b: f32| [x + a * w / 2.0, y + b * h / 2.0, 0.5];
            vec![[c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0)], [c(-1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)]]
        };
        let mut c = Cluster { wheel: Some(-0.37), ..Default::default() };
        c.screens.extend(quad(-0.36, 0.8, 0.26, 0.1));
        // the radio's is larger, and not the driver's
        c.screens.extend(quad(0.05, 0.75, 0.3, 0.18));
        let s = c.spots();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].kind, Gauge::Whole);
        assert!((s[0].mid[0] + 0.36).abs() < 1e-3 && (s[0].half[0] - 0.13).abs() < 1e-3 && (s[0].half[1] - 0.05).abs() < 1e-3);
        assert!(Cluster::default().spots().is_empty());
    }

    /// The gauges found in cars (VCS_CARS: zips or folders of them, with `;` between), written to VCS_OUT. Only looks.
    #[test]
    #[ignore = "needs Forza Horizon 6"]
    fn gauges_of_the_cars() {
        use rayon::prelude::*;
        let mut zips: Vec<std::path::PathBuf> = Vec::new();
        for p in std::env::var("VCS_CARS").unwrap().split(';').map(std::path::PathBuf::from) {
            if p.is_dir() {
                zips.extend(std::fs::read_dir(&p).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zip"))));
            } else {
                zips.push(p);
            }
        }
        let one = |path: &std::path::PathBuf| -> Result<Value> {
            let mut car = Car::open(path)?;
            let mut c = Cluster::default();
            for s in car.scene.shown(&car.scene.stock()) {
                let m = &car.scene.models[s.model];
                let Some(entry) = forza_parts::file_of(&m.path).filter(|f| forza_parts::plain(&m.path).contains("gauge") && car.has(f)) else { continue };
                let b = car.read(&entry)?;
                let m = &car.scene.models[s.model];
                c.read(&b, m, s.level, &m.assembly.to_lowercase())?;
            }
            let spots: Vec<Value> = c.spots().iter().map(|s| json!({ "kind": format!("{:?}", s.kind), "at": s.mid, "right": s.right, "up": s.up, "half": s.half })).collect();
            let draw = std::env::var("VCS_SHAPES").is_ok().then(|| json!([c.faces, c.screens, c.solid]));
            Ok(json!({ "car": car.name, "wheel": c.wheel, "pivots": c.pivots.len(), "faces": c.faces.len(), "screens": c.screens.len(), "solid": c.solid.len(), "spots": spots, "draw": draw }))
        };
        let all: Vec<Value> = zips.par_iter().map(|p| one(p).unwrap_or_else(|e| json!({ "car": p.file_stem().map(|s| s.to_string_lossy().into_owned()), "error": format!("{e:#}") }))).collect();
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&all).unwrap()).unwrap();
        println!("{} cars", all.len());
    }
}
