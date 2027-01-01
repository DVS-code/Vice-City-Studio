//! Opening doors, bonnet and boot out of a body that came in one piece.
//!
//! Many models have no part called a door: the body is one mesh, with the shut lines modelled in it as gaps, grooves or
//! sharp steps. The donor says where its own panel is. Seen along the way that panel faces, its outline is laid over the
//! model, and the model's surface is parted inside from outside along the cheapest line: next to nothing where two
//! triangles meet at an angle, its length where they are one smooth surface, so it runs along the model's own shut lines
//! even when they are not quite where the donor's are. A panel whose line would have to run across smooth paint isn't
//! modelled as one: it stays shut.

use std::collections::HashMap;

use serde::Serialize;

use super::{Kind, Options, Part, bbox, is_lamp, islands, normalize, opens_with, sub};

/// A cell of the grid the outline is drawn on, metres.
const CELL: f32 = 0.01;
/// This far from the donor's outline a place is as surely in the panel, or out of it, as it gets; the model's shut line
/// is looked for up to `FAR` from it (a coupé's door on a saloon ends well into the rear one).
const BAND: f32 = 0.22;
const FAR: f32 = 0.5;
/// How deep behind the model's outermost surface a panel goes (its own inner side). Much of an engine bay is no deeper: `whose`.
const DEEP: f32 = 0.07;
/// What lies under a lid is looked at down to here: most of it higher, it can be the lid's.
const UNDER: f32 = 0.12;
/// A piece whose triangles lie this near the model's outermost surface is seen from outside.
const SEEN: f32 = 0.015;
/// What touches: a clip and what it holds.
const TOUCHES: f32 = 0.02;
/// How much of the donor's bonnet the model's own covers, at least: 0.71 and up on 21 cars, 0.56 and less without theirs.
const COVERS: f32 = 0.63;
/// Two triangles at a smaller angle than this (its cosine, 30 degrees) are one smooth surface.
const SMOOTH: f32 = 0.866;
/// The most of the line around a panel that may run across smooth surface: of all of it, and in metres.
const MOST_SMOOTH: (f32, f32) = (0.12, 0.35);
/// Parts named as a panel are one when this much of them is seen, square metres.
const NAMED: f32 = 0.2;
/// How much a square metre on the wrong side counts, in metres of line across smooth surface.
const WRONG: f32 = 2.0;

/// A door, bonnet or boot of the donor: the piece's name and its triangles' corners.
#[derive(Clone)]
pub struct Panel {
    pub name: String,
    pub corners: Vec<[f32; 3]>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cut {
    pub panel: String,
    pub open: bool,
    /// of the line around it, how much runs across smooth surface (0 to 1)
    pub smooth: f32,
    pub area: f32,
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

/// A donor's panel seen along the way it faces.
struct View {
    out: [f32; 3],
    u: [f32; 3],
    v: [f32; 3],
    lo: [f32; 2],
    size: [usize; 2],
    /// how far inside the outline each cell is, in metres; outside below 0
    inside: Vec<f32>,
    /// the donor's outermost surface there, along `out`
    skin: Vec<f32>,
    area: f32,
}

impl View {
    fn of(p: &Panel) -> Option<View> {
        // the way it faces: a door to its side, a lid up and (a hatch) to its end
        let b = bbox(p.corners.iter())?;
        let mid: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
        let out = if p.name.starts_with("door_") {
            [mid[0].signum(), 0.0, 0.0]
        } else {
            let size: [f32; 3] = std::array::from_fn(|k| b.1[k] - b.0[k]);
            normalize([0.0, mid[1].signum() * size[2].max(0.01), size[1].max(0.01)])
        };
        let u = if out[0] != 0.0 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        let v = cross(out, u);
        let at = |q: &[f32; 3]| [dot(*q, u), dot(*q, v)];
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for q in &p.corners {
            let a = at(q);
            for k in 0..2 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(a[k]);
            }
        }
        let lo = lo.map(|x| x - FAR - 4.0 * CELL);
        let size: [usize; 2] = std::array::from_fn(|k| ((hi[k] - lo[k] + FAR + 4.0 * CELL) / CELL).ceil() as usize);
        if size[0] * size[1] > 4_000_000 {
            return None;
        }
        let mut s = View { out, u, v, lo, size, inside: Vec::new(), skin: vec![f32::MIN; size[0] * size[1]], area: 0.0 };
        for t in p.corners.chunks_exact(3) {
            s.draw(t, |c, d| *c = c.max(d));
        }
        // what the outline goes round is in it: a door's window
        let mut open = vec![false; s.skin.len()];
        let mut todo = vec![0usize];
        while let Some(i) = todo.pop() {
            if open[i] || s.skin[i] > f32::MIN {
                continue;
            }
            open[i] = true;
            let (x, y) = (i % size[0], i / size[0]);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < size[0] && (ny as usize) < size[1] {
                    todo.push(ny as usize * size[0] + nx as usize);
                }
            }
        }
        let (to_out, to_in) = (distance(&open, size), distance(&open.iter().map(|o| !o).collect::<Vec<_>>(), size));
        s.inside = open.iter().enumerate().map(|(i, &o)| if o { -to_in[i] } else { to_out[i] } * CELL).collect();
        s.area = open.iter().filter(|o| !**o).count() as f32 * CELL * CELL;
        Some(s)
    }

    fn cell(&self, p: [f32; 3]) -> Option<usize> {
        let (x, y) = ((dot(p, self.u) - self.lo[0]) / CELL, (dot(p, self.v) - self.lo[1]) / CELL);
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.size[0] && (y as usize) < self.size[1]).then(|| y as usize * self.size[0] + x as usize)
    }

    /// Every cell a triangle covers, with how far out it is there.
    fn draw(&mut self, t: &[[f32; 3]], mut put: impl FnMut(&mut f32, f32)) {
        let steps = ((len(sub(t[1], t[0])).max(len(sub(t[2], t[0]))).max(len(sub(t[2], t[1]))) / (CELL * 0.7)).ceil() as usize).clamp(1, 600);
        for i in 0..=steps {
            for j in 0..=steps - i {
                let (a, b) = (i as f32 / steps as f32, j as f32 / steps as f32);
                let p: [f32; 3] = std::array::from_fn(|k| t[0][k] + (t[1][k] - t[0][k]) * a + (t[2][k] - t[0][k]) * b);
                if let Some(c) = self.cell(p) {
                    let d = dot(p, self.out);
                    put(&mut self.skin[c], d);
                }
            }
        }
    }
}

/// For each cell the way to the nearest one that is `to`, in cells (two passes, 1 and √2 a step).
fn distance(to: &[bool], size: [usize; 2]) -> Vec<f32> {
    let (w, h) = (size[0], size[1]);
    let mut d: Vec<f32> = to.iter().map(|t| if *t { 0.0 } else { 1e6 }).collect();
    let mut near = |x: usize, y: usize, steps: [(i32, i32); 4]| {
        for (dx, dy) in steps {
            let (nx, ny) = (x as i32 + dx, y as i32 + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h {
                let far = d[ny as usize * w + nx as usize] + if dx != 0 && dy != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
                let me = &mut d[y * w + x];
                *me = me.min(far);
            }
        }
    };
    for y in 0..h {
        for x in 0..w {
            near(x, y, [(-1, 0), (-1, -1), (0, -1), (1, -1)]);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            near(x, y, [(1, 0), (1, 1), (0, 1), (-1, 1)]);
        }
    }
    d
}

/// The cheapest way to part `n` nodes in two: `pull` > 0 wants a node in, < 0 out, by that much; `ties` say what parting
/// two of them costs. True for the ones that come in. (Dinic's maximum flow.)
fn part_in_two(pull: &[f32], ties: &[(u32, u32, f32)]) -> Vec<bool> {
    let n = pull.len();
    let (s, t) = (n, n + 1);
    // arcs in pairs: `i ^ 1` is the way back
    let (mut to, mut room): (Vec<u32>, Vec<f32>) = Default::default();
    let mut of: Vec<Vec<u32>> = vec![Vec::new(); n + 2];
    let mut tie = |a: usize, b: usize, there: f32, back: f32| {
        of[a].push(to.len() as u32);
        of[b].push(to.len() as u32 + 1);
        to.extend([b as u32, a as u32]);
        room.extend([there, back]);
    };
    for (i, &p) in pull.iter().enumerate() {
        if p > 0.0 {
            tie(s, i, p, 0.0);
        } else if p < 0.0 {
            tie(i, t, -p, 0.0);
        }
    }
    for &(a, b, c) in ties {
        tie(a as usize, b as usize, c, c);
    }
    const NONE: u32 = u32::MAX;
    const LEAST: f32 = 1e-7;
    let mut level = vec![NONE; n + 2];
    loop {
        level.fill(NONE);
        level[s] = 0;
        let mut row = std::collections::VecDeque::from([s]);
        while let Some(a) = row.pop_front() {
            for &e in &of[a] {
                let b = to[e as usize] as usize;
                if room[e as usize] > LEAST && level[b] == NONE {
                    level[b] = level[a] + 1;
                    row.push_back(b);
                }
            }
        }
        if level[t] == NONE {
            return level[..n].iter().map(|l| *l != NONE).collect();
        }
        let mut next = vec![0usize; n + 2];
        let mut way: Vec<u32> = Vec::new();
        let mut a = s;
        loop {
            if a == t {
                let least = way.iter().map(|&e| room[e as usize]).fold(f32::MAX, f32::min);
                let mut back = 0;
                for (i, &e) in way.iter().enumerate().rev() {
                    room[e as usize] -= least;
                    room[e as usize ^ 1] += least;
                    if room[e as usize] <= LEAST {
                        back = i;
                    }
                }
                a = to[way[back] as usize ^ 1] as usize;
                way.truncate(back);
                continue;
            }
            let on = of[a][next[a]..].iter().position(|&e| room[e as usize] > LEAST && level[to[e as usize] as usize] == level[a] + 1 && level[a] != NONE);
            match on {
                Some(k) => {
                    next[a] += k;
                    let e = of[a][next[a]];
                    way.push(e);
                    a = to[e as usize] as usize;
                }
                None => {
                    level[a] = NONE;
                    let Some(e) = way.pop() else { break };
                    a = to[e as usize ^ 1] as usize;
                }
            }
        }
    }
}

/// What a part is to a panel.
#[derive(Clone, Copy, PartialEq)]
enum Is {
    /// the car's outside: cut
    Skin,
    /// a pane, a lamp or a door's lining: goes whole or stays
    Whole,
}

/// Cuts `panels` out of `parts` (fitted onto the donor): what comes with one gets `opens`. A panel that parts are named
/// as (`opens_with`, by `pieces`) is there already, if they are more than its trim, and isn't looked for in the rest.
pub(super) fn open(parts: &mut Vec<Part>, panels: &[Panel], pieces: &HashMap<String, [f32; 3]>, opt: &Options) -> Vec<Cut> {
    let base = |n: &str| n.trim_end_matches("_mesh").to_owned();
    let named: Vec<Option<String>> = parts.iter().map(|p| if p.kind == Kind::Wheel || matches!(p.tag, Some(super::Tag::Upgrade(..))) { None } else { opens_with(p, pieces).map(|n| base(&n)) }).collect();
    let is = |p: &Part| -> Option<Is> {
        if p.kind == Kind::Wheel || matches!(p.tag, Some(super::Tag::Upgrade(..))) || p.name.split(" | ").next() == Some(super::MOTOR) {
            return None;
        }
        match opt.finish_of(p) {
            "none" | "rubber" | "gauges" | "enginemetal" | "enginepaint" | "carpet" => None,
            "glass" | "softtrim" | "leather" | "fabric" => Some(Is::Whole),
            look if is_lamp(look) => Some(Is::Whole),
            _ => Some(Is::Skin),
        }
    };
    let mut done = Vec::new();
    // the panels the model has as parts of their own
    let mut ready: Vec<String> = Vec::new();
    let mut taken: HashMap<(usize, usize), usize> = HashMap::new();
    let mut todo: std::collections::VecDeque<(usize, std::borrow::Cow<Panel>, bool)> = panels.iter().enumerate().map(|(i, p)| (i, std::borrow::Cow::Borrowed(p), false)).collect();
    while let Some((pi, panel, again)) = todo.pop_front() {
        let Some(view) = View::of(&panel) else { continue };
        let mut has = View { skin: vec![f32::MIN; view.skin.len()], ..view_like(&view) };
        for (p, _) in parts.iter().zip(&named).filter(|(p, n)| n.as_deref() == Some(&base(&panel.name)) && is(p) == Some(Is::Skin)) {
            p.idx.chunks_exact(3).for_each(|t| has.draw(&[0, 1, 2].map(|k| p.pos[t[k] as usize]), |c, d| *c = c.max(d)));
        }
        // whatever the donor's size: a lid or a door, not the trim of one
        if has.skin.iter().filter(|s| **s > f32::MIN).count() as f32 * CELL * CELL > NAMED {
            ready.push(panel.name.clone());
            continue;
        }
        let door = panel.name.starts_with("door_");
        // a boot's wing stands over its lid, which would then be under something
        let bonnet = panel.name.starts_with("bonnet");
        // the model's own outermost surface over the donor's panel
        let mut own = View { inside: Vec::new(), skin: vec![f32::MIN; view.skin.len()], ..view_like(&view) };
        let near = |c: usize, d: f32| view.skin[c] == f32::MIN || (d - view.skin[c]).abs() < 0.4;
        for (p, _) in parts.iter().zip(&named).filter(|(p, n)| is(p).is_some() && n.is_none()) {
            for t in p.idx.chunks_exact(3) {
                let t: [[f32; 3]; 3] = std::array::from_fn(|k| p.pos[t[k] as usize]);
                if own.cell(t[0]).or(own.cell(t[1])).or(own.cell(t[2])).is_some() {
                    own.draw(&t, |c, d| *c = c.max(d));
                }
            }
        }
        // the triangles there may be a panel's, with how much they want in
        struct Tri {
            of: (usize, usize),
            pull: f32,
            area: f32,
            n: [f32; 3],
            p: [[f32; 3]; 3],
        }
        let mut tris: Vec<Tri> = Vec::new();
        let mut whole: Vec<(usize, Vec<usize>, f32, f32)> = Vec::new();
        for (i, p) in parts.iter().enumerate() {
            let Some(what) = is(p).filter(|_| named[i].is_none()) else { continue };
            let want = |t: &[u32]| -> Option<(f32, f32, [f32; 3], [[f32; 3]; 3])> {
                let c: [[f32; 3]; 3] = std::array::from_fn(|k| p.pos[t[k] as usize]);
                let mid: [f32; 3] = std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
                let n = cross(sub(c[1], c[0]), sub(c[2], c[0]));
                let area = len(n) / 2.0;
                let at = view.cell(mid)?;
                let d = dot(mid, view.out);
                // on the far side of the car, or far off the panel
                if view.inside[at] < -FAR || !near(at, d) && view.inside[at] > 0.0 || door && mid[0] * view.out[0] < 0.2 {
                    return None;
                }
                let deep = (own.skin[at] - d) / if what == Is::Skin { DEEP } else { 0.28 };
                let s = (view.inside[at] / BAND).clamp(-1.0, 1.0).min(1.0 - deep);
                Some((s.max(-1.0), area, n, c))
            };
            match what {
                Is::Skin => {
                    for (k, t) in p.idx.chunks_exact(3).enumerate() {
                        if taken.contains_key(&(i, k)) {
                            continue;
                        }
                        if let Some((s, area, n, c)) = want(t) {
                            tris.push(Tri { of: (i, k), pull: s, area, n: normalize(n), p: c });
                        }
                    }
                }
                Is::Whole => {
                    for of in islands(&p.pos, &p.idx) {
                        let (mut inn, mut all) = (0.0, 0.0);
                        for &k in &of {
                            let t = &p.idx[3 * k..3 * k + 3];
                            let c: [[f32; 3]; 3] = std::array::from_fn(|j| p.pos[t[j] as usize]);
                            all += len(cross(sub(c[1], c[0]), sub(c[2], c[0]))) / 2.0;
                            if let Some((s, area, ..)) = want(t) && s > 0.0 {
                                inn += area;
                            }
                        }
                        whole.push((i, of, inn, all));
                    }
                }
            }
        }
        // which triangles meet, by where their corners are
        let key = |p: [f32; 3]| p.map(|c| (c * 5000.0).round() as i32);
        let mut edges: HashMap<([i32; 3], [i32; 3]), Vec<u32>> = HashMap::new();
        for (i, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (key(t.p[k]), key(t.p[(k + 1) % 3]));
                if a != b {
                    edges.entry(if a < b { (a, b) } else { (b, a) }).or_default().push(i as u32);
                }
            }
        }
        let long = |e: &([i32; 3], [i32; 3])| (0..3).map(|k| ((e.0[k] - e.1[k]) as f32 / 5000.0).powi(2)).sum::<f32>().sqrt();
        let flat = |a: u32, b: u32| dot(tris[a as usize].n, tris[b as usize].n).abs() > SMOOTH;
        let mut ties: Vec<(u32, u32, f32)> = Vec::new();
        for (e, of) in &edges {
            for w in of.windows(2) {
                ties.push((w[0], w[1], long(e) * if flat(w[0], w[1]) { 1.0 } else { 0.04 } + 1e-5));
            }
        }
        ties.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)).then(a.2.total_cmp(&b.2)));
        let pull: Vec<f32> = tris.iter().map(|t| WRONG * t.area * t.pull).collect();
        let mut inn = part_in_two(&pull, &ties);
        // a small piece of its own (a handle, a badge, a mirror) is not cut
        let mut up: Vec<usize> = (0..tris.len()).collect();
        fn root(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        for &(a, b, _) in &ties {
            let (a, b) = (root(&mut up, a as usize), root(&mut up, b as usize));
            up[b] = a;
        }
        let mut lumps: HashMap<usize, Vec<usize>> = HashMap::new();
        for i in 0..tris.len() {
            lumps.entry(root(&mut up, i)).or_default().push(i);
        }
        for of in lumps.values() {
            let b = bbox(of.iter().flat_map(|&i| tris[i].p.iter())).unwrap();
            if (0..3).all(|k| b.1[k] - b.0[k] < 0.45) {
                let (mut yes, mut all) = (0.0, 1e-12);
                for &i in of {
                    all += tris[i].area;
                    if tris[i].pull > 0.0 {
                        yes += tris[i].area;
                    }
                }
                of.iter().for_each(|&i| inn[i] = yes > 0.6 * all);
            }
        }
        // the line around what came in, and how much of it is no shut line of the model's
        let (mut round, mut across) = (0.0, 0.0);
        for (e, of) in &edges {
            let yes = of.iter().filter(|&&i| inn[i as usize]).count();
            if yes == 0 || yes == of.len() && of.len() > 1 {
                continue;
            }
            let on = of.iter().find(|&&i| inn[i as usize]).unwrap();
            // an edge with nothing beside it is the line only near the outline: a window's rim isn't
            if of.len() == 1 && tris[*on as usize].pull > 0.6 {
                continue;
            }
            round += long(e);
            if of.windows(2).any(|w| inn[w[0] as usize] != inn[w[1] as usize] && flat(w[0], w[1])) {
                across += long(e);
            }
        }
        // its outer side: what is seen of it
        let area: f32 = tris.iter().zip(&inn).filter(|(t, i)| **i && dot(t.n, view.out).abs() > 0.3).map(|(t, _)| t.area * dot(t.n, view.out).abs()).sum();
        let smooth = if round > 0.0 { across / round } else { 1.0 };
        let mut good = smooth <= MOST_SMOOTH.0 && across <= MOST_SMOOTH.1 && area > 0.35 * view.area;
        if !good && bonnet && !again {
            let loose = parts.iter().zip(&named).filter(|(p, n)| n.is_none() && is(p) == Some(Is::Skin) && opt.finish_of(p) == "paint").map(|x| x.0);
            if let Some(corners) = whole_front(loose, &panel, &view) {
                todo.push_front((pi, std::borrow::Cow::Owned(Panel { name: panel.name.clone(), corners }), true));
                continue;
            }
        }
        done.push(Cut { panel: panel.name.clone(), open: good, smooth, area });
        // what lies under a bonnet is all the bonnet's or all the engine bay's
        let mut under: Vec<Lump> = Vec::new();
        let facing = |i: usize, k: usize| {
            let t = &parts[i].idx[3 * k..3 * k + 3];
            t.iter().map(|&v| dot(parts[i].nrm[v as usize], view.out)).sum::<f32>() / 3.0
        };
        let deep = |p: [[f32; 3]; 3]| {
            let mid: [f32; 3] = std::array::from_fn(|k| (p[0][k] + p[1][k] + p[2][k]) / 3.0);
            view.cell(mid).filter(|&c| view.inside[c] > 0.0 && own.skin[c] > f32::MIN).map(|c| own.skin[c] - dot(mid, view.out))
        };
        if good && bonnet {
            // of one part each: the bay's trim often shares its rim with the wings
            let mut up: Vec<usize> = (0..tris.len()).collect();
            for &(a, b, _) in ties.iter().filter(|t| tris[t.0 as usize].of.0 == tris[t.1 as usize].of.0) {
                let (a, b) = (root(&mut up, a as usize), root(&mut up, b as usize));
                up[b] = a;
            }
            let mut lids: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
            for i in 0..tris.len() {
                lids.entry(root(&mut up, i)).or_default().push(i);
            }
            let lids: Vec<(Vec<usize>, Lump)> = lids
                .into_values()
                .map(|of| {
                    let mut l = Lump { of: of.iter().map(|&i| tris[i].of).collect(), ..Default::default() };
                    of.iter().for_each(|&i| l.add(tris[i].p, tris[i].area, facing(tris[i].of.0, tris[i].of.1), deep(tris[i].p)));
                    (of, l)
                })
                .collect();
            let most = lids.iter().map(|x| x.1.seen).fold(0.0, f32::max);
            for (of, mut l) in lids {
                if l.seen < 0.4 * most {
                    // a scoop or a grille is seen, and is with what it touches; so is a wiper
                    if l.seen > 0.5 * l.over {
                        l.outside = true;
                        l.mine = Some(false).filter(|_| of.iter().filter(|&&i| inn[i]).map(|&i| tris[i].area).sum::<f32>() <= 0.6 * l.area);
                    }
                    under.push(l);
                    continue;
                }
                // the car's skin: the line runs through it
                for mine in [true, false] {
                    let mut l = Lump { mine: Some(mine), ..Default::default() };
                    of.iter().filter(|&&i| inn[i] == mine).for_each(|&i| l.add(tris[i].p, tris[i].area, facing(tris[i].of.0, tris[i].of.1), deep(tris[i].p)));
                    under.push(l);
                }
            }
            for (i, of, ..) in whole.iter().filter(|w| opt.finish_of(&parts[w.0]) != "glass" && !is_lamp(opt.finish_of(&parts[w.0]))) {
                let mut l = Lump { of: of.iter().map(|&k| (*i, k)).collect(), whole: true, ..Default::default() };
                for &k in of {
                    let c: [[f32; 3]; 3] = std::array::from_fn(|j| parts[*i].pos[parts[*i].idx[3 * k + j] as usize]);
                    l.add(c, len(cross(sub(c[1], c[0]), sub(c[2], c[0]))) / 2.0, facing(*i, k), deep(c));
                }
                under.push(l);
            }
            // what never comes along (the engine) is something to touch as well
            for (i, p) in parts.iter().enumerate().filter(|(i, p)| p.kind != Kind::Wheel && !matches!(p.tag, Some(super::Tag::Upgrade(..))) && named[*i].is_none() && is(p).is_none() && !matches!(opt.finish_of(p), "none" | "rubber")) {
                let mut l = Lump { mine: Some(false), ..Default::default() };
                for (k, t) in p.idx.chunks_exact(3).enumerate() {
                    let c: [[f32; 3]; 3] = std::array::from_fn(|j| p.pos[t[j] as usize]);
                    if deep(c).is_some_and(|d| d < 2.0 * UNDER) {
                        l.add(c, 0.0, facing(i, k), None);
                    }
                }
                under.push(l);
            }
            whose(&mut under);
            let at: HashMap<(usize, usize), usize> = tris.iter().enumerate().map(|(n, t)| (t.of, n)).collect();
            for l in under.iter().filter(|l| !l.whole) {
                l.of.iter().for_each(|k| inn[at[k]] = l.mine == Some(true));
            }
            // a car whose bonnets are all upgrades has none of its own: what is there is the rim of its engine bay
            let mut lid = View { inside: Vec::new(), skin: vec![f32::MIN; view.skin.len()], ..view_like(&view) };
            tris.iter().zip(&inn).filter(|x| *x.1).for_each(|(t, _)| lid.draw(&t.p, |c, d| *c = c.max(d)));
            let over = |of: &[f32]| of.iter().zip(&view.inside).filter(|(s, i)| **i > 0.0 && **s > f32::MIN).count() as f32;
            let covers = over(&lid.skin) / over(&view.skin).max(1.0);
            good = covers > COVERS;
            done.last_mut().unwrap().open = good;
        }
        if good {
            for (t, _) in tris.iter().zip(&inn).filter(|x| *x.1) {
                taken.insert(t.of, pi);
            }
            let corners: Vec<[f32; 3]> = tris.iter().zip(&inn).filter(|x| *x.1).flat_map(|(t, _)| t.p).collect();
            let b = bbox(corners.iter()).unwrap();
            // a boot's window opens with it on a hatchback only: its boot is as high as that
            let hatch = !door && b.1[2] - b.0[2] > 0.7;
            for l in under.iter().filter(|l| l.whole && l.mine == Some(true)) {
                for k in &l.of {
                    taken.entry(*k).or_insert(pi);
                }
            }
            for (i, of, inn, all) in &whole {
                if bonnet && opt.finish_of(&parts[*i]) != "glass" && !is_lamp(opt.finish_of(&parts[*i])) {
                    continue;
                }
                if *inn > 0.75 * all && (door || hatch || opt.finish_of(&parts[*i]) != "glass") {
                    of.iter().for_each(|k| {
                        taken.entry((*i, *k)).or_insert(pi);
                    });
                }
            }
            if door {
                riders(parts, &is, &named, pi, view.out[0], b, corners, opt, &mut taken);
            }
        }
    }
    // a sheet of glass over both doors of a side goes to each where it is over it
    for side in ["_dside_", "_pside_"] {
        let doors: Vec<(usize, ([f32; 3], [f32; 3]))> = (0..panels.len())
            .filter(|&k| panels[k].name.contains(side) && done.iter().any(|c| c.open && c.panel == panels[k].name))
            .filter_map(|k| {
                let mine = taken.iter().filter(|(_, p)| **p == k).flat_map(|((i, t), _)| parts[*i].idx[3 * t..3 * t + 3].iter().map(|&v| &parts[*i].pos[v as usize]));
                Some((k, bbox(mine)?))
            })
            .collect();
        let [(a, x), (b, y)] = doors[..] else { continue };
        let (front, back, fb, bb) = if x.0[1] > y.0[1] { (a, b, x, y) } else { (b, a, y, x) };
        let line = (fb.0[1] + bb.1[1]) / 2.0;
        for (i, p) in parts.iter().enumerate().filter(|(i, p)| named[*i].is_none() && is(p).is_some() && opt.finish_of(p) == "glass") {
            for of in islands(&p.pos, &p.idx) {
                let c = bbox(of.iter().flat_map(|&t| &p.idx[3 * t..3 * t + 3]).map(|&v| &p.pos[v as usize])).unwrap();
                let beside = if fb.0[0] < 0.0 { c.1[0] < -0.3 } else { c.0[0] > 0.3 };
                if !beside || c.0[1] > line - 0.25 || c.1[1] < line + 0.25 || of.iter().any(|&t| taken.contains_key(&(i, t))) {
                    continue;
                }
                for t in of {
                    let mid = p.idx[3 * t..3 * t + 3].iter().map(|&v| p.pos[v as usize][1]).sum::<f32>() / 3.0;
                    taken.insert((i, t), if mid > line { front } else { back });
                }
            }
        }
    }
    // a door opens with the one across the car, or was misread
    let twin = |n: &str| if n.contains("_dside_") { n.replace("_dside_", "_pside_") } else { n.replace("_pside_", "_dside_") };
    let open: Vec<String> = done.iter().filter(|c| c.open).map(|c| c.panel.clone()).chain(ready).collect();
    for c in &mut done {
        if c.panel.starts_with("door_") && panels.iter().any(|p| p.name == twin(&c.panel)) && !open.contains(&twin(&c.panel)) {
            c.open = false;
        }
    }
    let shut: Vec<usize> = panels.iter().enumerate().filter(|(_, p)| !done.iter().any(|c| c.open && c.panel == p.name)).map(|x| x.0).collect();
    taken.retain(|_, p| !shut.contains(p));

    // the parts in pieces
    let mut more = Vec::new();
    for (i, p) in parts.iter_mut().enumerate() {
        let mut by: std::collections::BTreeMap<Option<usize>, Vec<usize>> = Default::default();
        for k in 0..p.idx.len() / 3 {
            by.entry(taken.get(&(i, k)).copied()).or_default().push(k);
        }
        for (panel, of) in by.iter().filter_map(|(p, of)| Some(((*p)?, of))) {
            let mut q = p.some_of(of);
            q.opens = Some(panels[panel].name.clone());
            more.push(q);
        }
        if by.keys().any(|k| k.is_some()) {
            *p = by.get(&None).map_or_else(|| p.some_of(&[]), |of| p.some_of(of));
        }
    }
    parts.retain(|p| !p.idx.is_empty());
    parts.extend(more);
    done
}

/// The bonnet of a model on which it is far larger than the donor's (the Viper's has the tops of the wings on it), so that no line
/// near the donor's is one of the model's: a piece of paint by itself that lies over the donor's. Its corners.
fn whole_front<'a>(paint: impl Iterator<Item = &'a Part>, donor: &Panel, view: &View) -> Option<Vec<[f32; 3]>> {
    let b = bbox(donor.corners.iter())?;
    let all = view.skin.iter().zip(&view.inside).filter(|(s, i)| **i > 0.0 && **s > f32::MIN).count() as f32;
    let mut best: Option<(f32, Vec<[f32; 3]>)> = None;
    for p in paint {
        for of in islands(&p.pos, &p.idx) {
            let corners: Vec<[f32; 3]> = of.iter().flat_map(|&k| &p.idx[3 * k..3 * k + 3]).map(|&v| p.pos[v as usize]).collect();
            let c = bbox(corners.iter()).unwrap();
            // with a wing's side or a bumper it would reach further down, with a roof or a door further back
            if c.0[2] < b.0[2] - 0.1 || c.1[2] > b.1[2] + 0.2 || c.0[1] < b.0[1] - 0.8 || c.1[1] > b.1[1] + 0.3 || c.1[0] - c.0[0] < 0.8 * (b.1[0] - b.0[0]) {
                continue;
            }
            let mut over = View { skin: vec![f32::MIN; view.skin.len()], ..view_like(view) };
            corners.chunks_exact(3).for_each(|t| over.draw(t, |c, d| *c = c.max(d)));
            let covers = over.skin.iter().zip(&view.inside).zip(&view.skin).filter(|((s, i), w)| **s > f32::MIN && **i > 0.0 && **w > f32::MIN).count() as f32 / all.max(1.0);
            if covers > COVERS && best.as_ref().is_none_or(|b| covers > b.0) {
                best = Some((covers, corners));
            }
        }
    }
    best.map(|b| b.1)
}

/// Something loose at a lid: under it, or a part of what is seen from outside.
#[derive(Default)]
struct Lump {
    /// its triangles, by part and number
    of: Vec<(usize, usize)>,
    whole: bool,
    /// on the lid, or beside it, and not under it
    outside: bool,
    area: f32,
    /// how much of it is the car's outermost surface, and how much lies close under the lid
    seen: f32,
    close: f32,
    /// how much is over the lid's outline, at any depth
    over: f32,
    /// what of the outermost surface faces the lid's way, less what faces the other
    outer: f32,
    /// its area seen along the way the lid faces, less what faces the other way
    faces: f32,
    corners: Vec<[[f32; 3]; 3]>,
    /// the lid's, or the car's; none: not known
    mine: Option<bool>,
}

impl Lump {
    fn add(&mut self, p: [[f32; 3]; 3], area: f32, facing: f32, deep: Option<f32>) {
        self.area += area;
        self.faces += area * facing;
        self.over += if deep.is_some() { area } else { 0.0 };
        if deep.is_some_and(|d| d < SEEN) {
            self.seen += area;
            self.outer += area * facing;
        }
        self.close += if deep.is_some_and(|d| d < UNDER) { area } else { 0.0 };
        self.corners.push(p);
    }
}

/// Tells for each lump whose it is. The lid's lining and frame face down into the car, for nobody sees their other side, and
/// what is in the car's bay faces up. A pipe or a clip faces every way: it is with what it is nearest to.
fn whose(lumps: &mut [Lump]) {
    // some models are inside out, or have both sides
    let (outer, seen) = lumps.iter().filter(|l| l.mine == Some(true)).fold((0.0, 0.0), |s, l| (s.0 + l.outer, s.1 + l.seen));
    let sign = if outer < -0.3 * seen { -1.0 } else if outer < 0.3 * seen { 0.0 } else { 1.0 };
    for l in lumps.iter_mut().filter(|l| l.mine.is_none() && !l.outside) {
        l.mine = match sign * l.faces / l.area.max(1e-12) {
            _ if l.close < 0.5 * l.area => Some(false),
            f if f > 0.15 => Some(false),
            f if f < -0.3 => Some(true),
            _ => None,
        };
    }
    // points all over the triangles, a centimetre apart, in cells as wide as what touches
    let cell = |p: [f32; 3]| p.map(|c| (c / TOUCHES).floor() as i32);
    let mut cells: HashMap<[i32; 3], Vec<(u32, [f32; 3])>> = HashMap::new();
    let mut points: Vec<Vec<[f32; 3]>> = Vec::new();
    for (n, l) in lumps.iter().enumerate() {
        let mut own: std::collections::HashSet<[i32; 3]> = Default::default();
        let mut mine = Vec::new();
        for t in &l.corners {
            let (a, b) = (sub(t[1], t[0]), sub(t[2], t[0]));
            let steps = ((len(a).max(len(b)).max(len(sub(t[2], t[1])))) / 0.01).ceil().clamp(1.0, 200.0) as usize;
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (u, v) = (i as f32 / steps as f32, j as f32 / steps as f32);
                    let p: [f32; 3] = std::array::from_fn(|k| t[0][k] + a[k] * u + b[k] * v);
                    if own.insert(p.map(|c| (c / 0.005).floor() as i32)) {
                        cells.entry(cell(p)).or_default().push((n as u32, p));
                        mine.push(p);
                    }
                }
            }
        }
        points.push(mine);
    }
    // from the open ones: how near each other lump is
    let mut near: HashMap<(usize, usize), f32> = HashMap::new();
    // and how many of its points are: an airbox only touches the lining, a hose lies along it
    let mut along: HashMap<(usize, usize), usize> = HashMap::new();
    for n in (0..lumps.len()).filter(|&n| lumps[n].mine.is_none()) {
        for p in &points[n] {
            let c = cell(*p);
            let mut met: std::collections::BTreeSet<usize> = Default::default();
            for x in -1..=1 {
                for y in -1..=1 {
                    for z in -1..=1 {
                        for (m, q) in cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten().filter(|q| q.0 as usize != n) {
                            let d = len(sub(*p, *q));
                            if d < TOUCHES {
                                let e = near.entry((n, *m as usize)).or_insert(d);
                                *e = e.min(d);
                                met.insert(*m as usize);
                            }
                        }
                    }
                }
            }
            met.into_iter().for_each(|m| *along.entry((n, m)).or_default() += 1);
        }
    }
    let mut near: Vec<((usize, usize), f32)> = near.into_iter().collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
    // the nearest first; what then is known tells of the next
    let mut links = vec![0; lumps.len()];
    while let Some(&((n, m), _)) = near.iter().find(|((n, m), d)| lumps[*n].mine.is_none() && lumps[*m].mine.is_some_and(|lid| !lid || links[*m] < 2 && *d < 0.01 && along[&(*n, *m)] as f32 > 0.15 * points[*n].len() as f32)) {
        lumps[n].mine = lumps[m].mine;
        links[n] = links[m] + 1;
    }
}

/// What stands on a door though the donor's outline isn't there: the window (a convertible's door has none) and the
/// mirror. A piece no longer than the door, over it and outside, that touches it or something that came along.
#[allow(clippy::too_many_arguments)]
fn riders(parts: &[Part], is: &dyn Fn(&Part) -> Option<Is>, named: &[Option<String>], panel: usize, side: f32, door: ([f32; 3], [f32; 3]), corners: Vec<[f32; 3]>, opt: &Options, taken: &mut HashMap<(usize, usize), usize>) {
    const TOUCH: f32 = 0.03;
    let cell = |p: [f32; 3]| p.map(|c| (c / TOUCH).floor() as i32);
    let mut there: std::collections::HashSet<[i32; 3]> = corners.into_iter().map(cell).collect();
    let mut left: Vec<(usize, Vec<usize>, Vec<[f32; 3]>)> = Vec::new();
    for (i, p) in parts.iter().enumerate() {
        if is(p).is_none() || named[i].is_some() {
            continue;
        }
        for of in islands(&p.pos, &p.idx) {
            if of.iter().any(|&k| taken.contains_key(&(i, k))) {
                continue;
            }
            let ps: Vec<[f32; 3]> = of.iter().flat_map(|&k| &p.idx[3 * k..3 * k + 3]).map(|&v| p.pos[v as usize]).collect();
            let b = bbox(ps.iter()).unwrap();
            let out = if side < 0.0 { -b.1[0] } else { b.0[0] };
            let pane = opt.finish_of(p) == "glass";
            // over the door's length, up from its middle, and on its side of the car
            let along = b.1[1].min(door.1[1]) - b.0[1].max(door.0[1]);
            let over = (b.0[1] > door.0[1] - 0.06 && b.1[1] < door.1[1] + 0.06 || pane && along > 0.65 * (b.1[1] - b.0[1])) && b.0[2] > (door.0[2] + door.1[2]) / 2.0 - 0.1;
            let small = (0..3).all(|k| b.1[k] - b.0[k] < 0.4) && out > if side < 0.0 { -door.1[0] } else { door.0[0] } - 0.05;
            if over && (pane && out > 0.3 || small) {
                left.push((i, of, ps));
            }
        }
    }
    loop {
        let before = left.len();
        left.retain(|(i, of, ps)| {
            let near = ps.iter().any(|&p| {
                let c = cell(p);
                (-1..=1).any(|x| (-1..=1).any(|y| (-1..=1).any(|z| there.contains(&[c[0] + x, c[1] + y, c[2] + z]))))
            });
            if near {
                of.iter().for_each(|k| {
                    taken.insert((*i, *k), panel);
                });
                // what stands on a window (the roof's frame) isn't the door's
                if opt.finish_of(&parts[*i]) != "glass" {
                    there.extend(ps.iter().map(|&p| cell(p)));
                }
            }
            !near
        });
        if left.len() == before {
            return;
        }
    }
}

/// `v`'s place and size, for another picture over the same panel.
fn view_like(v: &View) -> View {
    View { out: v.out, u: v.u, v: v.v, lo: v.lo, size: v.size, inside: Vec::new(), skin: Vec::new(), area: v.area }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cheapest_line_parts_a_row() {
        // a row of six: the first wants in, the last out; the third tie is the cheapest
        let ties: Vec<_> = (0..5).map(|i| (i as u32, i as u32 + 1, if i == 2 { 0.1 } else { 1.0 })).collect();
        assert_eq!(part_in_two(&[5.0, 0.0, 0.01, 0.0, 0.0, -5.0], &ties), [true, true, true, false, false, false]);
        assert_eq!(part_in_two(&[1.0, -1.0], &[]), [true, false]);
    }

    /// A car's side, 4 m long and 1.2 m high, in 4 cm squares, with a groove round a door (y -0.5 to 0.6) or without.
    fn side(x: f32, groove: bool) -> Part {
        let (mut pos, mut idx): (Vec<[f32; 3]>, Vec<u32>) = Default::default();
        let on = |a: i32, b: i32| {
            let (y, z) = (a as f32 * 0.04 - 2.0, b as f32 * 0.04);
            let line = groove && ((a == 37 || a == 65) && (3..=27).contains(&b) || (b == 3 || b == 27) && (37..=65).contains(&a));
            [x - if line { 0.02 * x.signum() } else { 0.0 }, y, z]
        };
        for a in 0..100 {
            for b in 0..30 {
                let n = pos.len() as u32;
                pos.extend([on(a, b), on(a + 1, b), on(a + 1, b + 1), on(a, b + 1)]);
                idx.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
            }
        }
        Part { name: "body".into(), kind: Kind::Paint, material: "paint".into(), colour: None, nrm: vec![[1.0, 0.0, 0.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
    }

    #[test]
    fn a_door_is_cut_along_its_groove_and_not_across_smooth_paint() {
        let opt = Options { fit: None, yaw: None, plain: false, finishes: HashMap::from([("paint".to_string(), "paint".to_string())]) };
        // the donor's doors are 8 cm off the model's
        let door = |name: &str, x: f32| {
            let c = |y: f32, z: f32| [x, y, z];
            let (a, b, l, h) = (-0.44, 0.68, 0.16, 1.12);
            Panel { name: name.into(), corners: vec![c(a, l), c(b, l), c(b, h), c(a, l), c(b, h), c(a, h)] }
        };
        let panels = [door("door_dside_f", -0.9), door("door_pside_f", 0.9)];
        let mut parts = vec![side(-0.9, true), side(0.9, true)];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(done.iter().all(|c| c.open && c.smooth < 0.1), "{done:?}");
        for p in parts.iter().filter(|p| p.opens.is_some()) {
            let b = bbox(p.pos.iter()).unwrap();
            assert!((b.0[1] + 0.52).abs() < 0.05 && (b.1[1] - 0.6).abs() < 0.05 && (b.0[2] - 0.12).abs() < 0.05 && (b.1[2] - 1.08).abs() < 0.05, "{b:?}");
        }
        assert_eq!(parts.iter().map(|p| p.idx.len()).sum::<usize>(), 2 * 100 * 30 * 6);
        // no line of its own there: it stays shut; and so does a door whose twin does
        let mut parts = vec![side(-0.9, true), side(0.9, false)];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(done.iter().all(|c| !c.open), "{done:?}");
        assert_eq!(parts.len(), 2);
    }

    #[test]
    fn a_bonnet_far_larger_than_the_donors_is_cut_as_it_is() {
        // smooth paint in 4 cm squares, down at its sides to `low`
        let front = |name: &str, x: (f32, f32), y: (f32, f32), low: f32| {
            let (mut pos, mut idx): (Vec<[f32; 3]>, Vec<u32>) = Default::default();
            let (nx, ny) = (((x.1 - x.0) / 0.04).round() as i32, ((y.1 - y.0) / 0.04).round() as i32);
            for a in 0..nx {
                for b in 0..ny {
                    let at = |a: i32, b: i32| {
                        let x = x.0 + a as f32 * 0.04;
                        [x, y.0 + b as f32 * 0.04, 0.8 - (0.8 - low) * (x.abs() / 1.0).powi(4)]
                    };
                    let n = pos.len() as u32;
                    pos.extend([at(a, b), at(a + 1, b), at(a + 1, b + 1), at(a, b + 1)]);
                    idx.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
                }
            }
            Part { name: name.into(), kind: Kind::Paint, material: name.into(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
        };
        let opt = Options { fit: None, yaw: None, plain: false, finishes: ["front", "scuttle"].iter().map(|n| (n.to_string(), "paint".to_string())).collect() };
        let c = |x: f32, y: f32| [x, y, 0.8];
        let mut corners = vec![c(-0.6, 0.8), c(0.6, 0.8), c(0.6, 2.0), c(-0.6, 0.8), c(0.6, 2.0), c(-0.6, 2.0)];
        corners.iter_mut().filter(|c| c[1] > 1.9).for_each(|c| c[2] = 0.6);
        let panels = [Panel { name: "bonnet".into(), corners }];
        // its sides end above the wheels
        let mut parts = vec![front("front", (-1.0, 1.0), (0.2, 2.2), 0.55), front("scuttle", (-1.0, 1.0), (0.0, 0.16), 0.55)];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(done.len() == 1 && done[0].open, "{done:?}");
        assert_eq!(parts.iter().map(|p| (p.name.as_str(), p.opens.is_some())).collect::<Vec<_>>(), [("scuttle", false), ("front", true)]);
        // with the wings' sides on it, it is the car's front and no bonnet
        let mut parts = vec![front("front", (-1.0, 1.0), (0.2, 2.2), 0.1)];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(!done[0].open && parts.iter().all(|p| p.opens.is_none()), "{done:?}");
    }

    #[test]
    fn the_engine_bay_stays_when_the_bonnet_opens() {
        // a sheet of 4 cm squares at height z; `up`: the way its triangles face
        let sheet = |name: &str, x: (f32, f32), y: (f32, f32), z: f32, up: f32| {
            let (mut pos, mut idx): (Vec<[f32; 3]>, Vec<u32>) = Default::default();
            let (nx, ny) = (((x.1 - x.0) / 0.04).round() as i32, ((y.1 - y.0) / 0.04).round() as i32);
            for a in 0..nx {
                for b in 0..ny {
                    let at = |a: i32, b: i32| [x.0 + a as f32 * 0.04, y.0 + b as f32 * 0.04, z];
                    let n = pos.len() as u32;
                    pos.extend([at(a, b), at(a + 1, b), at(a + 1, b + 1), at(a, b + 1)]);
                    idx.extend(if up > 0.0 { [n, n + 1, n + 2, n, n + 2, n + 3] } else { [n, n + 2, n + 1, n, n + 3, n + 2] });
                }
            }
            Part { name: name.into(), kind: Kind::Paint, material: name.into(), colour: None, nrm: vec![[0.0, 0.0, up]; pos.len()], pos, uv: None, idx, picture: None, drawn: None, tag: None, opens: None }
        };
        let opt = Options { fit: None, yaw: None, plain: false, finishes: ["skin", "wing", "lining", "cover", "clip", "pipe"].iter().map(|n| (n.to_string(), if *n == "skin" || *n == "wing" { "paint" } else { "plastic" }.to_string())).collect() };
        let c = |x: f32, y: f32| [x, y, 0.8];
        let panels = [Panel { name: "bonnet".into(), corners: vec![c(-0.6, 0.8), c(0.6, 0.8), c(0.6, 2.0), c(-0.6, 0.8), c(0.6, 2.0), c(-0.6, 2.0)] }];
        let mut parts = vec![
            sheet("skin", (-0.6, 0.6), (0.8, 2.0), 0.8, 1.0),
            sheet("wing", (0.64, 0.92), (0.8, 2.0), 0.8, 1.0),
            sheet("lining", (-0.4, 0.4), (1.0, 1.8), 0.77, -1.0),
            sheet("cover", (-0.4, 0.4), (1.0, 1.8), 0.75, 1.0),
            // neither way: on edge
            Part { nrm: vec![[1.0, 0.0, 0.0]; 4 * 2 * 2], ..sheet("clip", (0.0, 0.08), (1.2, 1.28), 0.765, 1.0) },
            Part { nrm: vec![[1.0, 0.0, 0.0]; 4 * 2 * 2], ..sheet("pipe", (0.2, 0.28), (1.2, 1.28), 0.753, 1.0) },
            // an engine through the bonnet, as painted as that
            Part { name: format!("{} | | | skin", crate::car_convert::MOTOR), ..sheet("skin", (-0.2, 0.2), (1.2, 1.6), 0.84, 1.0) },
        ];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(done[0].open, "{done:?}");
        let mut on: Vec<&str> = parts.iter().filter(|p| p.opens.is_some()).map(|p| p.name.as_str()).collect();
        on.sort();
        assert_eq!(on, ["clip", "lining", "skin"]);
        // its bonnets are upgrades: the rim of the bay is none
        let mut parts = vec![
            sheet("skin", (-0.6, -0.44), (0.8, 2.0), 0.78, 1.0),
            sheet("skin", (-0.44, 0.44), (0.8, 0.96), 0.78, 1.0),
            sheet("skin", (0.44, 0.6), (0.8, 2.0), 0.78, 1.0),
            sheet("wing", (0.64, 0.92), (0.8, 2.0), 0.8, 1.0),
        ];
        let done = open(&mut parts, &panels, &HashMap::new(), &opt);
        assert!(!done[0].open && parts.iter().all(|p| p.opens.is_none()), "{done:?}");
    }
}
