//! What a vehicle's farthest model says once more about where its bones are, beside its skeleton.
//!
//! - **The held list**, 48 bytes for every bone but the first, in their order: `parent << 16 | kind`, the part of the vehicle it is on, the
//!   cell of the damage cage it is in and the place in that cell, its place in the vehicle, `TAG`, its turn. The game goes by it once the
//!   cage is in use, for which a kerb is enough: a bone that is elsewhere by then jumps to where this has it.
//! - **The parts' matrices**, one for each part of the physics: its bone's place in the vehicle.
//! - **The damage cage**: corners, and cells of eight of them.
//!
//! Read from 80 stock vehicles on 2026-12-25: there both agree with the skeleton to 2 mm, the cell gives the place to 0.03 mm, and the
//! bones of one part are in cells that hang together.
//!
//! The kind's bits: 1 it has a cell and a part, 2 it is on a part that opens or comes off, 0x200 it rides on its parent as one piece, 0x400 it is
//! a part's own bone. Of a chain that rides the first has a cell (0x201, 0x203) and all below it have none, and no part (0x200, 0x202). The game climbs
//! to the first and takes its cell without a look: where that had none it stopped (image+0xC17787, 2026-12-25).

use super::*;

const TAG: u32 = 0xD418_625E;
const RECORD: usize = 48;
/// No cell, and no part.
const NONE: u16 = 0xFFFF;
#[cfg(test)]
const CELL: u16 = 1;
const OPENS: u16 = 2;
const RIDES: u16 = 0x200;
const OWN: u16 = 0x400;
/// How far out of the cage a bone may be and still be held by it, on its wall.
const OUTSIDE: f32 = 0.003;

/// The corners of a vehicle's damage cage and its cells: corner `i + 2j + 4l` is where a place in the cell is `(i, j, l)`.
struct Cage {
    corners: Vec<[f32; 3]>,
    cells: Vec<[usize; 8]>,
    /// for each cell, the first corner of the cells that hang together with it
    piece: Vec<usize>,
}

/// The three weights of a cell's corners at `t`.
fn weights(t: [f32; 3]) -> [f32; 8] {
    std::array::from_fn(|k| (0..3).map(|a| if k >> a & 1 == 1 { t[a] } else { 1.0 - t[a] }).product())
}

impl Cage {
    /// Its header is three lists, each an address, its length and its room (16 bits): the corners, one a cell, and the cells
    /// (32 bytes, their corners first). The largest such in the model.
    fn find(d: &[u8], virt: usize) -> Option<Cage> {
        let r = Res(d, virt);
        let list = |o: usize| {
            let (at, n) = (r.ptr(o)?, r.u32(o + 8)?);
            (n & 0xFFFF == n >> 16 && n != 0).then_some((at, n as usize & 0xFFFF))
        };
        let read = |o: usize| -> Option<Cage> {
            let (corners, one, cells) = (list(o)?, list(o + 16)?, list(o + 32)?);
            if corners.1 < 8 || one.1 != cells.1 || corners.0 + 12 * corners.1 > virt || cells.0 + 32 * cells.1 > virt {
                return None;
            }
            // as the file has them, the first axis is the slowest
            let cells: Vec<[usize; 8]> = (0..cells.1)
                .map(|c| {
                    let k: [usize; 8] = std::array::from_fn(|k| r.u16(cells.0 + 32 * c + 2 * (k >> 2 | k & 2 | (k & 1) << 2)).unwrap_or(usize::MAX));
                    k.iter().enumerate().all(|(i, v)| *v < corners.1 && !k[..i].contains(v)).then_some(k)
                })
                .collect::<Option<_>>()?;
            let corners: Vec<[f32; 3]> = (0..corners.1).map(|c| std::array::from_fn(|a| r.u32(corners.0 + 12 * c + 4 * a).map_or(f32::NAN, f32::from_bits))).collect();
            if !corners.iter().flatten().all(|v| v.abs() < 100.0) {
                return None;
            }
            let mut up: Vec<usize> = (0..corners.len()).collect();
            fn top(up: &mut [usize], mut i: usize) -> usize {
                while up[i] != i {
                    up[i] = up[up[i]];
                    i = up[i];
                }
                i
            }
            for c in &cells {
                for &k in &c[1..] {
                    let (a, b) = (top(&mut up, c[0]), top(&mut up, k));
                    up[b.max(a)] = a.min(b);
                }
            }
            let piece = cells.iter().map(|c| top(&mut up, c[0])).collect();
            Some(Cage { corners, cells, piece })
        };
        (0..virt.saturating_sub(48)).step_by(8).filter_map(read).max_by_key(|c| c.cells.len())
    }

    fn place(&self, cell: usize, t: [f32; 3]) -> [f32; 3] {
        let w = weights(t);
        std::array::from_fn(|a| (0..8).map(|k| w[k] * self.corners[self.cells[cell][k]][a]).sum())
    }

    /// Where in `cell` the place nearest `p` is, and how far off.
    fn nearest(&self, cell: usize, p: [f32; 3]) -> ([f32; 3], f32) {
        let mut t = [0.5f32; 3];
        let off = |t: [f32; 3]| -> [f32; 3] { std::array::from_fn(|a| p[a] - self.place(cell, t)[a]) };
        for _ in 0..30 {
            let e = off(t);
            // the cell's three axes at t; one of them at a time, so what is past a wall stays on it
            let mut most = 0.0f32;
            let mut left = e;
            for a in 0..3 {
                let (mut lo, mut hi) = (t, t);
                (lo[a], hi[a]) = (0.0, 1.0);
                let (lo, hi) = (self.place(cell, lo), self.place(cell, hi));
                let axis: [f32; 3] = std::array::from_fn(|k| hi[k] - lo[k]);
                let long = ms::dot(axis, axis).max(1e-12);
                let to = (t[a] + ms::dot(axis, left) / long).clamp(0.0, 1.0);
                let by = to - t[a];
                left = std::array::from_fn(|k| left[k] - axis[k] * by);
                (t[a], most) = (to, most.max(by.abs()));
            }
            if most < 1e-6 {
                break;
            }
        }
        let e = off(t);
        (t, ms::dot(e, e).sqrt())
    }
}

/// Where the cage holds a bone.
struct Spot {
    cell: usize,
    at: [f32; 3],
    off: f32,
    /// in the body's cells, no longer in those of the part it is on
    body: bool,
}

/// The place in the cage nearest `p` for a bone that was in `cell`. In the cells of the same part of the vehicle: what is on the trunk goes
/// with the trunk's. One on a part that doesn't open may go to the body's (`main`, a cell of it) where its own part's don't reach.
fn spot(cage: &Cage, cell: usize, main: Option<usize>, kind: u16, p: [f32; 3]) -> Spot {
    let in_piece = |of: usize, body: bool| {
        let (cell, (at, off)) = (0..cage.cells.len()).filter(|&c| cage.piece[c] == cage.piece[of]).map(|c| (c, cage.nearest(c, p))).min_by(|a, b| a.1.1.total_cmp(&b.1.1)).unwrap();
        Spot { cell, at, off, body }
    };
    let own = in_piece(cell, false);
    match main.filter(|&m| own.off > OUTSIDE && kind & (OPENS | OWN) == 0 && cage.piece[m] != cage.piece[cell]).map(|m| in_piece(m, true)) {
        Some(body) if body.off < own.off => body,
        _ => own,
    }
}

/// Whether it is a vehicle's farthest model, which has the list.
pub(super) fn has_list(x: &Model) -> bool {
    list(&x.d, x.virt, x.bones.len()).is_some()
}

/// The body's record in the held list at `at`: its part of the vehicle and its cell.
fn body(x: &Model, at: usize, cage: &Cage) -> Option<(usize, usize)> {
    let r = Res(&x.d, x.virt);
    ["bodyshell", "chassis"].iter().filter_map(|n| x.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n)).filter(|&i| i > 0)).map(|i| at + RECORD * (i - 1)).find_map(|o| Some((o, r.u16(o + 8).filter(|&c| c < cage.cells.len())?)))
}

/// `moves` with the lamps that would be out of the damage cage of `x` at its wall. What is out of the cage is at its wall once the car has
/// hit something, and a lamp's glass with it, 25 cm beside the lamp where the new car is that much shorter (a CT5-V on the Tulip, 2027-01-01). The
/// glass doesn't go by where its bone is as long as the bone doesn't jump, so only the light comes from a little further in.
pub(super) fn within(x: &Model, moves: &[LightMove]) -> Result<Vec<LightMove>> {
    let mut out = moves.to_vec();
    let Some(at) = list(&x.d, x.virt, x.bones.len()) else { return Ok(out) };
    let Some(cage) = Cage::find(&x.d, x.virt) else { return Ok(out) };
    let main = body(x, at, &cage).map(|b| b.1);
    let moved = x.moved(moves)?;
    let r = Res(&x.d, x.virt);
    for m in out.iter_mut().filter(|m| !m.off && is_light(&m.bone)) {
        let Some((i, to)) = x.bones.iter().position(|b| b.name.eq_ignore_ascii_case(&m.bone)).filter(|&i| i > 0).and_then(|i| Some((i, moved[i]?))) else { continue };
        let o = at + RECORD * (i - 1);
        let (Some(kind), Some(cell)) = (r.u16(o), r.u16(o + 8).filter(|&c| c < cage.cells.len())) else { continue };
        let p = [to[3][0], to[3][1], to[3][2]];
        let s = spot(&cage, cell, main, kind as u16, p);
        if s.off > OUTSIDE {
            let wall = cage.place(s.cell, s.at);
            let mut t = to_model(&matrix(&m.matrix)?);
            (0..3).for_each(|a| t[3][a] += wall[a] - p[a]);
            m.matrix = Some(flat(&to_app(&t)));
        }
    }
    Ok(out)
}

/// Where the held list of a model with `bones` bones starts; None for a model that has none (all but a vehicle's farthest).
fn list(d: &[u8], virt: usize, bones: usize) -> Option<usize> {
    let is = |o: usize| o + 4 <= virt && d[o..o + 4] == TAG.to_le_bytes();
    let n = bones.checked_sub(1).filter(|&n| n > 1)?;
    (28..(virt + RECORD).saturating_sub(RECORD * n).max(28))
        .step_by(4)
        .find(|&o| is(o) && !(o >= RECORD + 28 && is(o - RECORD)) && (1..n).all(|i| is(o + RECORD * i)) && !is(o + RECORD * n))
        .map(|o| o - 28)
}

/// Where the parts' matrices are, and each part's bone.
fn parts(d: &[u8], virt: usize, bones: &[Bone]) -> Option<(usize, Vec<usize>)> {
    let r = Res(d, virt);
    let (groups, n, at, own) = (r.u16(0x34)?, r.u16(0x36)?, r.ptr(0x20)?, r.ptr(0x28)?);
    let mut of = vec![None; n];
    for g in (0..groups).map(|g| at + 0x70 * g) {
        for part in r.u16(g + 0x1A)?..r.u16(g + 0x1E)? {
            *of.get_mut(part)? = r.u16(g + 0x10).filter(|&b| b < bones.len());
        }
    }
    let of: Vec<usize> = of.into_iter().collect::<Option<_>>().filter(|v: &Vec<usize>| !v.is_empty())?;
    let f = |o: usize| r.u32(o).map(f32::from_bits);
    let v3 = |o: usize| -> Option<[f32; 3]> { Some([f(o)?, f(o + 4)?, f(o + 8)?]) };
    let want: Vec<[f32; 3]> = of.iter().enumerate().map(|(k, &b)| Some(cc::apply(&bones[b].world, v3(own + 0x50 * k + 0x10)?))).collect::<Option<_>>()?;
    let fits = |t: usize| t + 0x40 * n <= virt && want.iter().enumerate().all(|(k, w)| v3(t + 0x40 * k + 0x30).is_some_and(|p| (0..3).all(|a| (p[a] - w[a]).abs() < 2e-3)));
    (0..virt.saturating_sub(16)).step_by(8).filter(|&o| d[o..o + 8] == d[o + 8..o + 16]).filter_map(|o| r.ptr(o)).find(|&t| fits(t)).map(|t| (t, of))
}

/// Has the held list and the parts' matrices say where the bones of `moved` are now (`Model::moved`, before the skeleton is written or
/// after: `x.bones` are the vehicle's own). Returns how many bones of the list went along; 0 for a model without one.
pub(super) fn follow(x: &mut Model, moved: &[Option<Mat4>]) -> Result<usize> {
    if moved.iter().all(Option::is_none) {
        return Ok(0);
    }
    let Some(at) = list(&x.d, x.virt, x.bones.len()) else { return Ok(0) };
    let cage = Cage::find(&x.d, x.virt);
    let matrices = parts(&x.d, x.virt, &x.bones);
    let main = cage.as_ref().and_then(|c| body(x, at, c));
    let u16_at = |d: &[u8], o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
    let mut done = 0;
    for (i, to) in moved.iter().enumerate().skip(1).filter_map(|(i, m)| m.map(|m| (i, m))) {
        let o = at + RECORD * (i - 1);
        let f = |k: usize| f32::from_le_bytes(x.d[o + k..o + k + 4].try_into().unwrap());
        let was = x.bones[i].world[3];
        ensure!((0..3).all(|a| (f(16 + 4 * a) - was[a]).abs() < 5e-3), "the list of what a vehicle holds has {} elsewhere than its skeleton", x.bones[i].name);
        let p = [to[3][0], to[3][1], to[3][2]];
        let size: [f32; 3] = std::array::from_fn(|c| ms::dot([to[c][0], to[c][1], to[c][2]], [to[c][0], to[c][1], to[c][2]]).sqrt());
        let turn: Mat4 = std::array::from_fn(|c| if c < 3 { std::array::from_fn(|r| to[c][r] / size[c]) } else { [0.0, 0.0, 0.0, 1.0] });
        for (k, v) in p.iter().enumerate() {
            x.d[o + 16 + 4 * k..o + 20 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        for (k, v) in quaternion(&turn).iter().enumerate() {
            x.d[o + 32 + 4 * k..o + 36 + 4 * k].copy_from_slice(&v.to_le_bytes());
        }
        done += 1;
        let (kind, cell) = (u16_at(&x.d, o), u16_at(&x.d, o + 8) as usize);
        if cell == NONE as usize {
            continue;
        }
        // under one that rides since it is out of the cage (parents come first): with it, as all below such a one
        if kind & OWN == 0 && x.bones[i].parent.is_some_and(|p| p > 0 && u16_at(&x.d, at + RECORD * (p - 1)) & RIDES != 0) {
            x.d[o..o + 2].copy_from_slice(&(kind & OPENS | RIDES).to_le_bytes());
            x.d[o + 4..o + 8].copy_from_slice(&[0xFF; 4]);
            x.d[o + 8..o + 16].copy_from_slice(&[0xFF, 0xFF, 0, 0, 0, 0, 0, 0]);
            continue;
        }
        let cage = cage.as_ref().filter(|c| cell < c.cells.len()).context("the vehicle's damage cage")?;
        let best = spot(cage, cell, main.map(|m| m.1), kind, p);
        if let Some((from, _)) = main.filter(|_| best.body) {
            x.d.copy_within(from + 4..from + 8, o + 4);
        }
        let t = best.at.map(|v| (v * 65535.0).round() as u16);
        for (k, v) in [best.cell as u16, t[0], t[1], t[2]].iter().enumerate() {
            x.d[o + 8 + 2 * k..o + 10 + 2 * k].copy_from_slice(&v.to_le_bytes());
        }
        // out of the cage: held by its wall there, and as one piece with its parent
        if best.off > OUTSIDE && kind & OWN == 0 {
            x.d[o..o + 2].copy_from_slice(&(kind | RIDES).to_le_bytes());
        }
    }
    if let Some((t, of)) = matrices {
        for (k, &b) in of.iter().enumerate() {
            let Some(to) = moved[b] else { continue };
            let by = cc::mul(&to, &inverse(&x.bones[b].world));
            let m: Mat4 = std::array::from_fn(|c| {
                let v: [f32; 3] = std::array::from_fn(|r| f32::from_le_bytes(x.d[t + 0x40 * k + 16 * c + 4 * r..][..4].try_into().unwrap()));
                [v[0], v[1], v[2], if c == 3 { 1.0 } else { 0.0 }]
            });
            let m = cc::mul(&by, &m);
            for c in 0..4 {
                for r in 0..3 {
                    x.d[t + 0x40 * k + 16 * c + 4 * r..][..4].copy_from_slice(&m[c][r].to_le_bytes());
                }
            }
        }
    }
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two cells side by side, one of them askew, and one far off that nothing joins to them.
    fn cage() -> Cage {
        let box_at = |x: f32, lean: f32| (0..8).map(move |k| [x + (k & 1) as f32, (k >> 1 & 1) as f32 + lean * (k & 1) as f32, (k >> 2 & 1) as f32]).collect::<Vec<_>>();
        let corners = [box_at(0.0, 0.0), box_at(1.0, 0.3), box_at(9.0, 0.0)].concat();
        Cage { corners, cells: (0..3).map(|c| std::array::from_fn(|k| 8 * c + k)).collect(), piece: vec![0, 0, 16] }
    }

    #[test]
    fn a_place_is_found_in_its_cell_and_on_its_wall() {
        let c = cage();
        for (cell, t) in [(0, [0.25, 0.5, 0.75]), (1, [0.9, 0.1, 0.4])] {
            let (found, off) = c.nearest(cell, c.place(cell, t));
            assert!(off < 1e-4 && (0..3).all(|a| (found[a] - t[a]).abs() < 1e-3), "{found:?} {off}");
        }
        let (t, off) = c.nearest(0, [0.5, 0.5, 1.2]);
        assert!((off - 0.2).abs() < 1e-4 && t[2] == 1.0, "{t:?} {off}");
    }

    #[test]
    fn what_its_own_part_does_not_reach_goes_to_the_body() {
        let c = cage();
        let p = [9.5, 0.5, 0.5];
        // on a bumper (cell 0) with the body at cell 2
        let s = spot(&c, 0, Some(2), CELL, p);
        assert!(s.body && s.cell == 2 && s.off < 1e-4);
        // what opens stays with its part, at its wall
        let s = spot(&c, 0, Some(2), CELL | OPENS, p);
        assert!(!s.body && s.cell == 1 && s.off > 7.0);
        // and so does what its own part reaches
        assert!(!spot(&c, 0, Some(2), CELL, [0.5; 3]).body);
    }

    /// Every bone's record says where the skeleton has it, stock and after a move, and its cell says the same.
    #[test]
    #[ignore = "needs the game"]
    fn the_held_list_follows_the_bones() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let mut seen = 0;
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| ["zion2", "elegy", "comet7", "dominator9", "penumbraff"].contains(&v.name.as_str())) {
            let mut x = Model::open(&reader, &game, v.low.as_ref().unwrap()).unwrap();
            let start = list(&x.d, x.virt, x.bones.len()).unwrap();
            let cage = Cage::find(&x.d, x.virt).unwrap();
            let (table, of) = parts(&x.d, x.virt, &x.bones).unwrap();
            // where on its bone each part is
            let own: Vec<[f32; 3]> = of.iter().enumerate().map(|(k, &b)| cc::apply(&inverse(&x.bones[b].world), std::array::from_fn(|a| f32::from_bits(Res(&x.d, x.virt).u32(table + 0x40 * k + 0x30 + 4 * a).unwrap())))).collect();
            let check = |x: &Model, world: &[Mat4]| {
                let r = Res(&x.d, x.virt);
                let v3 = |o: usize| -> [f32; 3] { std::array::from_fn(|a| f32::from_bits(r.u32(o + 4 * a).unwrap())) };
                let off = |a: [f32; 3], b: [f32; 4]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
                let mut rides = 0;
                for (i, w) in world.iter().enumerate().skip(1) {
                    let o = start + RECORD * (i - 1);
                    assert!(off(v3(o + 16), w[3]) < 2e-3, "{} {}", v.name, x.bones[i].name);
                    let kind = r.u16(o).unwrap() as u16;
                    let on = x.bones[i].parent.filter(|&p| p > 0).is_some_and(|p| r.u16(start + RECORD * (p - 1)).unwrap() as u16 & RIDES != 0);
                    match r.u16(o + 8).unwrap() {
                        0xFFFF => {
                            assert_eq!((r.u32(o + 4), kind & !OPENS), (Some(u32::MAX), RIDES));
                            assert!(on || x.bones[i].name == "chassis_dummy", "{} {} rides on nothing", v.name, x.bones[i].name);
                            rides += 1;
                        }
                        c => {
                            assert!(kind & CELL != 0 && !on && r.u32(o + 4) != Some(u32::MAX), "{} {} {kind:x}", v.name, x.bones[i].name);
                            // one that rides may be outside, held by the wall
                            if kind & RIDES != 0 {
                                rides += 1;
                                continue;
                            }
                            let t: [usize; 3] = std::array::from_fn(|a| r.u16(o + 10 + 2 * a).unwrap());
                            let p = cage.place(c, t.map(|v| v as f32 / 65535.0));
                            // so may a part's own bone, a seat's: that never rides, and the wall is the nearest it gets
                            if kind & OWN != 0 && t.iter().any(|v| [0, 65535].contains(v)) {
                                assert!(off(p, w[3]) < 0.06, "{} {}: {p:?} {:?}", v.name, x.bones[i].name, w[3]);
                                continue;
                            }
                            assert!(off(p, w[3]) < OUTSIDE + 1e-3, "{} {}: {p:?} {:?}", v.name, x.bones[i].name, w[3]);
                        }
                    }
                }
                for (k, &b) in of.iter().enumerate() {
                    let p = cc::apply(&world[b], own[k]);
                    assert!(off(v3(table + 0x40 * k + 0x30), [p[0], p[1], p[2], 1.0]) < 2e-3, "{} {}", v.name, x.bones[b].name);
                }
                rides
            };
            let was: Vec<Mat4> = x.bones.iter().map(|b| b.world).collect();
            let rides = check(&x, &was);
            // the plate 20 cm up and turned a little, the seats 8 cm down, a lamp 3 m off
            let rig = x.seat_rig(x.bones.iter().position(|b| b.name == "seat_dside_f").unwrap());
            assert!(x.bones[rig].name.starts_with("seat_base_lf"), "{}", x.bones[rig].name);
            let by = |z: f32, turn: f32| Some(vec![turn.cos(), 0.0, turn.sin(), 0.0, 0.0, 1.0, 0.0, 0.0, -turn.sin(), 0.0, turn.cos(), 0.0, 0.0, z, 0.0, 1.0]);
            let rig = x.bones[rig].name.clone();
            let moves = [("plate_r", by(0.2, 0.1)), (rig.as_str(), by(-0.08, 0.0)), ("taillight_l", by(3.0, 0.0))].map(|(b, m)| LightMove { bone: b.into(), matrix: m, off: false, size: None });
            let moved = x.moved(&moves).unwrap();
            assert!(moved[x.bones.iter().position(|b| b.name == "seat_dside_f").unwrap()].is_some());
            let n = follow(&mut x, &moved).unwrap();
            assert_eq!(n, moved.iter().flatten().count());
            let now: Vec<Mat4> = moved.iter().zip(&was).map(|(m, w)| m.unwrap_or(*w)).collect();
            println!("{}: {n} moved, {rides} went with their parent, {} do now", v.name, check(&x, &now));
            seen += 1;
        }
        assert_eq!(seen, 5);
    }

    /// Which vehicles have a list and matrices that are found; or, of a built farthest model (VCS_FILE of VCS_ENTRY), which bones they have elsewhere than its skeleton.
    #[test]
    #[ignore = "needs the game"]
    fn every_vehicle_has_a_held_list() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let look = |name: &str, x: &Model| {
            let r = Res(&x.d, x.virt);
            let f = |o: usize| f32::from_bits(r.u32(o).unwrap());
            let (at, cage, m) = (list(&x.d, x.virt, x.bones.len()), Cage::find(&x.d, x.virt), parts(&x.d, x.virt, &x.bones));
            let mut off = Vec::new();
            if let (Some(at), Some(cage)) = (at, &cage) {
                for (i, b) in x.bones.iter().enumerate().skip(1) {
                    let o = at + RECORD * (i - 1);
                    let far = |p: [f32; 3]| (0..3).map(|a| (p[a] - b.world[3][a]).abs()).fold(0.0, f32::max);
                    let held = far(std::array::from_fn(|a| f(o + 16 + 4 * a)));
                    let c = r.u16(o + 8).unwrap();
                    let cell = if c < cage.cells.len() { far(cage.place(c, std::array::from_fn(|a| r.u16(o + 10 + 2 * a).unwrap() as f32 / 65535.0))) } else { 0.0 };
                    if held > 3e-3 || cell > 0.01 || std::env::var("VCS_BONES").is_ok_and(|v| v.split(',').any(|v| b.name.contains(v))) {
                        off.push(format!("{} on {}: kind {:x}, list {held:.3}, cell {c} {cell:.3}", b.name, b.parent.map_or("-", |p| x.bones[p].name.as_str()), r.u16(o).unwrap()));
                    }
                }
            }
            println!("{name}: {} bones, list {}, cage {}, matrices {}, {} elsewhere", x.bones.len(), at.is_some(), cage.as_ref().map_or(0, |c| c.cells.len()), m.is_some(), off.len());
            (at.is_some() && m.is_some(), off)
        };
        if let Ok(file) = std::env::var("VCS_FILE") {
            let x = Model::open_from(&reader, &game, &std::env::var("VCS_ENTRY").unwrap(), Some(Path::new(&file))).unwrap().0;
            look(&file, &x).1.iter().for_each(|l| println!("  {l}"));
            return;
        }
        let (mut all, mut without) = (0, Vec::new());
        for v in vehicle::list(&reader, &game).unwrap() {
            let Some(x) = v.low.as_ref().and_then(|l| Model::open(&reader, &game, l).ok()) else { continue };
            all += 1;
            if !look(&v.name, &x).0 {
                without.push(v.name);
            }
        }
        println!("{all} vehicles, {} without: {}", without.len(), without.join(" "));
    }

    /// The records' kinds on the game's vehicles, with what is in them; and with VCS_BUILT (`<stock entry>=<file>`, `;` between) what a build changed.
    #[test]
    #[ignore = "needs the game"]
    fn kinds_of_the_records() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        // kind, a part, a cell, whether its parent rides too
        let read = |x: &Model| -> Vec<(u32, bool, bool, [f32; 3])> {
            let Some(at) = list(&x.d, x.virt, x.bones.len()) else { return Vec::new() };
            let r = Res(&x.d, x.virt);
            (0..x.bones.len()).map(|i| (at + RECORD * i) - RECORD).map(|o| (r.u32(o).unwrap() & 0xFFFF, r.u32(o + 4) != Some(u32::MAX), r.u16(o + 8) != Some(0xFFFF), std::array::from_fn(|a| f32::from_bits(r.u32(o + 16 + 4 * a).unwrap())))).collect()
        };
        if let Ok(b) = std::env::var("VCS_BUILT") {
            for b in b.split(';') {
                let (entry, file) = b.split_once('=').unwrap();
                let (was, now) = (Model::open(&reader, &game, entry).unwrap(), Model::open_from(&reader, &game, entry, Some(Path::new(file))).unwrap().0);
                let (a, b) = (read(&was), read(&now));
                for i in 0..a.len() {
                    if (a[i].0, a[i].1, a[i].2) != (b[i].0, b[i].1, b[i].2) {
                        println!("{entry}: {} {:x?} -> {:x?}, parent {:?}", was.bones[i].name, a[i], b[i], was.bones[i].parent.map(|p| (&was.bones[p].name, b[p].0)));
                    }
                }
            }
            return;
        }
        let mut kinds: std::collections::BTreeMap<(u32, bool, bool, bool), (usize, Vec<String>)> = Default::default();
        for v in vehicle::list(&reader, &game).unwrap().iter().step_by(4) {
            let Some(x) = v.low.as_ref().and_then(|l| Model::open(&reader, &game, l).ok()) else { continue };
            let k = read(&x);
            for i in 0..k.len() {
                let e = kinds.entry((k[i].0, k[i].1, k[i].2, x.bones[i].parent.is_some_and(|p| k[p].0 & 0x200 != 0))).or_default();
                e.0 += 1;
                if !e.1.contains(&x.bones[i].name) && e.1.len() < 14 {
                    e.1.push(x.bones[i].name.clone());
                }
            }
        }
        for (k, (n, names)) in kinds {
            println!("kind {:x} part {} cell {} parent rides {}: {n} {}", k.0, k.1, k.2, k.3, names.join(" "));
        }
    }

    /// Research: which vertices of stock vehicles are in cells of the damage cage, by level and bone, and whether the cell gives their place.
    #[test]
    #[ignore = "needs the game"]
    fn what_is_in_the_cage() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let want = std::env::var("VCS_CARS").unwrap_or("dominator9,elegy".into());
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| want.split(',').any(|w| w == v.name)) {
            let low = Model::open(&reader, &game, v.low.as_ref().unwrap()).unwrap();
            let cage = Cage::find(&low.d, low.virt).unwrap();
            let pieces: std::collections::BTreeSet<usize> = cage.piece.iter().copied().collect();
            println!("{}: {} corners, {} cells, {} pieces", v.name, cage.corners.len(), cage.cells.len(), pieces.len());
            for (file, x) in [("hi", v.high.as_ref()), ("mid", v.medium.as_ref())].into_iter().filter_map(|(n, e)| Some((n, Model::open(&reader, &game, e?).unwrap()))).chain([("low", low)]) {
                for level in 0..4 {
                    // bone, shader kind: vertices in cells, on bones, worst distance, pieces
                    let mut on: std::collections::BTreeMap<String, (usize, usize, f32, f32, std::collections::BTreeSet<usize>)> = Default::default();
                    for (g, _) in x.level(level) {
                        let Ok(m) = x.mesh(g) else { continue };
                        let Some(s) = m.stream(33).filter(|s| s.size == 8) else { continue };
                        for v in 0..m.pos.len() {
                            let w: [u16; 4] = std::array::from_fn(|k| u16::from_le_bytes([s.data[8 * v + 2 * k], s.data[8 * v + 2 * k + 1]]));
                            let e = on.entry(x.bone_name(m.bone(v))).or_default();
                            if w[0] & 0x8000 != 0 {
                                e.1 += 1;
                                continue;
                            }
                            e.0 += 1;
                            let c = w[0] as usize;
                            if c < cage.cells.len() {
                                let p = cage.place(c, [w[1], w[2], w[3]].map(|t| t as f32 / 65535.0));
                                let d = (0..3).map(|k| (p[k] - m.pos[v][k]).powi(2)).sum::<f32>().sqrt();
                                e.2 = e.2.max(d);
                                e.3 += d;
                                e.4.insert(cage.piece[c]);
                            } else {
                                e.2 = f32::INFINITY;
                            }
                        }
                    }
                    for (b, (cell, bone, worst, sum, p)) in on {
                        println!("{} {file} L{level} {b}: {cell} in cells, {bone} on bones; off at most {worst:.4} m, mean {:.4}; pieces {p:?}", v.name, sum / cell.max(1) as f32);
                    }
                }
            }
        }
    }
}
