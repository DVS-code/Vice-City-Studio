//! The farthest model of a converted car: one closed skin round all of its parts, thinned as one piece. Each part thinned by itself
//! draws in from its edges, and a car whose doors, sills and wings do shows its insides between them (up to 8 % of what is seen of a
//! converted Wraith; of the stock cars nothing).
//!
//! The car is filled with small cubes: one that no straight look from the side or from above reaches is in it, floor or no floor. The skin
//! of the cubes goes onto the nearest of the car's own surface that faces the same way, and takes what that is made of.
use super::*;

/// The size of the cubes: a gap up to it is closed.
const CELL: f32 = 0.025;
/// How far, in cubes, the skin looks for the surface it is to lie on.
const REACH: i32 = 2;
/// The most triangles a farthest model has: one with more is seen from nearer.
pub(super) const FAR: usize = 10_000;

/// A part's triangles where they are on the car, all of one `label`.
#[derive(Default)]
pub(super) struct Soup {
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub idx: Vec<u32>,
    pub label: Vec<u16>,
}

/// The skin of one label: its corners, their normals, and the triangles over them.
pub(super) struct Skin {
    pub label: u16,
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub idx: Vec<u32>,
}

struct Grid {
    lo: [f32; 3],
    n: [i32; 3],
}

impl Grid {
    fn at(&self, c: [i32; 3]) -> usize {
        ((c[2] * self.n[1] + c[1]) * self.n[0] + c[0]) as usize
    }
    fn holds(&self, c: [i32; 3]) -> bool {
        (0..3).all(|k| (0..self.n[k]).contains(&c[k]))
    }
    fn cell(&self, p: [f32; 3]) -> [i32; 3] {
        std::array::from_fn(|k| ((p[k] - self.lo[k]) / CELL).floor() as i32)
    }
    fn len(&self) -> usize {
        self.n.iter().map(|&n| n as usize).product()
    }
    fn cells(&self) -> impl Iterator<Item = [i32; 3]> + use<> {
        let n = self.n;
        (0..n[2]).flat_map(move |z| (0..n[1]).flat_map(move |y| (0..n[0]).map(move |x| [x, y, z])))
    }
}

const SIDES: [[i32; 3]; 6] = [[-1, 0, 0], [1, 0, 0], [0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1]];

fn plus(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    std::array::from_fn(|k| a[k] + b[k])
}

/// Whether the triangle passes through the cube at `mid` (half its size `h`, and a little over: one that lies between two is in one).
fn touches(mid: [f32; 3], h: f32, t: &[[f32; 3]; 3]) -> bool {
    let q = t.map(|p| sub(p, mid));
    let edges = [sub(q[1], q[0]), sub(q[2], q[1]), sub(q[0], q[2])];
    let apart = |axis: [f32; 3]| {
        let on = q.map(|p| ms::dot(p, axis));
        let r = h * axis.iter().map(|a| a.abs()).sum::<f32>();
        on.iter().all(|&v| v > r) || on.iter().all(|&v| v < -r)
    };
    let units = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    !units.iter().any(|&u| apart(u)) && !apart(ms::cross(edges[0], edges[1])) && !edges.iter().any(|&e| units.iter().any(|&u| apart(ms::cross(e, u))))
}

/// Marks the cubes a look along `d` reaches: every line of cubes from where it enters the grid up to the first that is `full`.
fn look(g: &Grid, d: [f32; 3], full: &[bool], seen: &mut [bool]) {
    let a = (0..3).max_by(|&i, &j| d[i].abs().total_cmp(&d[j].abs())).unwrap();
    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
    let (sb, sc) = (d[b] / d[a].abs(), d[c] / d[a].abs());
    let drift = |s: f32, k: i32| (s * k as f32).round() as i32;
    let (mb, mc) = (drift(sb, g.n[a]), drift(sc, g.n[a]));
    for u in -mb.max(0)..g.n[b] - mb.min(0) {
        for v in -mc.max(0)..g.n[c] - mc.min(0) {
            for k in 0..g.n[a] {
                let mut at = [0; 3];
                (at[a], at[b], at[c]) = (if d[a] > 0.0 { k } else { g.n[a] - 1 - k }, u + drift(sb, k), v + drift(sc, k));
                if !g.holds(at) {
                    continue;
                }
                let i = g.at(at);
                if full[i] {
                    break;
                }
                seen[i] = true;
            }
        }
    }
}

/// One skin round all of `s`, of about `want` triangles; none when there is nothing to go round.
pub(super) fn round(s: &Soup, want: usize) -> Vec<Skin> {
    let Some((lo, hi)) = cc::bbox(s.pos.iter()) else { return Vec::new() };
    let lo = lo.map(|v| v - 3.0 * CELL);
    let g = Grid { lo, n: std::array::from_fn(|k| ((hi[k] - lo[k]) / CELL).ceil() as i32 + 3) };
    if g.len() > 20_000_000 {
        return Vec::new(); // not a car's size
    }
    let tri = |t: usize| -> [[f32; 3]; 3] { std::array::from_fn(|k| s.pos[s.idx[3 * t + k] as usize]) };
    // the cubes the surface passes through
    let mut on: HashMap<usize, Vec<u32>> = HashMap::new();
    let hits: Vec<(usize, u32)> = (0..s.idx.len() / 3)
        .into_par_iter()
        .flat_map_iter(|t| {
            let q = tri(t);
            let b = cc::bbox(q.iter()).unwrap();
            let (a, b) = (g.cell(b.0), g.cell(b.1));
            let mut out = Vec::new();
            for z in a[2]..=b[2] {
                for y in a[1]..=b[1] {
                    for x in a[0]..=b[0] {
                        let c = [x, y, z];
                        if g.holds(c) && touches(std::array::from_fn(|k| g.lo[k] + (c[k] as f32 + 0.5) * CELL), 0.505 * CELL, &q) {
                            out.push((g.at(c), t as u32));
                        }
                    }
                }
            }
            out
        })
        .collect();
    let mut full = vec![false; g.len()];
    for (c, t) in hits {
        full[c] = true;
        on.entry(c).or_default().push(t);
    }
    // from all round, level and from above: never from below, where a model may have no floor
    let ways: Vec<[f32; 3]> = [0.0f32, 0.35, 0.8, 1.2]
        .iter()
        .flat_map(|&up| (0..24).map(move |k| (up, (k as f32 + 0.5 * (up > 0.0) as u8 as f32) * std::f32::consts::TAU / 24.0)))
        .map(|(up, round)| [-round.cos() * up.cos(), -round.sin() * up.cos(), -up.sin()])
        .chain([[0.0, 0.0, -1.0]])
        .collect();
    let mut out = ways
        .par_iter()
        .fold(|| vec![false; g.len()], |mut seen, &d| {
            look(&g, d, &full, &mut seen);
            seen
        })
        .reduce(|| vec![false; g.len()], |mut a, b| {
            a.iter_mut().zip(b).for_each(|(a, b)| *a |= b);
            a
        });
    tidy(&g, &mut out);
    skin(&g, s, &on, &out, want)
}

/// Fills what is only a pinhole or a slit in the cubes, takes off crumbs, and has no two cubes touch along an edge alone: thinning leaves
/// a corner where the skin meets itself as it is.
fn tidy(g: &Grid, out: &mut [bool]) {
    let is_out = |out: &[bool], c: [i32; 3]| !g.holds(c) || out[g.at(c)];
    for _ in 0..3 {
        let fill: Vec<usize> = g.cells().filter(|&c| out[g.at(c)] && SIDES.iter().filter(|&&d| !is_out(out, plus(c, d))).count() >= 5).map(|c| g.at(c)).collect();
        if fill.is_empty() {
            break;
        }
        fill.into_iter().for_each(|i| out[i] = false);
    }
    let mut island = vec![0u32; g.len()];
    let mut sizes = vec![0usize];
    for c in g.cells() {
        if out[g.at(c)] || island[g.at(c)] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        let mut todo = vec![c];
        island[g.at(c)] = id;
        let mut n = 0;
        while let Some(c) = todo.pop() {
            n += 1;
            for d in SIDES {
                let e = plus(c, d);
                if g.holds(e) && !out[g.at(e)] && island[g.at(e)] == 0 {
                    island[g.at(e)] = id;
                    todo.push(e);
                }
            }
        }
        sizes.push(n);
    }
    for (o, &i) in out.iter_mut().zip(&island) {
        *o |= i > 0 && sizes[i as usize] < 40;
    }
    for _ in 0..20 {
        let mut fill = Vec::new();
        for c in g.cells() {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let step = |x: i32, y: i32| {
                    let mut d = [0; 3];
                    (d[a], d[b]) = (x, y);
                    plus(c, d)
                };
                let four = [is_out(out, c), is_out(out, step(1, 0)), is_out(out, step(1, 1)), is_out(out, step(0, 1))];
                match four {
                    [false, true, false, true] => fill.push(step(1, 0)),
                    [true, false, true, false] => fill.push(c),
                    _ => {}
                }
            }
        }
        if fill.is_empty() {
            break;
        }
        fill.into_iter().filter(|&c| g.holds(c)).for_each(|c| out[g.at(c)] = false);
    }
}

/// The skin of the cubes that aren't `out`, on the surface of `s` (`on`: its triangles by their cubes).
fn skin(g: &Grid, s: &Soup, on: &HashMap<usize, Vec<u32>>, out: &[bool], want: usize) -> Vec<Skin> {
    // its faces, each by the four corners of the cube there, turned outwards
    let mut corner: HashMap<[i32; 3], u32> = HashMap::new();
    let (mut at, mut faces, mut ways): (Vec<[i32; 3]>, Vec<[u32; 4]>, Vec<[i32; 3]>) = Default::default();
    for c in g.cells().filter(|&c| !out[g.at(c)]) {
        for d in SIDES {
            let e = plus(c, d);
            if g.holds(e) && !out[g.at(e)] {
                continue;
            }
            let a = d.iter().position(|&v| v != 0).unwrap();
            let (b, h) = ((a + 1) % 3, (a + 2) % 3);
            let mut four = [[0, 0], [1, 0], [1, 1], [0, 1]].map(|[u, v]| {
                let mut p = c;
                (p[a], p[b], p[h]) = (p[a] + (d[a] > 0) as i32, p[b] + u, p[h] + v);
                *corner.entry(p).or_insert_with(|| {
                    at.push(p);
                    at.len() as u32 - 1
                })
            });
            if d[a] < 0 {
                four.reverse();
            }
            faces.push(four);
            ways.push(d);
        }
    }
    if faces.is_empty() {
        return Vec::new();
    }
    let mut way = vec![[0f32; 3]; at.len()];
    for (f, d) in faces.iter().zip(&ways) {
        f.iter().for_each(|&v| (0..3).for_each(|k| way[v as usize][k] += d[k] as f32));
    }
    // the nearest of the surface to `p` that faces the way `n`: its triangle and the weights of its corners
    let near = |p: [f32; 3], n: [f32; 3]| -> Option<(f32, u32, [f32; 3])> {
        let c = g.cell(p);
        let mut best: Option<(f32, u32, [f32; 3])> = None;
        for z in -REACH..=REACH {
            for y in -REACH..=REACH {
                for x in -REACH..=REACH {
                    let e = plus(c, [x, y, z]);
                    let Some(list) = g.holds(e).then(|| on.get(&g.at(e))).flatten() else { continue };
                    for &t in list {
                        let i: [usize; 3] = std::array::from_fn(|k| s.idx[3 * t as usize + k] as usize);
                        let own: [f32; 3] = std::array::from_fn(|k| s.nrm[i[0]][k] + s.nrm[i[1]][k] + s.nrm[i[2]][k]);
                        if ms::dot(own, n) <= 0.2 * ms::dot(own, own).sqrt() {
                            continue;
                        }
                        let (d, w) = closest(p, i.map(|v| s.pos[v]));
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, t, w));
                        }
                    }
                }
            }
        }
        best
    };
    let mix = |t: u32, w: [f32; 3], of: &[[f32; 3]]| -> [f32; 3] { std::array::from_fn(|k| (0..3).map(|c| w[c] * of[s.idx[3 * t as usize + c] as usize][k]).sum()) };
    let laid: Vec<([f32; 3], Option<[f32; 3]>)> = at
        .par_iter()
        .zip(&way)
        .map(|(c, &n)| {
            let p = std::array::from_fn(|k| g.lo[k] + c[k] as f32 * CELL);
            match near(p, ms::unit(n)) {
                Some((_, t, w)) => (mix(t, w, &s.pos), Some(ms::unit(mix(t, w, &s.nrm)))),
                None => (p, None),
            }
        })
        .collect();
    let (mut pos, nrm): (Vec<_>, Vec<_>) = laid.into_iter().unzip();
    // over a gap it goes straight across, from what is beside it
    let mut beside: HashMap<u32, Vec<u32>> = HashMap::new();
    for f in &faces {
        for k in 0..4 {
            if nrm[f[k] as usize].is_none() {
                beside.entry(f[k]).or_default().extend([f[(k + 1) % 4], f[(k + 3) % 4]]);
            }
        }
    }
    for _ in 0..30 {
        let to: Vec<(u32, [f32; 3])> = beside.iter().map(|(&v, by)| (v, std::array::from_fn(|k| by.iter().map(|&b| pos[b as usize][k]).sum::<f32>() / by.len() as f32))).collect();
        to.into_iter().for_each(|(v, p)| pos[v as usize] = p);
    }
    let mut turn = vec![[0f32; 3]; pos.len()];
    for f in &faces {
        let n = ms::cross(sub(pos[f[2] as usize], pos[f[0] as usize]), sub(pos[f[3] as usize], pos[f[1] as usize]));
        f.iter().for_each(|&v| (0..3).for_each(|k| turn[v as usize][k] += n[k]));
    }
    let nrm: Vec<[f32; 3]> = nrm.into_iter().zip(turn).map(|(n, t)| n.unwrap_or_else(|| ms::unit(t))).collect();
    // what each face is made of: a few faces on their own are as those round them
    let mut made: Vec<Option<u16>> = faces
        .par_iter()
        .zip(&ways)
        .map(|(f, d)| near(std::array::from_fn(|k| f.iter().map(|&v| pos[v as usize][k]).sum::<f32>() / 4.0), d.map(|v| v as f32)).map(|x| s.label[x.1 as usize]))
        .collect();
    let mut edges: HashMap<(u32, u32), [u32; 2]> = HashMap::new();
    for (i, f) in faces.iter().enumerate() {
        for k in 0..4 {
            let (a, b) = (f[k], f[(k + 1) % 4]);
            edges.entry((a.min(b), a.max(b))).or_insert([u32::MAX; 2])[(a > b) as usize] = i as u32;
        }
    }
    let next = |i: usize| -> [u32; 4] {
        std::array::from_fn(|k| {
            let (a, b) = (faces[i][k], faces[i][(k + 1) % 4]);
            edges[&(a.min(b), a.max(b))][(a < b) as usize]
        })
    };
    for _ in 0..40 {
        let new: Vec<Option<u16>> = (0..faces.len())
            .into_par_iter()
            .map(|i| {
                let by: Vec<u16> = next(i).iter().filter(|&&j| j != u32::MAX).filter_map(|&j| made[j as usize]).collect();
                let most = by.iter().map(|m| (by.iter().filter(|x| *x == m).count(), *m)).max();
                match (made[i], most) {
                    (None, Some(m)) => Some(m.1),
                    (Some(own), Some(m)) if m.0 >= 3 && m.1 != own => Some(m.1),
                    (own, _) => own,
                }
            })
            .collect();
        if new == made {
            break;
        }
        made = new;
    }
    // thinned as one, each corner twice where two things meet: they stay together
    let mut double: HashMap<(u32, u16), u32> = HashMap::new();
    let (mut from, mut idx): (Vec<(u32, u16)>, Vec<u32>) = Default::default();
    for (f, m) in faces.iter().zip(&made) {
        let m = m.unwrap_or(0);
        let q = f.map(|v| {
            *double.entry((v, m)).or_insert_with(|| {
                from.push((v, m));
                from.len() as u32 - 1
            })
        });
        // cut along its shorter diagonal
        let long = |a: usize, b: usize| {
            let d = sub(pos[f[a] as usize], pos[f[b] as usize]);
            ms::dot(d, d)
        };
        idx.extend(if long(0, 2) <= long(1, 3) { [q[0], q[1], q[2], q[0], q[2], q[3]] } else { [q[1], q[2], q[3], q[1], q[3], q[0]] });
    }
    let dense = Piece {
        pos: from.iter().map(|f| pos[f.0 as usize]).collect(),
        nrm: from.iter().map(|f| nrm[f.0 as usize]).collect(),
        idx,
        uv: None,
        shader: None,
        colours: None,
        name: String::new(),
        picture: None,
        more: None,
    };
    let (keep, idx) = as_one(&dense, want);
    let own = kept_normals(&dense, &keep, &idx);
    let under = tuck(&dense, &keep, &idx, &own, TUCK);
    let mut skins: Vec<Skin> = Vec::new();
    let mut to: HashMap<u32, u32> = HashMap::new();
    for t in idx.chunks_exact(3) {
        let label = from[keep[t[0] as usize]].1;
        let k = skins.iter().position(|s| s.label == label).unwrap_or_else(|| {
            skins.push(Skin { label, pos: Vec::new(), nrm: Vec::new(), idx: Vec::new() });
            skins.len() - 1
        });
        for &i in t {
            let v = keep[i as usize];
            let n = *to.entry(i).or_insert_with(|| {
                skins[k].pos.push(under.get(&v).copied().unwrap_or(dense.pos[v]));
                skins[k].nrm.push(own[v]);
                skins[k].pos.len() as u32 - 1
            });
            skins[k].idx.push(n);
        }
    }
    skins
}

/// Thins the skin to about `want` triangles without parting it where two things meet, which [`lighten_shaded`] may do for a part.
fn as_one(p: &Piece, want: usize) -> (Vec<usize>, Vec<u32>) {
    let shade: Vec<f32> = p.nrm.iter().flatten().copied().collect();
    let free = vec![false; p.pos.len()];
    let mut idx = p.idx.clone();
    for limit in [0.001, 0.003, 0.01, 0.03, 1.0] {
        idx = meshopt::simplify_with_attributes_and_locks_decoder(&p.idx, &p.pos, &shade, &[NORMAL_WEIGHT; 3], 12, &free, want * 3, limit, meshopt::SimplifyOptions::None, None);
        if idx.len() / 3 <= want + want / 8 {
            break;
        }
    }
    unfold(&p.pos, &p.nrm, &p.idx, &mut idx);
    let mut keep: Vec<usize> = Vec::new();
    let mut to: HashMap<u32, u32> = HashMap::new();
    let idx = idx
        .iter()
        .map(|&i| {
            *to.entry(i).or_insert_with(|| {
                keep.push(i as usize);
                keep.len() as u32 - 1
            })
        })
        .collect();
    (keep, idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box without a floor, with a slit in its side: the skin round it has no open edge, and keeps what each side is made of.
    #[test]
    fn a_skin_is_closed_and_keeps_its_colours() {
        let mut s = Soup::default();
        let mut side = |a: [f32; 3], u: [f32; 3], v: [f32; 3], label: u16| {
            let n = ms::unit(ms::cross(u, v));
            let from = s.pos.len() as u32;
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                s.pos.push(std::array::from_fn(|k| a[k] + x * u[k] + y * v[k]));
                s.nrm.push(n);
            }
            s.idx.extend([0, 1, 2, 0, 2, 3].map(|i| from + i));
            s.label.extend([label; 2]);
        };
        side([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.5], 1);
        side([1.0, 0.0, 0.0], [0.0, 0.99, 0.0], [0.0, 0.0, 0.5], 1);
        side([1.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 0.5], 1);
        side([0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 0.5], 1);
        side([0.0, 0.0, 0.5], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], 2);
        let skins = round(&s, 200);
        assert_eq!(skins.iter().map(|s| s.label).collect::<BTreeSet<_>>(), BTreeSet::from([1, 2]));
        let mut open: HashMap<([i32; 3], [i32; 3]), i32> = HashMap::new();
        let mut roof = 0.0;
        for s in &skins {
            for t in s.idx.chunks_exact(3) {
                let q = [t[0], t[1], t[2]].map(|i| s.pos[i as usize]);
                let n = ms::cross(sub(q[1], q[0]), sub(q[2], q[0]));
                roof += if s.label == 2 { 0.5 * n[2] } else { 0.0 };
                let at = q.map(|p| p.map(|v| (v * 10_000.0).round() as i32));
                for k in 0..3 {
                    let (a, b) = (at[k], at[(k + 1) % 3]);
                    if a != b {
                        *open.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
                    }
                }
            }
        }
        assert!(open.values().all(|n| *n == 0), "{} open edges", open.values().filter(|n| **n != 0).count());
        assert!((0.9..1.05).contains(&roof), "{roof} m2 of roof");
    }

    /// A triangle with two corners in one place has no width. Next to one the skin once got a corner that was no number, and the mod was not
    /// saved ("a vertex without a place", a user's wagon on stanier55, 0.7.3).
    #[test]
    fn a_triangle_without_width_leaves_the_skin_whole() {
        let mut s = Soup::default();
        let mut side = |a: [f32; 3], u: [f32; 3], v: [f32; 3]| {
            let n = ms::unit(ms::cross(u, v));
            let from = s.pos.len() as u32;
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                s.pos.push(std::array::from_fn(|k| a[k] + x * u[k] + y * v[k]));
                s.nrm.push(n);
            }
            // the ones without width come first, by each pair of corners
            s.pos.push(a);
            s.nrm.push(n);
            s.idx.extend([0, 4, 2, 0, 2, 4, 2, 0, 4, 0, 1, 2, 0, 2, 3].map(|i| from + i));
            s.label.extend([1; 5]);
        };
        side([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 0.5]);
        side([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 0.5]);
        side([1.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 0.5]);
        side([0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 0.5]);
        side([0.0, 0.0, 0.5], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let skins = round(&s, 200);
        assert!(!skins.is_empty());
        for p in skins.iter().flat_map(|s| &s.pos) {
            assert!(p.iter().all(|v| (-0.1..1.1).contains(v)), "{p:?}");
        }
    }
}
