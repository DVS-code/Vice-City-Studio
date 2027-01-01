//! What shines in the lamps of a new body.
//!
//! The glass of a vehicle's lamps (shader 389206d1) only colours the light behind it: a converted car with nothing else in its
//! lamps stays dark when it brakes. What lights up evenly is the emitter's shader, 29648098, on the lamp's own bone (seen in
//! the game, 2026-12-20: a plate of it on `brakelight_m1` shines while braking, one on `indicator_rr` with the indicator, the
//! same plates on `*_glass` and on the chassis never). 65 of the game's 143 cars have such strips and rings in their lamps.
//!
//! So `plan` takes what lies behind a new lamp's glass (the rings, rods and bulbs of the model's lamp) for the emitter, or
//! a copy of the glass just behind it when there is nothing. A lamp the model has no glass for shines through its neighbour's:
//! indicators through the tail light or the headlight, the brake light through the tail light.
//!
//! The emitter is white when it is off: a round of it in a headlight was a white dot by day (seen in the game, 2026-12-27). The game's
//! cars have a bulb of another material there (`BULB`, on 251 of its 252 cars with headlights), dark until it is lit, so headlights, fog
//! lamps and the front indicators in them get the stock car's own bulb, on its own mesh.
//!
//! It is black at night while it is off, and hides what is behind it: a brake light on top of the tail light put that out (GT3 RS), and a round
//! rear indicator was a black ball in it (both seen in the game, 2026-12-27). Lamps that share a glass each have every second line of it.
//!
//! The emitter's material is put into a model that has none (`material`), and one of the meshes the old body left empty
//! draws with it (`spare`, `repoint`).

use super::*;

pub(super) const EMITTER: u32 = 0x2964_8098;
/// What the bulbs and reflectors of the game's lamps are drawn with.
pub(super) const BULB: u32 = 0x03b2_7476;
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
/// The least half width of a bulb (metres).
const LEAST_BULB: f32 = 0.024;
/// How wide the lines are that lamps shining through the same glass share it in (metres), and the least an indicator needs of them (square
/// metres).
const BAND: f32 = 0.004;
const LEAST_LINES: f32 = 0.0006;
const MOST_LINES: usize = 12_000;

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

/// A mesh of the level that the old body left empty and no new part needs, with what the emitter's shader reads. `bones`: what it has to
/// name. One that names them in a single byte does where they are low enough: the '72 Tulip's middle model has no other empty one, and a
/// CT5-V on it had lamps that never shone (2027-01-01).
pub(super) fn spare(work: &Level, known: &[Known], bones: &[u16]) -> Option<usize> {
    let x = work.x;
    let taken: HashSet<usize> = known.iter().flat_map(|k| &k.looks).filter_map(|l| l.0.map(|l| l.geometry)).collect();
    let uses = |b: usize| x.l.models.iter().flat_map(|(_, m)| &m.geoms).filter(|&&g| g == b).count();
    let fits = |m: &Mesh| {
        let size = |slot: usize, bytes: usize| m.stream(slot).is_some_and(|s| s.size == bytes);
        let wide = size(20, 2);
        let names = wide || size(20, 1) && bones.iter().all(|&b| b < 256);
        (m.idx.is_empty() && m.follows.is_none() && names && [24, 25, 28, 29].iter().all(|&s| size(s, 4))).then_some(!wide)
    };
    // how many more meshes of its shader there are: the parts need the body's, the glass and the lamps' glass
    let more = |g: &(usize, u32)| work.geoms.iter().filter(|o| o.1 == g.1 && o.0 != g.0 && !work.meshes[&o.0].pos.is_empty()).count();
    work.geoms
        .iter()
        .filter(|g| g.1 != crate::livery::DECAL && !taken.contains(&g.0) && uses(g.0) == 1)
        .filter_map(|g| {
            let narrow = fits(&work.meshes[&g.0])?;
            let rank = match g.1 {
                EMITTER => 0,
                // the new lamps' bulbs go there
                BULB => 4,
                s if BODY.contains(&s) => (more(g) > 1).then_some(3)?,
                LAMP_GLASS | GLASS => (more(g) > 0).then_some(2)?,
                _ => 1,
            };
            Some((narrow, rank, g.0))
        })
        .min()
        .map(|g| g.2)
}

/// The bones of a model that what shines hangs on.
pub(super) fn lit_bones(x: &Model, glow: &Glow) -> Vec<u16> {
    let names: BTreeSet<&str> = glow.lit.iter().filter_map(|(a, _)| a.bone.as_deref()).collect();
    (0..x.bones.len()).filter(|&i| names.iter().any(|n| x.bones[i].name.eq_ignore_ascii_case(n))).map(|i| i as u16).collect()
}

/// How much of each bone's lamps shines, in square metres: of geometries drawn with the emitter or as bulbs.
pub(super) fn area_of(mesh: &Mesh, all: &mut HashMap<u16, f32>) {
    for t in mesh.idx.chunks_exact(3) {
        let Some(b) = mesh.triangle_bone(t) else { continue };
        let [a, c, d] = [0, 1, 2].map(|k| mesh.pos[t[k] as usize]);
        let n = ms::cross(sub(c, a), sub(d, a));
        *all.entry(b).or_default() += ms::dot(n, n).sqrt() / 2.0;
    }
}

/// Where a vehicle's model says how much of each lamp shines: the bones' numbers, the areas, how many. Two lists the head of the model
/// points to, each from its own place. The values are those of what it has in all its levels (measured on stock cars, 2027-01-01).
fn areas(x: &Model) -> Option<(usize, usize, usize)> {
    const BONES: u32 = 0xdb82_b1cc;
    const AREAS: u32 = 0xfae1_878f;
    let (d, v) = (&x.d, x.virt);
    let u32_at = |o: usize| (o + 4 <= v).then(|| u32::from_le_bytes(d[o..o + 4].try_into().unwrap()));
    let head = ptr(d, v, ptr(d, v, ptr(d, v, 24)? + 24)? + 80)?;
    if u32_at(head + 120)? != BONES || u32_at(head + 152)? != AREAS {
        return None;
    }
    let n = u32_at(head + 136)? as usize;
    let (bones, values) = (head + 144 + u32_at(head + 144)? as usize, head + 176 + u32_at(head + 176)? as usize);
    (n <= 512 && u32_at(head + 168)? as usize == n && bones + 4 * n <= v && values + 4 * n <= v).then_some((bones, values, n))
}

/// Writes how much of each lamp shines now, where that changed: the game shares a lamp's light out over it. A lamp with nothing that shines keeps what it has. Returns the lamps that shine and aren't in the list.
pub(super) fn set_areas(x: &mut Model, was: &HashMap<u16, f32>, now: &HashMap<u16, f32>) -> Vec<String> {
    let Some((bones, values, n)) = areas(x) else { return Vec::new() };
    let mut listed = HashSet::new();
    for k in 0..n {
        let b = u32::from_le_bytes(x.d[bones + 4 * k..bones + 4 * k + 4].try_into().unwrap());
        let Ok(b) = u16::try_from(b) else { continue };
        listed.insert(b);
        let at = values + 4 * k;
        let stock = f32::from_le_bytes(x.d[at..at + 4].try_into().unwrap());
        let (a, c) = (was.get(&b).copied().unwrap_or(0.0), now.get(&b).copied().unwrap_or(0.0));
        if let Some(area) = area_now(stock, a, c) {
            x.d[at..at + 4].copy_from_slice(&area.to_le_bytes());
        }
    }
    now.iter().filter(|(b, a)| **a > LEAST && !listed.contains(b)).map(|(b, _)| x.bone_name(Some(*b)).to_string()).filter(|b| is_light(b)).collect()
}

/// Whether a model lists its lamps at all: the farthest one has none that shine.
pub(super) fn measured(x: &Model) -> bool {
    areas(x).is_some()
}

/// A square centimetre's tenth: what shines on less is no lamp, and dividing by it would be blinding.
const LEAST: f32 = 1e-5;

/// What the list is to say of a lamp: the share of what it says of the stock one. In the near model that is the area itself; in the
/// middle one about twice it, as what shines in the near one is counted in too.
fn area_now(stock: f32, was: f32, now: f32) -> Option<f32> {
    if now <= LEAST || (now - was).abs() <= 0.005 * was.max(now) {
        return None;
    }
    Some(if was <= LEAST { stock + now } else { now * (stock / was).clamp(1.0, 2.5) })
}

// ---- what shines ----

pub(super) struct Glow {
    /// the glass that is left of the new lamps, by the edit and its part
    pub glass: HashMap<(usize, usize), Vec<Piece>>,
    /// what shines, on its lamp's bone, in the model's space
    pub lit: Vec<(Add, Vec<Piece>)>,
    /// the stock car's bulbs in the new headlights, the same way
    pub bulbs: Vec<(Add, Vec<Piece>)>,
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

    /// The middle and the radius of a lamp that is about as high as it is wide, not a strip: up to 6 cm.
    fn round(&self) -> Option<([f32; 3], f32)> {
        let side = |k: usize| Some((self.cells.keys().map(|c| c[k]).min()?, self.cells.keys().map(|c| c[k]).max()?));
        let (a, b) = (side(0)?, side(1)?);
        let (w, h) = ((a.1 - a.0 + 1) as f32, (b.1 - b.0 + 1) as f32);
        let full = self.cells.len() as f32 / (w * h);
        let mid = [(a.0 + a.1) as f32 / 2.0, (b.0 + b.1) as f32 / 2.0];
        let r = w.min(h) / 2.0 * CELL;
        (w.max(h) < 1.7 * w.min(h) && full > 0.6 && r > 0.015).then(|| (std::array::from_fn(|k| (self.across[k] * mid[0] + self.up[k] * mid[1]) * CELL), r.min(0.06)))
    }

    /// The square nearest to `at` where the glass has room for something of radius `r`.
    fn room(&self, at: [f32; 3], r: f32) -> Option<[i32; 2]> {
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
        Some(cells.into_iter().map(|c| (room(c) - 4.0 * off(c), c)).max_by(|a, b| a.0.total_cmp(&b.0))?.1)
    }

    /// A round light of radius `r` just behind the glass, as near to `at` as the glass has room for it.
    fn bulb(&self, at: [f32; 3], r: f32) -> Option<Piece> {
        let near = (r / CELL) as i32;
        let mid = self.room(at, r)?;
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

    /// A stock car's bulb behind the glass, as near to `at` as there is room for it and as far out as the glass lets it: it looks ahead as
    /// it did. Its half width is from `least` to `r`. With the middle of its front.
    fn fit(&self, stock: &Piece, at: [f32; 3], least: f32, r: f32) -> Option<(Piece, [f32; 3])> {
        let (lo, hi) = cc::bbox(stock.pos.iter())?;
        let half = ((hi[0] - lo[0]).max(hi[2] - lo[2]) / 2.0).max(1e-4);
        let by = half.clamp(least.min(r), r) / half;
        let mid = self.room(at, half * by)?;
        let to: [f32; 3] = std::array::from_fn(|k| self.across[k] * (mid[0] as f32 + 0.5) * CELL + self.up[k] * (mid[1] as f32 + 0.5) * CELL);
        let from: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        let put = |v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| (v[k] - from[k]) * by + to[k]) };
        let mut p = Piece { pos: stock.pos.iter().map(|&v| put(v)).collect(), ..stock.clone() };
        let out = p.pos.iter().filter_map(|&v| Some(self.skin(self.cell(v))? - BEHIND - ms::dot(v, self.out))).min_by(f32::total_cmp)?;
        p.pos.iter_mut().for_each(|v| *v = std::array::from_fn(|k| v[k] + self.out[k] * out));
        let front = if self.out[1] < 0.0 { lo[1] } else { hi[1] };
        let f = put([from[0], front, from[2]]);
        Some((p, std::array::from_fn(|k| f[k] + self.out[k] * out)))
    }
}

/// The bulbs of the stock car's headlights, fog lamps and front indicators, by their bones, in the model's space.
fn bulbs_of(x: &Model) -> Result<BTreeMap<String, Piece>> {
    let mut all: BTreeMap<String, Piece> = BTreeMap::new();
    for (g, _) in x.level(0).into_iter().filter(|g| g.1 == BULB) {
        let m = x.mesh(g)?;
        let (Some(a), Some(b), Some(uv)) = (m.stream(24).filter(|s| s.size == 4), m.stream(25).filter(|s| s.size == 4), m.uvs()) else { continue };
        let more = MORE.map(|slot| m.stream(slot).filter(|s| s.size == 4));
        // one that hangs on a single bone can't take the others'
        if m.follows.is_some() || m.stream(20).is_none() {
            continue;
        }
        let mut at: HashMap<(String, u32), u32> = HashMap::new();
        for t in m.idx.chunks_exact(3) {
            let bone = x.bone_name(m.triangle_bone(t)).to_ascii_lowercase();
            let mine = ["headlight_", "foglight_", "indicator_lf", "indicator_rf"].iter().any(|s| bone.starts_with(s)) && !bone.contains("case") && !bone.contains("glass");
            if !mine {
                continue;
            }
            let p = all.entry(bone.clone()).or_insert_with(|| Piece { uv: Some(Vec::new()), colours: Some(Vec::new()), more: Some(Vec::new()), shader: Some(BULB), name: "a lamp's bulb".into(), ..empty() });
            for &v in t {
                let i = *at.entry((bone.clone(), v)).or_insert_with(|| {
                    let k = v as usize;
                    p.pos.push(m.pos[k]);
                    p.nrm.push(m.normal(k).unwrap_or([0.0, 1.0, 0.0]));
                    p.uv.as_mut().unwrap().push(uv[k]);
                    p.colours.as_mut().unwrap().push(std::array::from_fn(|c| if c < 4 { a.data[4 * k + c] } else { b.data[4 * k + c - 4] }));
                    p.more.as_mut().unwrap().push(std::array::from_fn(|c| more[c].map_or([0; 4], |s| std::array::from_fn(|b| s.data[4 * k + b]))));
                    p.pos.len() as u32 - 1
                });
                p.idx.push(i);
            }
        }
    }
    Ok(all)
}

/// The bulb for a lamp: its own, else the high beam's or another one of its kind, else a headlight's; of the other side mirrored.
fn bulb_for(all: &BTreeMap<String, Piece>, lamp: &str) -> Option<Piece> {
    let kind = lamp.split('_').next().unwrap_or(lamp);
    let side = |n: &str| n.split('_').skip(1).find_map(|w| w.starts_with(['l', 'r']).then(|| w.as_bytes()[0]));
    let (name, p) = all.iter().min_by_key(|(n, _)| (n.as_str() != lamp, n.split('_').next() != Some(kind), !n.starts_with("headlight"), side(n) != side(lamp), n.contains("_hi")))?;
    let mut p = p.clone();
    if side(name).is_some() && side(lamp).is_some() && side(name) != side(lamp) {
        p.pos.iter_mut().chain(p.nrm.iter_mut()).for_each(|v| v[0] = -v[0]);
        p.idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    }
    Some(p)
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = sub(a, b);
    ms::dot(d, d).sqrt()
}
fn empty() -> Piece {
    Piece { pos: Vec::new(), nrm: Vec::new(), uv: None, idx: Vec::new(), shader: None, colours: None, name: "a lamp's light".into(), picture: None, more: None }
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

/// What of a part lies in the bands `keep` names, `wide` metres each and numbered along `axis`: triangles are cut where a band ends.
fn bands(p: &Piece, axis: [f32; 3], wide: f32, keep: impl Fn(i32) -> bool) -> Piece {
    type Corner = ([f32; 3], [f32; 3]);
    let mut out = empty();
    let mut at: HashMap<[u32; 6], u32> = HashMap::new();
    let side = |poly: &[Corner], edge: f32, sign: f32| -> Vec<Corner> {
        let far = |c: &Corner| sign * (ms::dot(c.0, axis) - edge);
        let mut new = Vec::new();
        for (i, a) in poly.iter().enumerate() {
            let b = &poly[(i + 1) % poly.len()];
            let (da, db) = (far(a), far(b));
            if da >= 0.0 {
                new.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                let mix = |u: [f32; 3], v: [f32; 3]| -> [f32; 3] { std::array::from_fn(|k| u[k] + (v[k] - u[k]) * t) };
                new.push((mix(a.0, b.0), ms::unit(mix(a.1, b.1))));
            }
        }
        new
    };
    for t in p.idx.chunks_exact(3) {
        let tri: Vec<Corner> = t.iter().map(|&i| (p.pos[i as usize], p.nrm[i as usize])).collect();
        let (lo, hi) = tri.iter().map(|c| ms::dot(c.0, axis)).fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c), b.max(c)));
        if !(hi - lo).is_finite() {
            continue;
        }
        for k in ((lo / wide).floor() as i32..=(hi / wide).floor() as i32).filter(|k| keep(*k)) {
            let poly = side(&side(&tri, k as f32 * wide, 1.0), (k + 1) as f32 * wide, -1.0);
            let ids: Vec<u32> = poly
                .iter()
                .map(|(a, n)| {
                    *at.entry([a[0], a[1], a[2], n[0], n[1], n[2]].map(f32::to_bits)).or_insert_with(|| {
                        out.pos.push(*a);
                        out.nrm.push(*n);
                        out.pos.len() as u32 - 1
                    })
                })
                .collect();
            for i in 1..ids.len().max(1) - 1 {
                if ids[0] != ids[i] && ids[i] != ids[i + 1] && ids[i + 1] != ids[0] {
                    out.idx.extend([ids[0], ids[i], ids[i + 1]]);
                }
            }
        }
    }
    out
}

/// Square metres.
fn area(p: &Piece) -> f32 {
    let one = |t: &[u32]| {
        let c = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
        let n = ms::cross(sub(c[1], c[0]), sub(c[2], c[0]));
        ms::dot(n, n).sqrt() / 2.0
    };
    p.idx.chunks_exact(3).map(one).sum()
}

fn moved(p: &Piece, by: [f32; 3]) -> Piece {
    Piece { pos: p.pos.iter().map(|v| std::array::from_fn(|k| v[k] + by[k])).collect(), ..p.clone() }
}

fn lens_sheet(shapes: &[&[Tri]]) -> Option<(Piece, [f32; 3])> {
    let s = Sheet::of(shapes)?;
    let (inner, _) = s.behind(shapes.len());
    let outer = shapes.iter().zip(&inner).filter(|i| !*i.1).flat_map(|i| i.0.iter());
    let p = piece(outer.filter(|t| t.1.iter().map(|n| ms::dot(*n, s.out)).sum::<f32>() > 0.0), -BEHIND);
    (!p.idx.is_empty()).then_some((p, s.out))
}

/// The round reflector cups among the pieces of a red lens: middle and width, widest first. One circuit can feed two of them.
fn cups_of(faces: &[&[Tri]]) -> Vec<([f32; 3], f32)> {
    let mut cups: Vec<([f32; 3], f32)> = Vec::new();
    for tris in faces.iter().filter(|t| t.len() >= 10) {
        let Some((lo, hi)) = cc::bbox(tris.iter().flat_map(|t| &t.0)) else { continue };
        let d = sub(hi, lo);
        let width = d[0].max(d[2]);
        if (0.016..=0.16).contains(&width) && d[0].min(d[2]) >= width * 0.72 && d[1] <= 0.10 {
            cups.push((std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0), width));
        }
    }
    cups.sort_by(|a, b| b.1.total_cmp(&a.1));
    // a small one is a lamp's only beside a whole reflector at its height; those below it are the signals'
    let large: Vec<f32> = cups.iter().filter(|c| c.1 >= 0.072).map(|c| c.0[2]).collect();
    cups.retain(|(p, w)| *w >= 0.072 || large.iter().any(|z| (p[2] - z).abs() < 0.035));
    cups
}

/// The lamps a plan puts on the car, with their triangles in the model's space.
fn lamps_of(m: &ModelPlan, sources: &Sources) -> Result<Vec<Lamp>> {
    let mut lamps: Vec<Lamp> = Vec::new();
    for (ei, e) in m.edits.iter().enumerate() {
        for (ai, a) in e.add.iter().enumerate().filter(|(_, a)| a.face_lights.is_empty() && a.look.as_deref().and_then(lens_tint).is_some()) {
            let Some(name) = a.emitter_bone.as_ref().or(a.bone.as_ref()).or(e.bones.first()).map(|n| n.to_ascii_lowercase()) else { continue };
            let name = lamp_of_glass(&name);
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

/// Some of a mesh's triangles, or all of them, as a piece of their own; `used`: those that are taken already.
fn selected_faces(p: &Piece, faces: Option<&[usize]>, used: &mut HashSet<usize>) -> Result<Piece> {
    let all: Vec<usize> = faces.map_or_else(|| (0..p.idx.len() / 3).collect(), <[usize]>::to_vec);
    let mut picked = Vec::new();
    for f in all {
        ensure!(f < p.idx.len() / 3 && used.insert(f), "Face {f} of {} is missing or lights up twice.", p.name);
        let i = std::array::from_fn::<_, 3, _>(|k| p.idx[3 * f + k] as usize);
        // one drawn together to a line has nothing to shine, and no mesh takes it
        if p.pos[i[0]] == p.pos[i[1]] || p.pos[i[1]] == p.pos[i[2]] || p.pos[i[0]] == p.pos[i[2]] {
            continue;
        }
        picked.push((i.map(|j| p.pos[j]), i.map(|j| p.nrm[j])));
    }
    Ok(piece(picked.iter(), 0.0))
}

/// What shines in the new lamps of a model (`x`: its nearest, as the game has it). None when the plan has no lamps.
pub(super) fn plan(m: &ModelPlan, sources: &Sources, x: &Model) -> Result<Option<Glow>> {
    let off = |n: &str| m.lights.iter().any(|l| l.off && l.bone.eq_ignore_ascii_case(n));
    let lamps = lamps_of(m, sources)?;
    if lamps.is_empty() && m.edits.iter().flat_map(|e| &e.add).all(|a| a.face_lights.is_empty()) {
        return Ok(None);
    }
    // the lamps that keep something of their own from the stock car
    let gone = |b: &str| m.edits.iter().any(|e| e.remove && (e.bones.is_empty() || e.bones.iter().any(|n| n.eq_ignore_ascii_case(b))));
    let mut left: HashSet<String> = HashSet::new();
    for (g, _) in x.level(0).into_iter().filter(|g| [LAMP_GLASS, EMITTER].contains(&g.1)) {
        let mesh = x.mesh(g)?;
        let bones: HashSet<Option<u16>> = mesh.idx.chunks_exact(3).map(|t| mesh.triangle_bone(t)).collect();
        left.extend(bones.into_iter().map(|b| x.bone_name(b).to_ascii_lowercase()).filter(|n| !gone(n)).map(|n| lamp_of_glass(&n)));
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
    let stock = bulbs_of(x)?;
    let mut bulbs: Vec<(String, Piece)> = Vec::new();
    let mut points: BTreeMap<String, Vec<[f32; 3]>> = BTreeMap::new();
    let mut sheets: HashMap<String, Sheet> = HashMap::new();
    let mut out: HashMap<(usize, usize, usize), HashSet<usize>> = HashMap::new();
    let mut sheets_only = HashSet::new();
    let by_hand: HashSet<String> = m.edits.iter().flat_map(|e| &e.add).flat_map(|a| &a.face_lights).map(|l| l.circuit.to_ascii_lowercase()).collect();
    for l in &lamps {
        let Some(at) = lamp(&l.name) else { continue };
        if ["taillight", "brakelight", "indicator", "reversinglight"].iter().any(|k| l.name.starts_with(k)) {
            let of = |i: &(Vec<Tri>, (usize, usize, usize, Vec<usize>))| &m.edits[i.1.0].add[i.1.1];
            let faces: Vec<&[Tri]> = l.islands.iter().filter(|i| of(i).full_lens).map(|i| i.0.as_slice()).collect();
            if !faces.is_empty() {
                let (p, way) = lens_sheet(&faces).with_context(|| format!("No outward lens faces for {}. Check its normals or turn off its full lens glow.", l.name))?;
                // round reflector cups each have a round light of their own; any other lens shines all over, just behind its glass
                let cups = if l.name.starts_with("taillight") || l.name.starts_with("brakelight") { cups_of(&faces) } else { Vec::new() };
                if !cups.is_empty() && let Some(s) = Sheet::of(&faces) {
                    let mut fitted: Vec<[f32; 3]> = Vec::new();
                    for (mid, width) in cups {
                        if fitted.iter().any(|v| dist(mid, *v) < 0.095) {
                            continue;
                        }
                        if let Some(e) = s.bulb(mid, if width < 0.072 { 0.034 } else { (width * 0.27).min(0.034) }).filter(|e| fitted.iter().all(|v| dist(e.pos[0], *v) >= 0.095)) {
                            fitted.push(e.pos[0]);
                            shine.push((l.name.clone(), e, s.out));
                        }
                    }
                    if !fitted.is_empty() {
                        sheets_only.insert(l.name.clone());
                        continue;
                    }
                }
                // all of it behind clear glass would be a white pane by day and a black one at night: a round light in it
                let clear = l.islands.iter().filter(|i| of(i).full_lens).all(|i| of(i).look.as_deref() == Some("lamp:clear"));
                if clear && let Some(s) = Sheet::of(&faces) && let Some((lo, hi)) = cc::bbox(faces.iter().flat_map(|f| f.iter()).flat_map(|t| &t.0))
                    && let Some(e) = s.bulb(std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0), 0.019) {
                    shine.push((l.name.clone(), e, s.out));
                    sheets_only.insert(l.name.clone());
                    continue;
                }
                let p = moved(&p, way.map(|c| c * 0.003));
                shine.push((l.name.clone(), p, way));
                sheets_only.insert(l.name.clone());
                continue;
            }
        }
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
            if let Some((p, front)) = bulb_for(&stock, &l.name).and_then(|b| s.fit(&b, at, LEAST_BULB, 0.036)) {
                points.entry(l.name.clone()).or_default().insert(0, front);
                bulbs.push((l.name.clone(), p));
            } else if let Some(p) = s.bulb(at, 0.032) {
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
        // a round one with nothing in it has a bulb too: all of its glass white by day is a dot as well
        let round = s.round().filter(|_| p.idx.is_empty() && l.name.starts_with("drlight"));
        if let Some((p, front)) = round.and_then(|(mid, r)| s.fit(&bulb_for(&stock, &l.name)?, mid, 0.9 * r, r)) {
            points.entry(l.name.clone()).or_insert_with(|| vec![front]);
            bulbs.push((l.name.clone(), p));
            sheets.insert(l.name.clone(), s);
            continue;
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
    let mut behind_red = Vec::new();
    for (name, left_side, front) in [("indicator_lf", true, true), ("indicator_rf", false, true), ("indicator_lr", true, false), ("indicator_rr", false, false)] {
        let Some(at) = lamp(name).filter(|_| bare(name) && !by_hand.contains(name)) else { continue };
        let kinds: &[&str] = if front { &["headlight", "drlight"] } else { &["taillight", "brakelight"] };
        let beside = |t: &&Tri| {
            let c: [f32; 3] = std::array::from_fn(|k| (t.0[0][k] + t.0[1][k] + t.0[2][k]) / 3.0);
            (c[0] < 0.0) == left_side && (c[1] > 0.0) == front && c[0].abs() > 0.3
        };
        let tris: Vec<Tri> = lamps.iter().filter(|l| kinds.iter().any(|k| l.name.starts_with(k))).flat_map(|l| &l.islands).flat_map(|i| &i.0).filter(beside).copied().collect();
        if tris.is_empty() {
            continue;
        }
        let Some(s) = Sheet::of(&[&tris]) else { continue };
        if !front {
            behind_red.push((name, left_side, at, s));
            continue;
        }
        if let Some((p, front)) = bulb_for(&stock, name).and_then(|b| s.fit(&b, at, LEAST_BULB, 0.03)) {
            points.insert(name.to_owned(), vec![front]);
            bulbs.push((name.to_owned(), p));
        } else if let Some((p, way)) = Some(&s).and_then(|s| Some((s.bulb(at, 0.045)?, s.out))) {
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
        let ones: Vec<(String, f32)> = ones.into_iter().filter(|n| !by_hand.contains(&n.0)).collect();
        if any || ones.is_empty() {
            continue;
        }
        // each has every second line of it: one in front of the other would hide it, as the emitter is black while it is off
        let mut theirs: Vec<(Piece, [f32; 3], bool)> = Vec::new();
        for (lamp, p, way) in shine.iter_mut().filter(|s| s.0.starts_with(from)) {
            let full = sheets_only.contains(lamp);
            // a strip that curves down round the car crosses many lines: wider ones then
            let (mine, other) = (0..4)
                .map(|w| [0, 1].map(|half| bands(p, [0.0, 0.0, 1.0], BAND * (1 << w) as f32, |k| k.rem_euclid(2) == half)))
                .map(|[a, b]| (a, b))
                .find(|(a, b)| a.idx.len() + b.idx.len() < 3 * MOST_LINES)
                .unwrap_or_else(|| (p.clone(), empty()));
            let (mine, other) = if (mine.idx.is_empty() || other.idx.is_empty()) && p.idx.len() >= 6 {
                // thinner than a line: every second triangle of it
                let half = |n: usize| {
                    let t: Vec<Tri> = p.idx.chunks_exact(3).enumerate().filter(|(k, _)| k % 2 == n).map(|(_, t)| ([0, 1, 2].map(|k| p.pos[t[k] as usize]), [0, 1, 2].map(|k| p.nrm[t[k] as usize]))).collect();
                    piece(t.iter(), 0.0)
                };
                (half(0), half(1))
            } else {
                (mine, other)
            };
            if mine.idx.is_empty() || other.idx.is_empty() {
                theirs.push((moved(p, way.map(|c| c * 0.0015)), *way, full));
            } else {
                *p = mine;
                theirs.push((other, *way, full));
            }
        }
        for (name, side) in ones {
            for (p, way, full) in theirs.iter().filter(|(p, ..)| side * p.pos.iter().map(|v| v[0]).sum::<f32>() >= 0.0) {
                if *full {
                    sheets_only.insert(name.clone());
                }
                shine.push((name.clone(), p.clone(), *way));
            }
        }
    }
    // a rear indicator has every second upright line of what shines there, or a round one where nothing does
    for (name, left_side, at, s) in behind_red {
        let Some(mid) = s.room(at, 0.045) else { continue };
        let mid = mid.map(|c| (c as f32 + 0.5) * CELL);
        let near = |k: i32| ((k as f32 + 0.5) * BAND - mid[0]).abs() < 0.06;
        let mut own = empty();
        let mut rest = Vec::new();
        for (i, (lamp, p, _)) in shine.iter().enumerate() {
            // a middle one reaches both sides
            if !(lamp.starts_with("taillight") || lamp.starts_with("brakelight")) || !p.pos.iter().any(|v| (v[0] < 0.0) == left_side) {
                continue;
            }
            // not the reflectors under it, nor the brake light in the rear window
            let (level, far): (Vec<&[u32]>, Vec<&[u32]>) = p.idx.chunks_exact(3).partition(|t| (t.iter().map(|&i| ms::dot(p.pos[i as usize], s.up)).sum::<f32>() / 3.0 - mid[1]).abs() < 0.08);
            let [level, mut far] = [level, far].map(|t| Piece { idx: t.concat(), ..p.clone() });
            let q = bands(&level, s.across, BAND, |k| k % 2 != 0 && near(k));
            if q.idx.is_empty() {
                continue;
            }
            let from = own.pos.len() as u32;
            own.pos.extend(q.pos);
            own.nrm.extend(q.nrm);
            own.idx.extend(q.idx.iter().map(|i| i + from));
            let keep = bands(&level, s.across, BAND, |k| k % 2 == 0 || !near(k));
            let from = far.pos.len() as u32;
            far.pos.extend(keep.pos);
            far.nrm.extend(keep.nrm);
            far.idx.extend(keep.idx.iter().map(|i| i + from));
            rest.push((i, far));
        }
        if area(&own) >= LEAST_LINES {
            rest.into_iter().for_each(|(i, p)| shine[i].1 = p);
            // the tail light beside its lines is lit too, and behind red glass orange doesn't turn white: at full light
            own.uv = Some(vec![SPOT; own.pos.len()]);
            shine.push((name.to_owned(), own, s.out));
        } else if let Some(p) = s.bulb(at, 0.045) {
            shine.push((name.to_owned(), p, s.out));
        }
    }
    // what was made to light up by hand, as it is
    let mut manual = Vec::new();
    for (ei, e) in m.edits.iter().enumerate() {
        for (ai, a) in e.add.iter().enumerate() {
            for light in &a.face_lights {
                let bone = light.circuit.to_ascii_lowercase();
                ensure!(is_light(&bone) && lamp(&bone).is_some(), "The car has no lamp {bone} for a part to light up with.");
                let all = &sources[&(a.from.clone(), a.from_bones.clone())];
                ensure!(light.mesh.is_none_or(|n| n < all.len()), "{} has changed since a part of it was made to light up.", a.from);
                for (n, src) in all.iter().enumerate().filter(|(n, _)| light.mesh.is_none_or(|m| m == *n)) {
                    let p = selected_faces(src, light.faces.as_deref(), out.entry((ei, ai, n)).or_default())?;
                    if !p.idx.is_empty() {
                        manual.push((Add { matrix: a.matrix.clone(), bone: Some(bone.clone()), look: Some(LOOK.into()), face_tint: Some(light.tint), by_hand: true, whole: true, full_lens: true, ..Default::default() }, vec![p]));
                    }
                }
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
        if sheets_only.contains(name) || points.contains_key(name) {
            continue;
        }
        let pieces: Vec<Piece> = shine.iter().filter(|s| &s.0 == name).map(|s| s.1.clone()).collect();
        let own = spread(&pieces, sheets.get(name.as_str()));
        if !own.is_empty() {
            points.insert(name.clone(), own);
        }
    }
    points.retain(|name, _| shine.iter().any(|s| &s.0 == name) || bulbs.iter().any(|b| &b.0 == name));
    let lit = shine.into_iter().map(|(bone, p, _)| (Add { face_tint: m.tints.get(&bone).copied(), full_lens: sheets_only.contains(&bone), bone: Some(bone), look: Some(LOOK.into()), whole: true, ..Default::default() }, vec![p]));
    let lit = manual.into_iter().chain(lit).collect();
    let bulbs = bulbs.into_iter().map(|(bone, p)| (Add { bone: Some(bone), own_look: true, whole: true, ..Default::default() }, vec![p])).collect();
    Ok(Some(Glow { glass, lit, bulbs, points }))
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
    fn lamps_that_share_a_glass_share_it_in_lines() {
        let tris = plate(-0.5, 0.4, 0.3, 0.1, -2.0);
        let p = piece(tris.iter(), 0.0);
        let (a, b) = (bands(&p, [0.0, 0.0, 1.0], BAND, |k| k % 2 == 0), bands(&p, [0.0, 0.0, 1.0], BAND, |k| k % 2 != 0));
        assert!((area(&a) + area(&b) - 0.03).abs() < 1e-5, "nothing is lost: {} {}", area(&a), area(&b));
        assert!((area(&a) - area(&b)).abs() < 0.002, "{} {}", area(&a), area(&b));
        let n = |p: &Piece| ms::cross(sub(p.pos[p.idx[1] as usize], p.pos[p.idx[0] as usize]), sub(p.pos[p.idx[2] as usize], p.pos[p.idx[0] as usize]))[1];
        assert!(n(&a) * n(&p) > 0.0, "it looks the way it did");
        // the lines of one never cover the other's
        let line = |v: &[f32; 3]| v[2] / BAND;
        for t in a.idx.chunks_exact(3) {
            let m = t.iter().map(|&i| line(&a.pos[i as usize])).sum::<f32>() / 3.0;
            assert_eq!(m.floor() as i32 % 2, 0);
        }
    }

    /// What shines on which bone of a model made here: material, square centimetres, where (VCS_GAME, VCS_NAMES, VCS_ENTRY, VCS_FILE). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn lamps_of_a_file() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let file = PathBuf::from(std::env::var("VCS_FILE").unwrap());
        let (m, _) = Model::open_from(&reader, &game, &std::env::var("VCS_ENTRY").unwrap(), Some(&file)).unwrap();
        let mut all: BTreeMap<(String, u32), Vec<[[f32; 3]; 3]>> = BTreeMap::new();
        for (g, s) in m.level(0).into_iter().filter(|g| [LAMP_GLASS, EMITTER, BULB].contains(&g.1)) {
            let x = m.mesh(g).unwrap();
            for t in x.idx.chunks_exact(3) {
                all.entry((m.bone_name(x.triangle_bone(t)).to_ascii_lowercase(), s)).or_default().push([0, 1, 2].map(|i| x.pos[t[i] as usize]));
            }
        }
        // and what one meets on the way ahead from behind at VCS_AT=x,z
        if let Ok(at) = std::env::var("VCS_AT") {
            let at: Vec<f32> = at.split(',').map(|n| n.parse().unwrap()).collect();
            let mut met = Vec::new();
            for (g, s) in m.level(0) {
                let x = m.mesh(g).unwrap();
                for t in x.idx.chunks_exact(3) {
                    let c = [0, 1, 2].map(|i| x.pos[t[i] as usize]);
                    let w = [0, 1, 2].map(|i| (c[(i + 1) % 3][0] - at[0]) * (c[(i + 2) % 3][2] - at[1]) - (c[(i + 1) % 3][2] - at[1]) * (c[(i + 2) % 3][0] - at[0]));
                    let all: f32 = w.iter().sum();
                    if all != 0.0 && w.iter().all(|v| v * all >= 0.0) {
                        met.push(((0..3).map(|i| w[i] * c[i][1]).sum::<f32>() / all, all < 0.0, s, m.bone_name(x.triangle_bone(t)), x.uv_at(t[0] as usize, 28)));
                    }
                }
            }
            met.sort_by(|a, b| a.0.total_cmp(&b.0));
            met.iter().take(8).for_each(|m| println!("met {m:x?} y {:.4} cm2", m.0));
        }
        for (g, _) in m.level(0).into_iter().filter(|g| g.1 == EMITTER) {
            let x = m.mesh(g).unwrap();
            let Some(tint) = x.stream(24).filter(|t| t.size == 4) else { continue };
            let mut tints: BTreeMap<(String, [u8; 3]), usize> = BTreeMap::new();
            for t in x.idx.chunks_exact(3) {
                let at = 4 * t[0] as usize;
                *tints.entry((m.bone_name(x.triangle_bone(t)).to_ascii_lowercase(), [0, 1, 2].map(|k| tint.data[at + k]))).or_default() += 1;
            }
            tints.iter().for_each(|((n, c), count)| println!("tint {n:24} {c:?} {count} tris"));
        }
        for ((n, s), l) in all {
            let area: f32 = l.iter().map(|t| ms::cross(sub(t[1], t[0]), sub(t[2], t[0]))).map(|c| ms::dot(c, c).sqrt() / 2.0).sum();
            let (lo, hi) = cc::bbox(l.iter().flatten()).unwrap();
            let back: f32 = l.iter().map(|t| ms::cross(sub(t[1], t[0]), sub(t[2], t[0]))[1]).filter(|c| *c < 0.0).sum::<f32>() / -2.0;
            println!("{n:24} {} {:7.1} cm2 {:5} tris, {:6.1} cm2 look back  {lo:.3?} {hi:.3?}", match s { LAMP_GLASS => "glass", EMITTER => "light", _ => "bulb " }, area * 1e4, l.len(), back * 1e4);
        }
    }

    /// What the game's own cars have on the bones of their headlights and fog lamps: material, square centimetres, how large, the places on the
    /// material's picture (VCS_GAME, VCS_NAMES, VCS_BONES: starts of names). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn headlights_of_the_game() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let of = std::env::var("VCS_BONES").unwrap_or("headlight,foglight".into());
        for v in crate::vehicle::list(&reader, &game).unwrap() {
            let Some(Ok(m)) = v.high.as_ref().map(|h| Model::open(&reader, &game, h)) else { continue };
            let mut all: BTreeMap<(String, u32), Vec<(f32, [f32; 3], [f32; 2])>> = BTreeMap::new();
            for (g, s) in m.level(0) {
                let Ok(x) = m.mesh(g) else { continue };
                for t in x.idx.chunks_exact(3) {
                    let n = m.bone_name(x.triangle_bone(t)).to_ascii_lowercase();
                    if !of.split(',').any(|b| n.starts_with(b)) {
                        continue;
                    }
                    let [a, b, c] = [0, 1, 2].map(|i| x.pos[t[i] as usize]);
                    let size = ms::dot(ms::cross(sub(b, a), sub(c, a)), ms::cross(sub(b, a), sub(c, a))).sqrt() / 2.0;
                    all.entry((n, s)).or_default().push((size, std::array::from_fn(|k| (a[k] + b[k] + c[k]) / 3.0), x.uv_at(t[0] as usize, 28).unwrap_or([9.0; 2])));
                }
            }
            let has = |e: &Option<String>| {
                let Some(Ok(m)) = e.as_ref().map(|h| Model::open(&reader, &game, h)) else { return "-".to_owned() };
                (0..4).map(|l| if m.level(l).is_empty() { '.' } else if m.level(l).iter().any(|g| g.1 == BULB) { 'y' } else { 'n' }).collect()
            };
            println!("{} levels with bulbs: {} | {} | {}", v.name, has(&v.high), has(&v.medium), has(&v.low));
            for ((n, s), l) in all {
                let area: f32 = l.iter().map(|x| x.0).sum();
                let span = |k: usize| l.iter().map(|x| x.1[k]).fold(f32::MIN, f32::max) - l.iter().map(|x| x.1[k]).fold(f32::MAX, f32::min);
                let u: [f32; 2] = std::array::from_fn(|k| l.iter().map(|x| x.0 * x.2[k]).sum::<f32>() / area.max(1e-9));
                println!("{} {n} {s:08x} {:.1} cm2 {:.0}x{:.0}x{:.0} mm n {} uv {:.3} {:.3}", v.name, area * 1e4, span(0) * 1e3, span(1) * 1e3, span(2) * 1e3, l.len(), u[0], u[1]);
            }
        }
    }

    #[test]
    fn faces_light_up_once_and_keep_the_way_they_look() {
        let mut p = empty();
        p.pos = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]];
        p.nrm = vec![[0.0, 0.0, 1.0]; 4];
        p.idx = vec![0, 1, 2, 2, 1, 3];
        let mut used = HashSet::new();
        let q = selected_faces(&p, Some(&[1]), &mut used).unwrap();
        assert_eq!(q.pos, vec![p.pos[2], p.pos[1], p.pos[3]]);
        assert!(selected_faces(&p, Some(&[1]), &mut used).is_err(), "twice");
        assert!(selected_faces(&p, Some(&[2]), &mut used).is_err(), "there is none");
        assert!(selected_faces(&p, Some(&[0]), &mut used).is_ok());
        let mut used = HashSet::new();
        assert_eq!(selected_faces(&p, None, &mut used).unwrap().idx.len(), 6);
        assert_eq!(used.len(), 2);
    }

    #[test]
    fn a_face_that_is_a_line_does_not_light_up() {
        let mut p = empty();
        p.pos = vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        p.nrm = vec![[0.0, 0.0, 1.0]; 4];
        p.idx = vec![0, 1, 2, 1, 3, 2];
        let mut used = HashSet::new();
        assert_eq!(selected_faces(&p, None, &mut used).unwrap().idx.len(), 3);
        assert_eq!(used.len(), 2);
    }

    #[test]
    fn a_lamp_says_how_much_of_it_shines() {
        let near = |a: Option<f32>, b: f32| (a.unwrap() - b).abs() < 1e-6;
        assert!(near(area_now(0.0116, 0.0116, 0.0178), 0.0178));
        // a middle model counts the near one's in
        assert!(near(area_now(0.04, 0.02, 0.1), 0.2));
        // a lamp nothing shone in, and a list that says less than there is
        assert!(near(area_now(0.03, 0.0, 0.02), 0.05));
        assert!(near(area_now(0.01, 0.05, 0.02), 0.02));
        // the same as before, or nothing there
        assert_eq!(area_now(0.0117, 0.0116, 0.0116), None);
        assert_eq!(area_now(0.0117, 0.0116, 0.0), None);
    }

    /// The list of a model (VCS_ENTRY, or the game's all) against what shines in it. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn areas_of_the_game() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let of = |x: &Model| {
            let mut all = HashMap::new();
            for level in 0..4 {
                for (g, _) in x.level(level).into_iter().filter(|g| [BULB, EMITTER].contains(&g.1)) {
                    area_of(&x.mesh(g).unwrap(), &mut all);
                }
            }
            all
        };
        let look = |name: &str, x: &Model| {
            let all = of(x);
            let Some((bones, values, n)) = areas(x) else { println!("{name}: no list"); return };
            let (mut good, mut bad) = (0, Vec::new());
            for k in 0..n {
                let b = u32::from_le_bytes(x.d[bones + 4 * k..bones + 4 * k + 4].try_into().unwrap()) as u16;
                let a = f32::from_le_bytes(x.d[values + 4 * k..values + 4 * k + 4].try_into().unwrap());
                let m = all.get(&b).copied().unwrap_or(0.0);
                if (a - m).abs() < 0.03 * m + 3e-5 { good += 1 } else { bad.push(format!("{} {:.1}/{:.1}", x.bone_name(Some(b)), a * 1e4, m * 1e4)) }
            }
            println!("{name}: {good} of {n}; {}", bad.join(", "));
        };
        if let Ok(files) = std::env::var("VCS_FILES") {
            for f in files.split(';') {
                let (entry, file) = f.split_once('=').unwrap();
                look(file.rsplit(['/', '\\']).next().unwrap(), &Model::open_from(&reader, &game, entry, Some(std::path::Path::new(file))).unwrap().0);
            }
            return;
        }
        for v in vehicle::list(&reader, &game).unwrap() {
            for e in [&v.high, &v.low].into_iter().flatten() {
                if let Ok(x) = Model::open(&reader, &game, e) { look(e.rsplit('/').next().unwrap(), &x) }
            }
        }
    }

    #[test]
    fn what_a_plan_says_of_lights() {
        let old: Add = serde_json::from_str(r#"{"from":"a.glb"}"#).unwrap();
        assert!(old.face_lights.is_empty() && old.emitter_bone.is_none() && !old.full_lens);
        let glass: Add = serde_json::from_str(r#"{"from":"a.glb","bone":"boot","emitterBone":"indicator_lr","fullLens":true}"#).unwrap();
        assert!(glass.bone.as_deref() == Some("boot") && glass.emitter_bone.as_deref() == Some("indicator_lr") && glass.full_lens);
        let strip: Add = serde_json::from_str(r#"{"from":"a.glb","faceLights":[{"mesh":0,"faces":[2,5],"circuit":"taillight_l","tint":[128,0,255]},{"circuit":"brakelight_l","tint":[255,0,0]}]}"#).unwrap();
        let [some, all] = &strip.face_lights[..] else { panic!() };
        assert_eq!((some.mesh, some.faces.as_deref(), some.tint), (Some(0), Some(&[2usize, 5][..]), [128, 0, 255]));
        assert!(all.mesh.is_none() && all.faces.is_none() && all.circuit == "brakelight_l");
    }

    #[test]
    fn full_lens_uses_the_outer_surface_even_over_a_bulb() {
        let glass = plate(-0.6, 0.5, 0.2, 0.2, -2.2);
        let bulb = plate(-0.6, 0.5, 0.1, 0.1, -2.18);
        let (p, _) = lens_sheet(&[&glass, &bulb]).unwrap();
        assert_eq!(p.idx.len(), 6);
        assert!(p.pos.iter().all(|v| (v[1] + 2.2 - BEHIND).abs() < 0.0001));
        assert!(p.pos.iter().any(|v| v[0] < -0.69));
        let a: Add = serde_json::from_str(r#"{"from":"a","fullLens":true}"#).unwrap();
        assert!(a.full_lens);
        assert!(!Add::default().full_lens);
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

    /// Which models of VCS_CAR and of its parts have bones that start with one of VCS_BONES, and where. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn bones_of_all_its_models() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let (cars, want) = (std::env::var("VCS_CAR").unwrap(), std::env::var("VCS_BONES").unwrap());
        for v in crate::vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| cars.split(',').any(|c| c == v.name)) {
            for e in [&v.high, &v.medium, &v.low].into_iter().flatten().chain(&v.parts).chain(&v.loose) {
                let Ok(m) = Model::open(&reader, &game, e) else { continue };
                let has: Vec<String> = m.bones.iter().filter(|b| want.split(',').any(|w| b.name.to_ascii_lowercase().starts_with(w))).map(|b| format!("{} {:.2} {:.2} {:.2}", b.name, b.world[3][0], b.world[3][1], b.world[3][2])).collect();
                if !has.is_empty() {
                    println!("{}: {} bones: {}", e.rsplit('/').next().unwrap(), m.bones.len(), has.join(" | "));
                }
            }
        }
    }

    /// The streams of the bulbs of VCS_CAR (VCS_FILE: a built file of it), with what each bone's corners have in them. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn streams_of_the_bulbs() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let own = std::env::var("VCS_FILE").ok().map(PathBuf::from);
        let car = std::env::var("VCS_CAR").unwrap();
        let v = crate::vehicle::list(&reader, &game).unwrap().into_iter().find(|v| v.name == car).unwrap();
        let (m, _) = Model::open_from(&reader, &game, v.high.as_ref().unwrap(), own.as_deref()).unwrap();
        for (g, _) in m.level(0).into_iter().filter(|g| g.1 == BULB) {
            let x = m.mesh(g).unwrap();
            println!("{g}: {} triangles, streams {:?}", x.idx.len() / 3, x.streams.iter().map(|s| (s.slot, s.size, s.format)).collect::<Vec<_>>());
            let mut of: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
            x.idx.chunks_exact(3).for_each(|t| of.entry(m.bone_name(x.triangle_bone(t))).or_default().extend(t.iter().map(|&v| v as usize)));
            for (bone, vs) in of.iter().filter(|b| ["headlight", "foglight", "drlight", "indicator_lf", "taillight_l"].iter().any(|s| b.0.starts_with(s))) {
                println!("  {bone}: {} corners", vs.len());
                for s in x.streams.iter().filter(|s| s.slot > 20) {
                    let mut n: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
                    vs.iter().for_each(|&v| *n.entry(s.data[s.size * v..s.size * (v + 1)].to_vec()).or_default() += 1);
                    let mut n: Vec<_> = n.into_iter().collect();
                    n.sort_by_key(|n| std::cmp::Reverse(n.1));
                    let uv = if s.slot >= 28 { format!("{:?}", vs.iter().take(3).map(|&v| x.uv_at(v, s.slot)).collect::<Vec<_>>()) } else { String::new() };
                    println!("    {}: {} kinds, {:02x?} {uv}", s.slot, n.len(), &n[..n.len().min(3)]);
                }
            }
        }
    }

    #[test]
    fn a_stock_bulb_goes_behind_the_new_glass() {
        let glass = plate(0.6, 0.5, 0.2, 0.2, 2.2).into_iter().map(|(p, _)| ([p[0], p[2], p[1]], [[0.0, 1.0, 0.0]; 3])).collect::<Vec<_>>();
        let s = Sheet::of(&[&glass]).unwrap();
        // a bulb of 0.2 m across and 0.05 deep, somewhere else on the stock car
        let mut stock = piece(plate(-0.7, 0.3, 0.2, 0.2, 1.8).iter().chain(&plate(-0.7, 0.3, 0.1, 0.1, 1.85)), 0.0);
        stock.colours = Some(vec![[9; 8]; stock.pos.len()]);
        let all = BTreeMap::from([("headlight_l".to_string(), stock.clone()), ("indicator_lf".to_string(), piece(plate(0.0, 0.0, 0.01, 0.01, 0.0).iter(), 0.0))]);
        assert_eq!(bulb_for(&all, "headlight_l").unwrap().idx, stock.idx);
        // the other side's is mirrored, its triangles still face the same way
        let right = bulb_for(&all, "headlight_r").unwrap();
        assert!(right.pos.iter().zip(&stock.pos).all(|(a, b)| a[0] == -b[0] && a[1] == b[1]) && right.idx != stock.idx);
        assert_eq!(bulb_for(&all, "foglight_rf").unwrap().pos, right.pos);
        assert_eq!(bulb_for(&all, "indicator_lf").unwrap().pos.len(), 4);
        let (p, front) = s.fit(&right, [0.62, 2.0, 0.5], LEAST_BULB, 0.036).unwrap();
        let (lo, hi) = cc::bbox(p.pos.iter()).unwrap();
        assert!((hi[0] - lo[0] - 0.072).abs() < 1e-4 && (hi[1] - lo[1] - 0.018).abs() < 1e-4, "{lo:?} {hi:?}");
        assert!((hi[1] - (2.2 - BEHIND)).abs() < 1e-4 && (front[1] - hi[1]).abs() < 1e-4, "just behind the glass, not {hi:?}");
        assert!(lo[0] > 0.5 && hi[0] < 0.7 && ((lo[0] + hi[0]) / 2.0 - 0.62).abs() < 0.01, "where the lamp is, not {lo:?} {hi:?}");
        assert_eq!(p.colours, right.colours);
        // a round lamp and a strip
        let (mid, r) = s.round().unwrap();
        assert!((mid[0] - 0.6).abs() < 0.003 && (mid[2] - 0.5).abs() < 0.003 && r == 0.06, "{mid:?} {r}");
        assert!(Sheet::of(&[&plate(0.6, 0.5, 0.3, 0.04, -2.2)]).unwrap().round().is_none());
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
