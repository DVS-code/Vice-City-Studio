//! The parts of a vehicle: told apart for the app's Part Workshop, moved, taken off, and replaced by parts of other
//! vehicles or by models from outside the game.
//!
//! A vehicle's body is one model skinned to a bone a piece (`bonnet`, `bumper_f`, `exhaust_pipe_lr`...), so a piece is
//! the triangles that follow its bone. Its add-on parts (other bumpers, exhausts, spoilers...) are models of their own,
//! given in the space of the bone they hang on; the vehicle's recipe names that bone beside the model: in the PSO
//! struct 0x77F2B89E, the model's name64 at member 0x8605BF0E and the joaat of the bone's name at 0x079BABA7 (read
//! here; all 45 parts of the Vitello are in its own recipes).
//!
//! The finish of a surface (paint, plastic, rubber, metals...) is a number in the last byte of a vertex's colour
//! (stream 24), the same numbers in every vehicle. A new part takes the number, the shader and every stream that is not
//! its shape from a piece of the vehicle: the one it replaces, unless told another.
//!
//! Matrices here are the app's: 16 floats with the translation in 12 to 14, in glTF's axes (y up), in the space of the
//! model they edit.

mod dials;
mod glow;
mod held;
mod shell;
pub(crate) use dials::Kind as Gauge;

use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vicerpf_core::hash;

use crate::car_convert::{self as cc, Mat4};
use crate::geometry_edit as ge;
use crate::mesh_store::{self as ms, Mesh};
use crate::toc::{self, Reader};
use crate::vehicle::{self, Res};

const PART: u32 = 0x77F2_B89E;
const PART_MODEL: u32 = 0x8605_BF0E;
const PART_BONE: u32 = 0x079B_ABA7;

// ---- reading ----

pub(crate) struct Bone {
    pub name: String,
    pub hash: u32,
    parent: Option<usize>,
    /// its place in the model (game axes)
    pub world: Mat4,
}

/// The inverse of a matrix that moves, turns and scales.
fn inverse(m: &Mat4) -> Mat4 {
    let c = |a: usize, b: usize| -> [f32; 3] { [m[a][1] * m[b][2] - m[a][2] * m[b][1], m[a][2] * m[b][0] - m[a][0] * m[b][2], m[a][0] * m[b][1] - m[a][1] * m[b][0]] };
    let rows = [c(1, 2), c(2, 0), c(0, 1)];
    let det = (0..3).map(|k| m[0][k] * rows[0][k]).sum::<f32>();
    std::array::from_fn(|col| {
        if col < 3 {
            [rows[0][col] / det, rows[1][col] / det, rows[2][col] / det, 0.0]
        } else {
            let t = |r: usize| -(0..3).map(|k| rows[r][k] * m[3][k]).sum::<f32>() / det;
            [t(0), t(1), t(2), 1.0]
        }
    })
}

/// The turn of a matrix without scale, as x, y, z, w.
fn quaternion(m: &Mat4) -> [f32; 4] {
    let (xx, yy, zz) = (m[0][0], m[1][1], m[2][2]);
    let q = if xx + yy + zz > 0.0 {
        let s = (xx + yy + zz + 1.0).sqrt() * 2.0;
        [(m[1][2] - m[2][1]) / s, (m[2][0] - m[0][2]) / s, (m[0][1] - m[1][0]) / s, s / 4.0]
    } else if xx > yy && xx > zz {
        let s = (1.0 + xx - yy - zz).sqrt() * 2.0;
        [s / 4.0, (m[0][1] + m[1][0]) / s, (m[2][0] + m[0][2]) / s, (m[1][2] - m[2][1]) / s]
    } else if yy > zz {
        let s = (1.0 + yy - xx - zz).sqrt() * 2.0;
        [(m[0][1] + m[1][0]) / s, s / 4.0, (m[1][2] + m[2][1]) / s, (m[2][0] - m[0][2]) / s]
    } else {
        let s = (1.0 + zz - xx - yy).sqrt() * 2.0;
        [(m[2][0] + m[0][2]) / s, (m[1][2] + m[2][1]) / s, s / 4.0, (m[0][1] - m[1][0]) / s]
    };
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    q.map(|v| v / n)
}

/// The bones of the first drawable with a skeleton (docs/FORMAT.md of vicerpf, "Skeleton").
fn skeleton(d: &[u8], virt: usize, l: &ge::Layout) -> Vec<Bone> {
    let r = Res(d, virt);
    let one = |o: usize| -> Option<Vec<Bone>> {
        let s = r.ptr(o + 0x18)?;
        let (at, n) = (r.ptr(s + 0x28)?, r.u16(s + 0x6C)?);
        let f = |o: usize| r.u32(o).map(f32::from_bits);
        let mut out: Vec<Bone> = Vec::new();
        for i in 0..n {
            let b = at + 0x50 * i;
            let name = r.ptr(b + 0x30).map(|n| String::from_utf8_lossy(d[n..virt].split(|&c| c == 0).next().unwrap_or_default()).into_owned()).unwrap_or_default();
            let (x, y, z, w) = (f(b)?, f(b + 4)?, f(b + 8)?, f(b + 12)?);
            let s = [f(b + 0x20)?, f(b + 0x24)?, f(b + 0x28)?];
            let rot = [
                [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
                [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
                [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
            ];
            let local: Mat4 = std::array::from_fn(|c| {
                if c < 3 { [rot[c][0] * s[c], rot[c][1] * s[c], rot[c][2] * s[c], 0.0] } else { [f(b + 0x10).unwrap_or(0.0), f(b + 0x14).unwrap_or(0.0), f(b + 0x18).unwrap_or(0.0), 1.0] }
            });
            let parent = usize::try_from(r.u16(b + 0x46)? as u16 as i16).ok().filter(|&p| p < i);
            let world = parent.map_or(local, |p| cc::mul(&out[p].world, &local));
            out.push(Bone { name, hash: r.u32(b + 0x1C)?, parent, world });
        }
        (!out.is_empty()).then_some(out)
    };
    l.drawables.iter().find_map(|&o| one(o)).unwrap_or_default()
}

/// A matrix of the game's axes as the app's, and the other way: C M C^-1 with C the turn between the axes.
fn to_app(m: &Mat4) -> Mat4 {
    turn(m, cc::to_gltf, cc::to_game)
}
fn to_model(m: &Mat4) -> Mat4 {
    turn(m, cc::to_game, cc::to_gltf)
}
fn turn(m: &Mat4, out: fn([f32; 3]) -> [f32; 3], back: fn([f32; 3]) -> [f32; 3]) -> Mat4 {
    let zero = out(cc::apply(m, back([0.0; 3])));
    std::array::from_fn(|c| {
        if c == 3 {
            return [zero[0], zero[1], zero[2], 1.0];
        }
        let mut e = [0.0; 3];
        e[c] = 1.0;
        let p = out(cc::apply(m, back(e)));
        [p[0] - zero[0], p[1] - zero[1], p[2] - zero[2], 0.0]
    })
}
pub(crate) fn matrix(v: &Option<Vec<f32>>) -> Result<Mat4> {
    let Some(v) = v else { return Ok(cc::IDENTITY) };
    ensure!(v.len() == 16 && v.iter().all(|x| x.is_finite()), "a matrix is 16 numbers");
    Ok(std::array::from_fn(|c| std::array::from_fn(|r| v[4 * c + r])))
}
fn flat(m: &Mat4) -> Vec<f32> {
    m.iter().flatten().copied().collect()
}

/// The lamp in the middle of a trunk lid.
pub(crate) const LID_LAMP: &str = "taillight_m";

/// A slot of the bones' table without a name.
const FREE: u32 = 0xFFFF_FFFF;

/// A decoded model, its layout and bones.
pub(crate) struct Model {
    pub d: Vec<u8>,
    pub virt: usize,
    pub l: ge::Layout,
    pub bones: Vec<Bone>,
    /// per drawable, its shaders' name hashes
    pub shaders: Vec<Vec<u32>>,
}

/// Whether a bone can't have another name: the game stops when a car has a license plate and not the bone it goes on (seen on the
/// Zion's, 2026-12-20).
fn keeps_name(bone: &str) -> bool {
    bone.to_ascii_lowercase().starts_with("plate_")
}

impl Model {
    pub(crate) fn new(d: Vec<u8>, virt: usize) -> Result<Self> {
        let l = ge::layout(&d, virt)?;
        ensure!(!l.buffers.is_empty(), "the model has no mesh that can be edited");
        let bones = skeleton(&d, virt, &l);
        let shaders = vehicle::shader_names(&d, virt);
        Ok(Model { d, virt, l, bones, shaders })
    }
    /// One of nothing but bones, for tests.
    #[cfg(test)]
    pub(crate) fn bare(bones: &[&str]) -> Self {
        let bones = bones.iter().map(|b| Bone { name: b.to_string(), hash: hash::joaat(b), parent: None, world: cc::IDENTITY }).collect();
        Model { d: Vec::new(), virt: 0, l: ge::Layout::default(), bones, shaders: vec![vec![0]] }
    }
    pub(crate) fn open(reader: &Reader, game: &Path, entry: &str) -> Result<Self> {
        let (id, inner) = split_entry(entry)?;
        let (d, virt) = toc::read_resource(reader, &game.join(id), &inner).with_context(|| entry.to_owned())?;
        Self::new(d, virt).with_context(|| entry.to_owned())
    }
    /// The model `entry` as a mod has it in the file `from`, and the textures that says it uses; the game's without one.
    pub(crate) fn open_from(reader: &Reader, game: &Path, entry: &str, from: Option<&Path>) -> Result<(Self, Vec<u64>)> {
        let (d, virt, uses) = resource(reader, game, entry, from)?;
        Ok((Self::new(d, virt).with_context(|| from.map_or_else(|| entry.to_owned(), |f| f.display().to_string()))?, uses))
    }
    /// What the game slides for the person on the seat bone `i`, with the seat and its back on it; the bone itself where nothing does.
    fn seat_rig(&self, i: usize) -> usize {
        std::iter::successors(Some(i), |&i| self.bones[i].parent).find(|&i| self.bones[i].name.to_ascii_lowercase().starts_with("seat_base_")).unwrap_or(i)
    }
    /// What the driver holds and steps on: the bones the steering wheel and the pedals hang on, the highest that is only theirs.
    fn holds(&self) -> BTreeSet<&str> {
        ["steeringwheel", "brake", "gas", "clutch"]
            .iter()
            .filter_map(|n| {
                let i = self.bones.iter().position(|b| b.name.eq_ignore_ascii_case(n))?;
                let own = if *n == "steeringwheel" { "steer" } else { *n };
                std::iter::successors(Some(i), |&i| self.bones[i].parent.filter(|&p| self.bones[p].name.to_ascii_lowercase().starts_with(own))).last()
            })
            .map(|i| self.bones[i].name.as_str())
            .collect()
    }
    /// The door, bonnet or boot `bone` opens with, if it hangs on one: zion2's brake, reversing and plate lamps are on its
    /// boot (2026-12-21).
    pub(crate) fn opens(&self, bone: &str) -> Option<String> {
        let mut i = self.bones.iter().position(|b| b.name.eq_ignore_ascii_case(bone));
        while let Some(b) = i.map(|i| &self.bones[i]) {
            let n = b.name.to_ascii_lowercase();
            if n == "boot" || n == "bonnet" || (n.starts_with("door_") && !n.contains("droop")) {
                return Some(n);
            }
            i = b.parent;
        }
        None
    }

    /// Where each bone is once the lamps of `moves` are elsewhere; None for a bone that stays. What hangs on a lamp
    /// goes with it.
    fn moved(&self, moves: &[LightMove]) -> Result<Vec<Option<Mat4>>> {
        let mut out: Vec<Option<Mat4>> = vec![None; self.bones.len()];
        for (i, b) in self.bones.iter().enumerate() {
            if let Some(m) = moves.iter().find(|m| m.bone.eq_ignore_ascii_case(&b.name)) {
                let t = to_model(&matrix(&m.matrix)?);
                let (_, det) = cc::normal_matrix(&t);
                ensure!((det - 1.0).abs() < 1e-3, "{}: a light can be moved and turned, not scaled", b.name);
                out[i] = Some(cc::mul(&t, &b.world));
            } else if let Some((p, to)) = b.parent.and_then(|p| out[p].map(|to| (p, to))) {
                out[i] = Some(cc::mul(&to, &cc::mul(&inverse(&self.bones[p].world), &b.world)));
            }
        }
        Ok(out)
    }

    /// Puts the bones of `moves` where `moved` has them. The vertices on them stay: the matrices they are drawn with
    /// at rest (skeleton +0x30) go along.
    fn place(&mut self, moved: &[Option<Mat4>], moves: &[LightMove]) -> Result<()> {
        if moved.iter().all(Option::is_none) {
            return Ok(());
        }
        let r = Res(&self.d, self.virt);
        let s = self.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(self.bones.len())).context("the model's skeleton")?;
        let (at, inverses, locals) = (r.ptr(s + 0x28).context("bones")?, r.ptr(s + 0x30).context("the bones' matrices")?, r.ptr(s + 0x38).context("the bones' places")?);
        let put = |d: &mut Vec<u8>, o: usize, v: &[f32]| {
            for (k, x) in v.iter().enumerate() {
                d[o + 4 * k..o + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
            }
        };
        for (i, to) in moved.iter().enumerate().filter_map(|(i, m)| m.map(|m| (i, m))) {
            let back = inverse(&to);
            for c in 0..4 {
                put(&mut self.d, inverses + 0x40 * i + 16 * c, &back[c][..3]);
            }
            let b = &self.bones[i];
            if !moves.iter().any(|m| m.bone.eq_ignore_ascii_case(&b.name)) {
                continue; // it hangs on a lamp that moved: its own place under it is the same
            }
            let parent = b.parent.map_or(cc::IDENTITY, |p| moved[p].unwrap_or(self.bones[p].world));
            let local = cc::mul(&inverse(&parent), &to);
            let size: [f32; 3] = std::array::from_fn(|c| local[c][..3].iter().map(|v| v * v).sum::<f32>().sqrt());
            let turn: Mat4 = std::array::from_fn(|c| if c < 3 { std::array::from_fn(|r| local[c][r] / size[c]) } else { [0.0, 0.0, 0.0, 1.0] });
            put(&mut self.d, at + 0x50 * i, &quaternion(&turn));
            put(&mut self.d, at + 0x50 * i + 0x10, &local[3][..3]);
            for c in 0..4 {
                put(&mut self.d, locals + 0x40 * i + 16 * c, &local[c][..3]);
            }
        }
        Ok(())
    }
    /// Switches the license plates of `moves` that are off: their bones keep their names and become a thousandth of their
    /// size, and what the game hangs on them with them. Returns how many.
    /// A plate of another size is made that the same way.
    fn shrink(&mut self, moves: &[LightMove]) -> Result<usize> {
        let of = |b: &Bone| moves.iter().find(|m| (m.off || m.size.is_some()) && m.bone.eq_ignore_ascii_case(&b.name)).map(|m| if m.off { [0.001; 3] } else { m.size.unwrap() });
        let sized: Vec<(usize, [f32; 3])> = self.bones.iter().enumerate().filter(|(_, b)| keeps_name(&b.name)).filter_map(|(i, b)| Some((i, of(b)?))).collect();
        if sized.is_empty() {
            return Ok(0);
        }
        ensure!(sized.iter().all(|s| s.1.iter().all(|k| (0.0005..=5.0).contains(k))), "a license plate can be up to five times as large");
        let r = Res(&self.d, self.virt);
        let s = self.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(self.bones.len())).context("the model's skeleton")?;
        let (at, locals) = (r.ptr(s + 0x28).context("bones")?, r.ptr(s + 0x38).context("the bones' places")?);
        for &(i, size) in &sized {
            // the bone's size, and the axes of its own matrix
            for (o, k) in (0..3).map(|c| (at + 0x50 * i + 0x20 + 4 * c, size[c])).chain((0..9).map(|c| (locals + 0x40 * i + 16 * (c / 3) + 4 * (c % 3), size[c / 3]))) {
                let v = f32::from_le_bytes(self.d[o..o + 4].try_into().unwrap());
                self.d[o..o + 4].copy_from_slice(&(v * k).to_le_bytes());
            }
        }
        Ok(sized.len())
    }
    /// Switches the lamps of `moves` that are off: their bones get another name, and the game hangs a light on a bone by
    /// its name. The vehicles' lamps name bones a vehicle hasn't got all the time (12,679 of the cars' 19,213, 2026-12-19).
    fn dark(&mut self, moves: &[LightMove]) -> Result<usize> {
        let small = self.shrink(moves)?;
        let off: Vec<usize> = self.bones.iter().enumerate().filter(|(_, b)| b.name.len() > 2 && !keeps_name(&b.name) && moves.iter().any(|m| m.off && m.bone.eq_ignore_ascii_case(&b.name))).map(|(i, _)| i).collect();
        let names = off.iter().map(|&i| (i, format!("x_{}", &self.bones[i].name[2..]))).collect::<Vec<_>>();
        self.rename(&names)?;
        Ok(small + names.len())
    }
    /// Gives bones another name, of the same length.
    fn rename(&mut self, to: &[(usize, String)]) -> Result<()> {
        if to.is_empty() {
            return Ok(());
        }
        let r = Res(&self.d, self.virt);
        let s = self.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(self.bones.len())).context("the model's skeleton")?;
        let (slots, used, table) = (r.u32(s + 0x18).context("the bones' table")? as usize, r.u32(s + 0x1C).context("the bones' table")? as usize, r.ptr(s + 0x20).context("the bones' table")?);
        let (at, locals) = (r.ptr(s + 0x28).context("bones")?, r.ptr(s + 0x38).context("the bones' places")?);
        ensure!(slots.is_power_of_two() && table + 8 * slots <= self.virt, "the bones' table has {slots} slots");
        let mut keys: Vec<(u32, u32)> = (0..slots).filter_map(|i| Some((r.u32(table + 8 * i)?, r.u32(table + 8 * i + 4)?))).filter(|k| k.0 != FREE).collect();
        ensure!(keys.len() == used, "the bones' table has {} names where {used} are said", keys.len());
        let names: Vec<Option<usize>> = (0..self.bones.len()).map(|i| r.ptr(at + 0x50 * i + 0x30)).collect();
        for (i, name) in to {
            let (i, was) = (*i, self.bones[*i].hash);
            ensure!(name.len() == self.bones[i].name.len(), "{name} isn't as long as {}", self.bones[i].name);
            let to = hash::joaat(name);
            ensure!(!keys.iter().any(|k| k.0 == to), "the model has a bone {name} already");
            let key = keys.iter_mut().find(|k| **k == (was, i as u32)).with_context(|| format!("{} isn't in the bones' table", self.bones[i].name))?;
            key.0 = to;
            self.d[at + 0x50 * i + 0x1C..at + 0x50 * i + 0x20].copy_from_slice(&to.to_le_bytes());
            let own = locals + 0x40 * i + 60;
            if self.d[own..own + 4] == was.to_le_bytes() {
                self.d[own..own + 4].copy_from_slice(&to.to_le_bytes());
            }
            // the name itself, where no other bone has the same text
            if let Some(p) = names[i].filter(|p| names.iter().filter(|n| **n == Some(*p)).count() == 1) {
                self.d[p..p + name.len()].copy_from_slice(name.as_bytes());
            }
            (self.bones[i].hash, self.bones[i].name) = (to, name.clone());
        }
        // the table anew: a name's place in it is its hash's, or the next free one after that
        let mut out = vec![(FREE, FREE); slots];
        for k in keys {
            let mut i = k.0 as usize & (slots - 1);
            while out[i].0 != FREE {
                i = (i + 1) & (slots - 1);
            }
            out[i] = k;
        }
        for (i, (key, bone)) in out.into_iter().enumerate() {
            self.d[table + 8 * i..table + 8 * i + 4].copy_from_slice(&key.to_le_bytes());
            if key != FREE {
                self.d[table + 8 * i + 4..table + 8 * i + 8].copy_from_slice(&bone.to_le_bytes());
            }
        }
        Ok(())
    }
    /// Gives a car without a tail or brake lamp on its trunk lid one there (`LID_LAMP`), out of a bone of the lid that nothing is
    /// on. The game hangs a light on a bone by its name; which bone hangs on which can't be changed. Of the 95 cars without such a
    /// lamp only sentinelclassic2 has a bone to spare; its data names `taillight_m` though the car has none, and other cars have
    /// that very lamp on their lid (sultan, dominator9).
    fn lend_lid_lamp(&mut self) -> Result<bool> {
        let lamp = |n: &str| is_light(n) && (n.starts_with("taillight") || n.starts_with("brakelight"));
        if self.bones.iter().any(|b| b.name.eq_ignore_ascii_case(LID_LAMP) || lamp(&b.name.to_ascii_lowercase()) && self.opens(&b.name).as_deref() == Some("boot")) {
            return Ok(false);
        }
        let Some(i) = self.bones.iter().position(|b| b.name.eq_ignore_ascii_case("boot_badges")) else { return Ok(false) };
        if self.opens("boot_badges").as_deref() != Some("boot") || self.bones.iter().any(|b| b.parent == Some(i)) {
            return Ok(false);
        }
        for g in self.l.models.iter().filter(|(_, m)| m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().copied()).collect::<HashSet<_>>() {
            let m = self.mesh(g)?;
            if m.idx.chunks_exact(3).any(|t| m.triangle_bone(t) == Some(i as u16)) {
                return Ok(false);
            }
        }
        self.rename(&[(i, LID_LAMP.into())])?;
        Ok(true)
    }

    /// The geometries of detail list `level`, each with the hash of its shader.
    pub(crate) fn level(&self, level: usize) -> Vec<(usize, u32)> {
        let mut seen = HashSet::new();
        self.l
            .models
            .iter()
            .filter(|(lv, m)| *lv == level && m.drawable == 0)
            .flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders).map(|(&g, &s)| (g, self.shaders.get(m.drawable).and_then(|v| v.get(s)).copied().unwrap_or(0))))
            .filter(|x| seen.insert(x.0))
            .collect()
    }
    /// The pictures of each geometry's material.
    fn skins(&self) -> HashMap<usize, Skin> {
        let res = sixng_core::resource::Resource { sys: self.d[..self.virt.min(self.d.len())].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let shaders = sixng_core::drawable::find_shaders(&res);
        let named = |s: usize, what: &str| shaders.get(s).and_then(|s| s.textures.iter().find(|t| t.param_hash == what)).and_then(|t| u64::from_str_radix(&t.hash64, 16).ok()).unwrap_or(0);
        self.l.models.iter().filter(|(_, m)| m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders)).map(|(&g, &s)| (g, (named(s, "c8e8c282"), named(s, "4d56d7fe"), named(s, "346394ea"), named(s, "84c69350"), named(s, "7d4f12e2")))).collect()
    }
    /// For each body geometry the place on its material's sheets (UV set 28) where the stock paint points (in all the game's cars a
    /// corner, about (0, 1)), or where it does in another geometry with the same pictures. The plain place of the sheets
    /// (`plain_places`) is their most common colour, which on a shade sheet isn't the paint's: a converted Silvia's panels came out
    /// white or rust-brown.
    fn paint_places(&self, skins: &HashMap<usize, Skin>) -> HashMap<usize, [f32; 2]> {
        let mut own: HashMap<usize, [f32; 2]> = HashMap::new();
        for level in 0..4 {
            for (g, shader) in self.level(level) {
                if !BODY.contains(&shader) || own.contains_key(&g) {
                    continue;
                }
                let Ok(m) = self.mesh(g) else { continue };
                let mut count: HashMap<[i32; 2], usize> = HashMap::new();
                for v in 0..m.pos.len() {
                    if let (Some(c), Some(uv)) = (colours_of(&m, v), m.uv_at(v, 28)) {
                        if c[3] <= 5 || is_panel(c[3]) {
                            *count.entry([(uv[0] * 512.0).round() as i32, (uv[1] * 512.0).round() as i32]).or_default() += 1;
                        }
                    }
                }
                if let Some((at, _)) = count.into_iter().max_by_key(|x| (x.1, std::cmp::Reverse(x.0))) {
                    own.insert(g, [at[0] as f32 / 512.0, at[1] as f32 / 512.0]);
                }
            }
        }
        let mut places = own.clone();
        for (&g, skin) in skins {
            if !places.contains_key(&g) {
                if let Some(at) = own.iter().filter(|(o, _)| skins.get(o) == Some(skin)).min_by_key(|(o, _)| **o).map(|x| *x.1) {
                    places.insert(g, at);
                }
            }
        }
        places
    }
    /// The geometries whose shade sheet (0x346394EA) is white at its plain place, which whitens what is put there: the window rubbers of
    /// a Silvia's right door were white on such a one (penumbraff's `0ed11ec154d34601`; the body's sheet is grey, 128, 128, 0).
    fn whites(&self, game: &Path, skins: &HashMap<usize, Skin>, plain: &HashMap<usize, [f32; 2]>) -> HashSet<usize> {
        let stores = sixng_core::ttpf::global(game);
        plain
            .iter()
            .filter(|(g, at)| {
                let Some(sheet) = skins.get(g).map(|s| s.2) else { return false };
                let picture = once(&SHEETS, sheet, || {
                    let (store, t) = stores.get(sheet)?;
                    let mip = (0..t.mips()).find(|m| (t.width.max(t.height) >> m) <= 512)?;
                    let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t).ok()?, mip).ok()?;
                    Some((rgba, w as usize, h as usize))
                });
                (*picture).as_ref().is_some_and(|(rgba, w, h)| {
                    let i = 4 * (((at[1] * *h as f32) as usize).min(h - 1) * w + ((at[0] * *w as f32) as usize).min(w - 1));
                    rgba[i..i + 3].iter().all(|c| *c > 200)
                })
            })
            .map(|x| *x.0)
            .collect()
    }
    /// For each geometry the place on its material's sheets (UV set 28) where they show nothing, where they have one.
    fn plain_places(&self, game: &Path) -> HashMap<usize, [f32; 2]> {
        let res = sixng_core::resource::Resource { sys: self.d[..self.virt.min(self.d.len())].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let shaders = sixng_core::drawable::find_shaders(&res);
        let mut places = HashMap::new();
        for (&g, &s) in self.l.models.iter().filter(|(_, m)| m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders)) {
            let Some(shader) = shaders.get(s) else { continue };
            let sheets: Vec<(bool, u64)> = shader.textures.iter().filter_map(|t| {
                let relief = RELIEF.contains(&t.param_hash.as_str());
                (relief || SHADES.contains(&t.param_hash.as_str())).then(|| u64::from_str_radix(&t.hash64, 16).ok().map(|h| (relief, h)))?
            }).collect();
            if let Some(at) = *once(&PLAIN, sheets.clone(), || plain_place(game, &sheets)) {
                places.insert(g, at);
            }
        }
        places
    }
    pub(crate) fn mesh(&self, bi: usize) -> Result<Mesh> {
        ms::read(&self.d, self.virt, self.l.buffers[bi].g)
    }
    pub(crate) fn bone_name(&self, b: Option<u16>) -> String {
        match b.and_then(|b| self.bones.get(b as usize)) {
            Some(b) if !b.name.is_empty() => b.name.clone(),
            Some(b) => format!("{:08x}", b.hash),
            None => "body".into(),
        }
    }
    /// The nearest bone from `bone` up that is a piece of its own.
    fn piece_above(&self, bone: usize, is_piece: impl Fn(&str) -> bool) -> Option<String> {
        std::iter::successors(Some(bone), |&b| self.bones[b].parent).take(self.bones.len()).map(|b| self.bone_name(Some(b as u16))).find(|n| is_piece(n))
    }
    /// The numbers of the bones with these names; none named: every bone.
    fn numbers(&self, names: &[String]) -> HashSet<u16> {
        (0..self.bones.len() as u16).filter(|&i| names.is_empty() || names.iter().any(|n| n.eq_ignore_ascii_case(&self.bone_name(Some(i))))).collect()
    }
}

/// An entry's contents, its virtual size and the textures it says it uses: the game's, or a mod's file in its place.
pub(crate) fn resource(reader: &Reader, game: &Path, entry: &str, from: Option<&Path>) -> Result<(Vec<u8>, usize, Vec<u64>)> {
    let stock = || -> Result<(Vec<u8>, usize)> {
        let (id, inner) = split_entry(entry)?;
        toc::read_resource(reader, &game.join(id), &inner).with_context(|| entry.to_owned())
    };
    let Some(file) = from else {
        let (d, virt) = stock()?;
        return Ok((d, virt, Vec::new()));
    };
    let (d, virt, uses) = ms::modded(std::fs::read(file).with_context(|| format!("reading {}", file.display()))?);
    let virt = match virt {
        Some(v) => v,
        None => stock()?.1,
    };
    ensure!(virt <= d.len(), "{} is cut short", file.display());
    Ok((d, virt, uses))
}

fn split_entry(entry: &str) -> Result<(String, String)> {
    let e = entry.replace('\\', "/");
    let (id, inner) = e.split_once('/').with_context(|| format!("{entry}: <archive>/<entry path>"))?;
    Ok((id.to_owned(), inner.to_owned()))
}

/// An entry's path starts with one of the game's archives; a file's with a drive or a folder.
fn is_entry(source: &str) -> bool {
    split_entry(source).is_ok_and(|(id, _)| id.to_ascii_lowercase().ends_with(".rpf"))
}

// ---- the scene: a vehicle in pieces ----

/// Tells which of a model's bones the points of vicerpf's glTF of it are on: each is a piece of the car.
pub(crate) struct Pieces<'a> {
    m: &'a Model,
    /// the drawables from this one on are the wheels'
    own: usize,
    /// the model's geometries without bone numbers, to tell which bone a primitive without joints follows
    loose: Vec<(usize, [f32; 3], Option<u16>)>,
}

impl<'a> Pieces<'a> {
    pub(crate) fn of(m: &'a Model) -> Self {
        let loose = m.level(0).iter().filter_map(|&(b, _)| m.mesh(b).ok()).filter(|x| x.stream(20).is_none() && !x.pos.is_empty()).map(|x| (x.pos.len(), x.pos[0], x.follows)).collect();
        Pieces { m, own: m.shaders.len().max(1), loose }
    }
    /// The drawable a material is of, by its name (`drawable0_shader3`).
    pub(crate) fn drawable(material: Option<&str>) -> usize {
        material.and_then(|n| n.strip_prefix("drawable")?.split_once('_')?.0.parse::<usize>().ok()).unwrap_or(0)
    }
    fn is_wheel(&self, drawable: usize) -> bool {
        drawable >= self.own
    }
    /// The piece of point `v` of a primitive.
    pub(crate) fn name(&self, joints: &[String], drawable: usize, pos: &[[f32; 3]], js: Option<&[[u16; 4]]>, ws: Option<&[[f32; 4]]>, v: usize) -> String {
        if self.is_wheel(drawable) {
            return format!("wheel {}", drawable - self.own + 1);
        }
        match (js, ws) {
            (Some(j), Some(w)) if !joints.is_empty() => {
                let k = (0..4).max_by(|&a, &b| w[v][a].total_cmp(&w[v][b]).then(b.cmp(&a))).unwrap();
                joints.get(j[v][k] as usize).cloned().unwrap_or_else(|| "body".into())
            }
            _ => {
                let p0 = cc::to_game(pos[0]);
                let hit = self.loose.iter().find(|(n, q, _)| *n == pos.len() && (0..3).all(|k| (q[k] - p0[k]).abs() < 1e-3));
                self.m.bone_name(hit.and_then(|h| h.2))
            }
        }
    }
}

#[derive(Default)]
struct ScenePiece {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    /// the surface each point has, on the body's shader
    surface: Vec<u8>,
    idx: Vec<u32>,
    textured: bool,
}

/// vicerpf's glTF of `entry` (as `vehicle-finish` leaves it) with a node a piece, named by the piece's bone; the rims
/// and tyres stay nodes `wheel <n>`. The report lists the pieces, and the add-on parts with the place each hangs at.
/// `from`: a mod's file in place of the game's model.
pub fn scene(reader: &Reader, game: &Path, entry: &str, from: Option<&Path>, glb: &[u8], vehicle_name: Option<&str>) -> Result<(Vec<u8>, Value)> {
    let mut m = Model::open_from(reader, game, entry, from)?.0;
    m.lend_lid_lamp()?;
    let g = gltf::Gltf::from_slice(glb).context("reading the glTF")?;
    let blob = g.blob.clone().unwrap_or_default();
    let doc = &g.document;
    let old: Value = {
        let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
        serde_json::from_slice(&glb[20..20 + n])?
    };
    let bones = Pieces::of(&m);
    // the body's shader draws paint, plastic, leather and metal alike, by a number in the points, which vicerpf's glTF lacks: from the model,
    // whose points it has in their order
    let bodies: Vec<Mesh> = m.level(0).into_iter().filter(|g| BODY.contains(&g.1)).filter_map(|g| m.mesh(g.0).ok()).filter(|x| !x.pos.is_empty() && colours_of(x, 0).is_some()).collect();

    let mut pieces: BTreeMap<String, BTreeMap<usize, ScenePiece>> = BTreeMap::new();
    for node in doc.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        let joints: Vec<String> = node.skin().map(|s| s.joints().map(|j| j.name().unwrap_or("").to_owned()).collect()).unwrap_or_default();
        for p in mesh.primitives() {
            let r = p.reader(|_| Some(&blob));
            let Some(pos) = r.read_positions().map(|p| p.collect::<Vec<_>>()) else { continue };
            let idx: Vec<u32> = match r.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..pos.len() as u32).collect(),
            };
            let nrm: Option<Vec<_>> = r.read_normals().map(|n| n.collect());
            let uv: Option<Vec<_>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
            let drawable = Pieces::drawable(p.material().name());
            let js: Option<Vec<[u16; 4]>> = r.read_joints(0).map(|j| j.into_u16().collect());
            let ws: Option<Vec<[f32; 4]>> = r.read_weights(0).map(|w| w.into_f32().collect());
            let vertex_piece = |v: usize| bones.name(&joints, drawable, &pos, js.as_deref(), ws.as_deref(), v);
            let body = (!bones.is_wheel(drawable)).then(|| {
                let same = |x: &Mesh, v: usize| {
                    let p = cc::to_game(pos[v]);
                    (0..3).all(|k| (x.pos[v][k] - p[k]).abs() < 1e-3)
                };
                bodies.iter().find(|x| x.pos.len() == pos.len() && [0, pos.len() / 2, pos.len() - 1].into_iter().all(|v| same(x, v)))
            });
            let body = body.flatten();
            // a primitive without joints is one piece: asked once
            let whole = (js.is_none() || bones.is_wheel(drawable)).then(|| vertex_piece(0));
            let mut to: HashMap<(String, u32), u32> = HashMap::new();
            for t in idx.chunks_exact(3) {
                let name = whole.clone().unwrap_or_else(|| vertex_piece(t[0] as usize));
                let piece = pieces.entry(name.clone()).or_default().entry(p.material().index().unwrap_or(usize::MAX)).or_default();
                piece.textured |= uv.is_some();
                for &v in t {
                    let id = *to.entry((name.clone(), v)).or_insert_with(|| {
                        piece.pos.push(pos[v as usize]);
                        piece.nrm.push(nrm.as_ref().map_or([0.0, 1.0, 0.0], |n| n[v as usize]));
                        piece.uv.push(uv.as_ref().map_or([0.0; 2], |t| t[v as usize]));
                        if let Some(c) = body.and_then(|x| colours_of(x, v as usize)) {
                            piece.surface.push(c[3]);
                        }
                        (piece.pos.len() - 1) as u32
                    });
                    piece.idx.push(id);
                }
            }
        }
    }

    let mut out = Glb::default();
    for k in ["materials", "textures", "samplers"] {
        if !old[k].is_null() {
            out.doc[k] = old[k].clone();
        }
    }
    let mut images = old["images"].as_array().cloned().unwrap_or_default();
    for i in images.iter_mut() {
        let Some(v) = i["bufferView"].as_u64() else { continue };
        let v = &old["bufferViews"][v as usize];
        let at = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = v["byteLength"].as_u64().unwrap_or(0) as usize;
        i["bufferView"] = json!(out.view(blob.get(at..at + len).context("an image past the glTF's end")?, None));
    }
    if !images.is_empty() {
        out.doc["images"] = json!(images);
    }
    let mut list = Vec::new();
    for (name, by_material) in &pieces {
        let mut prims = Vec::new();
        let (mut verts, mut tris) = (0, 0);
        for (mat, p) in by_material {
            verts += p.pos.len();
            tris += p.idx.len() / 3;
            let mut prim = out.primitive(&p.pos, &p.nrm, p.textured.then_some(&p.uv), &p.idx, (*mat != usize::MAX).then_some(*mat));
            // all of them, or it isn't known which is whose
            if p.surface.len() == p.pos.len() {
                prim["extras"] = json!({ "surfaces": out.bytes(&p.surface) });
            }
            prims.push(prim);
        }
        out.mesh(name, prims);
        let b = cc::bbox(by_material.values().flat_map(|p| p.pos.iter())).unwrap();
        let bone = m.bones.iter().find(|b| &b.name == name);
        list.push(json!({
            "name": name,
            "wheel": name.starts_with("wheel "),
            "vertices": verts,
            "triangles": tris,
            "min": b.0,
            "max": b.1,
            "origin": bone.map(|b| cc::to_gltf([b.world[3][0], b.world[3][1], b.world[3][2]])),
            "parent": bone.and_then(|b| b.parent).map(|p| m.bones[p].name.clone()),
            "on": bone.and_then(|b| b.parent).and_then(|p| m.piece_above(p, |n| pieces.contains_key(n))),
        }));
    }
    let lights: Vec<Value> = m.bones.iter().filter(|b| shines(&b.name) || marks(&b.name)).map(|b| json!({ "bone": b.name, "at": cc::to_gltf([b.world[3][0], b.world[3][1], b.world[3][2]]), "place": flat(&to_app(&b.world)), "opens": m.opens(&b.name) })).collect();
    let kit: Vec<Value> = match vehicle_name {
        Some(v) => attachments(&vehicle::vehicle_info(reader, game, v)?)
            .into_iter()
            .map(|(model, bone)| {
                let b = m.bones.iter().find(|b| b.hash == bone);
                json!({ "model": format!("{model:016x}"), "bone": b.map(|b| b.name.clone()), "place": flat(&to_app(&b.map_or(cc::IDENTITY, |b| b.world))) })
            })
            .collect(),
        None => Vec::new(),
    };
    // the finishes there are, by how many vertices have them
    let mut surfaces: BTreeMap<u8, usize> = BTreeMap::new();
    for (b, _) in m.level(0) {
        let x = m.mesh(b)?;
        for v in 0..x.pos.len() {
            if let Some(c) = colours_of(&x, v) {
                *surfaces.entry(c[3]).or_default() += 1;
            }
        }
    }
    let surfaces: BTreeMap<String, usize> = surfaces.into_iter().map(|(id, n)| (format!("{id:02x}"), n)).collect();
    Ok((out.finish("Vice City Studio (a vehicle in pieces)")?, json!({ "pieces": list, "attach": kit, "surfaces": surfaces, "lights": lights, "bones": m.bones.iter().map(|b| &b.name).collect::<Vec<_>>() })))
}

/// The models a recipe names with the bone each hangs on: (the model's name64, joaat of the bone).
fn attachments(d: &[u8]) -> Vec<(u64, u32)> {
    let r = Res(d, d.len());
    (|| {
        let schemas = r.ptr(0x28)?;
        let mut found = None;
        for s in (0..r.u16(0x48)?).map(|i| schemas + 32 * i) {
            if r.u32(s)? != PART {
                continue;
            }
            let (members, size, n) = (r.ptr(s + 16)?, r.u32(s + 24)? as usize, r.u16(s + 30)?);
            let find = |name: u32| (0..n).map(|k| members + 16 * k).find(|&m| r.u32(m) == Some(name)).and_then(|m| r.u32(m + 4));
            found = Some((size, find(PART_MODEL)? as usize, find(PART_BONE)? as usize));
        }
        let (size, model, bone) = found.filter(|f| f.0 > 0)?;
        let regions = r.ptr(0x38)?;
        let mut out: Vec<(u64, u32)> = Vec::new();
        for g in (0..r.u16(0x4C)?).map(|i| regions + 16 * i).filter(|&g| r.u32(g) == Some(PART)) {
            let (bytes, Some(at)) = (r.u32(g + 4)? as usize, r.ptr(g + 8)) else { continue };
            for o in (0..bytes / size).map(|j| at + j * size) {
                let x = (r.u64(o + model)?, r.u32(o + bone)?);
                if x.0 != 0 && !out.iter().any(|y| y.0 == x.0) {
                    out.push(x);
                }
            }
        }
        Some(out)
    })()
    .unwrap_or_default()
}

/// name64 of `name`, as the app looks its parts up in a scene's `attach`.
pub fn name_hash(name: &str) -> String {
    format!("{:016x}", hash::name64(name))
}

// ---- whole cars ----

/// Splits a car model into parts for the donor `entry`: car_convert::split, told the donor's pieces and size.
pub fn split_car(reader: &Reader, game: &Path, model: &Path, entry: &str, donor_glb: &Path, opt: &cc::Options, out: &Path) -> Result<Value> {
    let mut m = Model::open(reader, game, entry)?;
    m.lend_lid_lamp()?;
    let (mut boxes, mut glass): (HashMap<String, Vec<[f32; 3]>>, HashMap<String, Vec<[f32; 3]>>) = Default::default();
    for (b, shader) in m.level(0) {
        let x = m.mesh(b)?;
        for t in x.idx.chunks_exact(3) {
            let name = m.bone_name(x.triangle_bone(t));
            if shader == LAMP_GLASS && is_light(&lamp_of_glass(&name)) {
                glass.entry(name.clone()).or_default().extend(t.iter().map(|&i| x.pos[i as usize]));
            }
            boxes.entry(name).or_default().extend(t.iter().map(|&i| x.pos[i as usize]));
        }
    }
    if let Some(b) = m.bones.iter().find(|b| b.name == LID_LAMP && !glass.keys().any(|n| lamp_of_glass(n) == LID_LAMP) && !boxes.contains_key(&b.name)) {
        // one that was lent has no glass yet
        glass.insert(LID_LAMP.into(), vec![[b.world[3][0], b.world[3][1], b.world[3][2]]]);
    }
    // its doors, bonnet and boot: each one's pieces together, under the name of the largest
    let mut panels: BTreeMap<String, (usize, cc::Panel)> = BTreeMap::new();
    for (n, ps) in &boxes {
        let base = n.trim_end_matches("_mesh");
        if !matches!(base, "bonnet" | "boot" | "door_dside_f" | "door_pside_f" | "door_dside_r" | "door_pside_r") {
            continue;
        }
        let p = panels.entry(base.to_owned()).or_insert_with(|| (0, cc::Panel { name: n.clone(), corners: Vec::new() }));
        if ps.len() > p.0 {
            (p.0, p.1.name) = (ps.len(), n.clone());
        }
        p.1.corners.extend(ps);
    }
    let panels: Vec<cc::Panel> = panels.into_values().map(|p| p.1).collect();
    let mut body: Vec<[f32; 3]> = Vec::new();
    for (b, _) in m.level(0) {
        let x = m.mesh(b)?;
        body.extend(x.idx.iter().map(|&i| x.pos[i as usize]));
    }
    let seats: Vec<cc::Seat> = ["seat_dside_f", "seat_pside_f"]
        .iter()
        .filter_map(|n| m.bones.iter().find(|b| b.name == *n))
        .map(|b| [b.world[3][0], b.world[3][1], b.world[3][2]])
        .map(|at| {
            let tris = || body.chunks_exact(3).map(|t| [&t[0], &t[1], &t[2]]);
            cc::Seat { at, room: cc::room(at, tris()), back: cc::back(at, tris()) }
        })
        .collect();
    // what the driver holds, by the piece that turns
    let steering = m.bones.iter().find(|b| b.name == "steeringwheel").and_then(|b| Some(cc::Steering { piece: b.name.clone(), world: b.world, corners: boxes.get(&b.name)?.clone() }));
    let middles = |boxes: HashMap<String, Vec<[f32; 3]>>| -> HashMap<String, [f32; 3]> {
        boxes.into_iter().filter_map(|(n, ps)| cc::bbox(ps.iter()).map(|b| (n, std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0)))).collect()
    };
    let hinges: HashMap<String, String> = glass.keys().filter_map(|n| Some((n.clone(), m.opens(n)?))).collect();
    cc::split(model, donor_glb, ge::drawable_box(&m.d, &m.l, 0), &middles(boxes), &middles(glass), &hinges, &panels, &seats, steering.as_ref(), opt, out)
}

/// The cars a model can go onto, the ones shaped most like it first.
pub fn donors(reader: &Reader, game: &Path, model: &Path) -> Result<Value> {
    let want = cc::Measures::of_model(model)?;
    let measured = |v: vehicle::Vehicle| -> Option<(f32, Value)> {
        let (Some(_), Some(_), Some(low)) = (&v.high, &v.medium, &v.low) else { return None };
        if !(v.class.starts_with("cars_") || matches!(v.class.as_str(), "vans" | "police" | "security" | "bus" | "trucks")) {
            return None;
        }
        let m = Model::open(reader, game, low).ok()?;
        let at = |n: &str| m.bones.iter().find(|b| b.name == n).map(|b| [b.world[3][0], b.world[3][1], b.world[3][2]]);
        let (Some(a), Some(b), Some(c), Some(d)) = (at("wheel_lf"), at("wheel_rf"), at("wheel_lr"), at("wheel_rr")) else { return None };
        let x = cc::Measures {
            doors: Some(if at("door_dside_r").is_some() { 2 } else { 1 }),
            lid_lamps: Some(["taillight_l", "brakelight_l"].iter().any(|l| m.opens(l).as_deref() == Some("boot"))),
            ..cc::Measures::of([a, b, c, d], ge::drawable_box(&m.d, &m.l, 0))
        };
        (x.wheelbase > 0.5 && x.track > 0.5)
            .then(|| (x.off(&want), json!({ "name": v.name, "off": x.off(&want), "wheelbase": x.wheelbase, "track": x.track, "length": x.length, "doors": x.doors, "otherDoors": want.doors.is_some_and(|d| x.doors != Some(d)) })))
    };
    let mut out: Vec<(f32, Value)> = vehicle::list(reader, game)?.into_par_iter().filter_map(measured).collect();
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    Ok(json!(out.into_iter().map(|x| x.1).collect::<Vec<_>>()))
}

// ---- a part from somewhere else ----

/// A mesh to put on a vehicle, in the game's axes. From a vehicle: one a geometry, with its shader and colours.
#[derive(Clone)]
struct Piece {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Option<Vec<[f32; 2]>>,
    idx: Vec<u32>,
    shader: Option<u32>,
    /// the colour streams (24, 25) of each vertex
    colours: Option<Vec<[u8; 8]>>,
    name: String,
    /// a livery part's picture
    picture: Option<cc::Picture>,
    /// a stock lamp's bulb: what each vertex has in the streams `MORE` too, which tell the game how it is lit
    more: Option<Vec<[[u8; 4]; 4]>>,
}

/// The streams of a bulb that are kept as they are, with its colours (seen in the game, 2026-12-27: without 31 it stays dark).
const MORE: [usize; 4] = [26, 29, 30, 31];

/// Reads a part: a model file (.glb, .gltf, .obj), or the pieces named `bones` (all, when none) of a game entry.
fn source(reader: &Reader, game: &Path, from: &str, bones: &[String]) -> Result<Vec<Piece>> {
    if !is_entry(from) {
        let path = Path::new(from);
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let parts = match ext.as_str() {
            "glb" | "gltf" => cc::read_gltf(path, &mut Vec::new())?,
            "obj" => cc::read_obj(path)?,
            "fbx" | "blend" | "stl" | "dae" | "max" | "3ds" => bail!("a .{ext} file can't be read: export it as .glb or .obj first (Blender: File > Export > glTF 2.0)"),
            _ => bail!("{}: a .glb, .gltf or .obj file is needed", path.display()),
        };
        let v: Vec<Piece> = parts.into_iter().filter(|p| !p.idx.is_empty()).map(|p| Piece { name: p.name, pos: p.pos, nrm: p.nrm, uv: p.uv, idx: p.idx, shader: None, colours: None, picture: p.picture, more: None }).collect();
        ensure!(!v.is_empty(), "{from} has no triangles");
        return Ok(v);
    }
    let m = Model::open(reader, game, from)?;
    let want = m.numbers(bones);
    let mut out = Vec::new();
    for (bi, shader) in m.level(0) {
        let mut x = m.mesh(bi)?;
        x.idx = x
            .idx
            .chunks_exact(3)
            .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .filter(|t| m.bones.is_empty() || bones.is_empty() || x.triangle_bone(t).is_some_and(|b| want.contains(&b)))
            .flatten()
            .copied()
            .collect();
        if x.idx.is_empty() {
            continue;
        }
        x.compact();
        let n = x.pos.len();
        let nrm = (0..n).map(|v| x.normal(v)).collect::<Option<Vec<_>>>().unwrap_or_else(|| cc::smooth_normals(&x.pos, &x.idx));
        let colours = match (x.stream(24), x.stream(25)) {
            (Some(a), Some(b)) if a.size == 4 && b.size == 4 => {
                Some((0..n).map(|v| std::array::from_fn(|k| if k < 4 { a.data[4 * v + k] } else { b.data[4 * v + k - 4] })).collect())
            }
            _ => None,
        };
        out.push(Piece { name: format!("geometry {bi}"), uv: x.uvs(), nrm, colours, shader: Some(shader), idx: x.idx, pos: x.pos, picture: None, more: None });
    }
    ensure!(!out.is_empty(), "{from} has no piece {}", bones.join(", "));
    Ok(out)
}

/// A part as a glTF to look at, where it stands in its file; the report says how large it is.
pub fn source_glb(reader: &Reader, game: &Path, from: &str, bones: &[String]) -> Result<(Vec<u8>, Value)> {
    let parts = source(reader, game, from, bones)?;
    let mut out = Glb::default();
    out.doc["materials"] = json!([{ "name": "part", "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [0.55, 0.56, 0.58, 1.0], "metallicFactor": 0.6, "roughnessFactor": 0.4 } }]);
    let mut prims = Vec::new();
    for p in &parts {
        let pos: Vec<_> = p.pos.iter().map(|&v| cc::to_gltf(v)).collect();
        let nrm: Vec<_> = p.nrm.iter().map(|&v| cc::to_gltf(v)).collect();
        prims.push(out.primitive(&pos, &nrm, p.uv.as_ref(), &p.idx, Some(0)));
    }
    out.mesh("part", prims);
    let b = cc::bbox(parts.iter().flat_map(|p| p.pos.iter())).unwrap();
    let (a, c) = (cc::to_gltf(b.0), cc::to_gltf(b.1));
    let report = json!({
        "min": (0..3).map(|k| a[k].min(c[k])).collect::<Vec<_>>(),
        "max": (0..3).map(|k| a[k].max(c[k])).collect::<Vec<_>>(),
        "vertices": parts.iter().map(|p| p.pos.len()).sum::<usize>(),
        "triangles": parts.iter().map(|p| p.idx.len() / 3).sum::<usize>(),
        "names": parts.iter().map(|p| &p.name).collect::<Vec<_>>(),
    });
    Ok((out.finish("Vice City Studio (a part)")?, report))
}

// ---- the edits ----

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub models: Vec<ModelPlan>,
    /// models with nothing left in them, at every distance: the add-ons of a vehicle that has a whole new body
    #[serde(default)]
    pub empty: Vec<String>,
    /// where the picture of parts with the look `livery` goes: they are printed with it (a converted car's livery)
    #[serde(default)]
    pub livery: Option<LiveryTexture>,
    /// the mod changes something else of the vehicle (its lamps' light, its plates): no model has to be changed
    #[serde(default)]
    pub data: bool,
    /// the new parts' paint stays clean and of one colour: no rust, dirt or mud where the game car wears them, and the
    /// panels (bonnet, bumpers, boot, doors, wings) on the body's paint, so no recipe paints one of them another colour
    #[serde(default)]
    pub clean: bool,
    /// how far the seats go down, metres: a converted car's roof can be lower than the game car's
    #[serde(default)]
    pub seats: f32,
    /// how far the front seats go forward, metres, with the steering wheel and the pedals: a converted car's cabin can be elsewhere
    #[serde(default)]
    pub ahead: f32,
    /// a new part that can't be read or put on is left out and told of, not the end of it all
    #[serde(default)]
    pub leave_out: bool,
}

/// How the error of a part that can't be read or put on begins: the app then asks whether to save without it.
const PART_FAILED: &str = "This part can't be built";

/// Tells of a part that failed: for the user where it is one of a car's many files.
fn part_failed(a: &Add) -> String {
    let file = Path::new(&a.from).file_stem().map_or_else(|| a.from.clone(), |s| s.to_string_lossy().into_owned());
    format!("{PART_FAILED}: {file}{}", a.bone.as_ref().map(|b| format!(" ({b})")).unwrap_or_default())
}

/// A store texture that nothing in the world shows, which a converted car's livery picture takes the place of.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveryTexture {
    /// its hash (16 hex digits)
    pub texture: String,
    #[serde(default = "texture_size")]
    pub size: u32,
    /// the picture's file in the mod
    pub texture_out: PathBuf,
}

fn texture_size() -> u32 {
    1024
}

/// The shader of the glass of vehicles' lamps (headlights, tail lights, indicators, markers; their bulbs too).
pub(crate) const LAMP_GLASS: u32 = 0x3892_06d1;

/// The looks of lamp glass, by the first byte of stream 25: what colour the glass is (11 cars, 2026-12-19: 02 on
/// headlights, 0a on indicators, 0e on tail lights).
fn lens_tint(look: &str) -> Option<u8> {
    match look {
        "lamp:clear" => Some(0x02),
        "lamp:amber" => Some(0x0a),
        "lamp:red" => Some(0x0e),
        _ => None,
    }
}

/// Stream 25's last byte for new glass of this tint where the game car's has `stock`: the dirt on clear glass, and how strong a colour is.
/// The game's own (2026-12-25, the middle of each car's): clear headlights 6, and over 85 on a quarter of the cars, which looks milky on
/// smooth new glass; tail lamps 25, with red bulbs behind them that a converted lamp hasn't got, so it takes what the stronger quarter has.
fn lens_shade(tint: u8, stock: u8) -> u8 {
    match tint {
        0x02 => stock.min(12),
        0x0a => stock.max(71),
        0x0e => stock.max(177),
        _ => stock,
    }
}

/// The third byte of stream 24 of a lamp's glass, for a lamp that has none to copy it from.
fn lens_kind(bone: &str) -> u8 {
    match bone {
        b if b.starts_with("headlight") || b.starts_with("foglight") => 0x04,
        b if b.starts_with("taillight") || b.starts_with("brakelight") || b.starts_with("reversinglight") => 0x05,
        b if b.starts_with("indicator_lf") || b.starts_with("indicator_rf") => 0x06,
        b if b.starts_with("indicator") => 0x07,
        b if b.starts_with("marker") => 0x08,
        _ => 0xff,
    }
}

/// A smooth spot on the lens picture (70fdc96dc6b44b63: ribs, dots and scratches): where the stock bulbs lie.
const LENS_SPOT: [f32; 2] = [0.2739, 0.4312];

/// Whether a bone is one of the lamps on the outside of a vehicle: the game hangs the light itself on it.
pub(crate) fn is_light(bone: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    ["headlight_", "drlight", "foglight", "indicator", "taillight", "brakelight", "reversinglight", "platelight", "marker"].iter().any(|s| b.starts_with(s))
        && !b.contains("glass")
        && !b.contains("mesh")
        && !b.contains("case")
}

/// The lamp that the glass on a bone belongs to: `taillight_l` of `taillight_l_glass`, and of `taillight_glass_l` as zorrusso and others have it.
pub(crate) fn lamp_of_glass(bone: &str) -> String {
    let b = bone.to_ascii_lowercase();
    match b.strip_suffix("_glass") {
        Some(lamp) => lamp.to_owned(),
        None => b.replacen("_glass_", "_", 1),
    }
}

/// The look of a part printed with its own picture, the car's livery: drawn by the stickers' shader (livery.rs).
const LIVERY: &str = "livery";

/// Whether a light can hang on a bone by its name: the outside lamps (`is_light`) and the others of a vehicle, in the
/// cabin and the boot, on roofs, under it and on boats and planes.
fn shines(bone: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    let others = ["auxlight", "roof_auxlight", "bootlight", "doorlight", "interiorlight", "int_fixlight", "int_misc_passlight", "int_acc", "dashglow", "screenglow", "neon_", "navlight", "navigation", "strobelight", "landinglight", "searchlight", "shiftlight"];
    // the game's lamps are on the numbered sirens; siren_roof_1 and siren_grill_bar1 are places to mount them
    let siren = b.strip_prefix("siren").is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()));
    is_light(bone) || siren || others.iter().any(|s| b.starts_with(s)) && !["glass", "mesh", "case", "casing", "parent", "attach"].iter().any(|s| b.contains(s))
}

/// Whether the game hangs something other than a light on a bone by its name: the exhausts' fumes and backfire
/// (exhaust_vfxs names them), the number plates, the smoke of an engine that is done for, and the sound of one that runs
/// (`engine`: 1.0.2.1, 0x8ba2d0).
fn marks(bone: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    b.strip_prefix("exhaust").is_some_and(|n| n.is_empty() || n.strip_prefix('_').is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())))
        || matches!(b.as_str(), "plate_f" | "plate_r" | "overheat" | "overheat_2" | "engine")
}

/// Whether people sit on a bone: `seat_dside_f`, `seat_pside_r` and so on, not what a seat is made of (`seat_dside_f_mesh`).
fn is_seat(bone: &str) -> bool {
    let b = bone.to_ascii_lowercase();
    b.strip_prefix("seat_").is_some_and(|n| matches!(n.split_once('_'), Some(("dside" | "pside", r)) if !r.is_empty() && r.len() <= 2))
}

/// Which exhaust the game takes a bone of an exhaust option for: `mod_exhaust`, `mod_exhaust_1` to `_4` (exhaust_vfxs names them
/// beside `exhaust` to `exhaust_4`; 365 options of 4,003 models looked at have some, 2026-12-22), a few with a side in the name.
fn vent(bone: &str) -> Option<usize> {
    let b = bone.to_ascii_lowercase();
    let rest = b.strip_prefix("mod_exhaust")?;
    Some(rest.split('_').find_map(|w| w.parse::<usize>().ok()).unwrap_or(1).max(1))
}

/// Whether a bone is one of the car's exhausts: `exhaust`, `exhaust_2` and so on.
fn is_exhaust(bone: &str) -> bool {
    marks(bone) && bone.to_ascii_lowercase().starts_with("exhaust")
}

/// Where the exhausts of the options go when the car's own have been moved. A fitted exhaust option brings its own places for the
/// fumes and backfires, and the game uses those: on the owner's Silvia, whose exhaust leaves through the hood, the flames came out where
/// the game car's pipe had been. Only for options whose own shape is gone; by entry.
fn vents<'a>(reader: &Reader, game: &Path, main: &ModelPlan, options: impl Iterator<Item = &'a ModelPlan>) -> Result<HashMap<String, Vec<LightMove>>> {
    let mut out = HashMap::new();
    let lights = &main.lights;
    if !lights.iter().any(|l| is_exhaust(&l.bone)) {
        return Ok(out);
    }
    let entry = main.entries.first().context("the plan's vehicle")?;
    let car = Model::open(reader, game, entry)?;
    let moved = car.moved(lights)?;
    // the car's exhausts as they are now, by their number
    let mut now: BTreeMap<usize, Mat4> = BTreeMap::new();
    for (b, to) in car.bones.iter().zip(&moved) {
        if is_exhaust(&b.name) && !lights.iter().any(|l| l.off && l.bone.eq_ignore_ascii_case(&b.name)) {
            now.insert(b.name.rsplit('_').next().and_then(|n| n.parse().ok()).unwrap_or(1), to.unwrap_or(b.world));
        }
    }
    let name = entry.rsplit('/').next().unwrap_or(entry).trim_end_matches(".zft");
    let hung: HashMap<u64, u32> = attachments(&vehicle::vehicle_info(reader, game, name.strip_suffix("_hi").unwrap_or(name))?).into_iter().collect();
    for m in options.filter(|m| m.edits.iter().any(|e| e.remove && e.bones.is_empty())) {
        let all: Vec<String> = if m.details { m.entries.iter().flat_map(|e| vehicle::details(e)).filter(|e| toc::has(reader, game, e)).collect() } else { m.entries.clone() };
        for e in all {
            let stem = e.rsplit('/').next().unwrap_or(&e).trim_end_matches(".zft");
            let stem = stem.strip_suffix("_hi").or_else(|| stem.strip_suffix("_mid")).unwrap_or(stem);
            let Some(on) = hung.get(&hash::name64(stem)).and_then(|h| car.bones.iter().find(|b| b.hash == *h)) else { continue };
            // most options have none: not worth failing for one that can't be read
            let Ok(x) = Model::open(reader, game, &e) else { continue };
            let list: Vec<LightMove> = x
                .bones
                .iter()
                .filter_map(|b| {
                    let n = vent(&b.name)?;
                    // one more than the car has now comes out with the last
                    let to = now.get(&n).or_else(|| now.values().last());
                    let matrix = to.map(|to| flat(&to_app(&cc::mul(&cc::mul(&inverse(&on.world), to), &inverse(&b.world)))));
                    Some(LightMove { bone: b.name.clone(), off: matrix.is_none(), matrix, size: None })
                })
                .collect();
            if !list.is_empty() {
                out.insert(e, list);
            }
        }
    }
    Ok(out)
}

/// The edits of one model, made in each of its detail models.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ModelPlan {
    /// its entries, the most detailed first (`.../vitello_hi.zft`, `..._mid.zft`, `....zft`)
    pub entries: Vec<String>,
    /// its one entry stands for all the details there are of it (a tuning option's model)
    #[serde(default)]
    pub details: bool,
    pub edits: Vec<Edit>,
    /// lamps whose light goes elsewhere (the parts stay)
    #[serde(default)]
    pub lights: Vec<LightMove>,
    /// the share of a lamp's colour its own glass shines in, by its bone; none: all of it
    #[serde(default)]
    pub tints: HashMap<String, [u8; 3]>,
}

/// Moves the place a lamp's light shines from: its bone.
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LightMove {
    pub bone: String,
    /// from its own place, in the model's space
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// it doesn't shine: the game finds no bone of its name
    #[serde(default)]
    pub off: bool,
    /// a license plate of another size: how many times as large along its bone's own axes
    #[serde(default)]
    pub size: Option<[f32; 3]>,
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Edit {
    /// the pieces it is about, by bone; none: the whole model
    #[serde(default)]
    pub bones: Vec<String>,
    /// moves them
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// takes them off
    #[serde(default)]
    pub remove: bool,
    /// puts these on
    #[serde(default)]
    pub add: Vec<Add>,
}

/// Faces of a part that shine with one of the car's lamps, in place of the finish they had.
#[derive(Deserialize, Clone)]
pub struct FaceEmission {
    /// of this mesh of the part only, and these of its triangles; none: all
    #[serde(default)]
    mesh: Option<usize>,
    #[serde(default)]
    faces: Option<Vec<usize>>,
    /// the bone of the lamp they go on and off with
    circuit: String,
    /// their share of the lamp's colour, 255 for all of it
    tint: [u8; 3],
}

#[derive(Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Add {
    /// what of it shines, and with which lamps
    #[serde(default)]
    pub face_lights: Vec<FaceEmission>,
    #[serde(skip)]
    face_tint: Option<[u8; 3]>,
    /// what was made to light up by hand: all of it or none
    #[serde(skip)]
    by_hand: bool,
    /// a model file or a game entry, and the pieces of that entry
    pub from: String,
    #[serde(default)]
    pub from_bones: Vec<String>,
    /// from the source's own place to this model
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// the bone it goes on (none: the first of the edit's)
    #[serde(default)]
    pub bone: Option<String>,
    /// the piece whose finish it takes, or `#` and surfaces' numbers in hex with commas between (the first that a
    /// detail level has), or `livery` (its own picture, by its
    /// UVs: the plan's `livery`), or `gauges` (the vehicle's working dials, where its UVs say: dials.rs)
    /// (none: the piece it replaces)
    #[serde(default)]
    pub look: Option<String>,
    /// the lamp its glass lights up with, when that is not the one it hangs on
    #[serde(default)]
    pub emitter_bone: Option<String>,
    /// glass that shines all over, with no points of light
    #[serde(default)]
    pub full_lens: bool,
    /// keeps the finish it has on its own vehicle (parts of game vehicles)
    #[serde(default)]
    pub own_look: bool,
    /// part of a whole new body: in the farther models as much of it is left as of the vehicle, not of its bone's piece
    #[serde(default)]
    pub whole: bool,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct EntryDone {
    /// how much of each lamp that shines all over found room
    #[serde(skip)]
    lens_triangles: BTreeMap<String, usize>,
    entry: String,
    out: PathBuf,
    moved: usize,
    removed: usize,
    added: usize,
    bytes: usize,
    grown: usize,
    notes: Vec<String>,
    /// how many bones its held list has moved along with (held.rs)
    held: usize,
    /// the triangles printed with the livery picture
    livery: usize,
    /// the points of light of its new lamps, by their bones (glow.rs), for the vehicle's class list
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    points: BTreeMap<String, Vec<[f32; 3]>>,
}

/// Where a new part's streams come from: a geometry and the vertex of it to copy.
#[derive(Clone, Copy)]
struct Look {
    geometry: usize,
    vertex: usize,
    /// the surface to write there, where the model has nothing with it: the numbers are the same for every vehicle
    surface: Option<u8>,
}

/// What nearly all of the game's cars have beside a surface's number on the body's shader (streams 24 and 25).
/// A panel of the paint that a recipe can paint apart from the body (00): bonnet 01, bumpers 02/03, 04, boot 05, doors and
/// wings 3b-40, door edges 4a-4d.
fn is_panel(id: u8) -> bool {
    matches!(id, 1..=5 | 0x3b..=0x40 | 0x4a..=0x4d)
}

/// Takes the marks of the place a finish was taken from off a point's colours (streams 24 and 25). Beside the surface's number the stock cars
/// have marks that change along a panel (edges, creases), and a whole new part has those of the one point it takes its finish from: on 105 of
/// 142 cars that point is a marked one. Mustang GT on dominator9 (seventh byte 184 where most have 128) had blotchy paint; cars with 128 there
/// didn't, whatever their first three were. What most of the stock paint has: (0, 0, 0, id) and (any, 128, 128, 63 or 155).
fn unmarked(slot: usize, c: &mut [u8; 4]) {
    match slot {
        24 => c[..3].fill(0),
        _ => {
            c[1..3].fill(128);
            if !matches!(c[3], 63 | 155) {
                c[3] = 63;
            }
        }
    }
}

fn surface_bytes(id: u8) -> [(usize, [u8; 4]); 2] {
    [(24, [0, 0, 0, id]), (25, [0, 128, 128, 63])]
}

/// The shaders of a vehicle's body, up close and from far away. Their UV sets 30 and 31 lie on the store's dirt and
/// mud masks; paint without wear is at (0, 1) in all of the game's cars.
pub(crate) const BODY: [u32; 2] = [0x4aa3_8282, 0x476a_c73a];

/// The colour and bump pictures of a material (shader parameters 0xC8E8C282, 0x4D56D7FE; 0: names none), and its shade sheet
/// (0x346394EA), which colours what UV 28 points at: penumbraff's driver door went into a mesh with the body's colour and bump
/// pictures but another shade sheet, and came out white. Last its sheet of small bumps (0x84C69350) and of masks (0x7D4F12E2), which
/// UV 28 picks from too: a Silvia's right door went onto a material with penumbraff's shades but other bumps, where the paint's place is
/// tilted, and was another white than the car.
type Skin = (u64, u64, u64, u64, u64);

/// The colour picture of nearly every body material: white, so that the surface's number alone says what it looks like.
/// 84 of the 327 vehicles have body meshes with another, 23 of them the paint's: a stripe, a pattern, a shade.
/// The shader of window glass.
pub(crate) const GLASS: u32 = 0xfa9c_c069;
const NO_PICTURE: u64 = 0x5d7a_3a87_cc19_967d;
/// A white picture (4 by 4), which colours nothing either: all the outside of the Thrax has it.
const WHITE: u64 = 0xe2a9_4fec_5fcb_ceb5;
/// The bump pictures that most body materials have: none at all, and the two sheets of small parts.
const BUMPS: [u64; 3] = [0xc519_947b_da59_7c29, 0xfcf0_1033_b7e3_fab1, 0x85b4_80bc_7676_011e];

/// What an edit's new parts take from the model as it was before any edit.
struct Known {
    /// for each new part where its streams come from; for a lamp's glass also the lamp's own number and shade
    looks: Vec<(Option<Look>, (Option<u8>, u8))>,
    /// the triangles of the edit's pieces
    count: usize,
}

/// The most triangles a part of a whole new car (all of one finish that opens together) has.
const WHOLE: usize = 90_000;

type Sources = HashMap<(String, Vec<String>), Vec<Piece>>;

/// Where UV sets 30 and 31 lie on paint without wear.
const NO_PATTERN: [f32; 2] = [0.0, 1.0];

/// Whether a place on a wear set is that of no wear: the game's files have it a hair off in places.
fn unworn(uv: [f32; 2]) -> bool {
    uv[0].abs() < 0.004 && (uv[1] - 1.0).abs() < 0.004
}

/// The stock surfaces of one detail level by shader, with UV sets 30 and 31. They lie on the shared wear masks of
/// the vehicle texture store: dirt and mud splashes for paint (8c2357fdd6632efa on bogan), rain spots and the two
/// wiper sweeps for glass (59e37243cf3994bc).
#[derive(Default)]
struct Wear(HashMap<u32, Surface>, Indoors);

/// The stock car's surfaces, and which of their triangles are in its cabin. The game tells the cabin by UV set 29: there its u is below
/// 0, on everything else above, whatever the finish; what is laid out as the outside gathers the dirt and wear of the outside.
#[derive(Default)]
struct Indoors(Surface, Vec<bool>);

impl Indoors {
    /// Whether what is at `p` and faces `n` is in the cabin, as the nearest of the stock car that faces the same way is.
    fn at(&self, p: [f32; 3], n: [f32; 3]) -> bool {
        self.0.nearest(p, n, |_| false).is_some_and(|x| self.1[x.1 as usize])
    }
}

/// One shader's stock triangles, in a grid of the cells each one passes through, to find the nearest quickly.
#[derive(Default)]
struct Surface {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    uv: Vec<[[f32; 2]; 2]>,
    /// of glass, the pane: the number the game finds a window's stickers by (93 the windscreen, 97 the rear window, 101 to 108 the sides)
    pane: Vec<u8>,
    tris: Vec<[u32; 3]>,
    /// of each triangle: its middle, how far its corners are from that, and the way it faces
    about: Vec<([f32; 3], f32, [f32; 3])>,
    grid: HashMap<[i32; 3], Vec<u32>>,
    /// how the wear pictures lie on the panels, for each of the two sets, and the panel each triangle is of: one more than its
    /// number in `flats`, 0 where the stock car has no wear, or `SCRAP`
    flats: [Vec<Flat>; 2],
    panel: Vec<[u16; 2]>,
}

/// A picture laid flat on a panel: each of u and v grows evenly along the car, `(a, b, c)·p + d`.
type Flat = [[f32; 4]; 2];

/// A bit of the stock car too small to say how its panel is laid out.
const SCRAP: u16 = u16::MAX;

/// A material's sheets of small parts (trim, vents, seams), which UV set 28 picks from: the bumps, and the shades and masks that go with them.
const RELIEF: [&str; 3] = ["84c69350", "58b6e707", "1e77bf4c"];
const SHADES: [&str; 5] = ["346394ea", "7d4f12e2", "4d56d7fe", "2bb2ede8", "c6f46e79"];

type Once<K, V> = std::sync::Mutex<std::collections::BTreeMap<K, std::sync::Arc<V>>>;
/// The sheets `Model::whites` looks at and the places of `plain_place`: a car's models share them, and there can be hundreds.
static SHEETS: Once<u64, Option<(Vec<u8>, usize, usize)>> = Once::new(std::collections::BTreeMap::new());
static PLAIN: Once<Vec<(bool, u64)>, Option<[f32; 2]>> = Once::new(std::collections::BTreeMap::new());

/// What `make` gives for `key`, kept for this run. Two threads that ask at once may both make it, and nobody waits: `make` shares its work
/// out to the pool, and a thread that waits for that takes on another model, which can ask for the same key. In a cell that made the others
/// wait (until 0.6.9) it then waited for itself, and the save never ended.
fn once<K: Ord, V>(kept: &Once<K, V>, key: K, make: impl FnOnce() -> V) -> std::sync::Arc<V> {
    let seen = kept.lock().unwrap().get(&key).cloned();
    seen.unwrap_or_else(|| {
        let made = std::sync::Arc::new(make());
        kept.lock().unwrap().entry(key).or_insert(made).clone()
    })
}

/// The middle of the widest bit of a material's sheets (those with bumps are marked) that is flat and has no pattern. A part without
/// pictures of its own has all its corners at one place of UV set 28, and with nothing to say which way the sheet lies there a bump would
/// point anywhere, differently in each pixel: the leather of a converted cabin looked smeared and shimmered. None: the sheets are not in the
/// stores (the flat defaults aren't), or nothing on them is plain.
fn plain_place(game: &Path, sheets: &[(bool, u64)]) -> Option<[f32; 2]> {
    const N: usize = 256;
    let stores = sixng_core::ttpf::global(game);
    let mut busy = vec![false; N * N];
    let mut seen = HashSet::new();
    for (relief, hash) in sheets.iter().filter(|s| seen.insert(**s)) {
        let Some((store, t)) = stores.get(*hash) else { continue };
        // half a thousand texels across say enough
        let mip = (0..t.mips()).find(|m| (t.width.max(t.height) >> m) <= 512)?;
        let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t).ok()?, mip).ok()?;
        let (w, h) = (w as usize, h as usize);
        let at = |i: usize| [rgba[4 * i], rgba[4 * i + 1], rgba[4 * i + 2]];
        let usual: [u8; 3] = std::array::from_fn(|c| {
            let mut count = [0usize; 256];
            (0..w * h).for_each(|i| count[at(i)[c] as usize] += 1);
            let mut sum = 0;
            count.iter().position(|n| { sum += n; 2 * sum >= w * h }).unwrap_or(128) as u8
        });
        let odd = |p: [u8; 3]| match relief {
            true => p[0].abs_diff(128) > 6 || p[1].abs_diff(128) > 6,
            false => (0..3).any(|c| p[c].abs_diff(usual[c]) > 32),
        };
        for y in 0..N.max(h) {
            for x in 0..N.max(w) {
                let (sx, sy) = (x * w / N.max(w), y * h / N.max(h));
                busy[(y * N / N.max(h)) * N + x * N / N.max(w)] |= odd(at(sy * w + sx));
            }
        }
    }
    if !busy.contains(&true) {
        return None;
    }
    // how far each place is from something, the edges too
    let mut far = vec![0u32; N * N];
    for y in 1..N - 1 {
        for x in 1..N - 1 {
            if !busy[y * N + x] {
                far[y * N + x] = 1 + far[(y - 1) * N + x - 1].min(far[(y - 1) * N + x]).min(far[(y - 1) * N + x + 1]).min(far[y * N + x - 1]);
            }
        }
    }
    for y in (1..N - 1).rev() {
        for x in (1..N - 1).rev() {
            let next = far[(y + 1) * N + x - 1].min(far[(y + 1) * N + x]).min(far[(y + 1) * N + x + 1]).min(far[y * N + x + 1]);
            far[y * N + x] = far[y * N + x].min(1 + next);
        }
    }
    let (i, &d) = far.iter().enumerate().max_by_key(|x| (*x.1, std::cmp::Reverse(x.0)))?;
    (d >= 3).then(|| [((i % N) as f32 + 0.5) / N as f32, ((i / N) as f32 + 0.5) / N as f32])
}

/// How much of UV set 29 a metre of a vehicle's body takes. All of the game's are laid out flat at this scale, whatever they are made of:
/// the grain of every material (flakes in paint, leather, plastic) is tiled by it, and the tangents follow it.
const GRAIN: f32 = 0.15;

/// The place on UV set 29 of a point of something that faces `way` (an axis, and whether it looks back along it), in the cabin or not, at
/// `scale` a metre.
pub(crate) fn grain(p: [f32; 3], way: (usize, bool), indoors: bool, scale: f32) -> [f32; 2] {
    // as on the stock cars, u x v looks into the car on every side
    let (u, v) = match way {
        (0, back) => (-p[1], if back { -p[2] } else { p[2] }),
        (1, back) => (if back { p[0] } else { -p[0] }, -p[2]),
        (_, back) => (-p[1], if back { p[0] } else { -p[0] }),
    };
    // the pictures repeat every 1, so a whole step changes only which side of 0 it is on
    let u = (0.5 + scale * u).clamp(0.002, 0.998);
    [if indoors { u - 1.0 } else { u }, 0.5 + scale * v]
}

/// The way something faces, for `grain`.
pub(crate) fn facing(n: [f32; 3]) -> (usize, bool) {
    let axis = (0..3).max_by(|&a, &b| n[a].abs().total_cmp(&n[b].abs())).unwrap();
    (axis, n[axis] < 0.0)
}

/// How the triangles of a new part are laid out: the way each faces, its panels on the two wear sets, and whether it is in the cabin.
type Laid = ((usize, bool), [u16; 2], bool);

/// How far from a stock surface a new part still takes its wear, in metres; it is the grid's cell too.
const REACH: f32 = 0.25;
const CELL: f32 = REACH;

fn cell(p: [f32; 3]) -> [i32; 3] {
    p.map(|c| (c / CELL).floor() as i32)
}

impl Wear {
    fn of(geoms: &[(usize, u32)], meshes: &HashMap<usize, Mesh>) -> Self {
        let mut all: HashMap<u32, Surface> = HashMap::new();
        let mut indoors = Indoors::default();
        for &(g, shader) in geoms {
            let m = &meshes[&g];
            if m.follows.is_none() && shader != GLASS && m.stream(29).is_some() && m.stream(24).is_some() {
                let from = indoors.0.pos.len() as u32;
                indoors.0.pos.extend_from_slice(&m.pos);
                indoors.0.nrm.extend((0..m.pos.len()).map(|v| m.normal(v).unwrap_or([0.0; 3])));
                for t in m.idx.chunks_exact(3) {
                    indoors.0.tris.push([t[0] + from, t[1] + from, t[2] + from]);
                    indoors.1.push(m.uv_at(t[0] as usize, 29).is_some_and(|uv| uv[0] < 0.0));
                }
            }
            // a geometry that follows one bone has its points where that bone is, not where they are on the car
            if m.follows.is_some() || m.stream(30).is_none() || m.stream(31).is_none() {
                continue;
            }
            let s = all.entry(shader).or_default();
            let mut index: HashMap<u32, u32> = HashMap::new();
            for t in m.idx.chunks_exact(3) {
                let tri: [u32; 3] = std::array::from_fn(|k| {
                    *index.entry(t[k]).or_insert_with(|| {
                        let v = t[k] as usize;
                        s.pos.push(m.pos[v]);
                        s.nrm.push(m.normal(v).unwrap_or([0.0; 3]));
                        s.uv.push([m.uv_at(v, 30).unwrap_or(NO_PATTERN), m.uv_at(v, 31).unwrap_or(NO_PATTERN)]);
                        s.pane.push(colours_of(m, v).map_or(0, |c| c[0]));
                        (s.pos.len() - 1) as u32
                    })
                });
                s.tris.push(tri);
            }
        }
        for (shader, s) in &mut all {
            s.index();
            // glass is laid out window by window
            if *shader != GLASS {
                s.flatten();
            }
        }
        all.retain(|_, s| s.uv.iter().any(|u| u.iter().any(|&x| !unworn(x))));
        indoors.0.index();
        Wear(all, indoors)
    }
}

impl Surface {
    /// Puts each triangle in the cells its box passes through.
    fn index(&mut self) {
        self.grid.clear();
        self.about = self.tris.iter().map(|t| {
            let at = t.map(|k| self.pos[k as usize]);
            let middle: [f32; 3] = std::array::from_fn(|j| (at[0][j] + at[1][j] + at[2][j]) / 3.0);
            let far = at.iter().map(|&q| { let e = sub(q, middle); ms::dot(e, e) }).fold(0.0f32, f32::max).sqrt();
            (middle, far, ms::unit(std::array::from_fn(|j| t.iter().map(|&k| self.nrm[k as usize][j]).sum())))
        }).collect();
        for (i, t) in self.tris.iter().enumerate() {
            let (lo, hi) = t.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), &k| {
                let p = self.pos[k as usize];
                (std::array::from_fn(|j| lo[j].min(p[j])), std::array::from_fn(|j| hi[j].max(p[j])))
            });
            let (a, b) = (cell(lo), cell(hi));
            // a sliver across the whole car would fill the grid: such a triangle is left out
            if (0..3).any(|j| b[j] - a[j] > 64) {
                continue;
            }
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        self.grid.entry([x, y, z]).or_default().push(i as u32);
                    }
                }
            }
        }
    }

    /// The wear UVs at `p` (normal `n`): of the nearest stock triangle facing the same way, within reach. Also its pane; with
    /// `only`, of the triangles of that one.
    fn at(&self, p: [f32; 3], n: [f32; 3], only: Option<u8>) -> Option<([[f32; 2]; 2], u8)> {
        let (w, t) = self.nearest(p, n, |t| only.is_some_and(|o| self.pane[self.tris[t as usize][0] as usize] != o))?;
        let tri = self.tris[t as usize];
        let corner = tri[(0..3).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap()];
        let uv = std::array::from_fn(|set| {
            let uvs = tri.map(|k| self.uv[k as usize][set]);
            // across the edge of the worn part the corners don't belong together: the nearest corner's
            if uvs.into_iter().any(unworn) {
                return self.uv[corner as usize][set];
            }
            std::array::from_fn(|k| w[0] * uvs[0][k] + w[1] * uvs[1][k] + w[2] * uvs[2][k])
        });
        Some((uv, self.pane[corner as usize]))
    }

    /// The nearest stock triangle facing the same way, within reach, and the weights of its corners there; those to `skip` are not looked at.
    fn nearest(&self, p: [f32; 3], n: [f32; 3], skip: impl Fn(u32) -> bool) -> Option<([f32; 3], u32)> {
        let c = cell(p);
        let mut best: Option<(f32, [f32; 3], u32)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for &t in self.grid.get(&[c[0] + dx, c[1] + dy, c[2] + dz]).into_iter().flatten() {
                        if skip(t) {
                            continue;
                        }
                        // a panel's inside and outside are close together: the side facing the same way wins
                        let (middle, far, facing) = self.about[t as usize];
                        let wrong = if ms::dot(n, facing) < 0.2 { REACH } else { 0.0 };
                        // not nearer than this, so most of them needn't be looked at
                        let e = sub(p, middle);
                        let least = ms::dot(e, e).sqrt() - far - 1e-4;
                        if least > REACH || best.is_some_and(|b| least + wrong > b.0) {
                            continue;
                        }
                        let (d, w) = closest(p, self.tris[t as usize].map(|k| self.pos[k as usize]));
                        let score = d + wrong;
                        if d <= REACH && best.is_none_or(|b| score < b.0) {
                            best = Some((score, w, t));
                        }
                    }
                }
            }
        }
        best.map(|b| (b.1, b.2))
    }

    /// Finds the panels: what hangs together on a wear set, and how the set lies on it. The game's lie flat, so one even map says it for the
    /// whole panel, and a panel of another shape can be given the same without a bend or a tear.
    fn flatten(&mut self) {
        self.panel = vec![[0; 2]; self.tris.len()];
        for set in 0..2 {
            let mut first: HashMap<([i32; 3], [i32; 2]), usize> = HashMap::new();
            let mut up: Vec<usize> = (0..self.pos.len()).map(|i| *first.entry((self.pos[i].map(|c| (c * 2000.0).round() as i32), self.uv[i][set].map(|c| (c * 4000.0).round() as i32))).or_insert(i)).collect();
            for t in &self.tris {
                let a = top(&mut up, t[0] as usize);
                for &v in &t[1..] {
                    let b = top(&mut up, v as usize);
                    up[b] = a;
                }
            }
            let mut own: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for (i, t) in self.tris.iter().enumerate() {
                let bare = t.iter().filter(|&&v| unworn(self.uv[v as usize][set])).count();
                match bare {
                    0 => own.entry(top(&mut up, t[0] as usize)).or_default().push(i),
                    3 => {}
                    _ => self.panel[i][set] = SCRAP,
                }
            }
            for tris in own.into_values() {
                let number = match self.flat(&tris, set) {
                    Some(f) if self.flats[set].len() < SCRAP as usize - 1 => {
                        self.flats[set].push(f);
                        self.flats[set].len() as u16
                    }
                    _ => SCRAP,
                };
                tris.iter().for_each(|&t| self.panel[t][set] = number);
            }
        }
    }

    /// The even map that comes nearest to how a wear set lies on these triangles. None: they are too small, or it isn't laid flat at all.
    fn flat(&self, tris: &[usize], set: usize) -> Option<Flat> {
        let corners: Vec<(f32, [f32; 3], [f32; 2])> = tris.iter().flat_map(|&t| {
            let t = self.tris[t];
            let n = across(&self.pos, &t);
            let area = ms::dot(n, n).sqrt() / 2.0;
            t.map(|v| (area / 3.0, self.pos[v as usize], self.uv[v as usize][set]))
        }).collect();
        let area: f32 = corners.iter().map(|c| c.0).sum();
        if area < 0.01 {
            return None;
        }
        let middle: [f32; 3] = std::array::from_fn(|k| corners.iter().map(|c| c.0 * c.1[k]).sum::<f32>() / area);
        let mean: [f32; 2] = std::array::from_fn(|k| corners.iter().map(|c| c.0 * c.2[k]).sum::<f32>() / area);
        let mut m = [[0.0f32; 3]; 3];
        let mut r = [[0.0f32; 3]; 2];
        for (w, p, uv) in &corners {
            let e = sub(*p, middle);
            for a in 0..3 {
                for b in 0..3 {
                    m[a][b] += w * e[a] * e[b];
                }
                for k in 0..2 {
                    r[k][a] += w * e[a] * (uv[k] - mean[k]);
                }
            }
        }
        // a flat panel says nothing about the way out of it: nothing changes along that
        let loose = 1e-3 * (m[0][0] + m[1][1] + m[2][2]);
        (0..3).for_each(|k| m[k][k] += loose);
        let det = ms::dot(m[0], ms::cross(m[1], m[2]));
        if det <= 0.0 {
            return None;
        }
        let turned = [ms::cross(m[1], m[2]), ms::cross(m[2], m[0]), ms::cross(m[0], m[1])];
        let flat: Flat = std::array::from_fn(|k| {
            let g: [f32; 3] = std::array::from_fn(|a| ms::dot(turned[a], r[k]) / det);
            [g[0], g[1], g[2], mean[k] - ms::dot(g, middle)]
        });
        // nowhere near as tight as the game's densest: it isn't a panel but something folded up
        flat.iter().all(|g| g[0] * g[0] + g[1] * g[1] + g[2] * g[2] < 0.5).then_some(flat)
    }
}

/// How the triangles (`idx`, over `pos` with normals `nrm`) of a new part are laid out: each on the panel of the stock car it is on, and
/// neighbours alike, so that a panel has one edge and not a ragged one.
fn lay(stock: Option<&Surface>, indoors: &Indoors, pos: &[[f32; 3]], nrm: &[[f32; 3]], idx: &[u32]) -> Vec<Laid> {
    let tris: Vec<&[u32]> = idx.chunks_exact(3).collect();
    let mut laid: Vec<Laid> = tris.par_iter().map(|t| {
        let middle: [f32; 3] = std::array::from_fn(|k| t.iter().map(|&v| pos[v as usize][k]).sum::<f32>() / 3.0);
        let n = ms::unit(std::array::from_fn(|k| t.iter().map(|&v| nrm[v as usize][k]).sum()));
        let panel = std::array::from_fn(|set| stock.filter(|s| !s.flats[set].is_empty()).and_then(|s| s.nearest(middle, n, |t| s.panel[t as usize][set] == SCRAP).map(|x| s.panel[x.1 as usize][set])).unwrap_or(0));
        (facing(n), panel, indoors.at(middle, n))
    }).collect();
    let mut first: HashMap<[i32; 3], u32> = HashMap::new();
    let at: Vec<u32> = pos.iter().enumerate().map(|(i, p)| *first.entry(p.map(|c| (c * 2000.0).round() as i32)).or_insert(i as u32)).collect();
    let mut edges: HashMap<(u32, u32), Vec<u32>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (at[t[a] as usize], at[t[b] as usize]);
            edges.entry((a.min(b), a.max(b))).or_default().push(i as u32);
        }
    }
    let mut beside: Vec<Vec<u32>> = vec![Vec::new(); tris.len()];
    for of in edges.values().filter(|of| of.len() == 2) {
        beside[of[0] as usize].push(of[1]);
        beside[of[1] as usize].push(of[0]);
    }
    let two = |a: Option<&Laid>, b: Option<&Laid>, c: Option<&Laid>, own: Laid| -> Laid {
        fn most<T: PartialEq + Copy>(n: [Option<T>; 3], own: T) -> T {
            match n {
                [Some(a), Some(b), _] if a == b => a,
                [Some(a), _, Some(b)] if a == b => a,
                [_, Some(a), Some(b)] if a == b => a,
                _ => own,
            }
        }
        (most([a, b, c].map(|x| x.map(|x| x.0)), own.0), std::array::from_fn(|k| most([a, b, c].map(|x| x.map(|x| x.1[k])), own.1[k])), most([a, b, c].map(|x| x.map(|x| x.2)), own.2))
    };
    for _ in 0..4 {
        laid = laid.par_iter().enumerate().map(|(i, own)| {
            let n = |k: usize| beside[i].get(k).map(|&j| &laid[j as usize]);
            two(n(0), n(1), n(2), *own)
        }).collect();
    }
    laid
}

/// Gives each way of laying out its own corners: corner -> the corner of `idx` it was, and how it is laid out.
fn part_ways(idx: &mut [u32], laid: &[Laid]) -> Vec<(u32, Laid)> {
    let mut new: HashMap<(u32, Laid), u32> = HashMap::new();
    let mut all = Vec::new();
    for (t, way) in idx.chunks_exact_mut(3).zip(laid) {
        for v in t {
            *v = *new.entry((*v, *way)).or_insert_with(|| {
                all.push((*v, *way));
                all.len() as u32 - 1
            });
        }
    }
    all
}

/// The pane number of glass that is no window: a mirror's, a lamp's.
const NO_PANE: u8 = 0x3f;

/// Where a window is on UV set 31, the sheet its stickers are placed on, and how the sheet lies on it.
struct Sheet {
    /// the middle of the window across, and the place of its upper edge (the side windows': the lower one)
    u: f32,
    v: f32,
    /// the most of the sheet it takes: as high as this, unless it is too wide for that
    high: f32,
    wide: f32,
    /// the way u grows, and the way out of the car
    along: [f32; 3],
    out: [f32; 3],
    /// v grows upwards from the lower edge: the right side's; the left side's and the others' grows downwards
    up: bool,
    side: bool,
}

/// The pieces new glass is in (`idx` the triangles over its corners; corners at one place belong together): of each corner the
/// first corner of its piece, and the area of each piece by that.
fn pieces(pos: &[[f32; 3]], idx: &[u32]) -> (Vec<usize>, HashMap<usize, f32>) {
    let mut first: HashMap<[i32; 3], usize> = HashMap::new();
    let mut up: Vec<usize> = (0..pos.len()).map(|i| *first.entry(pos[i].map(|c| (c * 2000.0).round() as i32)).or_insert(i)).collect();
    for t in idx.chunks_exact(3) {
        let a = top(&mut up, t[0] as usize);
        for &v in &t[1..] {
            let b = top(&mut up, v as usize);
            up[b] = a;
        }
    }
    let of: Vec<usize> = (0..pos.len()).map(|i| top(&mut up, i)).collect();
    let mut area: HashMap<usize, f32> = HashMap::new();
    for t in idx.chunks_exact(3) {
        let n = across(pos, t);
        *area.entry(of[t[0] as usize]).or_default() += ms::dot(n, n).sqrt() / 2.0;
    }
    (of, area)
}

/// The first of those that belong together with `i`.
fn top(up: &mut [usize], mut i: usize) -> usize {
    while up[i] != i {
        up[i] = up[up[i]];
        i = up[i];
    }
    i
}

/// The normal of a triangle, as long as twice its area.
fn across(pos: &[[f32; 3]], t: &[u32]) -> [f32; 3] {
    let at = |k: usize| pos[t[k] as usize];
    ms::cross(sub(at(1), at(0)), sub(at(2), at(0)))
}

impl Surface {
    /// The sheet of a window. The game lays out all its cars' the same way: the windscreen (both halves, 93 and 94) around u 0.25 and
    /// the rear window (97 and 98) around 0.75, from 0.016 at the upper edge down to 0.25 or as wide as goes into half of the sheet;
    /// the side windows stand on the middle of the sheet from both sides, the right ones head down, each where the stock car has it.
    fn sheet(&self, pane: u8) -> Option<Sheet> {
        let whole = |u: f32, along: f32, out: f32| Sheet { u, v: 0.016, high: 0.234, wide: 0.48, along: [along, 0.0, 0.0], out: [0.0, out, 1.0], up: false, side: false };
        match pane {
            93 | 94 => Some(whole(0.25, -1.0, 1.0)),
            97 | 98 => Some(whole(0.75, 1.0, -1.0)),
            101..=108 => {
                let of = self.uv.iter().zip(&self.pane).filter(|x| *x.1 == pane && !unworn(x.0[1])).map(|x| x.0[1]);
                let (lo, hi) = of.fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), u| (std::array::from_fn(|k| lo[k].min(u[k])), std::array::from_fn(|k| hi[k].max(u[k]))));
                let right = pane > 104;
                (lo[0] < hi[0]).then(|| Sheet {
                    u: (lo[0] + hi[0]) / 2.0,
                    v: if right { 0.507 } else { 0.491 },
                    high: hi[1] - lo[1],
                    wide: (hi[0] - lo[0]) * 1.2,
                    along: [0.0, -1.0, 0.0],
                    out: [if right { 1.0 } else { -1.0 }, 0.0, 0.0],
                    up: right,
                    side: true,
                })
            }
            _ => None,
        }
    }

    /// The pane of every corner of new glass (`idx` the triangles over them) and its place on the stickers' UV set. A piece of it is
    /// the window most of its corners are nearest to (`near`), or else the nearest one, if it is large enough for a window.
    /// The place isn't that of the nearest stock glass: a window of another shape would have its stickers bent and cut off.
    fn windows(&self, pos: &[[f32; 3]], idx: &[u32], near: &[Option<u8>]) -> Vec<(u8, Option<[f32; 2]>)> {
        let (of, area) = pieces(pos, idx);
        let mut votes: HashMap<usize, BTreeMap<u8, usize>> = HashMap::new();
        for (i, n) in near.iter().enumerate() {
            if let Some(n) = n {
                *votes.entry(of[i]).or_default().entry(*n).or_default() += 1;
            }
        }
        let far = |piece: usize| -> Option<u8> {
            (area[&piece] > 0.02).then_some(())?;
            let own: Vec<[f32; 3]> = of.iter().zip(pos).filter(|x| *x.0 == piece).map(|x| *x.1).collect();
            let middle: [f32; 3] = std::array::from_fn(|k| own.iter().map(|p| p[k]).sum::<f32>() / own.len() as f32);
            let d = |p: &[f32; 3]| { let e = sub(*p, middle); ms::dot(e, e) };
            let (p, pane) = self.pos.iter().zip(&self.pane).filter(|x| (93..=108).contains(x.1)).min_by(|a, b| d(a.0).total_cmp(&d(b.0)))?;
            (d(p) < 0.36).then_some(*pane)
        };
        let pane: HashMap<usize, u8> = area.keys().map(|&p| (p, votes.get(&p).and_then(|v| v.iter().max_by_key(|v| *v.1).map(|v| *v.0)).or_else(|| far(p)).unwrap_or(NO_PANE))).collect();
        // the two halves of a window are one on the sheet
        let half = |p: u8| if matches!(p, 94 | 98) { p - 1 } else { p };
        let mut laid: HashMap<u8, Vec<Option<[f32; 2]>>> = HashMap::new();
        for p in pane.values().map(|p| half(*p)).collect::<std::collections::BTreeSet<_>>() {
            if let Some(s) = self.sheet(p) {
                // a small pane or a trim beside the window doesn't say how it lies
                let most = area.iter().filter(|a| half(pane[a.0]) == p).map(|a| *a.1).fold(0.0, f32::max);
                let main: Vec<&[u32]> = idx.chunks_exact(3).filter(|t| { let o = of[t[0] as usize]; half(pane[&o]) == p && area[&o] >= 0.2 * most }).collect();
                laid.insert(p, s.lay(pos, &main));
            }
        }
        of.iter().enumerate().map(|(i, o)| {
            let p = pane.get(o).copied().unwrap_or(NO_PANE);
            (p, laid.get(&half(p)).and_then(|l| l[i]))
        }).collect()
    }
}

impl Sheet {
    /// The places of `pos` on the sheet, laid flat on the window that the triangles `main` are, keeping its shape.
    fn lay(&self, pos: &[[f32; 3]], main: &[&[u32]]) -> Vec<Option<[f32; 2]>> {
        // both sides of the glass may be there: each triangle counts as if it faced outwards
        let n = main.iter().fold([0.0f32; 3], |n, t| {
            let m = across(pos, t);
            let way = if ms::dot(m, self.out) < 0.0 { -1.0 } else { 1.0 };
            std::array::from_fn(|k| n[k] + way * m[k])
        });
        let n = ms::unit(n);
        let along = ms::unit(sub(self.along, n.map(|c| c * ms::dot(self.along, n))));
        let up = ms::cross(n, along);
        let up = if up[2] < 0.0 { up.map(|c| -c) } else { up };
        let flat = |p: [f32; 3]| [ms::dot(p, along), ms::dot(p, up)];
        let (lo, hi) = main.iter().flat_map(|t| t.iter()).map(|&v| flat(pos[v as usize]))
            .fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), q| (std::array::from_fn(|k| lo[k].min(q[k])), std::array::from_fn(|k| hi[k].max(q[k]))));
        if !(hi[0] - lo[0] > 1e-3 && hi[1] - lo[1] > 1e-3) {
            return vec![None; pos.len()];
        }
        let middle = (lo[0] + hi[0]) / 2.0;
        // the edge the stickers are at, in the middle of the window: an upper edge is bent
        let mut edge: Option<f32> = None;
        for t in main {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (flat(pos[t[a] as usize]), flat(pos[t[b] as usize]));
                if (a[0] - middle) * (b[0] - middle) <= 0.0 && a[0] != b[0] {
                    let h = a[1] + (b[1] - a[1]) * (middle - a[0]) / (b[0] - a[0]);
                    edge = Some(edge.map_or(h, |e| if self.side { e.min(h) } else { e.max(h) }));
                }
            }
        }
        let edge = edge.unwrap_or(if self.side { lo[1] } else { hi[1] });
        let scale = (self.high / (hi[1] - lo[1])).min(self.wide / (hi[0] - lo[0]));
        pos.iter().map(|p| {
            let q = flat(*p);
            let rise = scale * (q[1] - edge);
            Some([self.u + scale * (q[0] - middle), if self.up { self.v + rise } else { self.v - rise }])
        }).collect()
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

/// How far `p` is from triangle `t`, and the weights of its corners at the nearest point (Ericson, Real-Time
/// Collision Detection, 5.1.5). A side without length (two corners in one place, which models of all kinds have a few of) is passed
/// over: the nearest point is on another, and 0 / 0 is no place.
pub(crate) fn closest(p: [f32; 3], t: [[f32; 3]; 3]) -> (f32, [f32; 3]) {
    let (a, b, c) = (t[0], t[1], t[2]);
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (ms::dot(ab, ap), ms::dot(ac, ap));
    let w = 'w: {
        if d1 <= 0.0 && d2 <= 0.0 {
            break 'w [1.0, 0.0, 0.0];
        }
        let bp = sub(p, b);
        let (d3, d4) = (ms::dot(ab, bp), ms::dot(ac, bp));
        if d3 >= 0.0 && d4 <= d3 {
            break 'w [0.0, 1.0, 0.0];
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 && d1 - d3 > 0.0 {
            let v = d1 / (d1 - d3);
            break 'w [1.0 - v, v, 0.0];
        }
        let cp = sub(p, c);
        let (d5, d6) = (ms::dot(ab, cp), ms::dot(ac, cp));
        if d6 >= 0.0 && d5 <= d6 {
            break 'w [0.0, 0.0, 1.0];
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 && d2 - d6 > 0.0 {
            let w = d2 / (d2 - d6);
            break 'w [1.0 - w, 0.0, w];
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 && (d4 - d3) + (d5 - d6) > 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            break 'w [0.0, 1.0 - w, w];
        }
        let den = va + vb + vc;
        if den.abs() < 1e-20 {
            break 'w [1.0, 0.0, 0.0];
        }
        let (v, w) = (vb / den, vc / den);
        [1.0 - v - w, v, w]
    };
    let q: [f32; 3] = std::array::from_fn(|k| w[0] * a[k] + w[1] * b[k] + w[2] * c[k]);
    let e = sub(p, q);
    (ms::dot(e, e).sqrt(), w)
}

/// What the farther details of a model are measured by: its most detailed one before any edit.
struct Near {
    /// its triangles
    all: usize,
    /// the bones that carry something
    used: HashSet<String>,
    /// how many triangles the pieces each edit is about have: the farther models' share of them is the share a new part gets there
    counts: Vec<usize>,
}

impl Near {
    fn of(x: &Model, edits: &[Edit]) -> Result<Near> {
        let geoms = x.level(0);
        let mut meshes: HashMap<usize, Mesh> = HashMap::new();
        for &(b, _) in &geoms {
            if let std::collections::hash_map::Entry::Vacant(e) = meshes.entry(b) {
                e.insert(x.mesh(b)?);
            }
        }
        let (mut changed, mut stickers, wear) = (HashSet::new(), HashMap::new(), Wear::default());
        let used = used_bones(x, &geoms, &meshes);
        let all = geoms.iter().map(|g| meshes[&g.0].idx.len() / 3).sum::<usize>().max(1);
        let work = Level { skins: &x.skins(), whites: &HashSet::new(), wanted: HashSet::new(), cabins: cabins(&geoms, &meshes), sides: sides(x, 0), dressed: HashMap::new(), plain: &HashMap::new(), paint: &HashMap::new(), idle: HashSet::new(), only: HashSet::new(), left: 1.0, x, geoms: &geoms, meshes: &mut meshes, changed: &mut changed, stickers: &mut stickers, level: 0, nearest: true, casts: false, wear: &wear, dials: None, ready: false, fit: 1.0, ease: 1.0, asked: 0, short: 0, kept: 0, clean: false };
        let counts = edits.iter().map(|e| work.known(e).count).collect();
        Ok(Near { all, used, counts })
    }
}

/// The names of the bones that carry something.
fn used_bones(x: &Model, geoms: &[(usize, u32)], meshes: &HashMap<usize, Mesh>) -> HashSet<String> {
    geoms.iter().flat_map(|g| meshes[&g.0].idx.chunks_exact(3).map(|t| meshes[&g.0].triangle_bone(t))).collect::<HashSet<_>>().into_iter().map(|b| x.bone_name(b)).collect()
}

/// Makes the plan's edits and writes every model it changes to `out`, at the model's entry path.
pub fn build(reader: &Reader, game: &Path, plan: &Plan, out: &Path) -> Result<Value> {
    crate::sounds::status("Reading the new parts...");
    // how many models are written so far, to say while they are made all at once
    let models_built = std::sync::atomic::AtomicUsize::new(0);
    let wanted: BTreeSet<(&String, &Vec<String>)> = plan.models.iter().flat_map(|m| &m.edits).flat_map(|e| &e.add).map(|a| (&a.from, &a.from_bones)).collect();
    let unread = std::sync::Mutex::new(Vec::new());
    let sources: Sources = wanted
        .into_par_iter()
        .map(|(from, bones)| {
            let read = source(reader, game, from, bones).with_context(|| format!("{PART_FAILED}: {}", Path::new(from).file_stem().map_or(from.as_str().into(), |s| s.to_string_lossy())));
            let pieces = match read {
                Err(e) if plan.leave_out => {
                    unread.lock().unwrap().push(format!("left out: {e:#}"));
                    Vec::new()
                }
                read => read?,
            };
            Ok(((from.clone(), bones.clone()), pieces))
        })
        .collect::<Result<_>>()?;
    let unread = unread.into_inner().unwrap();
    // the livery's picture, once for every model: at the texture's size, with a clear spot the stock stickers of its
    // shader are moved onto (they are not drawn)
    let livery_parts: Vec<&Piece> = plan.models.iter().flat_map(|m| &m.edits).flat_map(|e| &e.add).filter(|a| a.look.as_deref() == Some(LIVERY)).flat_map(|a| &sources[&(a.from.clone(), a.from_bones.clone())]).collect();
    let mut livery: Option<(u64, [f32; 2])> = None;
    let mut livery_notes = Vec::new();
    if !livery_parts.is_empty() {
        let t = plan.livery.as_ref().context("parts printed with a livery picture need a texture for it (the plan's livery)")?;
        let hash = u64::from_str_radix(&t.texture, 16).context("the livery texture is 16 hex digits")?;
        let mut pictures = livery_parts.iter().filter_map(|p| p.picture.as_ref());
        let first = pictures.next().context("a livery part has no picture")?;
        ensure!(pictures.all(|p| p == first), "a car's livery is one picture: its parts have more than one");
        let picture = image::load_from_memory(first).context("reading the livery picture")?.to_rgba8();
        let mut picture = image::imageops::resize(&picture, t.size, t.size, image::imageops::FilterType::Lanczos3);
        let spot = clear_spot(&mut picture, &mut livery_notes);
        if let Some(p) = t.texture_out.parent() {
            std::fs::create_dir_all(p)?;
        }
        crate::livery::edges(&mut picture);
        picture.save(&t.texture_out).with_context(|| format!("writing {}", t.texture_out.display()))?;
        livery = Some((hash, spot));
    }
    let mut empty = Vec::new();
    for path in &plan.empty {
        let there: Vec<String> = crate::vehicle::details(path).into_iter().filter(|e| toc::has(reader, game, e)).collect();
        ensure!(!there.is_empty(), "no entry {path}");
        // eleven cars have their front plate on a small mount of its own (elegy_bumpf_00_platemount, comet7_platemount_f): it would stay
        // in the air where the game car's bumper was
        let plate = LightMove { bone: "plate_f".into(), matrix: None, off: true, size: None };
        empty.push(ModelPlan { entries: there, details: false, edits: vec![Edit { remove: true, ..Default::default() }], lights: vec![plate], ..Default::default() });
    }
    let vents = plan.models.first().map_or_else(|| Ok(HashMap::new()), |main| vents(reader, game, main, plan.models[1..].iter().chain(&empty)))?;
    // the models don't share anything: all at once
    let models: Vec<&ModelPlan> = plan.models.iter().chain(&empty).collect();
    let done: Vec<Vec<EntryDone>> = models.into_par_iter().map(|m| -> Result<Vec<EntryDone>> {
        let all: Vec<String> = if m.details { m.entries.iter().flat_map(|e| crate::vehicle::details(e)).filter(|e| toc::has(reader, game, e)).collect() } else { m.entries.clone() };
        ensure!(!all.is_empty(), "no entry {}", m.entries.join(", "));
        let on_lid = m.edits.iter().flat_map(|e| e.bones.iter().chain(e.add.iter().filter_map(|a| a.bone.as_ref()))).chain(m.lights.iter().filter(|l| !l.off).map(|l| &l.bone)).any(|b| b.eq_ignore_ascii_case(LID_LAMP));
        let mut first = Model::open(reader, game, &all[0])?;
        if on_lid {
            first.lend_lid_lamp()?;
        }
        // the farthest model has the damage cage, and its lamps go by it: all of the models the same
        let held = m.entries.iter().map(|e| Model::open(reader, game, e)).find(|x| !matches!(x, Ok(x) if !held::has_list(x))).transpose()?;
        let lamps = held.map_or_else(|| Ok(m.lights.clone()), |x| held::within(&x, &m.lights))?;
        let (near, glow) = (Near::of(&first, &m.edits)?, glow::plan(m, &sources, &first)?);
        drop(first);
        let done: Vec<Option<EntryDone>> = all.par_iter().enumerate().map(|(ei, entry)| -> Result<Option<EntryDone>> {
            let mut x = Model::open(reader, game, entry)?;
            if on_lid {
                x.lend_lid_lamp()?;
            }
            let mut lights: Vec<LightMove> = lamps.iter().chain(vents.get(entry).into_iter().flatten()).cloned().collect();
            if (plan.seats > 0.0 || plan.ahead != 0.0) && plan.models.first().is_some_and(|f| std::ptr::eq(f, m)) {
                // the game sits people on these, and gives them these to hold and step on
                let by = |down: f32, ahead: f32| vec![1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -down, -ahead, 1.0];
                let seats: BTreeSet<(&str, bool)> = (0..x.bones.len()).filter(|&i| is_seat(&x.bones[i].name)).map(|i| (x.bones[x.seat_rig(i)].name.as_str(), x.bones[i].name.ends_with("_f"))).collect();
                let holds: BTreeSet<&str> = if plan.ahead == 0.0 { BTreeSet::new() } else { x.holds() };
                lights.extend(seats.into_iter().map(|(b, front)| (b, by(plan.seats, if front { plan.ahead } else { 0.0 }))).chain(holds.into_iter().map(|b| (b, by(0.0, plan.ahead))))
                    .map(|(b, matrix)| LightMove { bone: b.into(), matrix: Some(matrix), off: false, size: None }));
            }
            let before = x.d.len();
            let sets = ge::bone_sets(&x.d, x.virt, &x.l);
            let mut r = EntryDone { entry: entry.clone(), points: glow.as_ref().map(|g| g.points.clone()).unwrap_or_default(), ..Default::default() };
            let emitter = if glow.is_some() { Some(glow::material(&mut x, reader, game).with_context(|| entry.to_owned())?) } else { None };
            let mut emitters: Vec<(usize, usize)> = Vec::new();
            // what shines on each bone, before
            let mut shone: HashMap<u16, f32> = HashMap::new();
            let mut meshes: HashMap<usize, Mesh> = HashMap::new();
            let mut changed: HashSet<usize> = HashSet::new();
            let mut stickers: HashMap<usize, (usize, usize)> = HashMap::new();
            let (skins, plain) = (x.skins(), x.plain_places(game));
            let paint = x.paint_places(&skins);
            let whites = x.whites(game, &skins, &plain);
            // the geometries that get another material, by their level: whose
            let mut dressed: Vec<(usize, usize, usize)> = Vec::new();
            let has_gauges = m.edits.iter().flat_map(|e| &e.add).any(|a| a.look.as_deref() == Some(dials::GAUGES));
            for level in 0..4 {
                let geoms = x.level(level);
                for &(b, _) in &geoms {
                    if let std::collections::hash_map::Entry::Vacant(e) = meshes.entry(b) {
                        e.insert(x.mesh(b)?);
                    }
                }
                geoms.iter().filter(|g| [glow::BULB, glow::EMITTER].contains(&g.1)).for_each(|g| glow::area_of(&meshes[&g.0], &mut shone));
                let all: usize = geoms.iter().map(|g| meshes[&g.0].idx.len() / 3).sum();
                // without the wheels
                let body: usize = geoms.iter().map(|g| &meshes[&g.0]).filter(|m| m.follows.is_none()).map(|m| m.idx.len() / 3).sum();
                let used = used_bones(&x, &geoms, &meshes);
                let wear = Wear::of(&geoms, &meshes);
                let dials = if level == 0 && has_gauges { dials::of(&geoms, &meshes, &skins) } else { None };
                let mut work = Level { skins: &skins, whites: &whites, wanted: HashSet::new(), cabins: cabins(&geoms, &meshes), sides: sides(&x, level), dressed: HashMap::new(), plain: &plain, paint: &paint, idle: near.used.difference(&used).cloned().collect(), only: used.difference(&near.used).cloned().collect(), left: (all as f32 / near.all as f32).min(1.0), x: &x, geoms: &geoms, meshes: &mut meshes, changed: &mut changed, stickers: &mut stickers, level, nearest: ei == 0 && level == 0, casts: level > 0 || ei > 1, wear: &wear, dials: dials.as_ref(), ready: false, fit: 1.0, ease: 1.0, asked: 0, short: 0, kept: 0, clean: plan.clean };
                // the finishes and the pieces' sizes, read before any edit takes a piece away
                let mut known: Vec<Known> = m.edits.iter().map(|e| work.known(e)).collect();
                // what goes or moves first: its room is the new parts'
                for e in &m.edits {
                    work.clear(e, &mut r).with_context(|| entry.to_owned())?;
                }
                work.tidy(&mut known);
                work.wanted = known.iter().flat_map(|k| &k.looks).filter_map(|l| l.0.map(|l| l.geometry)).collect();
                // an empty mesh for what shines in the new lamps; without one they are glass all through
                let bulbs = glow.as_ref().map(|w| &w.bulbs);
                let require_sheet = work.nearest && glow.as_ref().is_some_and(|g| g.lit.iter().any(|(a, _)| a.full_lens));
                let wanted = glow.as_ref();
                let glow = wanted.and_then(|w| Some((w, glow::spare(&work, &known, &glow::lit_bones(&x, w))?)));
                if glow.is_none() && !geoms.is_empty() && glow::measured(&x) && wanted.is_some_and(|w| !w.lit.is_empty()) {
                    r.notes.push(format!("level {level}: no free mesh for what lights up, so its lamps stay dark there"));
                }
                ensure!(!require_sheet || glow.is_some(), "{entry} has no free mesh for what lights up. Take the lights off the parts or choose another game car.");
                let lit: Vec<(usize, u32)> = geoms.iter().map(|&g| if glow.as_ref().is_some_and(|w| w.1 == g.0) { (g.0, glow::EMITTER) } else { g }).collect();
                if let Some((_, spare)) = glow {
                    emitters.push((level, spare));
                    work.geoms = &lit;
                    work.changed.insert(spare);
                }
                // a model that is all new has no more room than it has: what comes is made light enough for it
                if m.edits.iter().any(|e| e.remove && e.bones.is_empty()) {
                    let room: usize = work.geoms.iter().filter(|g| BODY.contains(&g.1)).map(|g| ms::MAX_VERTICES.saturating_sub(work.meshes[&g.0].pos.len())).sum();
                    let need: usize = m.edits.iter().flat_map(|e| &e.add).flat_map(|a| &sources[&(a.from.clone(), a.from_bones.clone())]).map(|p| p.pos.len()).sum();
                    work.fit = (0.8 * room as f32 / need.max(1) as f32).min(1.0);
                }
                // a converted car can have more corners than all the meshes hold, and they don't go down as fast as its triangles:
                // when it doesn't fit it is all made lighter and put on once more, rather than leaving out what comes last
                let before = m.edits.iter().flat_map(|e| &e.add).any(|a| a.whole).then(|| (work.meshes.clone(), work.changed.clone(), work.stickers.clone(), r.added, r.livery, r.notes.len()));
                work.kept = if before.is_some() { LIVERY_ROOM } else { 0 };
                let skins = if level == 0 && ei > 0 && all < shell::FAR { work.one_skin(&m.edits, &known, &sources, body)? } else { None };
                loop {
                    for (k, (e, known)) in m.edits.iter().zip(&known).enumerate() {
                        for (i, (a, (look, lens))) in e.add.iter().zip(&known.looks).enumerate() {
                            let skin = skins.as_ref().filter(|_| in_skin(a, look.as_ref()));
                            work.ready = skin.is_some();
                            let parts = glow.and_then(|w| w.0.glass.get(&(k, i))).unwrap_or_else(|| &sources[&(a.from.clone(), a.from_bones.clone())]);
                            let parts = match skin {
                                Some(s) => match s.get(&(k, i)) {
                                    Some(p) => std::slice::from_ref(p),
                                    None => continue,
                                },
                                None => parts,
                            };
                            // what was put on of a part that then failed goes off again
                            let was = plan.leave_out.then(|| (work.meshes.clone(), work.changed.clone(), work.stickers.clone(), r.added, r.livery));
                            if let Err(e) = work.add(e, a, *look, *lens, parts, near.counts.get(k).copied(), known.count, &mut r).with_context(|| part_failed(a)) {
                                let Some(was) = was else { return Err(e.context(entry.to_owned())) };
                                (*work.meshes, *work.changed, *work.stickers, r.added, r.livery) = was;
                                r.notes.push(format!("left out: {e:#}"));
                            }
                        }
                    }
                    work.ready = false;
                    for (w, spare) in glow.iter() {
                        r.lens_triangles.clear();
                        for (a, parts) in &w.lit {
                            let start = work.meshes[spare].idx.len();
                            work.add(&Edit::default(), a, Some(Look { geometry: *spare, vertex: 0, surface: None }), (None, 0), parts, None, 0, &mut r).with_context(|| entry.to_owned())?;
                            if work.nearest && a.by_hand {
                                ensure!(work.meshes[spare].idx.len() - start == parts.iter().map(|p| p.idx.len()).sum::<usize>(), "There is no room for all that lights up with {} in {entry}.", a.bone.as_deref().unwrap_or_default());
                            }
                            if work.nearest && a.full_lens {
                                let added = work.meshes[spare].idx.len().saturating_sub(start) / 3;
                                *r.lens_triangles.entry(a.bone.clone().unwrap_or_default()).or_default() += added;
                            }
                        }
                    }
                    // where the game's model has no bulbs, far away, the new one has none either
                    let home = work.geoms.iter().find(|g| g.1 == glow::BULB).map(|g| Look { geometry: g.0, vertex: 0, surface: None });
                    for (a, parts) in home.iter().flat_map(|_| bulbs.into_iter().flatten()) {
                        work.add(&Edit::default(), a, home, (None, 0), parts, None, 0, &mut r).with_context(|| entry.to_owned())?;
                    }
                    let Some((meshes, changed, stickers, added, livery, notes)) = before.as_ref().filter(|_| work.short > 0 && work.ease > 0.05) else { break };
                    (*work.meshes, *work.changed, *work.stickers) = (meshes.clone(), changed.clone(), stickers.clone());
                    work.dressed.clear();
                    (r.added, r.livery) = (*added, *livery);
                    r.notes.truncate(*notes);
                    let held = 1.0 - work.short as f32 / work.asked.max(1) as f32;
                    (work.ease, work.asked, work.short) = (work.ease * (0.95 * held).clamp(0.3, 0.9), 0, 0);
                }
                dressed.extend(work.dressed.iter().map(|(&g, &of)| (level, g, of)));
                if require_sheet {
                    ensure!(r.lens_triangles.values().any(|&n| n > 0), "There is no room for what lights up in {entry}.");
                    r.notes.extend(r.lens_triangles.iter().filter(|l| *l.1 == 0).map(|l| format!("no room for what lights up with {}", l.0)));
                }
                if work.ease < 1.0 {
                    r.notes.push(format!("level {level}: made lighter to fit, {:.0} %", work.ease * 100.0));
                }
            }
            let shining: HashSet<usize> = (0..4).flat_map(|l| x.level(l)).filter(|g| [glow::BULB, glow::EMITTER].contains(&g.1)).map(|g| g.0).chain(emitters.iter().map(|e| e.1)).collect();
            for (level, b) in emitters {
                glow::repoint(&mut x, level, b, emitter.as_ref().unwrap().0).with_context(|| entry.to_owned())?;
            }
            if !dressed.is_empty() {
                dressed.sort_unstable();
                let own = |level: usize, of: usize| x.l.models.iter().filter(|(l, m)| *l == level && m.drawable == 0).find_map(|(_, m)| m.geoms.iter().position(|&o| o == of).map(|k| m.shaders[k]));
                let list = dressed.iter().map(|&(level, g, of)| Ok((level, g, own(level, of).context("no such material")?))).collect::<Result<Vec<_>>>()?;
                glow::dress(&mut x, &list).with_context(|| entry.to_owned())?;
            }
            let moved = x.moved(&lights)?;
            // a number plate's place is asked for in every model, and only the car's own have one
            for l in lights.iter().filter(|l| !l.bone.starts_with("plate_") && !(l.off && l.bone.eq_ignore_ascii_case(LID_LAMP)) && !x.bones.iter().any(|b| b.name.eq_ignore_ascii_case(&l.bone))) {
                r.notes.push(format!("no lamp {} in this model", l.bone));
            }
            // the points of a geometry that follows one bone are told from that bone: they stay where they are on the car
            for (&b, mesh) in meshes.iter_mut() {
                let Some((from, to)) = mesh.follows.and_then(|f| moved.get(f as usize).copied().flatten().map(|to| (x.bones[f as usize].world, to))) else { continue };
                let t = cc::mul(&inverse(&to), &from);
                let (nm, _) = cc::normal_matrix(&t);
                for v in 0..mesh.pos.len() {
                    mesh.pos[v] = cc::apply(&t, mesh.pos[v]);
                    let spin = mesh.spin(v);
                    if let Some(n) = mesh.normal(v) {
                        mesh.set_normal(v, ms::unit(std::array::from_fn(|r| ms::dot(nm[r], n))));
                    }
                    if let Some((s, left)) = spin {
                        mesh.set_spin(v, std::array::from_fn(|r| (0..3).map(|c| t[c][r] * s[c]).sum()), left);
                    }
                }
                changed.insert(b);
            }
            if changed.is_empty() && moved.iter().all(Option::is_none) && !lights.iter().any(|l| (l.off || l.size.is_some()) && x.bones.iter().any(|b| b.name.eq_ignore_ascii_case(&l.bone))) {
                return Ok(None);
            }
            // the livery's shaders: their stock stickers look at the picture's clear spot, as the livery takes them over
            let mut livery_shaders: Vec<usize> = Vec::new();
            if let Some((_, spot)) = livery.filter(|_| !stickers.is_empty()) {
                let index_of = |level: usize, g: usize| x.l.models.iter().filter(|(lv, m)| *lv == level && m.drawable == 0).find_map(|(_, m)| m.geoms.iter().position(|&gg| gg == g).map(|i| m.shaders[i]));
                livery_shaders = stickers.iter().filter_map(|(&g, &(level, _))| index_of(level, g)).collect();
                livery_shaders.sort_unstable();
                livery_shaders.dedup();
                for level in 0..4 {
                    for (g, _) in x.level(level).into_iter().filter(|g| g.1 == crate::livery::DECAL) {
                        if !index_of(level, g).is_some_and(|si| livery_shaders.contains(&si)) {
                            continue;
                        }
                        let m = meshes.get_mut(&g).unwrap();
                        let stock = stickers.get(&g).map_or(m.pos.len(), |s| s.1);
                        for v in 0..stock.min(m.pos.len()) {
                            m.set_uv(v, spot, 28..=29);
                        }
                        changed.insert(g);
                    }
                }
                r.notes.extend(livery_notes.iter().cloned());
            }
            let mut order: Vec<usize> = changed.into_iter().collect();
            order.sort_unstable();
            let written: HashSet<usize> = order.iter().copied().collect();
            for b in order {
                let mesh = meshes.get_mut(&b).unwrap();
                if mesh.idx.is_empty() {
                    mesh.empty();
                } else {
                    mesh.compact();
                }
                ms::write(&mut x.d, x.virt, x.l.buffers[b].g, mesh).with_context(|| format!("{entry}, geometry {b}"))?;
            }
            ge::set_bones(&mut x.d, x.virt, &x.l, &sets, |g| written.contains(&g)).with_context(|| entry.to_owned())?;
            if let Some((hash, _)) = livery.filter(|_| !livery_shaders.is_empty()) {
                for &si in &livery_shaders {
                    crate::livery::point(&mut x.d, x.virt, si, hash).with_context(|| format!("{entry}: shader {si}"))?;
                }
            }
            r.held = held::follow(&mut x, &moved).with_context(|| entry.to_owned())?;
            let mut shines: HashMap<u16, f32> = HashMap::new();
            shining.iter().filter_map(|g| meshes.get(g)).for_each(|g| glow::area_of(g, &mut shines));
            r.notes.extend(glow::set_areas(&mut x, &shone, &shines).into_iter().map(|b| format!("the game car has no measure of {b}")));
            x.place(&moved, &lights)?;
            x.dark(&lights).with_context(|| entry.to_owned())?;
            let l = ge::layout(&x.d, x.virt)?;
            ge::grow_bounds(&mut x.d, &l);
            r.grown = x.d.len() - before;
            let mut bytes = ms::finish(x.d, x.virt, before);
            let mut uses = emitter.map_or_else(Vec::new, |e| e.1);
            uses.extend(livery.filter(|_| !livery_shaders.is_empty()).map(|l| l.0));
            if !uses.is_empty() {
                // the textures the model now uses, for the mod's install (as livery.rs)
                let (mut d, grown) = ms::open(bytes);
                for hash in uses {
                    d.extend_from_slice(b"VCSDEP\0\0");
                    d.extend_from_slice(&hash.to_le_bytes());
                }
                d.extend_from_slice(b"VCSVIRT\0");
                d.extend_from_slice(&(grown.unwrap_or(x.virt) as u64).to_le_bytes());
                bytes = d;
            }
            r.bytes = bytes.len();
            r.out = entry.split(['/', '\\']).fold(out.to_path_buf(), |p, s| p.join(s));
            std::fs::create_dir_all(r.out.parent().unwrap())?;
            std::fs::write(&r.out, bytes).with_context(|| format!("writing {}", r.out.display()))?;
            let n = models_built.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            crate::sounds::status(&format!("Built {} ({n} models so far)...", entry.rsplit(['/', '\\']).next().unwrap_or(entry)));
            Ok(Some(r))
        }).collect::<Result<_>>()?;
        Ok(done.into_iter().flatten().collect())
    }).collect::<Result<_>>()?;
    let mut done: Vec<EntryDone> = done.into_iter().flatten().collect();
    if let Some(first) = done.first_mut() {
        first.notes.extend(unread);
    }
    ensure!(!done.is_empty() || plan.data, "nothing to change");
    Ok(json!({ "entries": done }))
}

/// Corners a converted car leaves free in each mesh of paint: a livery doubles those where two of its views meet (livery.rs `lay_views`),
/// and 1,900 to 2,700 of them were wanted in a mesh. In a full one, 1 % of the paint showed strips of the whole picture.
const LIVERY_ROOM: usize = 6000;

/// One detail level of a model being edited.
struct Level<'a> {
    x: &'a Model,
    /// the pictures of the geometries' materials
    skins: &'a HashMap<usize, Skin>,
    /// those that whiten what has no pictures of its own (`Model::whites`)
    whites: &'a HashSet<usize>,
    /// the geometries that new parts take their finish from
    wanted: HashSet<usize>,
    /// the geometries that are the stock car's cabin (`cabins`)
    cabins: HashSet<usize>,
    /// which of its lists of meshes each geometry is in (`sides`)
    sides: HashMap<usize, bool>,
    /// the geometries the old body left empty that have been given another's material: whose
    dressed: HashMap<usize, usize>,
    /// where their sheets are plain (`Model::plain_places`)
    plain: &'a HashMap<usize, [f32; 2]>,
    /// where the stock paint's UV set 28 points (`Model::paint_places`)
    paint: &'a HashMap<usize, [f32; 2]>,
    geoms: &'a [(usize, u32)],
    meshes: &'a mut HashMap<usize, Mesh>,
    changed: &'a mut HashSet<usize>,
    level: usize,
    /// the level drawn up close
    nearest: bool,
    /// a level farther off than those seen up close, which the game draws into its shadows
    casts: bool,
    /// how much of the nearest level's triangles the vehicle has here
    left: f32,
    /// the bones that carry something up close but nothing here: the game doesn't draw what is on them
    idle: HashSet<String>,
    /// the bones that carry something here but nothing up close
    only: HashSet<String>,
    /// the stock surfaces' wear UVs at this level, read before any edit
    wear: &'a Wear,
    /// where the gauges are drawn, read before any edit
    dials: Option<&'a dials::Dials>,
    /// what is put on now is part of the car's one skin (shell.rs), thinned already
    ready: bool,
    /// the share of their triangles the new parts have room for
    fit: f32,
    /// the share of what they would have that they get, when that didn't fit
    ease: f32,
    /// the corners of all that was to come here, and of what found no mesh with room
    asked: usize,
    short: usize,
    /// the corners that stay free in each mesh of paint
    kept: usize,
    /// the geometries a livery is printed into: their level and how many vertices they had before
    stickers: &'a mut HashMap<usize, (usize, usize)>,
    /// the new parts take no wear, and their paint panels the body's paint (`Plan::clean`)
    clean: bool,
}

impl Level<'_> {
    /// The numbers of an edit's bones. Up close the bonnet is on `bonnet_mesh`; in many vehicles' farthest model it is
    /// on `bonnet`, and so it is with the boot.
    fn pieces(&self, names: &[String]) -> HashSet<u16> {
        let far = |n: &String| n.strip_suffix("_mesh").and_then(|n| self.only.iter().find(|o| o.eq_ignore_ascii_case(n)).cloned());
        let all: Vec<String> = names.iter().cloned().chain(names.iter().filter_map(far)).collect();
        self.x.numbers(&all)
    }

    /// The finish each new part of an edit takes, and how many triangles the edit's pieces have here.
    fn known(&self, e: &Edit) -> Known {
        let x = self.x;
        let mine = self.pieces(&e.bones);
        let is_mine = |b: Option<u16>| x.bones.is_empty() || e.bones.is_empty() || b.map_or_else(|| e.bones.iter().any(|n| n == "body"), |b| mine.contains(&b));
        let mut count = 0;
        for (b, _) in self.geoms {
            let m = &self.meshes[b];
            count += m.idx.chunks_exact(3).filter(|t| is_mine(m.triangle_bone(t))).count();
        }

        let look = |a: &Add| -> Option<Look> {
            if a.look.as_deref().and_then(lens_tint).is_some() {
                let on = x.numbers(std::slice::from_ref(a.bone.as_ref().or(e.bones.first())?));
                return self.lens(|b| b.is_some_and(|b| on.contains(&b)));
            }
            if let Some(ids) = a.look.as_ref().and_then(|l| l.strip_prefix('#')) {
                let mut ids = ids.split(',').filter_map(|id| u8::from_str_radix(id.trim(), 16).ok());
                let first = ids.clone().next();
                let had = ids.clone();
                return ids.find_map(|id| self.surface(id, true)).or_else(|| self.new_surface(first?)).or_else(|| had.clone().find_map(|id| self.surface(id, false))).or_else(|| self.look(is_mine)).or_else(|| self.look(|_| true));
            }
            let look = a.look.as_ref().map(|n| x.numbers(std::slice::from_ref(n)));
            let is = |b: Option<u16>| match &look {
                Some(l) => x.bones.is_empty() || b.is_some_and(|b| l.contains(&b)),
                None => is_mine(b),
            };
            let glass = a.look.as_ref().is_some_and(|n| n.starts_with("wind"));
            if glass {
                return self.window(is).map(|l| self.pane(l, is)).or_else(|| self.look(|_| true));
            }
            self.look(is).or_else(|| self.look(|_| true))
        };
        let lens = |a: &Add| match (a.look.as_deref().and_then(lens_tint), a.bone.as_ref().or(e.bones.first())) {
            (Some(_), Some(n)) => self.lens_of(&x.numbers(std::slice::from_ref(n))),
            _ => Default::default(),
        };
        Known { looks: e.add.iter().map(|a| (look(a), lens(a))).collect(), count }
    }

    /// Leaves out the corners of the pieces that are gone, but for those the new parts take their finish from.
    fn tidy(&mut self, known: &mut [Known]) {
        for (g, _) in self.geoms.iter().filter(|g| self.changed.contains(&g.0)) {
            let stay: Vec<usize> = known.iter().flat_map(|k| &k.looks).filter_map(|l| l.0.filter(|l| l.geometry == *g)).map(|l| l.vertex).collect();
            let to = self.meshes.get_mut(g).unwrap().compact_but(&stay);
            for l in known.iter_mut().flat_map(|k| &mut k.looks).filter_map(|l| l.0.as_mut()).filter(|l| l.geometry == *g) {
                l.vertex = to[l.vertex] as usize;
            }
        }
    }

    /// Moves an edit's pieces, or takes them off.
    fn clear(&mut self, e: &Edit, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let mine = self.pieces(&e.bones);
        // a model without a skeleton is one piece
        let is_mine = |b: Option<u16>| x.bones.is_empty() || e.bones.is_empty() || b.map_or_else(|| e.bones.iter().any(|n| n == "body"), |b| mine.contains(&b));

        if e.matrix.is_some() {
            let t = to_model(&matrix(&e.matrix)?);
            let (nm, det) = cc::normal_matrix(&t);
            ensure!(det.abs() > 1e-12, "a part can't be scaled to nothing");
            for (b, _) in self.geoms {
                let m = self.meshes.get_mut(b).unwrap();
                let vs: Vec<usize> = (0..m.pos.len()).filter(|&v| is_mine(m.bone(v))).collect();
                if vs.is_empty() {
                    continue;
                }
                if det < 0.0 {
                    for i in 0..m.idx.len() / 3 {
                        if is_mine(m.triangle_bone(&m.idx[3 * i..3 * i + 3])) {
                            m.idx.swap(3 * i + 1, 3 * i + 2);
                        }
                    }
                }
                let rows: [[f32; 3]; 3] = std::array::from_fn(|r| std::array::from_fn(|c| t[c][r]));
                for &v in &vs {
                    m.pos[v] = cc::apply(&t, m.pos[v]);
                    let spin = m.spin(v);
                    if let Some(n) = m.normal(v) {
                        m.set_normal(v, ms::unit(std::array::from_fn(|r| ms::dot(nm[r], n))));
                    }
                    m.turn_tangent(v, &rows, det < 0.0);
                    if let Some((s, left)) = spin {
                        m.set_spin(v, rows.map(|r| ms::dot(r, s)), left != (det < 0.0));
                    }
                    // out of its cell of the cage it goes with its bone, or it would be back in its old place after a hit
                    if let Some(b) = m.bound(v).or_else(|| m.bone(v)) {
                        m.bind(v, b);
                    }
                }
                r.moved += vs.len();
                self.changed.insert(*b);
            }
        }

        if e.remove {
            for (b, _) in self.geoms {
                let m = self.meshes.get_mut(b).unwrap();
                let keep: Vec<u32> = m.idx.chunks_exact(3).filter(|t| !is_mine(m.triangle_bone(t))).flatten().copied().collect();
                if keep.len() != m.idx.len() {
                    r.removed += (m.idx.len() - keep.len()) / 3;
                    m.idx = keep;
                    self.changed.insert(*b);
                }
            }
        }
        Ok(())
    }

    /// Whose material a geometry is drawn with.
    fn dress(&self, g: usize) -> usize {
        self.dressed.get(&g).copied().unwrap_or(g)
    }

    /// Whether a geometry can be given the material of `of`: the old body left it empty, no new part takes its finish from it, and its
    /// points have what that material's have.
    fn vacant(&self, g: usize, of: usize) -> bool {
        let (m, like) = (&self.meshes[&g], &self.meshes[&of]);
        let shader = |g: usize| self.geoms.iter().find(|o| o.0 == g).map(|o| o.1);
        let form = |m: &Mesh, slot: usize| m.streams.iter().find(|s| s.slot == slot).map(|s| (s.format, s.size));
        m.idx.is_empty()
            && !self.wanted.contains(&g)
            && !self.dressed.contains_key(&g)
            && shader(g).is_some_and(|s| BODY.contains(&s) && shader(of) == Some(s))
            && [24, 25, 28, 29, 30, 31].iter().all(|&s| form(m, s) == form(like, s))
            && self.x.l.models.iter().flat_map(|(_, m)| &m.geoms).filter(|&&o| o == g).count() == 1
    }

    /// How many corners more a mesh takes.
    fn corners(&self, g: usize) -> usize {
        let kept = if self.geoms.iter().any(|o| o.0 == g && BODY.contains(&o.1)) { self.kept } else { 0 };
        (ms::MAX_VERTICES - kept).saturating_sub(self.meshes[&g].pos.len())
    }

    /// Where a part with the finish `look` that follows `bone` goes: the finish's own mesh, or when that can't follow
    /// the bone or is full another of its shader, with the finish's colours and UVs to copy there. None: no mesh can
    /// follow the bone. The bool: there is no room for `need` (corners, triangles) in one mesh. What is `inside` goes into the inside's
    /// meshes and the rest into the outside's, while there is one with the finish (`sides`).
    fn room(&mut self, look: Look, bone: Option<u16>, lamp: bool, need: (usize, usize), inside: bool) -> Option<(Look, Vec<(usize, u8, Vec<u8>)>, bool)> {
        let free = |g: usize| (self.corners(g), ms::MAX_TRIANGLES.saturating_sub(self.meshes[&g].idx.len() / 3));
        let fits = |g: usize| free(g).0 >= need.0 && free(g).1 >= need.1;
        let at_home = |g: usize| self.sides.get(&g).is_none_or(|s| *s == inside);
        if holds(&self.meshes[&look.geometry], bone) && fits(look.geometry) && at_home(look.geometry) {
            return Some((look, Vec::new(), false));
        }
        let shader = self.geoms.iter().find(|g| g.0 == look.geometry).map(|g| g.1);
        let roomy = |g: usize| free(g).0.min(3 * free(g).1);
        // a material with a picture of its own would colour what comes: the same pictures first (shade sheet too, as the
        // UVs are copied), then none
        // what comes after the body's own meshes are full gets one the old body left empty, with the body's material
        let own = self.skins.get(&look.geometry);
        let vacant: HashSet<usize> = self.geoms.iter().map(|g| g.0).filter(|&g| fits(g) && self.skins.get(&g) != own && self.vacant(g, look.geometry)).collect();
        let painted = look.surface.or_else(|| colours_of(&self.meshes[&look.geometry], look.vertex).map(|c| c[3])).is_some_and(|id| id <= 5 || is_panel(id));
        let alike = |g: usize| match self.skins.get(&self.dress(g)) {
            s if s == own => 5,
            _ if vacant.contains(&g) => 4,
            _ if self.whites.contains(&self.dress(g)) => 1,
            Some(s) if own.is_some_and(|o| (o.0, o.1) == (s.0, s.1)) => 3,
            _ => 2 * self.bare(self.dress(g)) as u8,
        };
        // what is outside stays out of the cabin's meshes while there is room elsewhere
        let outside = self.meshes[&look.geometry].uv_at(look.vertex, 29).is_none_or(|uv| uv[0] >= 0.0);
        let usable = |g: usize| fits(g) || roomy(g) >= 3000;
        // the finish itself, on the side it belongs to
        let good = |g: usize| if usable(g) && alike(g) >= 4 { 1 + at_home(g) as u8 } else { 0 };
        let skin = |g: usize| if !usable(g) { 0 } else { alike(g) + if outside && self.cabins.contains(&g) { 1 } else { 10 } };
        let g = self
            .geoms
            .iter()
            .filter(|g| (!lamp || g.1 == LAMP_GLASS) && holds(&self.meshes[&g.0], bone) && !self.meshes[&g.0].pos.is_empty())
            // a mesh of another shader only for a bone that none of the finish's can follow; paint where the stock paint has a place
            .max_by_key(|g| (Some(g.1) == shader, BODY.contains(&g.1), !painted || vacant.contains(&g.0) || self.paint.contains_key(&self.dress(g.0)), good(g.0), skin(g.0), fits(g.0), fits(g.0) && g.0 == look.geometry, roomy(g.0)))?;
        if g.0 == look.geometry {
            return Some((look, Vec::new(), !fits(g.0)));
        }
        let (g, split) = (*g, !fits(g.0));
        if vacant.contains(&g.0) {
            self.dressed.insert(g.0, look.geometry);
        }
        // the UVs lie on the shader's own pictures
        let slots: &[usize] = if Some(g.1) == shader { &[24, 25, 28, 29] } else { &[24, 25] };
        let dress = self.meshes[&look.geometry].streams.iter().filter(|s| slots.contains(&s.slot)).map(|s| (s.slot, s.format, s.data[s.size * look.vertex..s.size * (look.vertex + 1)].to_vec())).collect();
        let m = &self.meshes[&g.0];
        let vertex = colours_of(&self.meshes[&look.geometry], look.vertex).and_then(|c| (0..m.pos.len()).find(|&v| colours_of(m, v) == Some(c))).unwrap_or(0);
        Some((Look { geometry: g.0, vertex, surface: look.surface.filter(|_| BODY.contains(&g.1)) }, dress, split))
    }

    /// The bone what is put on `name` goes on: the farthest model has its body on the chassis, not on the body shell.
    fn bone_for(&self, name: Option<&String>) -> Option<u16> {
        let x = self.x;
        let bone = name.and_then(|n| (0..x.bones.len() as u16).find(|&i| x.bone_name(Some(i)).eq_ignore_ascii_case(n)));
        bone.map(|b| std::iter::successors(Some(b as usize), |&b| x.bones[b].parent).take(x.bones.len()).map(|b| b as u16).find(|&b| !self.idle.contains(&x.bone_name(Some(b)))).unwrap_or(b))
    }

    /// A whole new body as one closed skin (shell.rs), by the edit and the part each piece of it is made of; none where it is no whole
    /// one, or has a livery's picture, which lies by its own parts.
    fn one_skin(&self, edits: &[Edit], known: &[Known], sources: &Sources, want: usize) -> Result<Option<HashMap<(usize, usize), Piece>>> {
        let adds = || edits.iter().flat_map(|e| &e.add);
        if !adds().any(|a| a.whole) || adds().any(|a| a.look.as_deref() == Some(LIVERY)) {
            return Ok(None);
        }
        let mut soup = shell::Soup::default();
        // what is of one finish and moves as one is one thing, whatever parts it came in
        let mut labels: Vec<((Option<String>, Option<u16>, Option<String>), (usize, usize))> = Vec::new();
        for (k, (e, known)) in edits.iter().zip(known).enumerate() {
            for (i, (a, (look, _))) in e.add.iter().zip(&known.looks).enumerate() {
                if !in_skin(a, look.as_ref()) {
                    continue;
                }
                let name = a.bone.as_ref().or(e.bones.first());
                let lamp = a.look.as_deref().and_then(lens_tint).and(name).map(|n| n.to_ascii_lowercase());
                let key = (a.look.clone(), self.bone_for(name), lamp);
                let label = labels.iter().position(|l| l.0 == key).unwrap_or_else(|| {
                    labels.push((key, (k, i)));
                    labels.len() - 1
                }) as u16;
                let t = to_model(&matrix(&a.matrix)?);
                let (nm, _) = cc::normal_matrix(&t);
                for p in &sources[&(a.from.clone(), a.from_bones.clone())] {
                    if p.nrm.len() != p.pos.len() {
                        return Ok(None);
                    }
                    let from = soup.pos.len() as u32;
                    soup.pos.extend(p.pos.iter().map(|&v| cc::apply(&t, v)));
                    soup.nrm.extend(p.nrm.iter().map(|&n| ms::unit(std::array::from_fn(|r| ms::dot(nm[r], n)))));
                    soup.idx.extend(p.idx.iter().map(|i| from + i));
                    soup.label.extend(std::iter::repeat_n(label, p.idx.len() / 3));
                }
            }
        }
        let skins = shell::round(&soup, want.clamp(3000, 6000));
        if skins.is_empty() {
            return Ok(None);
        }
        let mut out = HashMap::new();
        for s in skins {
            let (k, i) = labels[s.label as usize].1;
            let a = &edits[k].add[i];
            // back to the part's own place, where the rest of the way is the same as a part's
            let t = to_model(&matrix(&a.matrix)?);
            let back = inverse(&t);
            let nrm = s.nrm.iter().map(|n| ms::unit(std::array::from_fn(|r| (0..3).map(|c| t[r][c] * n[c]).sum()))).collect();
            let pos = s.pos.iter().map(|&p| cc::apply(&back, p)).collect();
            let mirrored = cc::normal_matrix(&t).1 < 0.0;
            let idx = if mirrored { s.idx.chunks_exact(3).flat_map(|t| [t[0], t[2], t[1]]).collect() } else { s.idx };
            out.insert((k, i), Piece { pos, nrm, uv: None, idx, shader: None, colours: None, name: "the far body".into(), picture: None, more: None });
        }
        Ok(Some(out))
    }

    #[allow(clippy::too_many_arguments)]
    fn add(&mut self, e: &Edit, a: &Add, look: Option<Look>, glass: (Option<u8>, u8), parts: &[Piece], near: Option<usize>, count: usize, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let total: usize = parts.iter().map(|p| p.idx.len() / 3).sum();
        // what it may have here: as much as it comes with up close; farther off the stock piece's share, or a
        // sixteenth where there was none
        let share = match near {
            _ if self.nearest => 1.0,
            _ if a.whole => self.left,
            Some(n) if n > 0 && count > 0 => (count as f32 / n as f32).min(1.0),
            Some(n) if n > 0 => return Ok(()), // the game leaves the piece out of this level
            _ => 0.06,
        };
        let most = if a.whole { WHOLE } else { 60_000 };
        let budget = if self.nearest { (most.min((total as f32 * self.fit) as usize) as f32 * self.ease) as usize } else { ((total.min(if a.whole { WHOLE } else { 40_000 }) as f32 * share * self.ease) as usize).clamp(60, if a.whole { WHOLE / 2 } else { 8_000 }) };
        let budget = if self.ready { ((total as f32 * self.ease) as usize).max(1) } else { budget };
        if a.look.as_deref() == Some(dials::GAUGES) {
            return self.gauges(a, parts, r);
        }
        if a.look.as_deref() == Some(LIVERY) {
            return self.print(e, a, parts, budget, total, r);
        }
        let tint = a.look.as_deref().and_then(lens_tint);
        if tint.is_some() && look.is_none() {
            let note = format!("level {}: the vehicle has no lamp glass at this distance", self.level);
            // farther models have none, which isn't worth telling
            if self.nearest && !r.notes.contains(&note) {
                r.notes.push(note);
            }
            return Ok(());
        }
        let Some(look) = look else { return Ok(()) };
        let name = a.bone.as_ref().or(e.bones.first());
        let bone = self.bone_for(name);
        let t = to_model(&matrix(&a.matrix)?);
        let (nm, det) = cc::normal_matrix(&t);
        ensure!(det.abs() > 1e-18, "a part can't be scaled to nothing");
        // what shines only does on its own lamp
        let shines = a.look.as_deref() == Some(glow::LOOK);
        if shines && !bone.is_some_and(|b| name.is_some_and(|n| x.bone_name(Some(b)).eq_ignore_ascii_case(n))) {
            return Ok(());
        }
        for p in parts {
            // a part of a vehicle goes where its own shader is, when asked to keep its finish
            let own = (a.own_look && p.colours.is_some())
                .then(|| self.geoms.iter().filter(|g| Some(g.1) == p.shader && holds(&self.meshes[&g.0], bone)).max_by_key(|g| self.meshes[&g.0].idx.len()))
                .flatten()
                .map(|g| Look { geometry: g.0, vertex: 0, surface: None });
            let look = own.unwrap_or(look);
            // as light as its share of the budget asks for, then into as many meshes as it takes
            let want = if self.nearest && a.by_hand { p.idx.len() / 3 } else { (budget * (p.idx.len() / 3) / total.max(1)).max(12) };
            let (pos, mut left) = lighten(p, want, usize::MAX, usize::MAX);
            // what was thinned keeps a shading that fits what is left of it
            let nrm = kept_normals(p, &pos, &left);
            // the game draws the farther levels into its shadows, and what stands out over the near one shades it
            let under = if self.casts && !self.ready { tuck(p, &pos, &left, &nrm, TUCK / det.abs().cbrt()) } else { HashMap::new() };
            let spot = |v: usize| under.get(&v).copied().unwrap_or(p.pos[v]);
            // laid out as the stock car is; its glass goes by its windows, each in one piece
            let dressed = self.geoms.iter().find(|g| g.0 == look.geometry).map(|g| g.1);
            let (pos, ways): (Vec<usize>, Vec<Laid>) = {
                let at: Vec<_> = pos.iter().map(|&v| cc::apply(&t, spot(v))).collect();
                let normals: Vec<_> = pos.iter().map(|&v| ms::unit(std::array::from_fn(|r| ms::dot(nm[r], nrm[v])))).collect();
                if dressed == Some(GLASS) {
                    let (of, _) = pieces(&at, &left);
                    let mut way: HashMap<usize, [f32; 3]> = HashMap::new();
                    for t in left.chunks_exact(3) {
                        let n = across(&at, t);
                        let on = normals[t[0] as usize];
                        let n = if ms::dot(n, on) < 0.0 { n.map(|c| -c) } else { n };
                        let sum = way.entry(of[t[0] as usize]).or_default();
                        *sum = std::array::from_fn(|k| sum[k] + n[k]);
                    }
                    let ways = of.iter().map(|o| (facing(way.get(o).copied().unwrap_or([0.0, 0.0, 1.0])), [0; 2], false)).collect();
                    (pos, ways)
                } else {
                    let laid = lay(dressed.and_then(|s| self.wear.0.get(&s)), &self.wear.1, &at, &normals, &left);
                    let all = part_ways(&mut left, &laid);
                    (all.iter().map(|c| pos[c.0 as usize]).collect(), all.iter().map(|c| c.1).collect())
                }
            };
            self.asked += pos.len();
            // a finish of the cabin's is in the cabin wherever the part is; those of both are where the part is
            let cabin = self.meshes[&look.geometry].uv_at(look.vertex, 29).is_some_and(|uv| uv[0] < 0.0);
            // paint (00 to 05) is the outside's, on the insides of its panels too
            let paint = look.surface.or_else(|| colours_of(&self.meshes[&look.geometry], look.vertex).map(|c| c[3])).is_some_and(|id| id <= 5);
            let indoors = |t: &[u32]| cabin || ways[t[0] as usize].2 && !paint;
            let (inner, outer): (Vec<&[u32]>, Vec<&[u32]>) = left.chunks_exact(3).partition(|t| !self.sides.is_empty() && indoors(t));
            for (inside, mut left) in [(false, outer.concat()), (true, inner.concat())] {
            while !left.is_empty() {
                let need = (left.iter().collect::<HashSet<_>>().len(), left.len() / 3);
                let room = if shines { Some((look, Vec::new(), false)) } else { self.room(look, bone, tint.is_some(), need, inside) };
                let Some((to, dress, split)) = room else {
                    r.notes.push(format!("level {}: no mesh that can follow {}", self.level, name.map_or("the body", |n| n.as_str())));
                    break;
                };
                // a lamp's glass: the tint asked for, and the lamp's own number and shade where it has glass to tell them
                let lens = tint.map(|tint| (tint, glass.0.unwrap_or_else(|| lens_kind(name.map_or("", |n| n))), lens_shade(tint, glass.1)));
                let shader = self.geoms.iter().find(|g| g.0 == to.geometry).map(|g| g.1);
                let body = shader.is_some_and(|s| BODY.contains(&s));
                let worn = shader.and_then(|s| self.wear.0.get(&s));
                let flats = dressed.filter(|&s| s != GLASS).and_then(|s| self.wear.0.get(&s)).map(|s| &s.flats);
                let material = self.dress(to.geometry);
                let corners = self.corners(to.geometry);
                // paint in the cabin's mesh isn't drawn from beside the car: the car has to be lighter, so that the outside's have room
                let crowded = !inside && !shines && paint && self.sides.get(&to.geometry) == Some(&true)
                    && self.geoms.iter().any(|g| Some(g.1) == shader && self.sides.get(&g.0) == Some(&false) && holds(&self.meshes[&g.0], bone) && !self.meshes[&g.0].pos.is_empty());
                let m = self.meshes.get_mut(&to.geometry).unwrap();
                let (used, idx, rest) = fill(&left, corners, ms::MAX_TRIANGLES.saturating_sub(m.idx.len() / 3));
                if crowded {
                    self.short += used.len();
                }
                // a few corners' room isn't worth a split, and then nothing is left
                if idx.is_empty() || split && used.len() < 200 {
                    self.short += need.0;
                    r.notes.push(format!("level {}: no room left for {}", self.level, plain(&p.name)));
                    break;
                }
                left = rest;
                let from = m.pos.len();
                let plain = self.plain.get(&material).filter(|_| body);
                // paint and its panels where the stock paint points
                let painted = self.paint.get(&material).filter(|_| body);
                // the wear (UV sets 30 and 31: mud and dirt on paint, rain spots and the wipers' sweep on glass) lies on the part
                // as it does on the stock surface it covers, so it is where the game draws it on this car; off it, none on paint
                let worn_at = |i: u32, only: Option<u8>| {
                    let v = pos[i as usize];
                    worn.and_then(|s| s.at(cc::apply(&t, p.pos[v]), ms::unit(std::array::from_fn(|r| ms::dot(nm[r], nrm[v]))), only))
                };
                let mut wear: Vec<_> = if shader == Some(GLASS) { used.par_iter().map(|&i| worn_at(i, None)).collect() } else { vec![None; used.len()] };
                // each window is one of the car's own, or it would show another's stickers, or none
                let panes = if let (Some(s), true, None) = (worn, shader == Some(GLASS), lens) {
                    let at: Vec<_> = used.iter().map(|&i| cc::apply(&t, p.pos[pos[i as usize]])).collect();
                    let panes = s.windows(&at, &idx, &wear.iter().map(|w| w.map(|w| w.1)).collect::<Vec<_>>());
                    wear.par_iter_mut().zip(&panes).zip(&used).for_each(|((w, pane), &i)| {
                        if w.is_some_and(|w| w.1 != pane.0) {
                            *w = worn_at(i, Some(pane.0)).or(*w);
                        }
                    });
                    panes.into_iter().map(Some).collect()
                } else {
                    vec![None; used.len()]
                };
                for ((i, wear), pane) in used.iter().map(|&i| i as usize).zip(wear).zip(panes) {
                    let (v, way) = (pos[i], ways[i]);
                    let place = cc::apply(&t, spot(v));
                    let at = m.push_copy(to.vertex, place) as usize;
                    for (slot, format, bytes) in &dress {
                        if let Some(s) = m.streams.iter_mut().find(|s| s.slot == *slot && s.format == *format && s.size == bytes.len()) {
                            s.data[bytes.len() * at..bytes.len() * (at + 1)].copy_from_slice(bytes);
                        }
                    }
                    for (slot, bytes) in to.surface.map(surface_bytes).into_iter().flatten() {
                        if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                            s.data[4 * at..4 * at + 4].copy_from_slice(&bytes);
                        }
                    }
                    if self.clean && lens.is_none() && !shines {
                        for slot in [24, 25] {
                            if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                                let c: &mut [u8; 4] = (&mut s.data[4 * at..4 * at + 4]).try_into().unwrap();
                                if slot == 24 && is_panel(c[3]) {
                                    c[3] = 0;
                                }
                                if body {
                                    unmarked(slot, c);
                                }
                            }
                        }
                    }
                    let normal = ms::unit(std::array::from_fn(|r| ms::dot(nm[r], nrm[v])));
                    m.set_normal(at, normal);
                    // a file's UVs are for its own pictures, which the car doesn't have: its part keeps the one place on the
                    // car's textures that the finish was taken from, so it is plain
                    if let (Some(uv), Some(_)) = (&p.uv, &p.colours) {
                        m.set_uv(at, uv[v], 28..=28);
                    } else if let Some(&place) = painted.filter(|_| colours_of(m, at).is_some_and(|c| c[3] <= 5 || is_panel(c[3]))).or(plain) {
                        m.set_uv(at, place, 28..=28);
                    }
                    m.set_uv(at, grain(place, way.0, cabin || way.2 && !paint, GRAIN), 29..=29);
                    if let Some((tint, kind, shade)) = lens {
                        m.set_uv(at, LENS_SPOT, 28..=28);
                        for (slot, bytes) in [(24, [0x3f, 0xff, kind, 0xff]), (25, [tint, 0, 0, shade])] {
                            if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                                s.data[4 * at..4 * at + 4].copy_from_slice(&bytes);
                            }
                        }
                    }
                    if shines {
                        m.set_uv(at, p.uv.as_ref().map_or_else(|| glow::spot(name.map_or("", |n| n)), |uv| uv[v]), 28..=28);
                        let [red, green, blue] = a.face_tint.unwrap_or([255; 3]);
                        for (slot, bytes) in [(24, [red, green, blue, 255]), (25, [0xff, 0, 15, 15])] {
                            if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                                s.data[4 * at..4 * at + 4].copy_from_slice(&bytes);
                            }
                        }
                    }
                    if let (Some((pane, _)), Some(s)) = (pane, m.streams.iter_mut().find(|s| s.slot == 24 && s.size == 4)) {
                        s.data[4 * at] = pane;
                    }
                    if let Some(([u30, u31], _)) = wear {
                        m.set_uv(at, u30, 30..=30);
                        m.set_uv(at, u31, 31..=31);
                    } else if shader != Some(GLASS) && (body || flats.is_some()) {
                        for set in 0..2 {
                            let flat = flats.filter(|_| !self.clean).and_then(|f| f[set].get((way.1[set] as usize).wrapping_sub(1)));
                            m.set_uv(at, flat.map_or(NO_PATTERN, |f| f.map(|g| ms::dot([g[0], g[1], g[2]], place) + g[3])), 30 + set..=30 + set);
                        }
                    }
                    if let Some((_, Some(place))) = pane {
                        m.set_uv(at, place, 31..=31);
                    }
                    if let (true, Some(c)) = (own.is_some(), &p.colours) {
                        let more = p.more.iter().flat_map(|m| MORE.iter().zip(&m[v])).map(|(&slot, c)| (slot, &c[..]));
                        for (slot, c) in [(24, &c[v][..4]), (25, &c[v][4..])].into_iter().chain(more) {
                            if let Some(s) = m.streams.iter_mut().find(|s| s.slot == slot && s.size == 4) {
                                s.data[4 * at..4 * at + 4].copy_from_slice(c);
                            }
                        }
                    }
                    if let (Some(b), None) = (bone, m.follows) {
                        ensure!(m.tie(at, b), "bone {b} is past what the mesh can name");
                    }
                    if let Some(b) = bone.or_else(|| m.bone(at)) {
                        m.bind(at, b);
                    }
                }
                for t in idx.chunks_exact(3) {
                    let t = if det < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                    m.idx.extend(t.map(|i| i + from as u32));
                }
                let end = m.pos.len();
                m.remake_tangents(from..end);
                r.added += idx.len() / 3;
                self.changed.insert(to.geometry);
            }
            }
        }
        Ok(())
    }

    /// Puts a livery part on: into a geometry of the stickers' shader that can follow its bone, at its own UVs on the
    /// livery picture, a little out from the surface it lies on (as livery.rs). A level without that shader has none.
    fn print(&mut self, e: &Edit, a: &Add, parts: &[Piece], budget: usize, total: usize, r: &mut EntryDone) -> Result<()> {
        let x = self.x;
        let name = a.bone.as_ref().or(e.bones.first());
        let bone = name.and_then(|n| (0..x.bones.len() as u16).find(|&i| x.bone_name(Some(i)).eq_ignore_ascii_case(n)));
        let bone = bone.map(|b| std::iter::successors(Some(b as usize), |&b| x.bones[b].parent).take(x.bones.len()).map(|b| b as u16).find(|&b| !self.idle.contains(&x.bone_name(Some(b)))).unwrap_or(b));
        let chassis = (0..x.bones.len()).find(|&b| x.bone_name(Some(b as u16)) == "chassis").map(|b| b as u16);
        let t = to_model(&matrix(&a.matrix)?);
        let (nm, det) = cc::normal_matrix(&t);
        ensure!(det.abs() > 1e-18, "a part can't be scaled to nothing");
        let lift = if self.nearest { 0.004 } else { 0.012 };
        for p in parts {
            let Some(uv) = &p.uv else {
                r.notes.push(format!("level {}: {} has no UVs for the livery", self.level, plain(&p.name)));
                continue;
            };
            // a sticker geometry with room: one whose vertices name their bones (a door's livery opens with the door)
            let need = p.pos.len().min(60_000);
            let free = |m: &Mesh| ms::MAX_VERTICES.saturating_sub(m.pos.len());
            let named = |m: &Mesh| m.follows.is_none() && m.stream(20).is_some_and(|s| matches!(s.size, 1 | 2 | 4 | 8 | 16));
            let Some(g) = self
                .geoms
                .iter()
                .filter(|g| g.1 == crate::livery::DECAL && !self.meshes[&g.0].pos.is_empty())
                .max_by_key(|g| {
                    let m = &self.meshes[&g.0];
                    (free(m) >= need.min(1000), m.follows.is_none_or(|f| Some(f) == bone), named(m), free(m))
                })
                .map(|g| g.0)
            else {
                let note = format!("level {}: no geometry of the stickers' shader: no livery or badges at this distance", self.level);
                if self.nearest && !r.notes.contains(&note) {
                    r.notes.push(note);
                }
                return Ok(());
            };
            let level = self.level;
            let m = self.meshes.get_mut(&g).unwrap();
            self.stickers.entry(g).or_insert((level, m.pos.len()));
            let want = if self.nearest && a.by_hand { p.idx.len() / 3 } else { (budget * (p.idx.len() / 3) / total.max(1)).max(12) };
            self.asked += need;
            let room = free(m).min(60_000);
            let (pos, idx) = lighten(p, want, room, ms::MAX_TRIANGLES.saturating_sub(m.idx.len() / 3));
            let nrm = kept_normals(p, &pos, &idx);
            if idx.is_empty() {
                self.short += need;
                r.notes.push(format!("level {level}: no room left for {}", plain(&p.name)));
                continue;
            }
            let from = m.pos.len();
            for &v in &pos {
                let normal = ms::unit(std::array::from_fn(|r| ms::dot(nm[r], nrm[v])));
                let place: [f32; 3] = std::array::from_fn(|k| cc::apply(&t, p.pos[v])[k] + normal[k] * lift);
                let at = m.push_copy(0, place) as usize;
                m.set_normal(at, normal);
                m.set_uv(at, uv[v], 28..=29);
                if let Some(b) = bone {
                    if m.follows.is_none() && !m.tie(at, b) {
                        // a bone past what the mesh's numbers hold: numbered to the chassis, still bound to its own
                        ensure!(chassis.is_some_and(|c| m.tie(at, c)), "bone {b} is past what the stickers' mesh can name");
                    }
                    m.bind(at, b);
                }
            }
            for t in idx.chunks_exact(3) {
                let t = if det < 0.0 { [t[0], t[2], t[1]] } else { [t[0], t[1], t[2]] };
                m.idx.extend(t.map(|i| i + from as u32));
            }
            let end = m.pos.len();
            m.remake_tangents(from..end);
            r.added += idx.len() / 3;
            r.livery += idx.len() / 3;
            self.changed.insert(g);
        }
        Ok(())
    }

    /// Whether a geometry's material has no picture of its own to colour or bump what is put into it.
    fn bare(&self, g: usize) -> bool {
        self.skins.get(&g).is_none_or(|s| matches!(s.0, 0 | NO_PICTURE | WHITE) && (s.1 == 0 || BUMPS.contains(&s.1)))
    }

    /// The geometry with most triangles of surface `id` (the last byte of stream 24), and a vertex of it, on the side most of it is: paint is
    /// outside wherever there is some there. What is made like a place in the cabin can be gone from 25 m away: a Corvette's doors, bonnet and
    /// wings on the Thrax were (seen in the game, 2026-12-29). `bare`: of those only.
    fn surface(&self, id: u8, bare: bool) -> Option<Look> {
        let mut best: Option<((bool, usize), Look)> = None;
        for (b, shader) in self.geoms.iter().filter(|g| !bare || self.bare(g.0)) {
            let m = &self.meshes[b];
            let of = |t: &&[u32]| colours_of(m, t[0] as usize).is_some_and(|c| c[3] == id);
            let n = m.idx.chunks_exact(3).filter(of).count();
            // the same number also lies on lamps' insides, which another shader draws
            let n = (BODY.contains(shader), n);
            if n.1 > 0 && best.is_none_or(|x| n > x.0) {
                let cabin = |t: &&[u32]| m.uv_at(t[0] as usize, 29).is_some_and(|uv| uv[0] < 0.0);
                let inside = m.idx.chunks_exact(3).filter(of).filter(cabin).count();
                let inside = if id <= 5 { inside == n.1 } else { 2 * inside > n.1 };
                let vertex = m.idx.chunks_exact(3).filter(of).find(|t| cabin(t) == inside).unwrap()[0] as usize;
                best = Some((n, Look { geometry: *b, vertex, surface: None }));
            }
        }
        best.map(|x| x.1)
    }

    /// A place for a surface nothing here has: the body shader's largest geometry, of the bare ones.
    fn new_surface(&self, id: u8) -> Option<Look> {
        let g = self.geoms.iter().filter(|g| g.1 == BODY[0] && self.bare(g.0) && !self.meshes[&g.0].idx.is_empty()).max_by_key(|g| (self.skins.get(&g.0).is_none_or(|s| s.1 == BUMPS[0]), self.meshes[&g.0].idx.len()))?;
        Some(Look { geometry: g.0, vertex: self.meshes[&g.0].idx[0] as usize, surface: Some(id) })
    }

    /// The geometry with most triangles of the bones `is`, and a vertex there with the finish most of them have.
    fn look(&self, is: impl Fn(Option<u16>) -> bool) -> Option<Look> {
        self.look_in(is, |_| true)
    }

    /// The finish of a window: its glass, not the seal or the trim around it, which can be more triangles (the '72 Tulip's windscreen:
    /// a CT5-V on it had none, 2027-01-01).
    fn window(&self, is: impl Fn(Option<u16>) -> bool) -> Option<Look> {
        self.look_in(&is, |s| s == GLASS).or_else(|| self.look_in(|_| true, |s| s == GLASS)).or_else(|| self.look(&is))
    }

    fn look_in(&self, is: impl Fn(Option<u16>) -> bool, shader: impl Fn(u32) -> bool) -> Option<Look> {
        let mut best: Option<(usize, Look)> = None;
        for (b, _) in self.geoms.iter().filter(|g| shader(g.1)) {
            let m = &self.meshes[b];
            let mut finishes: HashMap<[u8; 4], (usize, usize)> = HashMap::new();
            let mut n = 0;
            for t in m.idx.chunks_exact(3).filter(|t| is(m.triangle_bone(t))) {
                n += 1;
                finishes.entry(colours_of(m, t[0] as usize).unwrap_or_default()).or_insert((0, t[0] as usize)).0 += 1;
            }
            let Some(&(_, vertex)) = finishes.values().max_by_key(|f| (f.0, std::cmp::Reverse(f.1))) else { continue };
            if best.is_none_or(|x| n > x.0) {
                best = Some((n, Look { geometry: *b, vertex, surface: None }));
            }
        }
        best.map(|x| x.1)
    }

    /// Lamp glass to copy a new lamp's from: of the lamp `on` where it has some, else the vehicle's largest.
    fn lens(&self, on: impl Fn(Option<u16>) -> bool) -> Option<Look> {
        self.geoms
            .iter()
            .filter(|g| g.1 == LAMP_GLASS && !self.meshes[&g.0].idx.is_empty())
            .map(|g| {
                let m = &self.meshes[&g.0];
                let own: Vec<usize> = m.idx.chunks_exact(3).filter(|t| on(m.triangle_bone(t))).map(|t| t[0] as usize).collect();
                (own.len(), m.idx.len(), Look { geometry: g.0, vertex: own.first().copied().unwrap_or(m.idx[0] as usize), surface: None })
            })
            .max_by_key(|x| (x.0, x.1))
            .map(|x| x.2)
    }

    /// What the stock glass of these bones has in stream 24's third byte (most of it), and the middle of what it has in
    /// stream 25's last (0 to 255 over a lens; what it does isn't known).
    fn lens_of(&self, on: &HashSet<u16>) -> (Option<u8>, u8) {
        let (mut kinds, mut shades): (BTreeMap<u8, usize>, Vec<u8>) = Default::default();
        for (g, _) in self.geoms.iter().filter(|g| g.1 == LAMP_GLASS) {
            let m = &self.meshes[g];
            let Some(shade) = m.stream(25).filter(|s| s.size == 4) else { continue };
            for t in m.idx.chunks_exact(3).filter(|t| m.triangle_bone(t).is_some_and(|b| on.contains(&b))) {
                let v = t[0] as usize;
                *kinds.entry(colours_of(m, v).unwrap_or_default()[2]).or_default() += 1;
                shades.push(shade.data[4 * v + 3]);
            }
        }
        shades.sort_unstable();
        (kinds.into_iter().max_by_key(|k| k.1).map(|k| k.0), shades.get(shades.len() / 2).copied().unwrap_or(0))
    }

    /// The finish of the middle of a window: towards its edges the glass is printed black or with dots, and a new
    /// window would be all of that.
    fn pane(&self, look: Look, is: impl Fn(Option<u16>) -> bool) -> Look {
        let m = &self.meshes[&look.geometry];
        let vs: Vec<usize> = m.idx.chunks_exact(3).filter(|t| is(m.triangle_bone(t))).flatten().map(|&v| v as usize).collect();
        let edge = |pick: fn(f32, f32) -> f32, from: f32| -> [f32; 3] { std::array::from_fn(|k| vs.iter().fold(from, |a, &v| pick(a, m.pos[v][k]))) };
        let (lo, hi) = (edge(f32::min, f32::MAX), edge(f32::max, f32::MIN));
        // as a share of the window's size each way, so that a wide one counts its height as much
        let off = |v: usize| (0..3).map(|k| ((2.0 * m.pos[v][k] - lo[k] - hi[k]) / (hi[k] - lo[k]).max(0.15)).powi(2)).sum::<f32>();
        Look { vertex: vs.iter().copied().min_by(|&a, &b| off(a).total_cmp(&off(b))).unwrap_or(look.vertex), ..look }
    }
}

/// A place on the livery picture that is clear (no alpha) in a square of a 32nd of its size, the stock stickers of
/// its shader are moved onto, as UV. A picture with none gets one cleared in its bottom right corner.
fn clear_spot(picture: &mut image::RgbaImage, notes: &mut Vec<String>) -> [f32; 2] {
    let (w, h) = picture.dimensions();
    let cell = (w / 32).max(4);
    let clear = |x0: u32, y0: u32| (y0..y0 + cell).all(|y| (x0..x0 + cell).all(|x| picture.get_pixel(x, y)[3] < 8));
    for y0 in (0..h.saturating_sub(cell) + 1).step_by(cell as usize).rev() {
        for x0 in (0..w.saturating_sub(cell) + 1).step_by(cell as usize).rev() {
            if clear(x0, y0) {
                return [(x0 as f32 + cell as f32 / 2.0) / w as f32, (y0 as f32 + cell as f32 / 2.0) / h as f32];
            }
        }
    }
    let (x0, y0) = (w - cell, h - cell);
    for y in y0..h {
        for x in x0..w {
            picture.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
        }
    }
    notes.push(format!("the livery picture has no clear place: {cell} x {cell} pixels of its bottom right corner were cleared"));
    [(x0 as f32 + cell as f32 / 2.0) / w as f32, (y0 as f32 + cell as f32 / 2.0) / h as f32]
}

/// A piece's name once: a glTF's is `material | texture | node | mesh`, often the same word over and over.
fn plain(name: &str) -> String {
    let mut words: Vec<&str> = Vec::new();
    for w in name.split('|').map(str::trim).filter(|w| !w.is_empty()) {
        if !words.contains(&w) {
            words.push(w);
        }
    }
    words.join(", ")
}

/// Whether a geometry is of the inside: up close a vehicle's meshes come in three lists, what is seen through, the outside, and the
/// cabin with what is under the body. The game goes by the list and not by what is in it: paint in the last was lit as if it were
/// indoors, with dark patches (0.7.0: a Wraith's bonnet and doors, all of a Supra), and a cabin's meshes aren't always drawn (`cabins`).
/// Of what is seen through, and of a model in other lists, nothing is said.
fn sides(x: &Model, level: usize) -> HashMap<usize, bool> {
    sides_of(&x.l.models.iter().filter(|(l, m)| *l == level && m.drawable == 0).map(|(_, m)| &m.geoms[..]).collect::<Vec<_>>())
}

fn sides_of(lists: &[&[usize]]) -> HashMap<usize, bool> {
    let [_, outside, inside] = lists[..] else { return HashMap::new() };
    outside.iter().map(|&g| (g, false)).chain(inside.iter().map(|&g| (g, true))).collect()
}

/// The geometries that are the cabin (UV set 29 below 0) in more than half of their points. The game leaves these out while there is no
/// looking in through the windscreen or the rear window: a converted Silvia had no right door, mirrors or turbo from the side, whose
/// paint was in the mesh of penumbraff's sun visors (2026-12-22).
fn cabins(geoms: &[(usize, u32)], meshes: &HashMap<usize, Mesh>) -> HashSet<usize> {
    let inside = |m: &Mesh| 2 * (0..m.pos.len()).filter(|&v| m.uv_at(v, 29).is_some_and(|uv| uv[0] < 0.0)).count() > m.pos.len();
    geoms.iter().map(|g| g.0).filter(|g| inside(&meshes[g])).collect()
}

/// Whether the geometry can hold vertices that follow `bone`.
fn holds(m: &Mesh, bone: Option<u16>) -> bool {
    match (bone, m.follows, m.stream(20)) {
        (None, ..) => true,
        (Some(b), Some(f), _) => b == f,
        (Some(b), None, Some(s)) => b < 256 || !matches!(s.size, 1 | 4),
        (Some(_), None, None) => true,
    }
}

pub(crate) fn colours_of(m: &Mesh, v: usize) -> Option<[u8; 4]> {
    let s = m.stream(24).filter(|s| s.size == 4)?;
    s.data.get(4 * v..4 * v + 4)?.try_into().ok()
}

/// As many of the triangles `idx` as go into room for `vertices` and `triangles`: the corners they use, the triangles
/// over those, and the triangles left.
fn fill(idx: &[u32], vertices: usize, triangles: usize) -> (Vec<u32>, Vec<u32>, Vec<u32>) {
    let mut used: Vec<u32> = Vec::new();
    let mut to: HashMap<u32, u32> = HashMap::new();
    let mut out: Vec<u32> = Vec::new();
    for (k, t) in idx.chunks_exact(3).enumerate() {
        let new = t.iter().filter(|v| !to.contains_key(v)).count();
        if k == triangles || used.len() + new > vertices {
            return (used, out, idx[3 * k..].to_vec());
        }
        for &v in t {
            out.push(*to.entry(v).or_insert_with(|| {
                used.push(v);
                used.len() as u32 - 1
            }));
        }
    }
    (used, out, Vec::new())
}

/// The part with at most about `want` triangles, `vertices` vertices and `triangles` triangles: which of its vertices
/// are left, and the triangles over them.
fn lighten(p: &Piece, want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    let badges = badges(p, want.min(triangles) / 10);
    if badges.is_empty() || p.idx.len() / 3 <= want.min(triangles) {
        return lighten_shaded(&p.pos, &p.nrm, &p.idx, want, vertices, triangles);
    }
    // the badges as they are, the rest with what is left
    let (mut own, mut rest) = (Vec::new(), Vec::new());
    for (i, t) in p.idx.chunks_exact(3).enumerate() {
        if badges.contains(&i) { own.extend(t) } else { rest.extend(t) }
    }
    let corners = own.iter().collect::<HashSet<_>>().len();
    let n = own.len() / 3;
    let (mut keep, mut idx) = lighten_shaded(&p.pos, &p.nrm, &rest, want.saturating_sub(n), vertices.saturating_sub(corners), triangles.saturating_sub(n));
    if idx.is_empty() {
        return lighten_shaded(&p.pos, &p.nrm, &p.idx, want, vertices, triangles);
    }
    let mut to: HashMap<u32, u32> = HashMap::new();
    for v in own {
        idx.push(*to.entry(v).or_insert_with(|| {
            keep.push(v as usize);
            keep.len() as u32 - 1
        }));
    }
    (keep, idx)
}

/// The triangles of a car's badges and lettering: small flat pieces of fine triangles on its nose or tail, no more than `most` in
/// all, the finest first. Made lighter with the rest, letters lose their strokes long before a panel shows anything.
fn badges(p: &Piece, most: usize) -> HashSet<usize> {
    if most < 60 || p.idx.len() / 3 <= most {
        return HashSet::new();
    }
    let mut all: Vec<(f32, Vec<usize>)> = cc::islands(&p.pos, &p.idx)
        .into_iter()
        .filter(|of| of.len() >= 40 && of.len() <= most)
        .filter_map(|of| {
            let corners = || of.iter().flat_map(|&t| &p.idx[3 * t..3 * t + 3]).map(|&v| &p.pos[v as usize]);
            let b = cc::bbox(corners())?;
            let mut size: [f32; 3] = std::array::from_fn(|k| b.1[k] - b.0[k]);
            let end = (b.0[1] + b.1[1]).abs() / 2.0;
            size.sort_by(f32::total_cmp);
            let area: f32 = of.iter().map(|&t| { let q = [0, 1, 2].map(|k| p.pos[p.idx[3 * t + k] as usize]); let f = ms::cross(std::array::from_fn(|k| q[1][k] - q[0][k]), std::array::from_fn(|k| q[2][k] - q[0][k])); ms::dot(f, f).sqrt() / 2.0 }).sum();
            let fine = area / of.len() as f32;
            (end > 1.2 && size[0] < 0.035 && size[1] < 0.14 && (0.01..0.3).contains(&size[2]) && fine < 2e-5).then_some((fine, of))
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = HashSet::new();
    for (_, of) in all {
        if out.len() + of.len() <= most {
            out.extend(of);
        }
    }
    out
}

/// Whether a part of a whole new body goes into its one skin on the farthest model: what has a place of its own there doesn't.
fn in_skin(a: &Add, look: Option<&Look>) -> bool {
    a.whole && look.is_some() && !a.own_look && ![dials::GAUGES, LIVERY, glow::LOOK].contains(&a.look.as_deref().unwrap_or(""))
}

/// How far a farther level stays under the near one, in metres, and the most a corner goes in for it.
const TUCK: f32 = 0.004;
const TUCK_MOST: f32 = 0.03;

/// Where the corners `keep` of the part made lighter (the triangles `idx` over them) go for it to stay `depth` under what the part was:
/// along their normals `nrm` (one for each of the part's vertices), as far as the triangles they are in stand out. Two shapes made of flat
/// triangles are furthest apart at a corner of one of them, and those of the lighter one lie on the part: so its own corners tell.
fn tuck(p: &Piece, keep: &[usize], idx: &[u32], nrm: &[[f32; 3]], depth: f32) -> HashMap<usize, [f32; 3]> {
    let reach = depth * TUCK_MOST / TUCK;
    let cell = 4.0 * reach;
    let at = |c: [f32; 3]| c.map(|v| (v / cell).floor() as i32);
    let tri = |t: usize| -> [[f32; 3]; 3] { std::array::from_fn(|k| p.pos[keep[idx[3 * t + k] as usize]]) };
    let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
    for t in 0..idx.len() / 3 {
        let b = cc::bbox(tri(t).iter()).unwrap();
        let (lo, hi) = (at(b.0.map(|v| v - reach)), at(b.1.map(|v| v + reach)));
        // a triangle across the whole car would be in too many cells: it is a flat one
        if (0..3).map(|k| (hi[k] - lo[k] + 1) as usize).product::<usize>() > 4096 {
            continue;
        }
        for x in lo[0]..=hi[0] {
            for y in lo[1]..=hi[1] {
                for z in lo[2]..=hi[2] {
                    grid.entry([x, y, z]).or_default().push(t as u32);
                }
            }
        }
    }
    let used: Vec<u32> = p.idx.iter().copied().collect::<HashSet<_>>().into_iter().collect();
    let out: Vec<(u32, f32)> = used
        .par_iter()
        .filter_map(|&v| {
            let (o, n) = (p.pos[v as usize], ms::unit(*nrm.get(v as usize)?));
            // the nearest triangle of the lighter part along the normal, that faces the same way
            let near = grid.get(&at(o))?.iter().filter_map(|&t| {
                let q = tri(t as usize);
                let (a, b): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| q[1][k] - q[0][k]), std::array::from_fn(|k| q[2][k] - q[0][k]));
                let f = ms::cross(a, b);
                let along = ms::dot(f, n);
                if along <= 0.3 * ms::dot(f, f).sqrt() {
                    return None;
                }
                let s: [f32; 3] = std::array::from_fn(|k| o[k] - q[0][k]);
                let far = -ms::dot(f, s) / along;
                let c = ms::cross(s, n);
                let (u, w) = (-ms::dot(b, c) / along, ms::dot(a, c) / along);
                (far.abs() < reach && u >= -0.01 && w >= -0.01 && u + w <= 1.01).then_some((t, far))
            });
            near.min_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
        })
        .collect();
    let mut push = vec![depth; keep.len()];
    for (t, far) in out {
        for &i in &idx[3 * t as usize..3 * t as usize + 3] {
            push[i as usize] = push[i as usize].max(far + depth).min(reach);
        }
    }
    // corners in one place go together, or the shape would tear at its seams
    let place = |v: usize| p.pos[v].map(|c| (c / (0.01 * depth)).round() as i64);
    let mut ways: HashMap<[i64; 3], (f32, [f32; 3])> = HashMap::new();
    for (&v, &d) in keep.iter().zip(&push) {
        let w = ways.entry(place(v)).or_default();
        *w = (w.0.max(d), std::array::from_fn(|k| w.1[k] + nrm.get(v).map_or(0.0, |n| ms::unit(*n)[k])));
    }
    keep.iter()
        .filter_map(|&v| {
            let (d, n) = ways[&place(v)];
            // a sheet's two sides pull it both ways: it stays
            (ms::dot(n, n) > 0.01).then(|| (v, std::array::from_fn(|k| p.pos[v][k] - ms::unit(n)[k] * d)))
        })
        .collect()
}

/// A part's normals with those of the vertices `keep` (and the triangles `idx` over them) as [`thinned_normals`] has them.
fn kept_normals(p: &Piece, keep: &[usize], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut nrm = if p.nrm.len() == p.pos.len() { p.nrm.clone() } else { vec![[0.0; 3]; p.pos.len()] };
    for (&v, n) in keep.iter().zip(thinned_normals(&p.pos, &p.nrm, keep, idx)) {
        nrm[v] = n;
    }
    nrm
}

pub(crate) fn lighten_mesh(pos: &[[f32; 3]], idx: &[u32], want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    thin(pos, None, idx, want, vertices, triangles)
}

/// How much a turn of the normals counts against a change of shape when a mesh is thinned (meshopt's attribute weight).
const NORMAL_WEIGHT: f32 = 0.5;

/// [`lighten_mesh`] for a car's pieces: no further from their shape than it takes to come down to about `want`
/// (meshopt's error limit, from a tenth of a percent of the piece's size up), and weighing how far the normals `nrm`
/// (one a vertex, or none) turn. With no limit, a target out of reach has every corner merged that can be: thinned to
/// a fifth, the curved roof of a Forza BMW's trim was flattened to its edges (1.14 m2 facing up to 0.01) and its
/// headliner showed through it on the middle model; a limit of half a percent kept 1.06 m2 of it.
pub(crate) fn lighten_shaded(pos: &[[f32; 3]], nrm: &[[f32; 3]], idx: &[u32], want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    thin(pos, Some(nrm), idx, want, vertices, triangles)
}

fn thin(pos: &[[f32; 3]], nrm: Option<&[[f32; 3]]>, idx: &[u32], want: usize, vertices: usize, triangles: usize) -> (Vec<usize>, Vec<u32>) {
    use meshopt::SimplifyOptions as O;
    let shade: Option<Vec<f32>> = nrm.filter(|n| !pos.is_empty() && n.len() == pos.len()).map(|n| n.iter().flat_map(|&n| ms::unit(n)).collect());
    let open = vec![false; if shade.is_some() { pos.len() } else { 0 }];
    let simplify = |idx: &[u32], target: usize, opt: O, limit: f32| match &shade {
        Some(a) => meshopt::simplify_with_attributes_and_locks_decoder(idx, pos, a, &[NORMAL_WEIGHT; 3], 12, &open, target, limit, opt, None),
        None => meshopt::simplify_decoder(idx, pos, target, limit, opt, None),
    };
    let free = O::Prune | O::Permissive;
    let careful: &[(O, f32)] = &[(O::None, 0.001), (O::None, 0.005), (free, 0.001), (free, 0.003), (free, 0.01), (free, 0.03), (free, 1.0)];
    let whole: Vec<u32> = idx.chunks_exact(3).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).flatten().copied().collect();
    let mut idx = whole.clone();
    // from what is there: a limit far above it would never come down far enough in the rounds below
    let mut target = want.min(triangles).min(idx.len() / 3);
    let mut gone = false;
    for round in 0..12 {
        if idx.len() / 3 > target {
            let tries: &[(O, f32)] = match (nrm.is_some(), round < 2) {
                (true, true) => careful,
                (false, true) => &[(O::None, 1.0)],
                _ => &[(free, 1.0)],
            };
            let mut less = Vec::new();
            for &(opt, limit) in tries {
                less = simplify(&idx, target * 3, opt, limit);
                if less.len() / 3 <= target + target / 8 {
                    break;
                }
            }
            if less.len() / 3 > target * 2 && round >= 2 {
                less = meshopt::simplify_sloppy_decoder(&less, pos, target * 3, 1.0, None);
            }
            // a part of small loose pieces can lose them all on the way to a few triangles: then it keeps some more
            if less.is_empty() {
                (gone, target) = (true, target * 2);
                continue;
            }
            idx = less;
        }
        let used: HashSet<u32> = idx.iter().copied().collect();
        let fits = used.len() <= vertices && idx.len() / 3 <= triangles;
        if fits && (idx.len() / 3 <= target * 2 || round >= 2) {
            break;
        }
        if !fits && gone {
            return (Vec::new(), Vec::new());
        }
        if !fits {
            target = (target as f32 * (vertices as f32 / used.len().max(1) as f32).min(0.9) * 0.95) as usize;
        }
        if target == 0 {
            return (Vec::new(), Vec::new());
        }
    }
    if let Some(nrm) = nrm.filter(|n| n.len() == pos.len()) {
        unfold(pos, nrm, &whole, &mut idx);
    }
    let mut keep: Vec<usize> = Vec::new();
    let mut to: HashMap<u32, u32> = HashMap::new();
    let idx: Vec<u32> = idx
        .iter()
        .map(|&i| {
            *to.entry(i).or_insert_with(|| {
                keep.push(i as usize);
                (keep.len() - 1) as u32
            })
        })
        .collect();
    if keep.len() > vertices || idx.len() / 3 > triangles { (Vec::new(), Vec::new()) } else { (keep, idx) }
}

/// How much against the normals of all its corners a triangle must face to count as folded over (a cosine).
const FOLDED: f32 = -0.25;

/// Turns the triangles of a thinned mesh `idx` that were folded over: an edge collapsed past its neighbour leaves them facing
/// away from the side their corners were seen from, and the game, which draws one side only, shows a hole there. Corners
/// whose own triangles in the `whole` mesh face against their normal already say nothing. Gives how many it turned.
fn unfold(pos: &[[f32; 3]], nrm: &[[f32; 3]], whole: &[u32], idx: &mut [u32]) -> usize {
    let face = |t: &[u32]| {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| pos[i as usize]);
        ms::cross(std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]))
    };
    let mut told = vec![true; pos.len()];
    for t in whole.chunks_exact(3) {
        let f = face(t);
        for &i in t {
            told[i as usize] &= ms::dot(f, nrm[i as usize]) >= 0.0;
        }
    }
    let mut turned = 0;
    for t in idx.chunks_exact_mut(3) {
        let f = face(t);
        if ms::dot(f, f) > 0.0 && t.iter().all(|&i| told[i as usize] && ms::dot(ms::unit(f), nrm[i as usize]) < FOLDED * ms::dot(nrm[i as usize], nrm[i as usize]).sqrt()) {
            t.swap(1, 2);
            turned += 1;
        }
    }
    turned
}

/// How far (radians) the triangles left around a vertex of a thinned mesh may face from its own normal before it takes theirs.
const THINNED_TURN: f32 = 0.785;

/// The normals of a thinned mesh (`keep` and `idx` as [`lighten_mesh`] gives them): each vertex keeps its own unless the
/// triangles left around it face more than [`THINNED_TURN`] away from it. An edge collapsed across a crease or onto the
/// inside of a panel leaves a vertex with the normal of a surface it is no longer on: the paint of a converted body was
/// shaded as if it were dented (the owner's BMW on the willard, 2026-12-21). Such a vertex takes its triangles' normal.
pub(crate) fn thinned_normals(pos: &[[f32; 3]], nrm: &[[f32; 3]], keep: &[usize], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut around = vec![[0f32; 3]; keep.len()];
    for t in idx.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| pos[keep[i as usize]]);
        // as big as the triangle: a sliver says little
        let f = ms::cross(std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        for &i in t {
            (0..3).for_each(|k| around[i as usize][k] += f[k]);
        }
    }
    let least = THINNED_TURN.cos();
    keep.iter()
        .zip(around)
        .map(|(&v, around)| {
            let own = nrm.get(v).copied().unwrap_or([0.0; 3]);
            if ms::dot(around, around) == 0.0 {
                return own;
            }
            let theirs = ms::unit(around);
            if ms::dot(own, own) == 0.0 || ms::dot(ms::unit(own), theirs) < least { theirs } else { own }
        })
        .collect()
}

// ---- glTF out ----

pub(crate) struct Glb {
    pub doc: Value,
    bin: Vec<u8>,
    views: Vec<Value>,
    pub accessors: Vec<Value>,
    pub meshes: Vec<Value>,
    pub nodes: Vec<Value>,
}

impl Default for Glb {
    fn default() -> Self {
        Glb { doc: json!({}), bin: Vec::new(), views: Vec::new(), accessors: Vec::new(), meshes: Vec::new(), nodes: Vec::new() }
    }
}

impl Glb {
    /// One that is there, to change it and put more into it.
    pub fn open(glb: &[u8]) -> Result<Self> {
        ensure!(glb.len() >= 20 && glb.starts_with(b"glTF"), "not a glTF binary");
        let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
        let mut doc: Value = serde_json::from_slice(glb.get(20..20 + n).context("glTF: JSON chunk cut short")?)?;
        ensure!(doc["buffers"].as_array().is_some_and(|b| b.len() == 1 && b[0]["uri"].is_null()), "a glTF binary with one buffer is needed");
        let mut list = |k: &str| doc[k].as_array_mut().map(std::mem::take).unwrap_or_default();
        let (views, accessors, meshes, nodes) = (list("bufferViews"), list("accessors"), list("meshes"), list("nodes"));
        Ok(Glb { bin: glb.get(28 + n..).unwrap_or_default().to_vec(), doc, views, accessors, meshes, nodes })
    }
    pub fn view(&mut self, bytes: &[u8], target: Option<u32>) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let mut v = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = json!(t);
        }
        self.views.push(v);
        self.bin.extend_from_slice(bytes);
        self.views.len() - 1
    }
    pub fn floats<const N: usize>(&mut self, v: &[[f32; N]], bounds: bool) -> usize {
        let view = self.view(&v.iter().flatten().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(), Some(34962));
        let mut a = json!({ "bufferView": view, "componentType": 5126, "count": v.len(), "type": format!("VEC{N}") });
        if bounds {
            a["min"] = json!((0..N).map(|k| v.iter().map(|x| x[k]).fold(f32::MAX, f32::min)).collect::<Vec<_>>());
            a["max"] = json!((0..N).map(|k| v.iter().map(|x| x[k]).fold(f32::MIN, f32::max)).collect::<Vec<_>>());
        }
        self.accessors.push(a);
        self.accessors.len() - 1
    }
    pub fn indices(&mut self, idx: &[u32]) -> usize {
        let view = self.view(&idx.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), Some(34963));
        self.accessors.push(json!({ "bufferView": view, "componentType": 5125, "count": idx.len(), "type": "SCALAR" }));
        self.accessors.len() - 1
    }
    pub fn primitive(&mut self, pos: &[[f32; 3]], nrm: &[[f32; 3]], uv: Option<&Vec<[f32; 2]>>, idx: &[u32], material: Option<usize>) -> Value {
        let (pv, nv) = (self.floats(pos, true), self.floats(nrm, false));
        let mut p = json!({ "attributes": { "POSITION": pv, "NORMAL": nv } });
        if let Some(uv) = uv {
            p["attributes"]["TEXCOORD_0"] = json!(self.floats(uv, false));
        }
        p["indices"] = json!(self.indices(idx));
        if let Some(m) = material {
            p["material"] = json!(m);
        }
        p
    }
    /// A number from 0 to 255 for each point.
    fn bytes(&mut self, v: &[u8]) -> usize {
        let view = self.view(v, None);
        self.accessors.push(json!({ "bufferView": view, "componentType": 5121, "count": v.len(), "type": "SCALAR" }));
        self.accessors.len() - 1
    }
    pub fn mesh(&mut self, name: &str, primitives: Vec<Value>) {
        self.meshes.push(json!({ "name": name, "primitives": primitives }));
        self.nodes.push(json!({ "name": name, "mesh": self.meshes.len() - 1 }));
    }
    /// Puts the last node into the scene of one that was opened.
    pub fn show_last(&mut self) {
        let (node, scene) = (self.nodes.len() - 1, self.doc["scene"].as_u64().unwrap_or(0) as usize);
        if !self.doc["scenes"][scene]["nodes"].is_array() {
            self.doc["scene"] = json!(0);
            self.doc["scenes"] = json!([{ "nodes": [] }]);
        }
        let scene = self.doc["scene"].as_u64().unwrap_or(0) as usize;
        self.doc["scenes"][scene]["nodes"].as_array_mut().unwrap().push(json!(node));
    }
    /// With every node in the one scene.
    pub fn finish(mut self, generator: &str) -> Result<Vec<u8>> {
        self.doc["asset"] = json!({ "version": "2.0", "generator": generator });
        self.doc["scene"] = json!(0);
        self.doc["scenes"] = json!([{ "nodes": (0..self.nodes.len()).collect::<Vec<_>>() }]);
        self.write()
    }
    pub fn write(mut self) -> Result<Vec<u8>> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.doc["nodes"] = json!(self.nodes);
        self.doc["meshes"] = json!(self.meshes);
        self.doc["accessors"] = json!(self.accessors);
        self.doc["bufferViews"] = json!(self.views);
        self.doc["buffers"] = json!([{ "byteLength": self.bin.len() }]);
        let mut js = serde_json::to_vec(&self.doc)?;
        js.resize(js.len().next_multiple_of(4), b' ');
        let total = 28 + js.len() + self.bin.len();
        ensure!(total <= u32::MAX as usize, "the model is over 4 GiB");
        Ok([b"glTF", &2u32.to_le_bytes()[..], &(total as u32).to_le_bytes(), &(js.len() as u32).to_le_bytes(), b"JSON", &js, &(self.bin.len() as u32).to_le_bytes(), b"BIN\0", &self.bin].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window 1 m square facing +y with its wear mask over all of it (UV set 30 from (0,0) to (1,1)), and 5 cm
    /// behind it the inside of a panel facing -y, without wear.
    fn window() -> Surface {
        let mut s = Surface::default();
        let quad = |s: &mut Surface, y: f32, n: f32, uv: &dyn Fn(f32, f32) -> [[f32; 2]; 2]| {
            let base = s.pos.len() as u32;
            for (x, z) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                s.pos.push([x, y, z]);
                s.nrm.push([0.0, n, 0.0]);
                s.uv.push(uv(x, z));
                s.pane.push(if n > 0.0 { 93 } else { 0 });
            }
            for t in [[0, 1, 2], [0, 2, 3]] {
                s.tris.push(t.map(|c| base + c));
            }
        };
        quad(&mut s, 0.0, 1.0, &|x, z| [[x, z], [0.5, 0.5]]);
        quad(&mut s, -0.05, -1.0, &|_, _| [NO_PATTERN; 2]);
        s.index();
        s
    }

    #[test]
    fn a_vehicles_lists_tell_inside_from_outside() {
        let of = |lists: &[&[usize]]| sides_of(lists);
        assert_eq!(of(&[&[0, 1], &[2, 3], &[4]]), HashMap::from([(2, false), (3, false), (4, true)]));
        // the farthest model and other things are one list
        assert!(of(&[&[0, 1, 2]]).is_empty() && of(&[&[0], &[1]]).is_empty());
    }

    #[test]
    fn a_clean_part_has_no_marks_of_the_point_it_was_taken_from() {
        // dominator9's first paint point, a plain one, and coquette2's
        for (was, is) in [([136, 0, 0, 0, 157, 128, 184, 63], [0, 0, 0, 0, 157, 128, 128, 63]), ([0, 0, 0, 7, 83, 128, 128, 155], [0, 0, 0, 7, 83, 128, 128, 155]), ([254, 254, 254, 0, 255, 128, 255, 87], [0, 0, 0, 0, 255, 128, 128, 63])] {
            let was: [u8; 8] = was;
            let (mut a, mut b): ([u8; 4], [u8; 4]) = (was[..4].try_into().unwrap(), was[4..].try_into().unwrap());
            unmarked(24, &mut a);
            unmarked(25, &mut b);
            assert_eq!([a, b].concat(), is);
        }
    }

    #[test]
    fn what_is_kept_never_waits_for_itself() {
        use rayon::prelude::*;
        use std::time::{Duration, Instant};
        let (done, wait) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let pool = rayon::ThreadPoolBuilder::new().num_threads(8).build().unwrap();
            let busy = |micros: u64| {
                let from = Instant::now();
                while from.elapsed() < Duration::from_micros(micros) {
                    std::hint::spin_loop();
                }
            };
            // as a save: three models of five files at once, each asks for the same pictures, and to make one takes the pool. Cells that made
            // the others wait hung in 3 of 20 rounds; with many more files than threads they never did
            let make = |k: usize| (0..32usize).into_par_iter().with_max_len(1).map(|i| { busy(30); i * k }).sum::<usize>();
            for round in 0..200 {
                let kept: Once<usize, usize> = Default::default();
                let file = |f: usize| { busy((f + round) as u64 % 11 * 20); (0..3).map(|k| *once(&kept, k, || make(k))).sum::<usize>() };
                let sum: usize = pool.install(|| (0..3usize).into_par_iter().with_max_len(1).map(|m| (0..5usize).into_par_iter().with_max_len(1).map(|f| file(m * 7 + f * 13)).sum::<usize>()).sum());
                assert_eq!(sum, 15 * 496 * 3);
            }
            done.send(()).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(60)).expect("a round never ended");
    }

    #[test]
    fn a_new_part_takes_the_wear_of_the_surface_it_covers() {
        let s = window();
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
        // a new window 2 cm out from the old one, near a corner: the mask where it is, not one corner's
        let (at, pane) = s.at([0.9, 0.02, 0.1], [0.0, 1.0, 0.0], None).unwrap();
        assert!(near(at[0], [0.9, 0.1]) && near(at[1], [0.5, 0.5]) && pane == 93, "{at:?}");
        // facing inward, it is the panel's inside
        assert_eq!(s.at([0.9, -0.03, 0.1], [0.0, -1.0, 0.0], None).unwrap(), ([NO_PATTERN; 2], 0));
        // asked for the window, it is the window
        assert_eq!(s.at([0.9, -0.03, 0.1], [0.0, -1.0, 0.0], Some(93)).unwrap().1, 93);
        // too far from any stock surface: none
        assert!(s.at([0.5, 0.6, 0.5], [0.0, 1.0, 0.0], None).is_none());
        // past the window's edge it takes the edge's
        let (edge, _) = s.at([1.1, 0.0, 0.5], [0.0, 1.0, 0.0], None).unwrap();
        assert!(near(edge[0], [1.0, 0.5]), "{edge:?}");
    }

    /// Windows of one part, one of them cut in two at the same places: each is the pane most of its corners are nearest to, a
    /// large one beyond reach the nearest, and a small one none.
    #[test]
    fn each_window_is_one_pane() {
        let quad = |x: f32, s: f32| [[x, 0.0, 0.0], [x + s, 0.0, 0.0], [x + s, 0.0, s], [x, 0.0, s]];
        let pos: Vec<_> = [quad(0.0, 1.0), quad(5.0, 1.0), quad(6.0, 1.0), quad(8.0, 1.0), quad(9.5, 0.05)].concat();
        let idx: Vec<u32> = (0..5).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|c| c + 4 * q)).collect();
        let near = [Some(93), Some(93), Some(101), None, Some(97), None, None, Some(97), Some(97), Some(107), Some(107), Some(97), None, None, None, None, None, None, None, None];
        let car = Surface { pos: vec![[0.0; 3], [8.5, 0.3, 0.5]], uv: vec![[NO_PATTERN; 2]; 2], pane: vec![93, 97], ..Default::default() };
        let panes: Vec<u8> = car.windows(&pos, &idx, &near).iter().map(|w| w.0).collect();
        assert_eq!(panes, [[93u8; 4], [97; 4], [97; 4], [97; 4], [NO_PANE; 4]].concat());
    }

    /// A windscreen 1.6 m wide, leaning back, lies on the sheet as the game's do: its upper edge at 0.016, as high as 0.234, the
    /// car's left (-x) at the larger u, not stretched. A side window stands on the middle, the right one head down.
    #[test]
    fn windows_lie_on_the_sheet_as_the_games_do() {
        let idx = [0, 1, 2, 0, 2, 3, 2, 1, 0];
        let near = |p: u8| [Some(p); 4];
        let car = Surface {
            pos: vec![[0.0; 3]; 4],
            uv: vec![[NO_PATTERN, [0.5, 0.33]], [NO_PATTERN, [0.8, 0.491]], [NO_PATTERN, [0.5, 0.506]], [NO_PATTERN, [0.8, 0.667]]],
            pane: vec![103, 103, 107, 107],
            ..Default::default()
        };
        let close = |got: &[(u8, Option<[f32; 2]>)], want: [[f32; 2]; 4]| {
            for (g, w) in got.iter().zip(want) {
                let g = g.1.unwrap();
                assert!((g[0] - w[0]).abs() < 1e-3 && (g[1] - w[1]).abs() < 1e-3, "{got:?}");
            }
        };
        // 1 m from the lower to the upper edge
        let screen = [[-0.8, 1.2, 0.0], [0.8, 1.2, 0.0], [0.8, 0.4, 0.6], [-0.8, 0.4, 0.6]];
        close(&car.windows(&screen, &idx, &near(94)), [[0.4372, 0.25], [0.0628, 0.25], [0.0628, 0.016], [0.4372, 0.016]]);
        let rear = screen.map(|p| [p[0], -p[1], p[2]]);
        close(&car.windows(&rear, &idx, &near(97)), [[0.5628, 0.25], [0.9372, 0.25], [0.9372, 0.016], [0.5628, 0.016]]);
        let side = |x: f32| [[x, 0.3, 0.0], [x, -0.3, 0.0], [x, -0.3, 0.4], [x, 0.3, 0.4]];
        close(&car.windows(&side(-0.8), &idx, &near(103)), [[0.5293, 0.491], [0.7707, 0.491], [0.7707, 0.33], [0.5293, 0.33]]);
        close(&car.windows(&side(0.8), &idx, &near(107)), [[0.5293, 0.507], [0.7707, 0.507], [0.7707, 0.668], [0.5293, 0.668]]);
    }

    /// A curved panel 1 m across, 10 cm high in the middle, among small loose pieces that keep a simplifier from coming
    /// down far enough by merging corners alone: as a car's roof among its trim, it keeps its shape (with no limit it was
    /// flattened to its edges).
    #[test]
    fn thinning_keeps_a_curved_panel() {
        let (mut pos, mut nrm, mut idx) = (Vec::new(), Vec::new(), Vec::new());
        let n = 40usize;
        for k in 0..n * n {
            let (x, y) = ((k % n) as f32 / (n - 1) as f32 - 0.5, (k / n) as f32 / (n - 1) as f32 - 0.5);
            pos.push([x, y, 0.1 * (1.0 - 2.0 * (x * x + y * y))]);
            nrm.push(ms::unit([0.4 * x, 0.4 * y, 1.0]));
        }
        for r in 0..n - 1 {
            for c in 0..n - 1 {
                let v = (r * n + c) as u32;
                idx.extend([v, v + 1, v + n as u32 + 1, v, v + n as u32 + 1, v + n as u32]);
            }
        }
        // hard-edged: each face has corners of its own, so where three meet none can be merged away
        for k in 0..500 {
            let (x, y) = ((k % 25) as f32 * 0.048 - 0.6, (k / 25) as f32 * 0.05 - 0.5);
            for axis in 0..3 {
                for side in [0.0, 0.004] {
                    let b = pos.len() as u32;
                    let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                    for (du, dv) in [(0.0, 0.0), (0.004, 0.0), (0.004, 0.004), (0.0, 0.004)] {
                        let mut c = [x, y, -0.3];
                        c[axis] += side;
                        c[u] += du;
                        c[v] += dv;
                        pos.push(c);
                        let mut n = [0.0; 3];
                        n[axis] = if side > 0.0 { 1.0 } else { -1.0 };
                        nrm.push(n);
                    }
                    let quad = if side > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
                    idx.extend(quad.map(|i| i + b));
                }
            }
        }
        let p = Piece { pos, nrm, uv: None, idx, shader: None, colours: None, name: "roof".into(), picture: None, more: None };
        let want = p.idx.len() / 3 / 5;
        let (keep, idx) = lighten(&p, want, 60_000, 60_000);
        assert!(idx.len() / 3 <= want * 2, "{} triangles for {want}", idx.len() / 3);
        // the panel's upper part: what lies over 5 cm
        let high = |pos: &dyn Fn(u32) -> [f32; 3], idx: &[u32]| -> f32 {
            idx.chunks_exact(3).map(|t| t.iter().map(|&i| pos(i)).collect::<Vec<_>>()).filter(|c| c.iter().map(|v| v[2]).sum::<f32>() / 3.0 > 0.05).map(|c| {
                let f = ms::cross(std::array::from_fn(|k| c[1][k] - c[0][k]), std::array::from_fn(|k| c[2][k] - c[0][k]));
                ms::dot(f, f).sqrt() / 2.0
            }).sum()
        };
        let (before, after) = (high(&|i| p.pos[i as usize], &p.idx), high(&|i| p.pos[keep[i as usize]], &idx));
        assert!(after > 0.8 * before, "the panel's upper part is down from {before} m2 to {after}");
    }

    /// A triangle left facing the other way is turned back, unless the model had it so.
    #[test]
    fn folded_triangles_are_turned_back() {
        let pos = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let up = [[0.0, 0.0, 1.0]; 4];
        let whole = [0, 1, 2, 0, 2, 3];
        let mut idx = vec![0, 1, 2, 0, 3, 2];
        assert_eq!((unfold(&pos, &up, &whole, &mut idx), &idx[..]), (1, &[0, 1, 2, 0, 2, 3][..]));
        // inside out from the start: its corners say nothing
        let mut idx = vec![0, 2, 1, 0, 3, 2];
        assert_eq!(unfold(&pos, &up, &[0, 2, 1, 0, 3, 2], &mut idx), 0);
        // on its side it stays as it is
        let along = [[1.0, 0.0, 0.0]; 4];
        assert_eq!(unfold(&pos, &along, &whole, &mut vec![0, 1, 2]), 0);
    }

    /// What thinning leaves keeps its own normals where they still fit, and takes its faces' where they no longer do.
    #[test]
    fn thinned_normals_follow_what_is_left() {
        // a flat square in two triangles, its corners' normals as left by a thinned slope: one off by 60 degrees
        let pos = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let tilt = |deg: f32| [deg.to_radians().sin(), 0.0, deg.to_radians().cos()];
        let nrm = [tilt(60.0), tilt(20.0), [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]];
        let got = thinned_normals(&pos, &nrm, &[0, 1, 2, 3], &[0, 1, 2, 0, 2, 3]);
        let close = |a: [f32; 3], b: [f32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-4);
        assert!(close(got[0], [0.0, 0.0, 1.0]), "{:?}", got[0]);
        assert!(close(got[1], tilt(20.0)), "{:?}", got[1]);
        assert!(close(got[2], [0.0, 0.0, 1.0]) && close(got[3], [0.0, 0.0, 1.0]), "{got:?}");
    }

    /// The nearest point of a triangle is a place on it, also where two or all of its corners are in one place.
    #[test]
    fn the_nearest_point_of_a_flat_triangle_is_on_it() {
        let (a, b) = ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        for t in [[a, a, b], [a, b, a], [b, a, a]] {
            for (p, far) in [([0.5, 0.3, 0.0], 0.3), ([-0.4, 0.0, 0.0], 0.4), ([1.2, 0.0, 0.0], 0.2)] {
                let (d, w) = closest(p, t);
                assert!((d - far).abs() < 1e-5 && (w.iter().sum::<f32>() - 1.0).abs() < 1e-5, "{t:?} {p:?}: {d} {w:?}");
            }
        }
        assert_eq!(closest([0.0, 2.0, 0.0], [a; 3]).0, 2.0);
    }

    /// A grille or a set of bolts: loose pieces that each are less than what a simplifier may take away.
    #[test]
    fn a_part_of_loose_pieces_never_vanishes() {
        for across in [4usize, 9, 20] {
            let (mut pos, mut idx) = (Vec::new(), Vec::new());
            for k in 0..across * across {
                let (x, y, n) = ((k % across) as f32 * 0.05, (k / across) as f32 * 0.05, pos.len() as u32);
                pos.extend([[x, y, 0.0], [x + 0.01, y, 0.0], [x, y + 0.01, 0.0], [x, y, 0.01]]);
                idx.extend([0, 1, 2, 0, 3, 1, 0, 2, 3, 1, 3, 2].map(|i| i + n));
            }
            let p = Piece { nrm: vec![[0.0, 0.0, 1.0]; pos.len()], pos, uv: None, idx, shader: None, colours: None, name: "bolts".into(), picture: None, more: None };
            for want in [12, 30, 60, 300] {
                let (keep, idx) = lighten(&p, want, 60_000, 60_000);
                assert!(!idx.is_empty() && idx.iter().all(|&i| (i as usize) < keep.len()), "{across} across, {want} wanted");
            }
            // without room nothing is left, as it should be
            assert!(lighten(&p, 60, 0, 60_000).1.is_empty());
        }
    }

    #[test]
    fn an_inverse_and_a_turn_undo_a_matrix() {
        let (s, c) = 0.7f32.sin_cos();
        let m: Mat4 = cc::mul(&[[c, s, 0.0, 0.0], [-s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, -2.0, 3.0, 1.0]], &[[1.0, 0.0, 0.0, 0.0], [0.0, c, s, 0.0], [0.0, -s, c, 0.0], [0.5, 0.0, 0.0, 1.0]]);
        let one = cc::mul(&inverse(&m), &m);
        assert!((0..4).all(|a| (0..4).all(|b| (one[a][b] - cc::IDENTITY[a][b]).abs() < 1e-5)), "{one:?}");
        let [x, y, z, w] = quaternion(&m);
        let back = [[1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)], [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)]];
        assert!((0..2).all(|a| (0..3).all(|b| (back[a][b] - m[a][b]).abs() < 1e-5)), "{back:?} {m:?}");
    }

    /// A bumper of 40,000 triangles with four letters on it: made lighter to a tenth, the bumper gives and the letters stay.
    #[test]
    fn a_badge_keeps_its_letters() {
        let mut p = Piece { pos: Vec::new(), nrm: Vec::new(), uv: None, idx: Vec::new(), shader: None, colours: None, name: String::new(), picture: None, more: None };
        let mut sheet = |x: f32, z: f32, w: f32, h: f32, n: usize, m: usize, out: f32| {
            let first = p.pos.len() as u32;
            for i in 0..=n {
                for j in 0..=m {
                    let (a, b) = (x + w * i as f32 / n as f32, z + h * j as f32 / m as f32);
                    p.pos.push([a, 2.0 + 0.1 * (b * 3.0).sin() + out + if out > 0.0 { 0.002 * ((i + j) % 2) as f32 } else { 0.0 }, b]);
                    p.nrm.push([0.0, 1.0, 0.0]);
                }
            }
            for i in 0..n as u32 {
                for j in 0..m as u32 {
                    let v = first + i * (m as u32 + 1) + j;
                    p.idx.extend([v, v + m as u32 + 1, v + 1, v + 1, v + m as u32 + 1, v + m as u32 + 2]);
                }
            }
        };
        sheet(-0.9, 0.3, 1.8, 0.5, 200, 100, 0.0);
        (0..4).for_each(|k| sheet(-0.1 + 0.05 * k as f32, 0.5, 0.03, 0.04, 6, 8, 0.01));
        let letters = p.idx[3 * 40_000..].to_vec();
        assert_eq!(badges(&p, 400).len(), 4 * 96);
        let (keep, idx) = lighten(&p, 4000, 60_000, 60_000);
        assert!(idx.len() / 3 < 4800, "{}", idx.len() / 3);
        let there: HashSet<[usize; 3]> = idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| keep[t[k] as usize])).collect();
        assert!(letters.chunks_exact(3).all(|t| there.contains(&[0, 1, 2].map(|k| t[k] as usize))));
        // no room for them: they give with the rest
        assert!(badges(&p, 50).is_empty());
    }

    #[test]
    fn the_glass_of_a_lamp_is_known_however_it_is_named() {
        assert_eq!(["taillight_l_glass", "taillight_glass_l", "brakelight_glass_m", "headlight_l"].map(lamp_of_glass), ["taillight_l", "taillight_l", "brakelight_m", "headlight_l"]);
    }

    #[test]
    fn the_exhausts_of_an_option_have_the_cars_numbers() {
        assert_eq!(["mod_exhaust", "mod_exhaust_1", "mod_exhaust_4", "mod_exhaust_lr_2", "mod_exhaust_2_rr"].map(vent), [Some(1), Some(1), Some(4), Some(2), Some(2)]);
        assert_eq!(["exhaust", "exhaust_2", "mod_attach_exhaust_lr"].map(vent), [None; 3]);
    }

    #[test]
    fn the_lights_of_a_vehicle_are_its_outside_lamps() {
        assert!(["headlight_l", "indicator_rr", "marker_fs1", "platelight", "brakelight_r"].into_iter().all(is_light));
        assert!(!["headlight_l_glass", "headlightcase_lf", "interiorlight", "bootlight_m", "doorlight_lf"].into_iter().any(is_light));
    }

    #[test]
    fn matrices_turn_between_the_axes() {
        // 2 up in the app is 2 up in the game
        let mut m = cc::IDENTITY;
        m[3] = [1.0, 2.0, 3.0, 1.0];
        assert_eq!(to_model(&m)[3], [1.0, -3.0, 2.0, 1.0]);
        assert_eq!(flat(&to_app(&to_model(&m))), flat(&m));
        // a point moved either way ends in the same place
        let a = 0.3f32;
        let turn: Mat4 = [[a.cos(), 0.0, -a.sin(), 0.0], [0.0, 1.0, 0.0, 0.0], [a.sin(), 0.0, a.cos(), 0.0], [1.0, 2.0, 3.0, 1.0]];
        let p = [0.4, 0.5, 0.6];
        let (x, y) = (cc::to_game(cc::apply(&turn, p)), cc::apply(&to_model(&turn), cc::to_game(p)));
        assert!((0..3).all(|k| (x[k] - y[k]).abs() < 1e-6), "{x:?} {y:?}");
    }

    #[test]
    fn entries_and_files_are_told_apart() {
        assert!(is_entry("levels.rpf/levels/x.rpf/vitello_hi.zft"));
        assert!(!is_entry(r"C:\parts\levels.rpf\x.obj"));
        assert!(!is_entry("part.glb"));
    }

    /// A valley and a hill, thinned to flat triangles: where they would stand over the shape they now lie under it.
    #[test]
    fn what_is_thinned_stays_under_its_shape() {
        let w = 41u32;
        let high = |x: f32| 0.02 * (x * 8.0).sin();
        let pos: Vec<[f32; 3]> = (0..w * w).map(|i| [(i % w) as f32 * 0.02, (i / w) as f32 * 0.02, 0.0]).map(|p| [p[0], p[1], high(p[0])]).collect();
        let nrm: Vec<[f32; 3]> = pos.iter().map(|p| ms::unit([-0.16 * (p[0] * 8.0).cos(), 0.0, 1.0])).collect();
        let idx: Vec<u32> = (0..w - 1).flat_map(|y| (0..w - 1).flat_map(move |x| { let i = y * w + x; [i, i + 1, i + w, i + 1, i + w + 1, i + w] })).collect();
        let p = Piece { pos: pos.clone(), nrm: nrm.clone(), uv: None, idx, shader: None, colours: None, name: String::new(), picture: None, more: None };
        let (keep, less) = lighten(&p, 60, usize::MAX, usize::MAX);
        assert!(less.len() / 3 < 400);
        let to = tuck(&p, &keep, &less, &nrm, TUCK);
        // how far the thinned one is over the shape, at the middles of its triangles
        let over = |at: &dyn Fn(usize) -> [f32; 3]| less.chunks_exact(3).map(|t| { let c: [f32; 3] = std::array::from_fn(|k| t.iter().map(|&i| at(keep[i as usize])[k]).sum::<f32>() / 3.0); c[2] - high(c[0]) }).fold(f32::MIN, f32::max);
        let (was, is) = (over(&|v| pos[v]), over(&|v| to.get(&v).copied().unwrap_or(pos[v])));
        assert!(was > 0.0 && is < 0.0005, "{was} {is}");
    }

    #[test]
    fn lighten_fits_room() {
        // a 60 x 60 grid: 3,600 vertices, 6,962 triangles, into room for 500
        let w = 60u32;
        let pos: Vec<[f32; 3]> = (0..w * w).map(|i| [(i % w) as f32 * 0.01, (i / w) as f32 * 0.01, ((i % 7) as f32) * 0.0001]).collect();
        let mut idx = Vec::new();
        for y in 0..w - 1 {
            for x in 0..w - 1 {
                let i = y * w + x;
                idx.extend([i, i + 1, i + w, i + 1, i + w + 1, i + w]);
            }
        }
        let (keep, idx) = lighten(&Piece { pos, nrm: Vec::new(), uv: None, idx, shader: None, colours: None, name: String::new(), picture: None, more: None }, usize::MAX, 500, usize::MAX);
        assert!(keep.len() <= 500 && idx.len() >= 300 && idx.iter().all(|&i| (i as usize) < keep.len()));
    }

    /// A converted car's livery picture: the stock stickers of its shader go to a clear place of it, or to a corner
    /// cleared for them when it has none, so they are not drawn.
    #[test]
    fn the_livery_picture_has_a_clear_spot_for_the_stock_stickers() {
        let mut notes = Vec::new();
        let mut opaque = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 0, 0, 255]));
        for y in 0..8 {
            for x in 8..16 {
                opaque.put_pixel(x, y, image::Rgba([0, 0, 0, 0]));
            }
        }
        let spot = clear_spot(&mut opaque.clone(), &mut notes);
        assert!(notes.is_empty());
        let at = |s: [f32; 2]| ((s[0] * 64.0) as u32, (s[1] * 64.0) as u32);
        assert_eq!(opaque.get_pixel(at(spot).0, at(spot).1)[3], 0, "{spot:?}");

        let mut full = image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 0, 0, 255]));
        let spot = clear_spot(&mut full, &mut notes);
        assert_eq!(notes.len(), 1);
        assert_eq!(full.get_pixel(at(spot).0, at(spot).1)[3], 0);
        assert_eq!(full.get_pixel(0, 0)[3], 255);
    }

    #[test]
    fn bones_that_carry_lamps() {
        for b in ["headlight_l", "siren1", "siren37", "neon_b2", "neon_wheel_well_lf", "interiorlight_f", "bootlight", "dashglow"] {
            assert!(shines(b), "{b}");
        }
        for b in ["siren_roof_1", "siren_grill_bar1", "siren11_glass", "siren_case_ext_5", "siren_l", "bonnet", "doorlight_glass", "sirens"] {
            assert!(!shines(b), "{b}");
        }
        for b in ["exhaust", "exhaust_2", "exhaust_4", "plate_f", "plate_r", "overheat", "overheat_2", "engine"] {
            assert!(marks(b) && !shines(b), "{b}");
        }
        for b in ["exhaust_pipe_break", "exhaust_tip_lr", "exhaust_", "exhaust_mesh", "mod_attach_exhaust_lr", "platelight", "plate_frame", "engine_mesh", "engineblock"] {
            assert!(!marks(b), "{b}");
        }
    }

    /// How strong the stock lamps' glass is, by its tint: stream 25's last byte over the triangles of every vehicle's near model. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn how_strong_lamp_glass_is() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let of: Vec<BTreeMap<(u8, u8), Vec<u8>>> = vehicle::list(&reader, &game).unwrap().par_iter().filter_map(|v| {
            let x = Model::open(&reader, &game, v.high.as_ref()?).ok()?;
            let mut out: BTreeMap<(u8, u8), Vec<u8>> = BTreeMap::new();
            for (g, _) in x.level(0).into_iter().filter(|g| g.1 == LAMP_GLASS) {
                let m = ms::read(&x.d, x.virt, x.l.buffers[g].g).ok()?;
                let c = m.stream(25).filter(|s| s.size == 4)?.data.clone();
                for t in m.idx.chunks_exact(3) {
                    let v = t[0] as usize;
                    out.entry((c[4 * v], colours_of(&m, v).unwrap_or_default()[2])).or_default().push(c[4 * v + 3]);
                }
            }
            Some(out)
        }).collect();
        // the middle of each vehicle's, then over the vehicles
        let mut all: BTreeMap<(u8, u8), Vec<u8>> = BTreeMap::new();
        for (k, mut v) in of.into_iter().flatten().filter(|x| x.1.len() > 40) {
            v.sort_unstable();
            all.entry(k).or_default().push(v[v.len() / 2]);
        }
        for (k, mut v) in all {
            v.sort_unstable();
            println!("tint {:02x} kind {:02x}: {} vehicles, 10 % {} 25 % {} middle {} 75 % {} 90 % {}", k.0, k.1, v.len(), v[v.len() / 10], v[v.len() / 4], v[v.len() / 2], v[v.len() * 3 / 4], v[v.len() * 9 / 10]);
        }
    }

    /// A lamp that is off is a bone under another name: the game finds it by its old one no more, and all the others as before.
    #[test]
    #[ignore = "needs the game"]
    fn a_lamp_that_is_off_is_not_found() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        // as the game looks a bone up: from its hash's place on, until a free one
        let find = |x: &Model, h: u32| -> Option<u32> {
            let r = Res(&x.d, x.virt);
            let s = x.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(x.bones.len())).unwrap();
            let (slots, table) = (r.u32(s + 0x18).unwrap() as usize, r.ptr(s + 0x20).unwrap());
            (0..slots).map(|i| table + 8 * ((h as usize + i) & (slots - 1))).map(|at| (r.u32(at).unwrap(), r.u32(at + 4).unwrap())).take_while(|k| k.0 != FREE).find(|k| k.0 == h).map(|k| k.1)
        };
        let off = |b: &str| LightMove { bone: b.into(), matrix: None, off: true, size: None };
        let mut seen = 0;
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| ["bogan", "vigero3", "penumbraff", "akuma"].contains(&v.name.as_str())) {
            for entry in [v.high.as_ref(), v.medium.as_ref(), v.low.as_ref()].into_iter().flatten() {
                let mut x = Model::open(&reader, &game, entry).unwrap();
                let was: Vec<(String, u32)> = x.bones.iter().map(|b| (b.name.clone(), b.hash)).collect();
                assert!(was.iter().enumerate().all(|(i, b)| find(&x, b.1) == Some(i as u32)), "{entry}");
                let lamps: Vec<&(String, u32)> = was.iter().filter(|b| shines(&b.0)).collect();
                let n = x.dark(&lamps.iter().map(|b| off(&b.0)).collect::<Vec<_>>()).unwrap();
                assert!(n == lamps.len() && n > 0, "{entry}: {n} of {}", lamps.len());
                for (i, b) in was.iter().enumerate() {
                    assert_eq!(find(&x, b.1), (!shines(&b.0)).then_some(i as u32), "{entry}: {}", b.0);
                    assert_eq!(find(&x, x.bones[i].hash), Some(i as u32));
                }
                // and read again
                let names: Vec<String> = x.bones.iter().map(|b| b.name.clone()).collect();
                assert_eq!(names.iter().filter(|n| n.starts_with("x_")).count(), n);
                seen += 1;
            }
        }
        assert!(seen >= 9, "{seen}");
    }

    /// A license plate that is off keeps its bone, a thousandth as large: without the bone the game stops.
    #[test]
    #[ignore = "needs the game"]
    fn a_plate_that_is_off_keeps_its_bone() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let v = vehicle::list(&reader, &game).unwrap().into_iter().find(|v| v.name == "zion2").unwrap();
        let mut x = Model::open(&reader, &game, v.high.as_ref().unwrap()).unwrap();
        let (i, was) = x.bones.iter().enumerate().find(|(_, b)| b.name == "plate_f").map(|(i, b)| (i, b.hash)).unwrap();
        let of = |x: &Model| {
            let r = Res(&x.d, x.virt);
            let s = x.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(x.bones.len())).unwrap();
            let (at, locals) = (r.ptr(s + 0x28).unwrap() + 0x50 * i, r.ptr(s + 0x38).unwrap() + 0x40 * i);
            let f = |o: usize| f32::from_bits(r.u32(o).unwrap());
            ([f(at + 0x20), f(at + 0x24), f(at + 0x28)], (0..3).map(|c| (0..3).map(|k| f(locals + 16 * c + 4 * k).powi(2)).sum::<f32>().sqrt()).collect::<Vec<_>>(), r.u32(at + 0x1C).unwrap())
        };
        assert_eq!(of(&x).0, [1.0; 3]);
        assert_eq!(x.dark(&[LightMove { bone: "plate_f".into(), matrix: None, off: true, size: None }]).unwrap(), 1);
        let (size, axes, hash) = of(&x);
        assert_eq!((size, hash, x.bones[i].name.as_str()), ([0.001; 3], was, "plate_f"));
        assert!(axes.iter().all(|a| (a - 0.001).abs() < 1e-6), "{axes:?}");
    }

    /// The one car with a bone to spare gets a lamp on its lid in every file it has; cars with one there, or with something on the bone, don't.
    #[test]
    #[ignore = "needs the game"]
    fn a_lid_without_a_lamp_is_lent_one() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let mut got = Vec::new();
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.class.starts_with("cars_")) {
            let Some(high) = v.high.as_ref() else { continue };
            for entry in vehicle::details(high).into_iter().filter(|e| toc::has(&reader, &game, e)) {
                let mut x = Model::open(&reader, &game, &entry).unwrap();
                let (size, bones) = (x.d.len(), x.bones.len());
                if x.lend_lid_lamp().unwrap() {
                    let y = Model::new(x.d.clone(), x.virt).unwrap();
                    assert!(x.d.len() == size && y.bones.len() == bones && y.opens(LID_LAMP).as_deref() == Some("boot") && !y.bones.iter().any(|b| b.name == "boot_badges"), "{entry}");
                    got.push(entry.rsplit('/').next().unwrap().to_owned());
                }
            }
        }
        got.sort();
        println!("{got:?}");
        assert!(!got.is_empty() && got.iter().all(|e| e.starts_with("sentinelclassic2")), "{got:?}");
    }

    /// Every vehicle's bones with their hashes, as JSON into VCS_OUT (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn bones_of_the_vehicles() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all: Vec<_> = vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.high.is_some()).collect();
        let done: BTreeMap<String, Value> = all
            .par_iter()
            .filter_map(|v| {
                let m = Model::open(&reader, &game, v.high.as_ref().unwrap()).ok()?;
                let r = Res(&m.d, m.virt);
                let s = m.l.drawables.iter().filter_map(|&o| r.ptr(o + 0x18)).find(|&s| r.u16(s + 0x6C) == Some(m.bones.len()))?;
                let head: Vec<String> = (0..0x1C).map(|i| format!("{:08x}", r.u32(s + 4 * i).unwrap_or(0))).collect();
                Some((v.name.clone(), json!({ "bones": m.bones.iter().map(|b| json!([b.name, b.hash, b.parent, b.world[3][..3]])).collect::<Vec<_>>(), "head": head })))
            })
            .collect();
        println!("{} of {}", done.len(), all.len());
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&done).unwrap()).unwrap();
    }

    /// Moves bones of a built model file (VCS_FILE) of VCS_ENTRY in place: VCS_MOVE has `name=x,y,z;name=x,y,z` in metres. For tests in the game.
    #[test]
    #[ignore = "needs the game"]
    fn move_bones_of_a_file() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let file = PathBuf::from(std::env::var("VCS_FILE").unwrap());
        let (mut m, _) = Model::open_from(&reader, &game, &std::env::var("VCS_ENTRY").unwrap(), Some(&file)).unwrap();
        // `*` is all of them but what the car stands on and people sit on
        let ask = std::env::var("VCS_MOVE").unwrap();
        let stays = |n: &str| ["wheel", "suspension", "susp", "hub", "seat", "chassis", "root", "axle", "misc", "steer", "handle"].iter().any(|w| n.to_ascii_lowercase().contains(w));
        let ask: Vec<String> = ask.split(';').flat_map(|s| match s.strip_prefix('*') {
            Some(by) => m.bones.iter().filter(|b| b.parent.is_some() && !b.name.is_empty() && !stays(&b.name)).map(|b| format!("{}{by}", b.name)).collect(),
            None => vec![s.to_owned()],
        }).collect();
        let moves: Vec<LightMove> = ask.iter().map(|s| {
            let (bone, by) = s.split_once('=').unwrap();
            let v: Vec<f32> = by.split(',').map(|n| n.parse().unwrap()).collect();
            let mut t = cc::IDENTITY;
            t[3][..3].copy_from_slice(&v);
            LightMove { bone: bone.into(), matrix: Some(flat(&to_app(&t))), off: false, size: None }
        }).collect();
        let (moved, was) = (m.moved(&moves).unwrap(), m.d.clone());
        m.place(&moved, &moves).unwrap();
        let mut raw = std::fs::read(&file).unwrap();
        assert_eq!(raw[..m.virt], was[..m.virt], "the file is laid out another way");
        raw[..m.virt].copy_from_slice(&m.d[..m.virt]);
        std::fs::write(&file, raw).unwrap();
        let x = Model::new(m.d, m.virt).unwrap();
        for (i, b) in x.bones.iter().enumerate().filter(|b| moved[b.0].is_some()) {
            println!("{} {:.2?} -> {:.2?}", b.name, &m.bones[i].world[3][..3], &b.world[3][..3]);
        }
    }

    /// The body shader's geometries of the cars in VCS_CARS up close (or of the model file VCS_FILE): their materials' textures and their
    /// surfaces (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn materials_of_the_body() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let cars = std::env::var("VCS_CARS").unwrap();
        let own = std::env::var("VCS_FILE").ok().map(PathBuf::from);
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| cars.split(',').any(|c| c == v.name)) {
            let (m, _) = Model::open_from(&reader, &game, v.high.as_ref().unwrap(), own.as_deref()).unwrap();
            println!("{}", v.name);
            let res = sixng_core::resource::Resource { sys: m.d[..m.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
            let shaders = sixng_core::drawable::find_shaders(&res);
            let of: HashMap<usize, usize> = m.l.models.iter().filter(|(lv, m)| *lv == 0 && m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().copied().zip(m.shaders.iter().copied())).collect();
            for (g, s) in m.level(0).into_iter().filter(|g| BODY.contains(&g.1)) {
                let x = m.mesh(g).unwrap();
                let mut ids: HashMap<u8, usize> = HashMap::new();
                x.idx.chunks_exact(3).for_each(|t| *ids.entry(colours_of(&x, t[0] as usize).unwrap_or_default()[3]).or_default() += 1);
                let mut ids: Vec<_> = ids.into_iter().collect();
                ids.sort_by_key(|i| std::cmp::Reverse(i.1));
                let t: Vec<String> = shaders.get(of[&g]).map(|s| s.textures.iter().map(|t| format!("{}={}", t.param_hash, t.hash64)).collect()).unwrap_or_default();
                println!("  {g} shader{} {s:08x} {:?} of {} {} triangles, ids {:x?}; {}", of[&g], shaders.get(of[&g]).map(|s| &s.name_hash), shaders.len(), x.idx.len() / 3, &ids[..ids.len().min(4)], t.join(" "));
            }
        }
    }

    /// The paint of VCS_CARS (names with commas between; VCS_FILE: another file of one of them): the materials it is on, the places it has on
    /// their sheets and what the sheets show there. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn paint_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let cars = std::env::var("VCS_CARS").unwrap();
        let own = std::env::var("VCS_FILE").ok().map(PathBuf::from);
        let stores = sixng_core::ttpf::global(&game);
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| cars.split(',').any(|c| c == v.name)) {
            let (m, _) = Model::open_from(&reader, &game, v.high.as_ref().unwrap(), own.as_deref()).unwrap();
            println!("== {}", v.name);
            let res = sixng_core::resource::Resource { sys: m.d[..m.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
            let shaders = sixng_core::drawable::find_shaders(&res);
            let of: HashMap<usize, usize> = m.l.models.iter().filter(|(lv, m)| *lv == 0 && m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().copied().zip(m.shaders.iter().copied())).collect();
            let mut told = HashSet::new();
            for (g, _) in m.level(0).into_iter().filter(|g| BODY.contains(&g.1)) {
                let x = m.mesh(g).unwrap();
                let paint: HashSet<usize> = x.idx.iter().map(|&v| v as usize).filter(|&v| colours_of(&x, v).is_some_and(|c| c[3] <= 5 || is_panel(c[3]))).collect();
                if paint.len() < 100 {
                    continue;
                }
                let most = |set: usize, by: f32| {
                    let mut n: HashMap<[i32; 2], usize> = HashMap::new();
                    paint.iter().filter_map(|&v| x.uv_at(v, set)).for_each(|uv| *n.entry([(uv[0] * by).round() as i32, (uv[1] * by).round() as i32]).or_default() += 1);
                    let mut n: Vec<_> = n.into_iter().collect();
                    n.sort_by_key(|n| std::cmp::Reverse(n.1));
                    (n.len(), n.into_iter().take(3).map(|(k, n)| (k[0] as f32 / by, k[1] as f32 / by, n)).collect::<Vec<_>>())
                };
                let mut marks: HashMap<Vec<u8>, usize> = HashMap::new();
                for &v in &paint {
                    let of = |slot: usize| x.streams.iter().find(|s| s.slot == slot && s.size == 4).map_or(vec![], |s| s.data[4 * v..4 * v + 4].to_vec());
                    *marks.entry([of(24), of(25)].concat()).or_default() += 1;
                }
                let mut marks: Vec<_> = marks.into_iter().collect();
                marks.sort_by_key(|n| std::cmp::Reverse(n.1));
                println!("  geometry {g} shader {} paint {}: 28 {:?} | 29 {} places | 30 {:?} | 31 {:?} | colours {:?}", of[&g], paint.len(), most(28, 512.0), most(29, 512.0).0, most(30, 512.0), most(31, 512.0), &marks[..marks.len().min(3)]);
                let place = most(28, 512.0).1.first().map(|p| [p.0, p.1]).unwrap_or_default();
                let s = &shaders[of[&g]];
                if told.insert(of[&g]) {
                    for t in &s.textures {
                        let texel = u64::from_str_radix(&t.hash64, 16).ok().and_then(|h| stores.get(h)).and_then(|(store, t)| {
                            let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t).ok()?, 0).ok()?;
                            let i = 4 * (((place[1].clamp(0.0, 1.0) * h as f32) as usize).min(h as usize - 1) * w as usize + ((place[0].clamp(0.0, 1.0) * w as f32) as usize).min(w as usize - 1));
                            Some(format!("{w}x{h} {:?}", &rgba[i..i + 4]))
                        });
                        println!("      {}={} {}", t.param_hash, t.hash64, texel.unwrap_or_default());
                    }
                    println!("      constants {:?}", s.constants.iter().map(|c| format!("{c:?}")).collect::<Vec<_>>());
                }
            }
        }
    }

    /// The streams of the window glass of VCS_CARS (names with commas between, or model files) and where each pane is in its UV sets. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn glass_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let cars = std::env::var("VCS_CARS").unwrap();
        let own = std::env::var("VCS_FILE").ok().map(PathBuf::from);
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| cars.split(',').any(|c| c == v.name)) {
            let entry = v.high.as_ref().unwrap();
            let (m, _) = Model::open_from(&reader, &game, entry, own.as_deref()).unwrap();
            println!("{}", v.name);
            for (g, s) in m.level(0).into_iter().filter(|g| g.1 == GLASS) {
                let x = m.mesh(g).unwrap();
                println!("  {g} {s:08x} {} triangles, streams {:?}", x.idx.len() / 3, x.streams.iter().map(|s| (s.slot, s.size, s.format)).collect::<Vec<_>>());
                let mut of: BTreeMap<String, Vec<usize>> = BTreeMap::new();
                x.idx.chunks_exact(3).for_each(|t| of.entry(format!("{} {:?}", m.bone_name(x.triangle_bone(t)), colours_of(&x, t[0] as usize).map(|c| c[0]))).or_default().extend(t.iter().map(|&v| v as usize)));
                for (bone, vs) in of {
                    let about = |k: usize| {
                        let p: Vec<[f32; 2]> = vs.iter().filter_map(|&v| x.uv_at(v, k)).collect();
                        let pick = |f: fn(f32, f32) -> f32, from: f32, j: usize| p.iter().fold(from, |a, q| f(a, q[j]));
                        if p.is_empty() { "-".to_string() } else { format!("{:.3}..{:.3} {:.3}..{:.3}", pick(f32::min, f32::MAX, 0), pick(f32::max, f32::MIN, 0), pick(f32::min, f32::MAX, 1), pick(f32::max, f32::MIN, 1)) }
                    };
                    let side = |f: fn(f32, f32) -> f32, from: f32| vs.iter().fold([from; 3], |a, &v| std::array::from_fn(|j| f(a[j], x.pos[v][j]))).map(|c| (c * 100.0).round() / 100.0);
                    println!("    {bone}: at {:?}..{:?}", side(f32::min, f32::MAX), side(f32::max, f32::MIN));
                    println!("    {bone}: {} | 28 {} | 29 {} | 30 {} | 31 {}", vs.len() / 3, about(28), about(29), about(30), about(31));
                }
            }
        }
    }

    /// Which meshes of a built model (VCS_FILE, or the game's VCS_ENTRY with VCS_GAME and VCS_NAMES) are the cabin's, by their list and by UV set 29, and how much of the doors, bonnet and boot is
    /// in each: what is outside and in a cabin's mesh isn't seen from beside the car. Only looks.
    #[test]
    #[ignore = "needs a built model"]
    fn what_is_in_the_cabins_meshes() {
        let x = if let Ok(entry) = std::env::var("VCS_ENTRY") {
            let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
            Model::open(&Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap(), &game, &entry).unwrap()
        } else {
            let (d, tag) = ms::open(std::fs::read(std::env::var("VCS_FILE").unwrap()).unwrap());
            Model::new(d, tag.unwrap()).unwrap()
        };
        for level in 0..4 {
            let (geoms, sides) = (x.level(level), sides(&x, level));
            for (g, shader) in geoms {
                let Ok(m) = x.mesh(g) else { continue };
                let n = m.pos.len();
                let cabin = (0..n).filter(|&v| m.uv_at(v, 29).is_some_and(|uv| uv[0] < 0.0)).count();
                let opens = (0..n).filter(|&v| ["door", "boot", "bonnet"].iter().any(|w| x.bone_name(m.bone(v)).contains(w))).count();
                // each finish: its number, its triangles, those in the cabin
                let mut finishes: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
                for t in m.idx.chunks_exact(3) {
                    let f = finishes.entry(colours_of(&m, t[0] as usize).map_or(0xff, |c| c[3])).or_default();
                    *f = (f.0 + 1, f.1 + m.uv_at(t[0] as usize, 29).is_some_and(|uv| uv[0] < 0.0) as usize);
                }
                let finishes: Vec<String> = finishes.iter().map(|(id, n)| format!("{id:02x} {}/{}", n.1, n.0)).collect();
                println!("level {level} geometry {g:3} shader {shader:08x} inside {:?}: {n:6} points, {:6} triangles, {cabin:6} of the cabin, {opens:6} on doors and lids; skin {:?}; {}", sides.get(&g), m.idx.len() / 3, x.skins().get(&g), finishes.join(", "));
            }
        }
    }

    /// The textures VCS_HASHES (hex, comma between) of the game's loose stores as PNGs into the folder VCS_OUT (VCS_GAME). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn pictures_of_the_stores() {
        let stores = sixng_core::ttpf::global(&PathBuf::from(std::env::var("VCS_GAME").unwrap()));
        let out = PathBuf::from(std::env::var("VCS_OUT").unwrap());
        for h in std::env::var("VCS_HASHES").unwrap().split(',') {
            match stores.get(u64::from_str_radix(h, 16).unwrap()) {
                Some((s, t)) => println!("{h}: {} slices, {:?}", t.slices(), sixng_core::ttpf::write_png_slices(s, t, &out).map(|f| f.len())),
                None => println!("{h}: in none of the stores"),
            }
        }
    }

    /// The vehicles whose windows are more triangles of something else than of glass, in one of their levels: a new window there took
    /// that for its finish. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn windows_that_are_mostly_trim() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = vehicle::list(&reader, &game).unwrap();
        let mut found: Vec<String> = all.par_iter().filter_map(|v| {
            let m = Model::open(&reader, &game, v.high.as_ref()?).ok()?;
            let mut of: BTreeMap<String, BTreeMap<u32, usize>> = BTreeMap::new();
            for (g, s) in m.level(0) {
                let Ok(x) = m.mesh(g) else { continue };
                for t in x.idx.chunks_exact(3) {
                    let name = m.bone_name(x.triangle_bone(t));
                    if name.starts_with("wind") {
                        *of.entry(name.to_string()).or_default().entry(s).or_default() += 1;
                    }
                }
            }
            let bad: Vec<String> = of.iter().filter(|(_, n)| n.contains_key(&GLASS)).filter_map(|(b, n)| n.iter().max_by_key(|n| n.1).filter(|t| *t.0 != GLASS).map(|t| format!("{b} {:08x}", t.0))).collect();
            (!bad.is_empty()).then(|| format!("{}: {}", v.name, bad.join(", ")))
        }).collect();
        found.sort();
        found.iter().for_each(|f| println!("{f}"));
        println!("{} of {}", found.len(), all.len());
    }

    /// The triangles on each bone of every vehicle's near model, as JSON into the file VCS_OUT (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn triangles_on_the_bones() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = vehicle::list(&reader, &game).unwrap();
        let of: BTreeMap<String, Value> = all
            .par_iter()
            .filter_map(|v| {
                let m = Model::open(&reader, &game, v.high.as_ref()?).ok()?;
                let mut n: BTreeMap<String, usize> = BTreeMap::new();
                for (g, _) in m.level(0) {
                    let Ok(x) = m.mesh(g) else { continue };
                    x.idx.chunks_exact(3).for_each(|t| *n.entry(m.bone_name(x.triangle_bone(t)).to_string()).or_default() += 1);
                }
                let names: Vec<_> = m.bones.iter().map(|b| json!([b.name, b.parent])).collect();
                Some((v.name.clone(), json!({ "on": n, "bones": names })))
            })
            .collect();
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&of).unwrap()).unwrap();
        println!("{} of {} vehicles", of.len(), all.len());
    }

    /// Which of the entries in the file VCS_LIST (one a line) hold one of the numbers VCS_HASHES (hex of 16 or 8 digits, comma
    /// between) in their virtual block (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn entries_with_a_number() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let list = std::fs::read_to_string(std::env::var("VCS_LIST").unwrap()).unwrap();
        let hashes = std::env::var("VCS_HASHES").unwrap();
        let want: Vec<(&str, u64)> = hashes.split(',').map(|h| (h, u64::from_str_radix(h, 16).unwrap())).collect();
        let (wide, narrow): (HashMap<u64, &str>, HashMap<u64, &str>) = want.iter().fold(Default::default(), |mut m: (HashMap<u64, &str>, HashMap<u64, &str>), w| {
            if w.0.len() > 8 { m.0.insert(w.1, w.0) } else { m.1.insert(w.1, w.0) };
            m
        });
        let lines: Vec<&str> = list.lines().filter(|l| !l.is_empty()).collect();
        let read = std::sync::atomic::AtomicUsize::new(0);
        lines.par_iter().for_each(|e| {
            let Ok((d, virt, _)) = resource(&reader, &game, e, None) else { return };
            read.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let mut found: BTreeMap<&str, usize> = BTreeMap::new();
            for o in (0..virt.saturating_sub(7)).step_by(4) {
                let v = u64::from_le_bytes(d[o..o + 8].try_into().unwrap());
                if let Some(h) = wide.get(&v).or_else(|| narrow.get(&(v & 0xFFFF_FFFF))) {
                    found.entry(h).or_insert(o);
                }
            }
            if !found.is_empty() {
                println!("{e}: {} of them, {:?}", found.len(), found.iter().take(4).collect::<Vec<_>>());
            }
        });
        println!("{} of {} read", read.into_inner(), lines.len());
    }

    /// Every stream of VCS_ENTRY's geometries (or of VCS_FILE in its place) as raw files into the folder VCS_OUT, with an index (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn streams_of_a_model() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let (own, out) = (std::env::var("VCS_FILE").ok().map(PathBuf::from), PathBuf::from(std::env::var("VCS_OUT").unwrap()));
        let (m, _) = Model::open_from(&reader, &game, &std::env::var("VCS_ENTRY").unwrap(), own.as_deref()).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("virtual"), &m.d[..m.virt]).unwrap();
        let res = sixng_core::resource::Resource { sys: m.d[..m.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let shaders = sixng_core::drawable::find_shaders(&res);
        let of: HashMap<usize, usize> = m.l.models.iter().filter(|(_, m)| m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().copied().zip(m.shaders.iter().copied())).collect();
        let mut index = Vec::new();
        for level in 0..4 {
            for (g, s) in m.level(level) {
                let Ok(x) = m.mesh(g) else { continue };
                let put = |name: String, b: Vec<u8>| std::fs::write(out.join(name), b).unwrap();
                put(format!("{level}_{g}_pos"), x.pos.iter().flatten().flat_map(|v| v.to_le_bytes()).collect());
                put(format!("{level}_{g}_idx"), x.idx.iter().flat_map(|v| v.to_le_bytes()).collect());
                put(format!("{level}_{g}_nrm"), (0..x.pos.len()).flat_map(|v| x.normal(v).unwrap_or_default()).flat_map(|v| v.to_le_bytes()).collect());
                put(format!("{level}_{g}_bone"), x.idx.chunks_exact(3).flat_map(|t| x.triangle_bone(t).unwrap_or(0xFFFF).to_le_bytes()).collect());
                x.streams.iter().for_each(|s| put(format!("{level}_{g}_s{}", s.slot), s.data.clone()));
                let t: Vec<_> = shaders.get(of[&g]).map(|s| s.textures.iter().map(|t| json!([t.param_hash, t.hash64])).collect()).unwrap_or_default();
                index.push(json!({ "level": level, "g": g, "list": m.l.models.iter().filter(|(l, m)| *l == level && m.drawable == 0).position(|(_, m)| m.geoms.contains(&g)), "shader": format!("{s:08x}"), "material": of[&g], "follows": x.follows, "streams": x.streams.iter().map(|s| json!([s.slot, s.size, s.format])).collect::<Vec<_>>(), "textures": t }));
            }
        }
        std::fs::write(out.join("index.json"), serde_json::to_string(&json!({ "bones": m.bones.iter().map(|b| json!([b.name, b.parent, b.world])).collect::<Vec<_>>(), "geoms": index })).unwrap()).unwrap();
    }

    /// Where the game's vehicles seat their drivers: the places of the bones of seats, doors, handles and the steering wheel (VCS_GAME,
    /// VCS_NAMES, VCS_OUT: a JSON file). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn driver_sides_of_the_vehicles() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let rows: Vec<serde_json::Value> = vehicle::list(&reader, &game)
            .unwrap()
            .par_iter()
            .filter_map(|v| {
                let m = Model::open(&reader, &game, v.high.as_ref()?).ok()?;
                let wanted = |n: &str| ["seat_", "door_", "handle_", "steer", "dials", "brake", "gas", "handbrake"].iter().any(|w| n.starts_with(w));
                let at: BTreeMap<&str, _> = m.bones.iter().filter(|b| wanted(&b.name)).map(|b| (b.name.as_str(), json!(b.world))).collect();
                Some(json!({ "name": v.name, "class": v.class, "bones": at }))
            })
            .collect();
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&rows).unwrap()).unwrap();
        println!("{} vehicles", rows.len());
    }

    /// The meshes of the instruments' shader (5a693bbe) in the game's vehicles: per level their bones, pictures, box and the part of the
    /// picture they show (VCS_GAME, VCS_NAMES, VCS_OUT: a JSON file). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn instruments_of_the_vehicles() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = vehicle::list(&reader, &game).unwrap();
        let rows: Vec<serde_json::Value> = all
            .par_iter()
            .flat_map_iter(|v| [("near", &v.high), ("far", &v.low)].into_iter().filter_map(|(w, e)| Some((v, w, e.as_ref()?))).collect::<Vec<_>>())
            .filter_map(|(v, which, entry)| {
                let m = Model::open(&reader, &game, entry).ok()?;
                let res = sixng_core::resource::Resource { sys: m.d[..m.virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
                let shaders = sixng_core::drawable::find_shaders(&res);
                let of: HashMap<usize, usize> = m.l.models.iter().filter(|(_, m)| m.drawable == 0).flat_map(|(_, m)| m.geoms.iter().copied().zip(m.shaders.iter().copied())).collect();
                let mut meshes = Vec::new();
                for level in 0..4 {
                    for (g, _) in m.level(level).into_iter().filter(|g| g.1 == 0x5a69_3bbe) {
                        let Ok(x) = m.mesh(g) else { continue };
                        let mut on: BTreeMap<String, usize> = BTreeMap::new();
                        x.idx.chunks_exact(3).for_each(|t| *on.entry(m.bone_name(x.triangle_bone(t)).to_owned()).or_default() += 1);
                        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                        x.pos.iter().for_each(|p| (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(p[k]), hi[k].max(p[k]))));
                        let uv = x.uvs().unwrap_or_default();
                        let (mut a, mut b) = ([f32::MAX; 2], [f32::MIN; 2]);
                        uv.iter().for_each(|p| (0..2).for_each(|k| (a[k], b[k]) = (a[k].min(p[k]), b[k].max(p[k]))));
                        let t: BTreeMap<_, _> = shaders.get(of[&g]).map(|s| s.textures.iter().map(|t| (format!("{:?}", t.param_hash), format!("{:?}", t.hash64))).collect()).unwrap_or_default();
                        // each piece of it: its box and its part of the picture
                        let islands: Vec<_> = cc::islands(&x.pos, &x.idx)
                            .iter()
                            .map(|tris| {
                                let vs: BTreeSet<usize> = tris.iter().flat_map(|t| x.idx[3 * t..3 * t + 3].iter().map(|&i| i as usize)).collect();
                                let span = |of: &dyn Fn(usize) -> f32| vs.iter().map(|&v| of(v)).fold((f32::MAX, f32::MIN), |s, c| (s.0.min(c), s.1.max(c)));
                                let at: Vec<_> = (0..3).map(|k| span(&|v| x.pos[v][k])).collect();
                                let on: Vec<_> = (0..2).map(|k| span(&|v| uv.get(v).map_or(0.0, |u| u[k]))).collect();
                                json!([tris.len(), at, on])
                            })
                            .collect();
                        meshes.push(json!({ "level": level, "g": g, "material": of[&g], "on": on, "lo": lo, "hi": hi, "uv": [a, b], "textures": t, "islands": islands }));
                    }
                }
                let dials = m.bones.iter().any(|b| b.name == "dials");
                Some(json!({ "name": v.name, "class": v.class, "which": which, "dials": dials, "meshes": meshes }))
            })
            .collect();
        std::fs::write(std::env::var("VCS_OUT").unwrap(), serde_json::to_string(&rows).unwrap()).unwrap();
        println!("{} models of {} vehicles", rows.len(), all.len());
    }

    /// The meshes of the emitter shader (29648098) in the game's cars: per level the bones they light, the bytes of their points and how
    /// the bone numbers are kept (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn emitters_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.class.starts_with("cars_")) {
            for (which, entry) in [("near", &v.high), ("far", &v.low)] {
                let Some(m) = entry.as_ref().and_then(|e| Model::open(&reader, &game, e).ok()) else { continue };
                let mut line = format!("{} {which}", v.name);
                for level in 0..3 {
                    for (g, _) in m.level(level).into_iter().filter(|g| g.1 == 0x2964_8098) {
                        let x = m.mesh(g).unwrap();
                        let mut on: BTreeMap<String, usize> = BTreeMap::new();
                        x.idx.chunks_exact(3).for_each(|t| *on.entry(m.bone_name(x.triangle_bone(t)).to_owned()).or_default() += 1);
                        let mut dress: HashMap<([u8; 4], [u8; 4]), usize> = HashMap::new();
                        for p in 0..x.pos.len() {
                            let at = |slot| x.stream(slot).filter(|s| s.size == 4).map_or([0; 4], |s| s.data[4 * p..4 * p + 4].try_into().unwrap());
                            *dress.entry((at(24), at(25))).or_default() += 1;
                        }
                        let mut dress: Vec<_> = dress.into_iter().collect();
                        dress.sort_by_key(|d| std::cmp::Reverse(d.1));
                        dress.truncate(4);
                        line += &format!(" | level {level} mesh {g} follows {:?} s20 {:?} streams {:?} {on:?} {dress:?}", x.follows, x.stream(20).map(|s| (s.size, s.format)), x.streams.iter().map(|s| s.slot).collect::<Vec<_>>());
                    }
                }
                println!("{line}");
            }
        }
    }

    /// Which surface ids the game's cars have, and on what (VCS_GAME, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn surfaces_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all: Vec<_> = vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.class.starts_with("cars_") && v.high.is_some()).collect();
        type Seen = BTreeMap<u8, (HashSet<String>, usize, HashMap<String, usize>, HashMap<u32, usize>, HashMap<[u8; 7], usize>)>;
        let one = |v: &vehicle::Vehicle| -> Result<Seen> {
            let m = Model::open(&reader, &game, v.high.as_ref().unwrap())?;
            let mut seen = Seen::new();
            for (b, shader) in m.level(0) {
                let x = m.mesh(b)?;
                for t in x.idx.chunks_exact(3) {
                    let Some(c) = colours_of(&x, t[0] as usize) else { continue };
                    let d = x.stream(25).filter(|s| s.size == 4).map_or([0; 4], |s| s.data[4 * t[0] as usize..4 * t[0] as usize + 4].try_into().unwrap());
                    let e = seen.entry(c[3]).or_default();
                    e.0.insert(v.name.clone());
                    e.1 += 1;
                    let bone = m.bone_name(x.triangle_bone(t)).trim_end_matches(|c: char| c.is_ascii_digit() || c == '_').to_owned();
                    *e.2.entry(bone).or_default() += 1;
                    *e.3.entry(shader).or_default() += 1;
                    *e.4.entry([c[0], c[1], c[2], d[0], d[1], d[2], d[3]]).or_default() += 1;
                }
            }
            Ok(seen)
        };
        let done: Vec<_> = all.par_iter().map(|v| (v.name.clone(), one(v))).collect();
        let mut sum = Seen::new();
        for (n, r) in done {
            match r {
                Err(e) => println!("{n}: {e:#}"),
                Ok(s) => for (id, x) in s {
                    let e = sum.entry(id).or_default();
                    e.0.extend(x.0);
                    e.1 += x.1;
                    x.2.into_iter().for_each(|(k, n)| *e.2.entry(k).or_default() += n);
                    x.3.into_iter().for_each(|(k, n)| *e.3.entry(k).or_default() += n);
                    x.4.into_iter().for_each(|(k, n)| *e.4.entry(k).or_default() += n);
                },
            }
        }
        fn top<K: std::fmt::Debug + Clone + Ord>(m: &HashMap<K, usize>, n: usize) -> Vec<(K, usize)> {
            let mut v: Vec<_> = m.iter().map(|(k, n)| (k.clone(), *n)).collect();
            v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            v.truncate(n);
            v
        }
        println!("{} cars", all.len());
        for (id, x) in sum {
            println!("{id:02x} cars {} tris {} bones {:?} shaders {:x?} rest {:?}", x.0.len(), x.1, top(&x.2, 7), top(&x.3, 3), top(&x.4, 2));
        }
    }

    /// What hangs on each car's trunk lid and where its rear lamps are (bone, what it opens with, its triangles). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn lids_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all: Vec<_> = vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.class.starts_with("cars_") && v.high.is_some()).collect();
        let mut lines: Vec<String> = all
            .par_iter()
            .filter_map(|v| {
                let x = Model::open(&reader, &game, v.high.as_ref().unwrap()).ok()?;
                let mut on: HashMap<String, usize> = HashMap::new();
                for (g, _) in x.level(0) {
                    let m = x.mesh(g).ok()?;
                    m.idx.chunks_exact(3).for_each(|t| *on.entry(x.bone_name(m.triangle_bone(t))).or_default() += 1);
                }
                let tell = |b: &Bone| format!("{}:{}", b.name, on.get(&b.name).unwrap_or(&0));
                let lid: Vec<String> = x.bones.iter().filter(|b| x.opens(&b.name).as_deref() == Some("boot")).map(tell).collect();
                let lamps: Vec<String> = x.bones.iter().filter(|b| is_light(&b.name) && x.opens(&b.name).as_deref() != Some("boot")).map(|b| b.name.clone()).collect();
                Some(format!("{}|{}|{}", v.name, lid.join(" "), lamps.join(" ")))
            })
            .collect();
        lines.sort();
        lines.iter().for_each(|l| println!("LID {l}"));
    }

    /// How a built car (VCS_FILE) stands beside the stock one: where its bones are, how low its body and its wheels reach. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn stance_of_the_cars() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let cars = std::env::var("VCS_CARS").unwrap();
        let own = std::env::var("VCS_FILE").ok().map(PathBuf::from);
        for v in vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| cars.split(',').any(|c| c == v.name)) {
            let was = Model::open(&reader, &game, v.high.as_ref().unwrap()).unwrap();
            let (is, _) = Model::open_from(&reader, &game, v.high.as_ref().unwrap(), own.as_deref()).unwrap();
            let far = was.bones.iter().zip(&is.bones).map(|(a, b)| (0..3).map(|k| (a.world[3][k] - b.world[3][k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
            println!("== {}: bones {} and {}, the most one is moved {far:.4}", v.name, was.bones.len(), is.bones.len());
            for (what, m) in [("stock", &was), ("built", &is)] {
                for b in m.bones.iter().filter(|b| matches!(b.name.as_str(), "wheel_lf" | "wheel_rf" | "wheel_lr" | "wheel_rr")) {
                    println!("  {what} {} at {:.3?}", b.name, &b.world[3][..3]);
                }
                let mut low: BTreeMap<usize, (f32, f32, usize)> = BTreeMap::new();
                for (_, d) in m.l.models.iter().filter(|(l, _)| *l == 0) {
                    for x in d.geoms.iter().filter_map(|&g| m.mesh(g).ok()) {
                        let l = low.entry(d.drawable).or_insert((f32::MAX, f32::MIN, 0));
                        l.2 += x.idx.len() / 3;
                        x.idx.iter().map(|&v| x.pos[v as usize][2]).for_each(|z| (l.0, l.1) = (l.0.min(z), l.1.max(z)));
                    }
                }
                println!("  {what} drawables, lowest and highest: {low:.3?}");
                // and what is on its lid, by shader
                let mut lid: BTreeMap<(String, bool, bool), usize> = BTreeMap::new();
                for (g, shader) in m.level(0) {
                    let x = m.mesh(g).unwrap();
                    x.idx.chunks_exact(3).map(|t| m.bone_name(x.triangle_bone(t))).filter(|n| m.opens(n).as_deref() == Some("boot")).for_each(|n| *lid.entry((n, shader == LAMP_GLASS, shader == 0x29648098)).or_default() += 1);
                }
                println!("  {what} lid (bone, lamp glass, shines): {lid:?}; empty: {:?}", m.bones.iter().filter(|b| m.opens(&b.name).as_deref() == Some("boot") && !lid.keys().any(|k| k.0 == b.name)).map(|b| &b.name).collect::<Vec<_>>());
            }
        }
    }

    /// The marks (the bytes beside the surface's number) that a new part in body paint takes from each of the game's cars, and what most of
    /// the stock paint has. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn marks_new_paint_takes() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all: Vec<_> = vehicle::list(&reader, &game).unwrap().into_iter().filter(|v| v.class.starts_with("cars_") && v.high.is_some()).collect();
        let one = |v: &vehicle::Vehicle| -> Result<String> {
            let x = Model::open(&reader, &game, v.high.as_ref().unwrap())?;
            let geoms = x.level(0);
            let meshes: HashMap<usize, Mesh> = geoms.iter().map(|g| Ok((g.0, x.mesh(g.0)?))).collect::<Result<_>>()?;
            let skins = x.skins();
            let bare = |g: usize| skins.get(&g).is_none_or(|s| matches!(s.0, 0 | NO_PICTURE | WHITE) && (s.1 == 0 || BUMPS.contains(&s.1)));
            let marks = |g: usize, v: usize| -> Option<[u8; 8]> { [24, 25].iter().filter_map(|&k| meshes[&g].stream(k).filter(|s| s.size == 4).map(|s| s.data[4 * v..4 * v + 4].to_vec())).collect::<Vec<_>>().concat().try_into().ok() };
            let (mut best, mut count) = (None::<((bool, usize), usize, usize)>, HashMap::<[u8; 7], usize>::new());
            for (g, shader) in geoms.iter().filter(|g| bare(g.0)) {
                let m = &meshes[g];
                let on: Vec<usize> = m.idx.chunks_exact(3).map(|t| t[0] as usize).filter(|&v| colours_of(m, v).is_some_and(|c| c[3] == 0)).collect();
                let n = (BODY.contains(shader), on.len());
                if n.1 > 0 && best.is_none_or(|b| n > b.0) {
                    best = Some((n, *g, on[0]));
                }
                on.iter().filter_map(|&v| marks(*g, v)).for_each(|b| *count.entry([b[0], b[1], b[2], b[3], b[5], b[6], b[7]]).or_default() += 1);
            }
            let Some((_, g, v)) = best else { return Ok("no bare paint".into()) };
            let most = count.iter().max_by_key(|c| (c.1, c.0));
            Ok(format!("{:?} most {:?}", marks(g, v), most))
        };
        let mut lines: Vec<String> = all.par_iter().map(|v| format!("{} {}", v.name, one(v).unwrap_or_else(|e| format!("{e:#}")))).collect();
        lines.sort();
        lines.iter().for_each(|l| println!("{l}"));
    }

    /// Research (2026-12-21): where UV set 30 of the body paint lies at each detail level of a built model (`VCS_FILE`).
    #[test]
    #[ignore]
    fn wear_of_the_levels() {
        let x = match std::env::var("VCS_ENTRY") {
            Ok(entry) => {
                let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
                let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
                Model::open(&reader, &game, &entry).unwrap()
            }
            Err(_) => {
                let (d, tag) = ms::open(std::fs::read(std::env::var("VCS_FILE").unwrap()).unwrap());
                Model::new(d, tag.unwrap()).unwrap()
            }
        };
        for level in 0..4 {
            for (g, shader) in x.level(level) {
                let m = x.mesh(g).unwrap();
                if !BODY.contains(&shader) || m.stream(30).is_none() {
                    continue;
                }
                let (mut unworn_n, mut zero, mut other) = (0, 0, 0);
                for v in 0..m.pos.len() {
                    let uv = m.uv_at(v, 30).unwrap();
                    if unworn(uv) { unworn_n += 1 } else if uv[0].abs() < 0.004 && uv[1].abs() < 0.004 { zero += 1 } else { other += 1 }
                }
                println!("level {level} geometry {g} shader {shader:08x}: {} points, unworn {unworn_n}, at (0,0) {zero}, worn {other}", m.pos.len());
                let mut ids: std::collections::BTreeMap<u8, usize> = Default::default();
                if let Some(c) = m.stream(24).filter(|c| c.size == 4) {
                    for v in 0..m.pos.len() {
                        *ids.entry(c.data[4 * v + 3]).or_default() += 1;
                    }
                }
                println!("  surfaces {ids:02x?}");
                let mut full: std::collections::BTreeMap<(String, [u8; 4]), usize> = Default::default();
                if let Some(c) = m.stream(24).filter(|c| c.size == 4) {
                    for t in m.idx.chunks_exact(3) {
                        let v = t[0] as usize;
                        let b: [u8; 4] = c.data[4 * v..4 * v + 4].try_into().unwrap();
                        if b[3] <= 5 || (0x3b..=0x4d).contains(&b[3]) {
                            *full.entry((x.bone_name(m.triangle_bone(t)).to_string(), b)).or_default() += 1;
                        }
                    }
                }
                for ((bone, b), n) in full.iter().filter(|(_, n)| **n > 20) {
                    println!("    {bone} {b:02x?} x{n}");
                }
                if level == 0 && std::env::var_os("VCS_UV28").is_some() {
                    // where the paint's UV 28 and 29 point, by bone: the most common places
                    let mut at: std::collections::BTreeMap<(String, [i32; 2]), usize> = Default::default();
                    if let Some(c) = m.stream(24).filter(|c| c.size == 4) {
                        for t in m.idx.chunks_exact(3) {
                            let v = t[0] as usize;
                            if c.data[4 * v + 3] <= 5 || (0x3b..=0x4d).contains(&c.data[4 * v + 3]) {
                                let uv = m.uv_at(v, 28).unwrap_or_default();
                                *at.entry((x.bone_name(m.triangle_bone(t)), [(uv[0] * 100.0).round() as i32, (uv[1] * 100.0).round() as i32])).or_default() += 1;
                            }
                        }
                    }
                    let mut v: Vec<_> = at.into_iter().collect();
                    v.sort_by_key(|x| std::cmp::Reverse(x.1));
                    for ((bone, uv), n) in v.iter().take(12) {
                        println!("    uv28 {bone} {:.2},{:.2} x{n}", uv[0] as f32 / 100.0, uv[1] as f32 / 100.0);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod research_many_bones {
    use super::*;

    /// Research (2026-12-21): how a model of more than 255 bones (futo: 296) ties the vertices of its doors to bones past 255:
    /// per geometry, the size of the bone numbers (stream 20) and, for vertices that stream 33 binds to a bone past 255, which
    /// bone stream 20 names. VCS_ENTRY (or VCS_FILE), VCS_GAME, VCS_NAMES. Only looks.
    #[test]
    #[ignore]
    fn bones_past_255() {
        let x = match std::env::var("VCS_ENTRY") {
            Ok(entry) => {
                let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
                let reader = Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
                Model::open(&reader, &game, &entry).unwrap()
            }
            Err(_) => {
                let (d, tag) = ms::open(std::fs::read(std::env::var("VCS_FILE").unwrap()).unwrap());
                Model::new(d, tag.unwrap()).unwrap()
            }
        };
        let opening: Vec<(usize, String)> = x.bones.iter().enumerate().filter(|(_, b)| ["door", "boot", "bonnet"].iter().any(|w| b.name.contains(w))).map(|(i, b)| (i, b.name.clone())).collect();
        println!("{} bones; doors, boot, bonnet: {opening:?}", x.bones.len());
        for level in 0..4 {
            for (g, shader) in x.level(level) {
                let Ok(m) = x.mesh(g) else { continue };
                let size = m.stream(20).map(|s| s.size);
                let mut past: std::collections::BTreeMap<(String, String), usize> = Default::default();
                let mut high_in_20 = 0;
                for v in 0..m.pos.len() {
                    if m.bone(v).is_some_and(|b| b > 255) {
                        high_in_20 += 1;
                    }
                    if let Some(b) = m.bound(v).filter(|b| *b > 255) {
                        *past.entry((x.bone_name(Some(b)), x.bone_name(m.bone(v)))).or_default() += 1;
                    }
                }
                // vertices of the doors, boot and bonnet: by the bone number and by what stream 33 binds them to
                let opening_bones: Vec<u16> = opening.iter().map(|o| o.0 as u16).collect();
                let mut on: std::collections::BTreeMap<(String, String), usize> = Default::default();
                for v in 0..m.pos.len() {
                    let (b, t) = (m.bone(v), m.bound(v));
                    if b.is_some_and(|b| opening_bones.contains(&b)) || t.is_some_and(|t| opening_bones.contains(&t)) {
                        *on.entry((x.bone_name(b), t.map_or("-".into(), |t| x.bone_name(Some(t))))).or_default() += 1;
                    }
                }
                if level == 0 && !on.is_empty() {
                    println!("level 0 geometry {g} shader {shader:08x} ({} points, stream 20 size {size:?}): opening parts {on:?}", m.pos.len());
                }
                if std::env::var_os("VCS_ALL").is_some() && (!past.is_empty() || high_in_20 > 0 || level == 0) {
                    println!("level {level} geometry {g} shader {shader:08x}: {} points, stream 20 size {size:?}, stream 33 {:?}, bone>255 in 20: {high_in_20}", m.pos.len(), m.stream(33).map(|s| s.size));
                    for ((bound, named), n) in past.iter().take(8) {
                        println!("    bound to {bound}, numbered {named}: {n}");
                    }
                }
            }
        }
    }
}
