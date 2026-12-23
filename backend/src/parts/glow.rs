//! What shines in the lamps of a new body.
//!
//! The glass of a vehicle's lamps (shader 389206d1) only colours the light behind it: a converted car with nothing else in its
//! lamps stays dark when it brakes. What lights up evenly is the emitter's shader, 29648098, on the lamp's own bone (seen in
//! the game, 2026-12-20: a plate of it on `brakelight_m1` shines while braking, one on `indicator_rr` with the indicator, the
//! same plates on `*_glass` and on the chassis never). 65 of the game's 143 cars have such strips and rings in their lamps.
//!
//! So `plan` takes what lies behind a new lamp's glass (the rings, rods and bulbs of the model's lamp) for the emitter, or
//! a copy of the glass just behind it when there is nothing; headlights get a bulb. A lamp the model has no glass for shines
//! through its neighbour's: indicators through the tail light or the headlight, the brake light through the tail light.
//!
//! The emitter's material is put into a model that has none (`material`), and one of the meshes the old body left empty
//! draws with it (`spare`, `repoint`).

use super::*;

pub(super) const EMITTER: u32 = 0x2964_8098;
/// The look of the parts of `plan`.
pub(super) const LOOK: &str = "glow";
/// The emitter's picture on most cars, and an evenly lit spot of it.
const PICTURE: &str = "1918f352de57c135";
const SPOT: [f32; 2] = [0.624, 0.736];
/// The dark line across it (a fifth of the light): an indicator at full light is so bright that its orange turns white.
const DIM: [f32; 2] = [0.45, 0.508];

/// The spot of the picture the light on a bone is lit with.
pub(super) fn spot(bone: &str) -> [f32; 2] {
    if bone.to_ascii_lowercase().starts_with("indicator") { DIM } else { SPOT }
}
/// A model of the game with that material.
const FROM: &str = "levels.rpf/levels/americas/vehicles/vehicles_cars_convertible.rpf/zion2_hi.zft";
/// The squares lamps are looked at in, and how far behind the glass a light lies (metres).
const CELL: f32 = 0.0025;
const BEHIND: f32 = 0.004;

// ---- the material ----

fn u16_at(d: &[u8], o: usize) -> Option<usize> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?) as usize)
}
fn ptr(d: &[u8], virt: usize, o: usize) -> Option<usize> {
    let p = u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?);
    (0x5000_0000..0x5000_0000 + virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
}
fn put_ptr(d: &mut [u8], o: usize, to: usize) {
    d[o..o + 8].copy_from_slice(&(0x5000_0000 + to as u64).to_le_bytes());
}

/// A model's list of materials: where the group keeps it, the list and how many.
fn list(x: &Model) -> Option<(usize, usize, usize)> {
    let group = ptr(&x.d, x.virt, x.l.drawables.first()? + 0x10)?;
    Some((group, ptr(&x.d, x.virt, group + 0x10)?, u16_at(&x.d, group + 0x18)?))
}

/// The emitter's material of a model, with the usual picture.
fn own(x: &Model) -> Option<usize> {
    let res = sixng_core::resource::Resource { sys: x.d[..x.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let name = format!("{EMITTER:08x}");
    sixng_core::drawable::find_shaders(&res).iter().position(|s| s.name_hash == name && s.textures.iter().filter(|t| t.hash64 == PICTURE).count() == 2)
}

/// The pictures of a model's materials (of one, or all).
fn pictures(x: &Model, one: Option<usize>) -> BTreeSet<u64> {
    let res = sixng_core::resource::Resource { sys: x.d[..x.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let all = sixng_core::drawable::find_shaders(&res);
    all.iter().filter(|s| one.is_none_or(|i| s.index == i)).flat_map(|s| &s.textures).filter_map(|t| u64::from_str_radix(&t.hash64, 16).ok()).collect()
}

/// The number of the emitter's material in `x`, and the pictures the model didn't use before: the mod has to say so, or the game
/// doesn't load them with it and stops. A model without one gets a copy of another car's at the end of its virtual block.
pub(super) fn material(x: &mut Model, reader: &Reader, game: &Path) -> Result<(usize, Vec<u64>)> {
    if let Some(i) = own(x) {
        return Ok((i, Vec::new()));
    }
    let had = pictures(x, None);
    let from = Model::open(reader, game, FROM)?;
    let i = graft(x, &from, own(&from).context("no emitter's material to copy")?)?;
    ensure!(own(x) == Some(i), "the emitter's material didn't arrive");
    Ok((i, pictures(x, Some(i)).difference(&had).copied().collect()))
}

/// Has geometries drawn with other materials of the model: `(level, geometry, the material's number)`. The game's models never have two
/// meshes of one material in the same list of meshes, and it draws only the first of such (2026-12-22: a converted Silvia had no right
/// door and no mirrors), so a mesh whose list has the material already gets a copy of it.
pub(super) fn dress(x: &mut Model, geometries: &[(usize, usize, usize)]) -> Result<()> {
    let of = |x: &Model, level: usize, g: usize| x.l.models.iter().position(|(l, m)| *l == level && m.drawable == 0 && m.geoms.contains(&g)).context("no such geometry");
    // the copies there are, and which lists use which materials now
    let mut copies: Vec<(usize, usize)> = Vec::new();
    let mut used: Vec<Vec<usize>> = x.l.models.iter().map(|(_, m)| m.shaders.clone()).collect();
    for &(level, g, to) in geometries {
        let list = of(x, level, g)?;
        let place = x.l.models[list].1.geoms.iter().position(|&o| o == g).context("no such geometry")?;
        let free = std::iter::once(to).chain(copies.iter().filter(|c| c.0 == to).map(|c| c.1)).find(|s| !used[list].contains(s));
        let material = match free {
            Some(s) => s,
            None => {
                let from = Model::new(x.d.clone(), x.virt)?;
                let s = graft(x, &from, to)?;
                copies.push((to, s));
                s
            }
        };
        repoint(x, level, g, material)?;
        used[list][place] = material;
    }
    Ok(())
}

/// Copies the material `i` of `from` into `x`.
fn graft(x: &mut Model, from: &Model, i: usize) -> Result<usize> {
    let (s, v) = (&from.d, from.virt);
    let (_, all, _) = list(from).context("no list of materials")?;
    let at = |o: usize| ptr(s, v, o).context("a material of another form");
    // the record, its table of parameters, its values, its textures and their names
    let record = at(all + 8 * i)?;
    let (values, textures, table) = (at(record + 8)?, at(record + 0x10)?, at(record + 0x20)?);
    let (pictures, entries) = (s[table + 1] as usize, s[table + 4] as usize);
    ensure!(values < textures && textures - values < 0x1000 && pictures <= entries, "a material of another form");
    let mut chunks = vec![(record, 0x40), (table, 8 + 8 * entries), (values, textures - values), (textures, 8 * pictures)];
    let mut named = Vec::new();
    for t in (0..pictures).filter_map(|k| ptr(s, v, textures + 8 * k)) {
        chunks.push((t, 0x50));
        named.push(chunks.len());
        chunks.push((at(t + 0x30)?, 0x20));
    }
    ensure!(chunks.iter().all(|c| c.0 + c.1 <= v), "a material of another form");
    let (group, old, count) = list(x).context("no list of materials")?;
    let base = x.virt;
    ensure!(base % 16 == 0, "a virtual block of another size");
    let mut new: Vec<u8> = Vec::new();
    let mut to: Vec<usize> = Vec::new();
    for &(o, len) in &chunks {
        to.push(base + new.len());
        new.extend_from_slice(&s[o..o + len]);
        new.resize(new.len().next_multiple_of(16), 0);
    }
    // what points into the copied pieces points into the copies
    for (k, &(o, len)) in chunks.iter().enumerate() {
        for q in (0..len / 8).map(|q| 8 * q) {
            let Some(p) = ptr(s, v, o + q) else { continue };
            if let Some(j) = chunks.iter().position(|c| p >= c.0 && p < c.0 + c.1) {
                put_ptr(&mut new, to[k] - base + q, to[j] + p - chunks[j].0);
            }
        }
    }
    // a texture's name is an empty text, which the game's files take from the zeros of the record before: from its own here
    for k in named {
        let o = to[k] - base;
        ensure!(new[o + 0x15] == 0, "a texture's record of another form");
        put_ptr(&mut new, o, to[k] + 0x15);
    }
    let array = base + new.len();
    new.extend_from_slice(&x.d[old..old + 8 * count]);
    new.extend_from_slice(&(0x5000_0000 + to[0] as u64).to_le_bytes());
    new.resize(new.len().next_multiple_of(16), 0);
    let mut d = std::mem::take(&mut x.d);
    let virt = base + new.len();
    d.splice(base..base, new);
    put_ptr(&mut d, group + 0x10, array);
    // the count, and the room it has beside it
    let room = u16_at(&d, group + 0x1A).unwrap_or(0).max(count + 1);
    d[group + 0x18..group + 0x1A].copy_from_slice(&(count as u16 + 1).to_le_bytes());
    d[group + 0x1A..group + 0x1C].copy_from_slice(&(room as u16).to_le_bytes());
    *x = Model::new(d, virt)?;
    // nothing of it may still name a place of the other model
    let (all, inside) = (base..virt, |p: usize| (base..virt).contains(&p));
    ensure!(all.step_by(8).filter(|&o| o < array).filter_map(|o| ptr(&x.d, x.virt, o)).all(inside), "a pointer of the copied material was left");
    Ok(count)
}

/// Has the geometry `b` of a level drawn with the material `to`.
pub(super) fn repoint(x: &mut Model, level: usize, b: usize, to: usize) -> Result<()> {
    let at = x.l.models.iter().filter(|(l, m)| *l == level && m.drawable == 0).find_map(|(_, m)| m.geoms.iter().position(|&g| g == b).map(|k| (m.at, k)));
    let (model, k) = at.context("no such geometry")?;
    let o = ptr(&x.d, x.virt, model + 0x20).context("a model without materials")? + 2 * k;
    x.d[o..o + 2].copy_from_slice(&(to as u16).to_le_bytes());
    Ok(())
}

/// A mesh of the level that the old body left empty and no new part needs, with what the emitter's shader reads.
pub(super) fn spare(work: &Level, known: &[Known]) -> Option<usize> {
    let x = work.x;
    let taken: HashSet<usize> = known.iter().flat_map(|k| &k.looks).filter_map(|l| l.0.map(|l| l.geometry)).collect();
    let uses = |b: usize| x.l.models.iter().flat_map(|(_, m)| &m.geoms).filter(|&&g| g == b).count();
    let fits = |m: &Mesh| {
        let size = |slot: usize, bytes: usize| m.stream(slot).is_some_and(|s| s.size == bytes);
        m.idx.is_empty() && m.follows.is_none() && size(20, 2) && [24, 25, 28, 29].iter().all(|&s| size(s, 4))
    };
    // how many more meshes of its shader there are: the parts need the body's, the glass and the lamps' glass
    let more = |g: &(usize, u32)| work.geoms.iter().filter(|o| o.1 == g.1 && o.0 != g.0 && !work.meshes[&o.0].pos.is_empty()).count();
    work.geoms
        .iter()
        .filter(|g| g.1 != crate::livery::DECAL && !taken.contains(&g.0) && uses(g.0) == 1 && fits(&work.meshes[&g.0]))
        .filter_map(|g| {
            let rank = match g.1 {
                EMITTER => 0,
                s if BODY.contains(&s) => (more(g) > 1).then_some(3)?,
                LAMP_GLASS | GLASS => (more(g) > 0).then_some(2)?,
                _ => 1,
            };
            Some((rank, g.0))
        })
        .min()
        .map(|g| g.1)
}

// ---- what shines ----

pub(super) struct Glow {
    /// the glass that is left of the new lamps, by the edit and its part
    pub glass: HashMap<(usize, usize), Vec<Piece>>,
    /// what shines, on its lamp's bone, in the model's space
    pub lit: Vec<(Add, Vec<Piece>)>,
    /// the points of light of each lamp (the game's bright dots of its bulbs and LEDs), in the model's space
    pub points: BTreeMap<String, Vec<[f32; 3]>>,
}

/// The most points of light a lamp gets (the game's have up to 99; most 1 to 8), and the least light that is one (m²).
const MOST_POINTS: usize = 24;
const LEAST_LED: f32 = 2e-6;
/// Lights nearer than that are one (m).
const NEAR: f32 = 0.015;

/// One point of light for each of `islands` (the middles of the LEDs, rings and bulbs behind a lamp's glass), as many as
/// fit: those beside each other become one.
fn points_of(islands: &[&[Tri]], s: &Sheet) -> Vec<[f32; 3]> {
    let middles: Vec<([f32; 3], f32)> = islands
        .iter()
        .filter_map(|tris| {
            let (mut sum, mut area) = ([0.0f32; 3], 0.0f32);
            for (p, _) in tris.iter() {
                let a = 0.5 * ms::dot(ms::cross(sub(p[1], p[0]), sub(p[2], p[0])), ms::cross(sub(p[1], p[0]), sub(p[2], p[0]))).sqrt();
                if !a.is_finite() {
                    continue;
                }
                for k in 0..3 {
                    sum[k] += a * (p[0][k] + p[1][k] + p[2][k]) / 3.0;
                }
                area += a;
            }
            (area >= LEAST_LED).then(|| (sum.map(|c| c / area), area))
        })
        .collect();
    // the parts of one light (a ring's inner and outer edge, a bulb in its holder) are one
    let mut kept: Vec<([f32; 3], f32)> = Vec::new();
    for (m, a) in middles {
        match kept.iter_mut().find(|k| dist(k.0, m) < NEAR) {
            Some(k) => {
                let all = k.1 + a;
                k.0 = std::array::from_fn(|c| (k.0[c] * k.1 + m[c] * a) / all);
                k.1 = all;
            }
            None => kept.push((m, a)),
        }
    }
    let mut middles = kept;
    // too many: those in one square of the lamp's face become one, the squares larger until they fit
    let mut cell = 0.005;
    while middles.len() > MOST_POINTS && cell < 1.0 {
        let mut merged: BTreeMap<[i32; 2], ([f32; 3], f32)> = BTreeMap::new();
        for (m, a) in &middles {
            let key = [ms::dot(*m, s.across), ms::dot(*m, s.up)].map(|c| (c / cell).floor() as i32);
            let e = merged.entry(key).or_insert(([0.0; 3], 0.0));
            for k in 0..3 {
                e.0[k] += m[k] * a;
            }
            e.1 += a;
        }
        middles = merged.into_values().map(|(m, a)| (m.map(|c| c / a), a)).collect();
        cell *= 1.5;
    }
    order(middles.into_iter().map(|m| m.0).collect())
}

/// Points of light spread over what shines of a lamp with nothing behind its glass: one every 6 cm across it, at most
/// `MOST_POINTS`.
fn spread(p: &[Piece], s: Option<&Sheet>) -> Vec<[f32; 3]> {
    // what shines, a point every centimetre or so
    let mut all: Vec<[f32; 3]> = Vec::new();
    for p in p {
        for t in p.idx.chunks_exact(3) {
            let c = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
            let long = [(0, 1), (1, 2), (2, 0)].iter().map(|&(a, b)| dist(c[a], c[b])).fold(0.0, f32::max);
            let steps = ((long / 0.01).ceil() as usize).clamp(1, 100);
            for a in 0..=steps {
                for b in 0..=steps - a {
                    let (u, v) = (a as f32 / steps as f32, b as f32 / steps as f32);
                    all.push(std::array::from_fn(|k| c[0][k] * (1.0 - u - v) + c[1][k] * u + c[2][k] * v));
                }
            }
        }
    }
    if all.is_empty() {
        return Vec::new();
    }
    let mid: [f32; 3] = std::array::from_fn(|k| all.iter().map(|v| v[k]).sum::<f32>() / all.len() as f32);
    let Some(s) = s else { return vec![mid] };
    let across = all.iter().map(|v| ms::dot(sub(*v, mid), s.across));
    let (lo, hi) = across.fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c), b.max(c)));
    let n = (((hi - lo) / 0.06).round() as usize).clamp(1, MOST_POINTS);
    // each at the middle of what shines in its slice
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (lo + (hi - lo) * i as f32 / n as f32, lo + (hi - lo) * (i + 1) as f32 / n as f32);
        let here: Vec<&[f32; 3]> = all.iter().filter(|v| (a..=b).contains(&ms::dot(sub(**v, mid), s.across))).collect();
        if !here.is_empty() {
            out.push(std::array::from_fn(|k| here.iter().map(|v| v[k]).sum::<f32>() / here.len() as f32));
        }
    }
    order(out)
}

/// Points from the car's middle outwards, then from the bottom up (the game's run along a lamp).
fn order(mut p: Vec<[f32; 3]>) -> Vec<[f32; 3]> {
    p.sort_by(|a, b| a[0].abs().total_cmp(&b[0].abs()).then(a[2].total_cmp(&b[2])));
    p
}

/// A triangle of a new lamp, in the model's space: its corners and their normals.
type Tri = ([[f32; 3]; 3], [[f32; 3]; 3]);

/// A new lamp: its islands of triangles, each with the edit, the part, the piece and the triangles it is of.
struct Lamp {
    name: String,
    islands: Vec<(Vec<Tri>, (usize, usize, usize, Vec<usize>))>,
}

/// A lamp seen from outside: how far out its islands come in each square.
struct Sheet {
    out: [f32; 3],
    across: [f32; 3],
    up: [f32; 3],
    cells: HashMap<[i32; 2], Vec<(usize, f32)>>,
}

impl Sheet {
    fn of(islands: &[&[Tri]]) -> Option<Sheet> {
        let all = || islands.iter().flat_map(|i| i.iter());
        let count = all().count().max(1) as f32;
        let mid = all().map(|t| (t.0[0][1] + t.0[1][1] + t.0[2][1]) / 3.0).sum::<f32>() / count;
        let back = if mid < 0.0 { -1.0 } else { 1.0 };
        // the way it faces: of what looks out of the car at all
        let mut out = [0.0, 1e-9 * back, 0.0];
        for (p, n) in all() {
            let c = ms::cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let area = ms::dot(c, c).sqrt();
            let n = ms::unit(std::array::from_fn(|k| n[0][k] + n[1][k] + n[2][k]));
            if n[1] * back > 0.2 && area.is_finite() {
                out = std::array::from_fn(|k| out[k] + n[k] * area);
            }
        }
        let out = ms::unit(out);
        let across = ms::unit(ms::cross(out, [0.0, 0.0, 1.0]));
        let mut s = Sheet { out, across, up: ms::cross(across, out), cells: HashMap::new() };
        if !s.out.iter().chain(&s.across).chain(&s.up).all(|c| c.is_finite()) {
            return None;
        }
        for (i, tris) in islands.iter().enumerate() {
            for (p, _) in tris.iter() {
                let long = [(0, 1), (1, 2), (2, 0)].iter().map(|&(a, b)| dist(p[a], p[b])).fold(0.0, f32::max);
                let steps = ((long / (0.7 * CELL)).ceil() as usize).clamp(1, 400);
                for a in 0..=steps {
                    for b in 0..=steps - a {
                        let (u, v) = (a as f32 / steps as f32, b as f32 / steps as f32);
                        let q: [f32; 3] = std::array::from_fn(|k| p[0][k] * (1.0 - u - v) + p[1][k] * u + p[2][k] * v);
                        let (cell, deep) = (s.cell(q), ms::dot(q, s.out));
                        let here = s.cells.entry(cell).or_default();
                        match here.iter_mut().find(|h| h.0 == i) {
                            Some(h) => h.1 = h.1.max(deep),
                            None => here.push((i, deep)),
                        }
                    }
                }
            }
        }
        Some(s)
    }

    fn cell(&self, p: [f32; 3]) -> [i32; 2] {
        [ms::dot(p, self.across), ms::dot(p, self.up)].map(|c| (c / CELL).floor() as i32)
    }

    /// How far out the outermost glass is round a square.
    fn skin(&self, c: [i32; 2]) -> Option<f32> {
        let deep = |c: [i32; 2]| self.cells.get(&c).and_then(|h| h.iter().map(|h| h.1).max_by(f32::total_cmp));
        deep(c)?;
        (-1..=1).flat_map(|a| (-1..=1).map(move |b| [c[0] + a, c[1] + b])).filter_map(deep).min_by(f32::total_cmp)
    }

    /// The islands (of `count`) that lie behind the others, and the share of the lamp they fill.
    fn behind(&self, count: usize) -> (Vec<bool>, f32) {
        let (mut mine, mut hidden) = (vec![0usize; count], vec![0usize; count]);
        for here in self.cells.values() {
            for &(i, deep) in here {
                mine[i] += 1;
                hidden[i] += here.iter().any(|o| o.0 != i && o.1 > deep + 0.0015) as usize;
            }
        }
        let inner: Vec<bool> = (0..count).map(|i| mine[i] > 0 && hidden[i] * 10 >= mine[i] * 6).collect();
        let filled = self.cells.values().filter(|h| h.iter().any(|h| inner[h.0])).count();
        (inner, filled as f32 / self.cells.len().max(1) as f32)
    }

    /// A round light of radius `r` just behind the glass, as near to `at` as the glass has room for it.
    fn bulb(&self, at: [f32; 3], r: f32) -> Option<Piece> {
        let near = (r / CELL) as i32;
        let want = self.cell(at);
        let room = |c: [i32; 2]| {
            let (mut had, mut all) = (0, 0);
            for a in (-near..=near).step_by(2) {
                for b in (-near..=near).step_by(2).filter(|b| a * a + b * b <= near * near) {
                    all += 1;
                    had += self.cells.contains_key(&[c[0] + a, c[1] + b]) as i32;
                }
            }
            had as f32 / all.max(1) as f32
        };
        let off = |c: [i32; 2]| ((c[0] - want[0]) as f32).hypot((c[1] - want[1]) as f32) * CELL;
        let mut cells: Vec<[i32; 2]> = self.cells.keys().copied().collect();
        cells.sort_unstable();
        let mid = cells.into_iter().map(|c| (room(c) - 4.0 * off(c), c)).max_by(|a, b| a.0.total_cmp(&b.0))?.1;
        let place = |a: f32, b: f32| -> Option<[f32; 3]> {
            let c = [mid[0] + a.round() as i32, mid[1] + b.round() as i32];
            let deep = self.skin(c)? - BEHIND;
            Some(std::array::from_fn(|k| self.across[k] * (c[0] as f32 + 0.5) * CELL + self.up[k] * (c[1] as f32 + 0.5) * CELL + self.out[k] * deep))
        };
        const ROUND: usize = 20;
        let mut p = empty();
        p.pos.push(place(0.0, 0.0)?);
        for ring in 1..=3 {
            for k in 0..ROUND {
                let turn = k as f32 / ROUND as f32 * std::f32::consts::TAU;
                let far = near as f32 * ring as f32 / 3.0;
                // where the glass ends the light does too
                let reach = (0..10).map(|s| far * (1.0 - 0.1 * s as f32)).find_map(|far| place(turn.cos() * far, turn.sin() * far));
                p.pos.push(reach.unwrap_or(p.pos[0]));
            }
        }
        let at = |ring: usize, k: usize| if ring == 0 { 0 } else { (1 + (ring - 1) * ROUND + k % ROUND) as u32 };
        for ring in 0..3 {
            for k in 0..ROUND {
                p.idx.extend([at(ring, k), at(ring + 1, k), at(ring + 1, k + 1)]);
                if ring > 0 {
                    p.idx.extend([at(ring, k), at(ring + 1, k + 1), at(ring, k + 1)]);
                }
            }
        }
        // the front of a triangle is where its corners go round to the left
        let t = [0, 1, 2].map(|k| p.pos[p.idx[k] as usize]);
        if ms::dot(ms::cross(sub(t[1], t[0]), sub(t[2], t[0])), self.out) < 0.0 {
            p.idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
        }
        p.nrm = vec![self.out; p.pos.len()];
        Some(p)
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    ms::dot(d, d).sqrt()
}
fn empty() -> Piece {
    Piece { pos: Vec::new(), nrm: Vec::new(), uv: None, idx: Vec::new(), shader: None, colours: None, name: "a lamp's light".into(), picture: None }
}

/// Triangles as a part, each point moved by `by` times its normal.
fn piece<'a>(tris: impl Iterator<Item = &'a Tri>, by: f32) -> Piece {
    let mut p = empty();
    let mut at: HashMap<[u32; 6], u32> = HashMap::new();
    for (pos, nrm) in tris {
        for k in 0..3 {
            let (a, n) = (pos[k], nrm[k]);
            let i = *at.entry([a[0], a[1], a[2], n[0], n[1], n[2]].map(f32::to_bits)).or_insert_with(|| {
                p.pos.push(std::array::from_fn(|c| a[c] + n[c] * by));
                p.nrm.push(n);
                p.pos.len() as u32 - 1
            });
            p.idx.push(i);
        }
    }
    p
}

fn moved(p: &Piece, by: [f32; 3]) -> Piece {
    Piece { pos: p.pos.iter().map(|v| std::array::from_fn(|k| v[k] + by[k])).collect(), ..p.clone() }
}

/// The lamps a plan puts on the car, with their triangles in the model's space.
fn lamps_of(m: &ModelPlan, sources: &Sources) -> Result<Vec<Lamp>> {
    let mut lamps: Vec<Lamp> = Vec::new();
    for (ei, e) in m.edits.iter().enumerate() {
        for (ai, a) in e.add.iter().enumerate().filter(|(_, a)| a.look.as_deref().and_then(lens_tint).is_some()) {
            let Some(name) = a.bone.as_ref().or(e.bones.first()).map(|n| n.to_ascii_lowercase()) else { continue };
            let name = name.trim_end_matches("_glass").to_owned();
            if !is_light(&name) || name.starts_with("platelight") {
                continue;
            }
            let t = to_model(&matrix(&a.matrix)?);
            let (nm, _) = cc::normal_matrix(&t);
            let k = lamps.iter().position(|l| l.name == name).unwrap_or_else(|| {
                lamps.push(Lamp { name, islands: Vec::new() });
                lamps.len() - 1
            });
            for (pi, p) in sources[&(a.from.clone(), a.from_bones.clone())].iter().enumerate() {
                let pos: Vec<[f32; 3]> = p.pos.iter().map(|&v| cc::apply(&t, v)).collect();
                let nrm: Vec<[f32; 3]> = p.nrm.iter().map(|&n| ms::unit(std::array::from_fn(|r| ms::dot(nm[r], n)))).collect();
                for tris in cc::islands(&pos, &p.idx) {
                    let of = |t: &usize| -> Tri {
                        let i: [usize; 3] = std::array::from_fn(|k| p.idx[3 * t + k] as usize);
                        (i.map(|i| pos[i]), i.map(|i| nrm[i]))
                    };
                    lamps[k].islands.push((tris.iter().map(of).collect(), (ei, ai, pi, tris)));
                }
            }
        }
    }
    Ok(lamps)
}

/// What shines in the new lamps of a model (`x`: its nearest, as the game has it). None when the plan has no lamps.
pub(super) fn plan(m: &ModelPlan, sources: &Sources, x: &Model) -> Result<Option<Glow>> {
    let off = |n: &str| m.lights.iter().any(|l| l.off && l.bone.eq_ignore_ascii_case(n));
    let lamps = lamps_of(m, sources)?;
    if lamps.is_empty() {
        return Ok(None);
    }
    // the lamps that keep something of their own from the stock car
    let gone = |b: &str| m.edits.iter().any(|e| e.remove && (e.bones.is_empty() || e.bones.iter().any(|n| n.eq_ignore_ascii_case(b))));
    let mut left: HashSet<String> = HashSet::new();
    for (g, _) in x.level(0).into_iter().filter(|g| [LAMP_GLASS, EMITTER].contains(&g.1)) {
        let mesh = x.mesh(g)?;
        let bones: HashSet<Option<u16>> = mesh.idx.chunks_exact(3).map(|t| mesh.triangle_bone(t)).collect();
        left.extend(bones.into_iter().map(|b| x.bone_name(b).to_ascii_lowercase()).filter(|n| !gone(n)).map(|n| n.trim_end_matches("_glass").to_owned()));
    }
    let places = x.moved(&m.lights)?;
    // a lamp of the car that can shine, and where
    let lamp = |n: &str| {
        x.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)).filter(|_| !off(n)).map(|i| {
            let w = places[i].unwrap_or(x.bones[i].world);
            [w[3][0], w[3][1], w[3][2]]
        })
    };
    let bare = |n: &str| !left.contains(n) && !lamps.iter().any(|l| l.name == n);
    let mut shine: Vec<(String, Piece, [f32; 3])> = Vec::new();
    let mut points: BTreeMap<String, Vec<[f32; 3]>> = BTreeMap::new();
    let mut sheets: HashMap<String, Sheet> = HashMap::new();
    let mut out: HashMap<(usize, usize, usize), HashSet<usize>> = HashMap::new();
    for l in &lamps {
        let Some(at) = lamp(&l.name) else { continue };
        let shapes: Vec<&[Tri]> = l.islands.iter().map(|i| i.0.as_slice()).collect();
        let Some(s) = Sheet::of(&shapes) else { continue };
        let (inner, filled) = s.behind(shapes.len());
        // a point of light for each LED, ring or bulb behind the glass
        let behind: Vec<&[Tri]> = shapes.iter().zip(&inner).filter(|i| *i.1).map(|i| *i.0).collect();
        let own = points_of(&behind, &s);
        if !own.is_empty() {
            points.insert(l.name.clone(), own);
        }
        if l.name.starts_with("headlight") || l.name.starts_with("foglight") {
            if let Some(p) = s.bulb(at, 0.032) {
                points.entry(l.name.clone()).or_insert_with(|| vec![p.pos[0]]);
                shine.push((l.name.clone(), p, s.out));
            }
            sheets.insert(l.name.clone(), s);
            continue;
        }
        let mut p = piece(l.islands.iter().zip(&inner).filter(|i| *i.1).flat_map(|i| &i.0.0), 0.0);
        for (i, _) in l.islands.iter().zip(&inner).filter(|i| *i.1) {
            out.entry((i.1.0, i.1.1, i.1.2)).or_default().extend(&i.1.3);
        }
        // nothing much in it: all of it shines
        if filled < 0.05 {
            let faces = |t: &&Tri| t.1.iter().map(|n| ms::dot(*n, s.out)).sum::<f32>() > 0.0;
            let shell = piece(l.islands.iter().zip(&inner).filter(|i| !*i.1).flat_map(|i| &i.0.0).filter(faces), -BEHIND);
            let from = p.pos.len() as u32;
            p.pos.extend(shell.pos);
            p.nrm.extend(shell.nrm);
            p.idx.extend(shell.idx.iter().map(|i| i + from));
        }
        if !p.idx.is_empty() {
            shine.push((l.name.clone(), p, s.out));
        }
        sheets.insert(l.name.clone(), s);
    }
    // an indicator without glass shines through the lamp beside it
    for (name, left_side, front) in [("indicator_lf", true, true), ("indicator_rf", false, true), ("indicator_lr", true, false), ("indicator_rr", false, false)] {
        let Some(at) = lamp(name).filter(|_| bare(name)) else { continue };
        let kinds: &[&str] = if front { &["headlight", "drlight"] } else { &["taillight", "brakelight"] };
        let beside = |t: &&Tri| {
            let c: [f32; 3] = std::array::from_fn(|k| (t.0[0][k] + t.0[1][k] + t.0[2][k]) / 3.0);
            (c[0] < 0.0) == left_side && (c[1] > 0.0) == front && c[0].abs() > 0.3
        };
        let tris: Vec<Tri> = lamps.iter().filter(|l| kinds.iter().any(|k| l.name.starts_with(k))).flat_map(|l| &l.islands).flat_map(|i| &i.0).filter(beside).copied().collect();
        if tris.is_empty() {
            continue;
        }
        if let Some((p, way)) = Sheet::of(&[&tris]).and_then(|s| Some((s.bulb(at, 0.045)?, s.out))) {
            shine.push((name.to_owned(), p, way));
        }
    }
    // brake lights without glass shine where the tail lights do, and the other way round
    for (kind, from) in [("brakelight", "taillight"), ("taillight", "brakelight")] {
        let any = lamps.iter().any(|l| l.name.starts_with(kind)) || left.iter().any(|l| l.starts_with(kind));
        let ones: Vec<(String, f32)> = [[("_l", -1.0), ("_r", 1.0)], [("_m1", -1.0), ("_m2", 1.0)], [("_m", 0.0), ("", 0.0)]]
            .iter()
            .map(|two| two.iter().map(|(end, side)| (format!("{kind}{end}"), *side)).filter(|n| lamp(&n.0).is_some()).collect::<Vec<_>>())
            .find(|two| !two.is_empty())
            .unwrap_or_default();
        if any || ones.is_empty() {
            continue;
        }
        let theirs: Vec<(Piece, [f32; 3])> = shine.iter().filter(|s| s.0.starts_with(from)).map(|s| (s.1.clone(), s.2)).collect();
        for (name, side) in ones {
            for (p, way) in theirs.iter().filter(|(p, _)| side * p.pos.iter().map(|v| v[0]).sum::<f32>() >= 0.0) {
                shine.push((name.clone(), moved(p, way.map(|c| c * 0.0015)), *way));
            }
        }
    }
    let mut glass: HashMap<(usize, usize), Vec<Piece>> = HashMap::new();
    for &(ei, ai, _) in out.keys() {
        let a = &m.edits[ei].add[ai];
        glass.entry((ei, ai)).or_insert_with(|| {
            let all = sources[&(a.from.clone(), a.from_bones.clone())].iter().enumerate();
            all.map(|(pi, p)| {
                let gone = out.get(&(ei, ai, pi));
                let idx = p.idx.chunks_exact(3).enumerate().filter(|(t, _)| !gone.is_some_and(|g| g.contains(t))).flat_map(|t| t.1).copied().collect();
                Piece { idx, ..p.clone() }
            })
            .collect()
        });
    }
    // a lamp with nothing behind its glass, or that shines through another's, has points over what shines of it
    let names: BTreeSet<&String> = shine.iter().map(|s| &s.0).collect();
    for name in names {
        if points.contains_key(name) {
            continue;
        }
        let pieces: Vec<Piece> = shine.iter().filter(|s| &s.0 == name).map(|s| s.1.clone()).collect();
        let own = spread(&pieces, sheets.get(name.as_str()));
        if !own.is_empty() {
            points.insert(name.clone(), own);
        }
    }
    points.retain(|name, _| shine.iter().any(|s| &s.0 == name));
    let lit = shine.into_iter().map(|(bone, p, _)| (Add { bone: Some(bone), look: Some(LOOK.into()), whole: true, ..Default::default() }, vec![p])).collect();
    Ok(Some(Glow { glass, lit, points }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat plate facing backwards (-y), `w` by `h` metres around (x, z), at `y`.
    fn plate(x: f32, z: f32, w: f32, h: f32, y: f32) -> Vec<Tri> {
        let p = |a: f32, b: f32| [x + a * w / 2.0, y, z + b * h / 2.0];
        let n = [[0.0, -1.0, 0.0]; 3];
        vec![([p(-1.0, -1.0), p(1.0, -1.0), p(1.0, 1.0)], n), ([p(-1.0, -1.0), p(1.0, 1.0), p(-1.0, 1.0)], n)]
    }

    #[test]
    fn what_lies_behind_the_glass_shines() {
        // a lamp's glass with a ring's worth of light 2 cm behind it, and a chrome frame beside it
        let (glass, light, frame) = (plate(-0.6, 0.5, 0.2, 0.2, -2.2), plate(-0.6, 0.5, 0.1, 0.1, -2.18), plate(-0.45, 0.5, 0.06, 0.2, -2.2));
        let s = Sheet::of(&[&glass, &light, &frame]).unwrap();
        assert!(s.out[1] < -0.99, "it looks backwards: {:?}", s.out);
        let (inner, filled) = s.behind(3);
        assert_eq!(inner, [false, true, false]);
        assert!((0.1..0.3).contains(&filled), "{filled}");
        // glass alone has nothing behind it
        let s = Sheet::of(&[&glass]).unwrap();
        assert_eq!(s.behind(1), (vec![false], 0.0));
    }

    #[test]
    fn a_bulb_stays_behind_the_glass() {
        let glass = plate(0.6, 0.5, 0.2, 0.2, -2.2);
        let s = Sheet::of(&[&glass]).unwrap();
        // asked for next to the lamp, it goes where the glass has room
        let p = s.bulb([0.75, -2.1, 0.5], 0.04).unwrap();
        assert!(p.pos.iter().all(|v| (0.49..0.71).contains(&v[0]) && (0.39..0.61).contains(&v[2])), "past the glass");
        assert!(p.pos.iter().all(|v| v[1] > -2.2 && v[1] < -2.19), "not just behind it");
        let wide = p.pos.iter().map(|v| v[0]).fold(f32::MIN, f32::max) - p.pos.iter().map(|v| v[0]).fold(f32::MAX, f32::min);
        assert!((0.07..0.085).contains(&wide), "{wide}");
        // and every triangle faces out
        for t in p.idx.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
            assert!(ms::cross(sub(b, a), sub(c, a))[1] <= 1e-9);
        }
    }

    #[test]
    fn each_led_behind_the_glass_is_a_point_of_light() {
        // a tail light's glass with three LEDs 2 cm behind it, and a screw too small to be one
        let glass = plate(-0.6, 0.5, 0.3, 0.1, -2.2);
        let leds: Vec<Vec<Tri>> = [-0.7, -0.6, -0.5].iter().map(|&x| plate(x, 0.5, 0.02, 0.02, -2.18)).collect();
        let screw = plate(-0.62, 0.53, 0.001, 0.001, -2.18);
        let mut all: Vec<&[Tri]> = vec![&glass];
        all.extend(leds.iter().map(|l| l.as_slice()));
        all.push(&screw);
        let s = Sheet::of(&all).unwrap();
        let p = points_of(&all[1..], &s);
        assert_eq!(p.len(), 3, "{p:?}");
        // from the middle of the car outwards
        assert!((p[0][0] + 0.5).abs() < 1e-4 && (p[2][0] + 0.7).abs() < 1e-4, "{p:?}");
        assert!(p.iter().all(|q| (q[1] + 2.18).abs() < 1e-4 && (q[2] - 0.5).abs() < 1e-4));
        // a hundred LEDs become at most MOST_POINTS
        let many: Vec<Vec<Tri>> = (0..100).map(|k| plate(-0.8 + 0.003 * k as f32, 0.5, 0.0015, 0.0015, -2.18)).collect();
        let many: Vec<&[Tri]> = many.iter().map(|l| l.as_slice()).collect();
        let p = points_of(&many, &s);
        assert!((2..=MOST_POINTS).contains(&p.len()), "{}", p.len());
    }

    #[test]
    fn a_strip_with_nothing_behind_it_has_points_along_it() {
        let strip = plate(0.0, 0.6, 0.3, 0.02, -2.2);
        let s = Sheet::of(&[&strip]).unwrap();
        let p = spread(&[piece(strip.iter(), 0.0)], Some(&s));
        assert_eq!(p.len(), 5, "{p:?}");
        assert!(p.iter().all(|q| q[0].abs() <= 0.15 && (q[2] - 0.6).abs() < 0.011));
    }

    #[test]
    fn indicators_are_dimmer() {
        assert_eq!(spot("indicator_lr"), DIM);
        assert_eq!(spot("Indicator_RF"), DIM);
        assert_eq!(spot("taillight_l"), SPOT);
    }
}
