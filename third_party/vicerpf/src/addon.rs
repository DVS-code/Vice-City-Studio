//! Vice City Studio: add-on vehicles, a new car that keeps its donor (docs/FORMAT.md has no section yet;
//! Vice City Studio's KNOWLEDGE.md "Add-on cars" has the game runs).
//!
//! An add-on is a copy of a stock vehicle (the donor) under a new name, every file of it added to the archives
//! the donor's are in, so the donor stays as it is:
//!
//! - `vehicle_metadata.rpf/<new>/vehicleinfo.zmt`: the donor's, with the model name (both strings: the model's and
//!   the one field 0xC07308CA names, written in place, so the new name is at most as long as the donor's), the
//!   model's 64-bit key (12 places in ambulance's), the joaats of the paths of its own files (member 0x42A27F04 of
//!   record 0xE59AA857: `<model>/vehicleinfostr`, `/hullinfo`, `/handlinginfo`; with the donor's paths the game
//!   reads the donor's files and draws no body) and its records' names (members `name`: they are the vehicle's
//!   own, and two vehicles with one name crash the game when the second spawns) changed;
//! - `vehicleinfostr`, `hullinfo`, `handlinginfo`, `lights` (those the donor has): the donor's, its model key
//!   changed (each holds it once at most);
//! - the donor's fragments (`<donor>.zft`, `_mid`, `_hi`), or built ones, as `<new>.zft`...; built add-on parts of the
//!   donor (`<donor>_<part>`) as `<new>_<part>`, their keys changed in the vehicleinfo;
//! - `vehiclecontent.zmt.vcsadd`: the new vehicleinfo added to the index's root file list (member 0xBDA5F9F5),
//!   without which the game never loads it;
//! - `vehicles_<class>.zmt.vcsadd`: copies of the donor's two records in its class's manifest (0x06B510A2 and the
//!   LOD set 0x35113883), named for the new model, the LOD set naming the new fragments.
//!
//! - `lights_and_vehicleinfo.zmt.vcsadd`: every record of the new vehicleinfo put into the game's list of all vehicles
//!   (pso/items.rs, `records`), which the garages and the phone's car app go by;
//! - with a name of its own (`title`): the 13 languages' `global` texts of the new car's name, maker and both together, under
//!   labels of its own (pso/handling.rs, `labels`).
//!
//! - `vehiclehandling.zmt.vcsadd`: a copy of the donor's handling under the new name, which the new vehicleinfo names
//!   (member 0xEC41BD9C, and 0xFB1F80FF of its upgrades' records: the engine), so that the two can be tuned apart (pso/handling.rs).
//!
//! - `gameconfig.zmt.vcsadd`: room for the new models. The game keeps what it knows of its vehicles' models in five pools
//!   (`POOLS`), nearly full as they are: with two new cars made of dominator9, 37 models each, it stopped while loading
//!   (2026-12-23, the check at image+0x37730DE).
//!
//! A LOD set also holds the points of light the game draws on the model's lamps when they are on (one per bulb or LED
//! of it), by the lamps' bones. They are no part of the fragments: a car with another body shows them where the lamps
//! of the car before it were. `{"unlit": [...]}` empties them for the models it names, as they are for most models.
//!
//! The two `.vcsadd` files are a converted form (unconvert.rs): every installed mod's are applied in load order to
//! the game's entry, so two add-on cars do not undo each other's. Tested in game with ambulance as the donor:
//! the add-on draws whole beside the donor, both spawned in one run, and after a restart (runs ad16 to ad19).

use crate::Ctx;
use anyhow::{bail, ensure, Context, Result};
use std::path::{Path, PathBuf};
use vicerpf_core::hash::{joaat, name64};
use vicerpf_core::rpf::Archive;
use vicerpf_core::write;

/// The game's languages, as their archives in data.rpf/data/lang are named.
const LANGUAGES: [&str; 13] = ["american", "brazilian", "chinesesimp", "chinesetrad", "french", "german", "italian", "japanese", "korean", "mexican", "polish", "russian", "spanish"];

/// The converted form's extension: `<entry>.vcsadd`.
pub const EXT: &str = "vcsadd";

const METADATA: &str = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf";
const CLASSES: &str = "levels/americas/vehicles/vehicles_";
/// The handling of every vehicle.
const HANDLING: &str = "data.rpf/data/vehiclehandling.zmt";
/// The game's settings, the sizes of its pools among them.
const CONFIG: &str = "data.rpf/data/gameconfig.zmt";
/// The pools of what a vehicle's model carries with it, filled where image+0x37711B0 makes one: 472, 64, 24, 16 and 24 bytes each, with
/// room for 100, 50, 11, 120 and 50.
const POOLS: [u32; 5] = [0x5659_2A7C, 0x1686_7620, 0xF9E0_C186, 0xE160_FB58, 0x1C65_2231];
/// How many vehicles' models they are to have room for: 2.4 MB in all.
const MODELS: u32 = 4000;
/// The vehicle index's root struct (vehiclecontent.zmt) and its list of root files.
const INDEX_ROOT: u32 = 0x3021_E8C0;
const ROOT_FILES: usize = 0x80;
/// The char block of a PSIN: long strings' text.
const CHARS: u32 = 0x10;
/// A class manifest's root (vehicles_<class>.zmt), its list of records, and the two record types a vehicle has.
const MANIFEST_ROOT: u32 = 0x70A0_6C31;
const RECORDS: usize = 0x28;
const MODEL_RECORD: (u32, usize) = (0x06B5_10A2, 0x38);
const LOD_RECORD: (u32, usize) = (0x3511_3883, 0xB0);
/// Of a LOD set: the points of light (x, y, z, and which of its lamp's it is, 0 to 1), and which of them each lamp has
/// (a map of the bone's joaat to the first and how many).
const LIGHT_POINTS: usize = 0x70;
const LIGHT_LAMPS: usize = 0xA0;
/// Fragments by detail, as the game names them.
const DETAILS: [&str; 3] = ["", "_mid", "_hi"];
/// The files of a vehicle's folder in the metadata besides vehicleinfo; the first three are named in its
/// vehicleinfo by the joaat of their path.
const OWN_FILES: [&str; 4] = ["vehicleinfostr", "hullinfo", "handlinginfo", "lights"];

/// Where stickers go on the glass (sticker_layout_presets.zmt): the root, its list of places (a name and an array of shapes, 24 bytes)
/// and the shapes (40 bytes: a name at 0, and halves from 12 on, 1 by the width and height, and a half less the middle).
const PLACES_ROOT: u32 = 0xDE5A_FE2D;
const PLACE: (u32, usize) = (0xB0DD_20CB, 24);
const SHAPE: (u32, usize) = (0xE2D9_C73A, 40);

/// What a `.vcsadd` file adds: `{"root_files": [...]}` to vehiclecontent.zmt (`<model>/vehicleinfo`), `{"models":
/// [{"like": donor, "name": new}]}` to a vehicles_<class>.zmt; `{"unlit": [model]}`, whose points of light it takes out
/// of one; and `{"lit": {model: {lamp bone: [[x, y, z], ...]}}}`, the points of light a model has instead (in its space).
/// `{"sticker_places": [{"like": place, "shape": its shape, "name": new, "at": [x, y], "size": [w, h]}]}` (names as eight hex digits) to
/// sticker_layout_presets.zmt: a place more, with that one shape, its middle and size in the glass's last UV set.
#[derive(Default)]
pub struct Add {
    pub root_files: Vec<String>,
    pub models: Vec<Model>,
    pub unlit: Vec<String>,
    pub lit: Vec<(String, Vec<(String, Vec<[f32; 3]>)>)>,
    /// to vehiclehandling.zmt (pso/handling.rs)
    pub handling: Vec<crate::pso::handling::Entry>,
    pub places: Vec<StickerPlace>,
}

#[derive(Debug, PartialEq)]
pub struct StickerPlace {
    like: u32,
    shape: u32,
    name: u32,
    at: [f32; 2],
    size: [f32; 2],
}

impl StickerPlace {
    fn parse(v: &serde_json::Value) -> Result<StickerPlace> {
        let o = v.as_object().context("a sticker's place is not an object")?;
        ensure!(o.keys().all(|k| ["like", "shape", "name", "at", "size"].contains(&k.as_str())), "a sticker's place holds more than like, shape, name, at and size");
        let name = |k: &str| o.get(k).and_then(|x| x.as_str()).filter(|x| x.len() == 8).and_then(|x| u32::from_str_radix(x, 16).ok()).with_context(|| format!("a sticker's place: {k} is not eight hex digits"));
        let two = |k: &str| {
            let n: Vec<f32> = o.get(k).and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_f64()).map(|x| x as f32).collect();
            <[f32; 2]>::try_from(n).ok().with_context(|| format!("a sticker's place: {k} is not two numbers"))
        };
        let p = StickerPlace { like: name("like")?, shape: name("shape")?, name: name("name")?, at: two("at")?, size: two("size")? };
        ensure!(p.size.iter().all(|s| (0.001..=4.0).contains(s)) && p.at.iter().all(|a| (-4.0..=4.0).contains(a)), "a sticker's place: too small, too large or too far off");
        Ok(p)
    }
}


impl Add {
    fn parse(text: &str) -> Result<Add> {
        let v: serde_json::Value = serde_json::from_str(text)?;
        let o = v.as_object().context("not a JSON object")?;
        let mut add = Add::default();
        for (k, x) in o {
            if k == "lit" {
                for (model, lamps) in x.as_object().context("lit is not an object")? {
                    let mut own = Vec::new();
                    for (bone, points) in lamps.as_object().with_context(|| format!("the lamps of {model} are not an object"))? {
                        let points = points.as_array().with_context(|| format!("{model} {bone}: not a list"))?;
                        let points = points
                            .iter()
                            .map(|q| {
                                let q = q.as_array().filter(|q| q.len() == 3).with_context(|| format!("{model} {bone}: a point is not [x, y, z]"))?;
                                let c = q.iter().map(|c| c.as_f64().map(|c| c as f32).filter(|c| c.is_finite())).collect::<Option<Vec<f32>>>();
                                c.map(|c| [c[0], c[1], c[2]]).with_context(|| format!("{model} {bone}: a point is not three numbers"))
                            })
                            .collect::<Result<Vec<_>>>()?;
                        ensure!(!points.is_empty() && points.len() <= u16::MAX as usize, "{model} {bone}: {} points", points.len());
                        own.push((bone.clone(), points));
                    }
                    add.lit.push((model.clone(), own));
                }
                continue;
            }
            let list = x.as_array().with_context(|| format!("{k} is not a list"))?;
            match k.as_str() {
                "root_files" => {
                    for f in list {
                        add.root_files.push(f.as_str().context("a root file is not a string")?.to_string());
                    }
                }
                "models" => {
                    for m in list {
                        let m = m.as_object().context("a model is not an object")?;
                        ensure!(m.keys().all(|k| k == "like" || k == "name"), "a model holds more than like and name");
                        let get = |k: &str| m.get(k).and_then(|x| x.as_str()).map(str::to_string).with_context(|| format!("a model has no {k}"));
                        add.models.push(Model { like: get("like")?, name: get("name")? });
                    }
                }
                "handling" => add.handling = list.iter().map(crate::pso::handling::Entry::parse).collect::<Result<_>>()?,
                "unlit" => {
                    for m in list {
                        add.unlit.push(m.as_str().context("an unlit model is not a string")?.to_string());
                    }
                }
                "sticker_places" => add.places = list.iter().map(StickerPlace::parse).collect::<Result<_>>()?,
                _ => bail!("{k}: not root_files, models, unlit, lit, handling or sticker_places"),
            }
        }
        Ok(add)
    }
}

pub struct Model {
    /// the donor
    pub like: String,
    /// the new model
    pub name: String,
}

/// A PSIN file in parts: everything before the first block (header, block table, padding), the blocks, and
/// the sections after them.
struct Psin {
    head: Vec<u8>,
    types: Vec<u32>,
    blocks: Vec<Vec<u8>>,
    tail: Vec<u8>,
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("past the end")?.try_into().unwrap()))
}
fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("past the end")?.try_into().unwrap()))
}
/// A reference: the block (from 1) in the low 20 bits, the offset in the next 36.
fn deref(r: u64) -> Result<(usize, usize)> {
    let b = (r & 0xF_FFFF) as usize;
    ensure!(b > 0, "a null reference");
    Ok((b - 1, ((r >> 20) & ((1 << 36) - 1)) as usize))
}
fn mkref(b: usize, o: usize) -> u64 {
    (b as u64 + 1) | ((o as u64) << 20)
}

impl Psin {
    fn read(d: &[u8]) -> Result<Psin> {
        ensure!(d.len() >= 16 && d.starts_with(b"PSIN"), "not a PSIN file");
        let plen = u32::from_be_bytes(d[4..8].try_into().unwrap()) as usize;
        ensure!(plen <= d.len(), "the PSIN section is longer than the file");
        let (mut o, mut types, mut sizes) = (8, Vec::new(), Vec::new());
        while o + 16 <= plen && d[o + 8..o + 16] == [0xAA; 8] {
            types.push(u32_at(d, o)?);
            sizes.push(u32_at(d, o + 4)? as usize);
            o += 16;
        }
        let first = (o + 15) & !15;
        let (mut p, mut blocks) = (first, Vec::new());
        for s in sizes {
            ensure!(p + s <= plen, "a block runs past the PSIN section");
            blocks.push(d[p..p + s].to_vec());
            p = (p + s + 15) & !15;
        }
        Ok(Psin { head: d[..first].to_vec(), types, blocks, tail: d[plen..].to_vec() })
    }

    /// The file again: blocks 16-aligned with zeros between them (as the game's are), the lengths and the
    /// checksum written again.
    fn write(&self) -> Vec<u8> {
        let mut o = self.head.clone();
        for (i, b) in self.blocks.iter().enumerate() {
            o[8 + 16 * i + 4..8 + 16 * i + 8].copy_from_slice(&(b.len() as u32).to_le_bytes());
        }
        for b in &self.blocks {
            o.extend_from_slice(b);
            o.resize((o.len() + 15) & !15, 0);
        }
        let n = o.len() as u32;
        o[4..8].copy_from_slice(&n.to_be_bytes());
        o.extend_from_slice(&self.tail);
        crate::pso::checksum(&mut o);
        o
    }

    fn block_of(&self, ty: u32) -> Result<usize> {
        let mut it = self.types.iter().enumerate().filter(|t| *t.1 == ty).map(|t| t.0);
        let b = it.next().with_context(|| format!("no block of type {ty:08x}"))?;
        ensure!(it.next().is_none(), "more than one block of type {ty:08x}");
        Ok(b)
    }

    /// An array { u32 count, u32 capacity, u64 reference } at `at` of block `b`.
    fn array(&self, b: usize, at: usize) -> Result<(usize, u64)> {
        Ok((u32_at(&self.blocks[b], at)? as usize, u64_at(&self.blocks[b], at + 8)?))
    }
    fn set_array(&mut self, b: usize, at: usize, count: usize, r: u64) {
        let d = &mut self.blocks[b];
        d[at..at + 4].copy_from_slice(&(count as u32).to_le_bytes());
        d[at + 4..at + 8].copy_from_slice(&(count as u32).to_le_bytes());
        d[at + 8..at + 16].copy_from_slice(&r.to_le_bytes());
    }

    /// `bytes` at the end of block `b`, at a multiple of `align`; where they went.
    fn append(&mut self, b: usize, bytes: &[u8], align: usize) -> usize {
        let d = &mut self.blocks[b];
        d.resize((d.len() + align - 1) / align * align, 0);
        let o = d.len();
        d.extend_from_slice(bytes);
        o
    }

    /// An array's items moved to the end of their block when they are not there already, so items can be
    /// added after them; its reference after that.
    fn at_end(&mut self, holder: usize, at: usize, stride: usize, align: usize) -> Result<(usize, usize, usize)> {
        let (count, r) = self.array(holder, at)?;
        let (b, o) = deref(r)?;
        ensure!(o + stride * count <= self.blocks[b].len(), "an array runs past its block");
        if o + stride * count == self.blocks[b].len() {
            return Ok((count, b, o));
        }
        let items = self.blocks[b][o..o + stride * count].to_vec();
        let no = self.append(b, &items, align);
        self.set_array(holder, at, count, mkref(b, no));
        Ok((count, b, no))
    }

    /// A 16-byte string: inline (flag byte 0x80 | length at +15) or { reference into the char block, u16 length, ... }.
    fn string(&self, b: usize, o: usize) -> Result<String> {
        let x = self.blocks[b].get(o..o + 16).context("a string past its block")?;
        if x[15] & 0x80 != 0 {
            let n = (x[15] & 0x7F) as usize;
            ensure!(n <= 15, "an inline string of {n} bytes");
            return Ok(String::from_utf8_lossy(&x[..n]).into_owned());
        }
        let (cb, co) = deref(u64_at(x, 0)?)?;
        let n = u16::from_le_bytes([x[8], x[9]]) as usize;
        let t = self.blocks.get(cb).and_then(|c| c.get(co..co + n)).context("a string's text past its block")?;
        Ok(String::from_utf8_lossy(t).into_owned())
    }
}

/// A PSIN file with `add` at the end of its blocks (one each).
pub(crate) fn longer(data: &[u8], add: &[Vec<u8>]) -> Result<Vec<u8>> {
    let mut p = Psin::read(data)?;
    ensure!(p.blocks.len() == add.len(), "{} blocks, additions to {}", p.blocks.len(), add.len());
    p.blocks.iter_mut().zip(add).for_each(|(b, a)| b.extend_from_slice(a));
    Ok(p.write())
}

/// Applies `.vcsadd` files (their texts, in load order) to an entry's data; `game`: the entry before any mod's changes.
pub fn apply(game: &[u8], data: &[u8], adds: &[(String, PathBuf)]) -> Result<Vec<u8>> {
    let mut p = Psin::read(data)?;
    let adds = adds.iter().map(|(text, path)| Ok((Add::parse(text).with_context(|| format!("reading {}", path.display()))?, path))).collect::<Result<Vec<_>>>()?;
    for (add, path) in &adds {
        for f in &add.root_files {
            add_root_file(&mut p, f).with_context(|| format!("{}: root file {f}", path.display()))?;
        }
        for m in &add.models {
            add_model(&mut p, m).with_context(|| format!("{}: model {}", path.display(), m.name))?;
        }
        for s in &add.places {
            add_place(&mut p, s).with_context(|| format!("{}: the sticker's place {:08X}", path.display(), s.name))?;
        }
    }
    // after every mod's new cars: one made of a car that another mod changes has that car's lamps
    for (add, path) in &adds {
        unlight(&mut p, &add.unlit).with_context(|| path.display().to_string())?;
    }
    // then their own
    for (add, path) in &adds {
        for (model, lamps) in &add.lit {
            light(&mut p, model, lamps).with_context(|| format!("{}: the points of light of {model}", path.display()))?;
        }
    }
    let mut out = p.write();
    for (add, path) in &adds {
        out = crate::pso::handling::add(game, out, &add.handling).with_context(|| path.display().to_string())?;
    }
    Ok(out)
}

/// `text` added to vehiclecontent.zmt's root files, unless it is there (in any letter case).
fn add_root_file(p: &mut Psin, text: &str) -> Result<()> {
    ensure!(!text.is_empty() && text.is_ascii() && !text.contains('\0'), "not a file name");
    let root = p.block_of(INDEX_ROOT).context("not the vehicle index (vehiclecontent.zmt)")?;
    let (count, r) = p.array(root, ROOT_FILES)?;
    let (sb, off) = deref(r)?;
    for k in 0..count {
        if p.string(sb, off + 16 * k)?.eq_ignore_ascii_case(text) {
            return Ok(());
        }
    }
    let (count, sb, off) = p.at_end(root, ROOT_FILES, 16, 16)?;
    let rec = if text.len() <= 14 {
        let mut r = text.as_bytes().to_vec();
        r.resize(15, 0);
        r.push(0x80 | text.len() as u8);
        r
    } else {
        let cb = p.block_of(CHARS)?;
        let mut t = text.as_bytes().to_vec();
        t.push(0);
        let so = p.append(cb, &t, 1);
        let mut r = mkref(cb, so).to_le_bytes().to_vec();
        r.extend_from_slice(&(text.len() as u16).to_le_bytes());
        r.extend_from_slice(&(text.len() as u16 + 1).to_le_bytes());
        r.extend_from_slice(&1u32.to_le_bytes());
        r
    };
    p.blocks[sb].extend_from_slice(&rec);
    p.set_array(root, ROOT_FILES, count + 1, mkref(sb, off));
    Ok(())
}

/// A number from 0.0001 on as a half, rounded (and 0).
fn half(v: f32) -> u16 {
    let sign = if v < 0.0 { 0x8000 } else { 0 };
    let a = v.abs();
    if a < 6.2e-5 {
        return 0;
    }
    // the exponent's bias goes from 127 to 15, and 13 bits of the fraction go
    sign | (((a.to_bits() + 0x1000) >> 13) - (112 << 10)) as u16
}

/// A place for stickers made after one of the game's; what a later mod puts under the same name is the one that counts.
fn add_place(p: &mut Psin, s: &StickerPlace) -> Result<()> {
    let root = p.block_of(PLACES_ROOT).context("not the places of stickers (sticker_layout_presets.zmt)")?;
    let (pb, sb) = (p.block_of(PLACE.0)?, p.block_of(SHAPE.0)?);
    let (count, b, o) = p.at_end(root, 0, PLACE.1, 8)?;
    ensure!(b == pb, "the list of places is not of places");
    let at = |p: &Psin, name: u32| (0..count).map(|k| o + PLACE.1 * k).find(|&q| u32_at(&p.blocks[pb], q).is_ok_and(|n| n == name));
    let like = at(p, s.like).with_context(|| format!("the game has no place {:08X}", s.like))?;
    let (shapes, r) = p.array(pb, like + 8)?;
    let (from, so) = deref(r)?;
    ensure!(from == sb, "the shapes of a place are not shapes");
    let shape = (0..shapes).map(|k| so + SHAPE.1 * k).find(|&q| u32_at(&p.blocks[sb], q).is_ok_and(|n| n == s.shape)).with_context(|| format!("no shape {:08X} in it", s.shape))?;
    let mut new = p.blocks[sb].get(shape..shape + SHAPE.1).context("a shape past its block")?.to_vec();
    for (i, v) in [1.0 / s.size[0], 1.0 / s.size[1], 0.5 - s.at[0], 0.5 - s.at[1]].into_iter().enumerate() {
        new[12 + 2 * i..14 + 2 * i].copy_from_slice(&half(v).to_le_bytes());
    }
    let to = p.append(sb, &new, 8);
    let q = match at(p, s.name) {
        Some(q) => q,
        None => {
            let mut place = p.blocks[pb][like..like + PLACE.1].to_vec();
            place[..4].copy_from_slice(&s.name.to_le_bytes());
            p.blocks[pb].extend_from_slice(&place);
            p.set_array(root, 0, count + 1, mkref(b, o));
            o + PLACE.1 * count
        }
    };
    p.set_array(pb, q + 8, 1, mkref(sb, to));
    Ok(())
}

/// The model `m.name` added to a class manifest as copies of `m.like`'s records, unless it is there.
fn add_model(p: &mut Psin, m: &Model) -> Result<()> {
    let (like, new) = (name64(&m.like), name64(&m.name));
    let root = p.block_of(MANIFEST_ROOT).context("not a vehicle class manifest (vehicles_<class>.zmt)")?;
    let (count, r) = p.array(root, RECORDS)?;
    let (rb, ro) = deref(r)?;
    let mut recs = std::collections::BTreeMap::new();
    for k in 0..count {
        let (b, o) = deref(u64_at(&p.blocks[rb], ro + 8 * k)?)?;
        match u64_at(&p.blocks[b], o + 8)? {
            n if n == new => return Ok(()),
            n if n == like => {
                recs.insert(p.types[b], (b, o));
            }
            _ => {}
        }
    }
    // a vehicle has both records, an add-on part of it (a bonnet, a spoiler) the LOD set alone
    ensure!(!recs.is_empty(), "{} has no record here", m.like);
    // the names of the LOD set: the donor's fragments, each made the new model's
    let renamed = |n: u64| DETAILS.iter().find(|d| name64(&format!("{}{d}", m.like)) == n).map_or(n, |d| name64(&format!("{}{d}", m.name)));
    let mut added = Vec::new();
    if let Some(&(tb, to)) = recs.get(&MODEL_RECORD.0) {
        let mut tr = p.blocks[tb].get(to..to + MODEL_RECORD.1).context("a record past its block")?.to_vec();
        tr[8..16].copy_from_slice(&new.to_le_bytes());
        let o1 = p.append(tb, &tr, 8);
        added.push(mkref(tb, o1));
    }
    if let Some(&(lb, lo)) = recs.get(&LOD_RECORD.0) {
        let (hb, ho) = deref(u64_at(&p.blocks[lb], lo + 0x18)?)?;
        let (c, nr) = p.array(hb, ho + 8)?;
        let (nb, no) = deref(nr)?;
        let names = (0..c).map(|k| u64_at(&p.blocks[nb], no + 8 * k).map(renamed)).collect::<Result<Vec<u64>>>()?;
        let bytes: Vec<u8> = names.iter().flat_map(|n| n.to_le_bytes()).collect();
        let on = p.append(nb, &bytes, 8);
        let mut holder = p.blocks[hb].get(ho..ho + 24).context("a holder past its block")?.to_vec();
        holder[8..12].copy_from_slice(&(c as u32).to_le_bytes());
        holder[12..16].copy_from_slice(&(c as u32).to_le_bytes());
        holder[16..24].copy_from_slice(&mkref(nb, on).to_le_bytes());
        let oh = p.append(hb, &holder, 8);
        let mut rec = p.blocks[lb].get(lo..lo + LOD_RECORD.1).context("a record past its block")?.to_vec();
        rec[8..16].copy_from_slice(&new.to_le_bytes());
        rec[0x18..0x20].copy_from_slice(&mkref(hb, oh).to_le_bytes());
        let o4 = p.append(lb, &rec, 16);
        added.push(mkref(lb, o4));
    }
    let (count, rb, ro) = p.at_end(root, RECORDS, 8, 8)?;
    for a in &added {
        p.blocks[rb].extend_from_slice(&a.to_le_bytes());
    }
    p.set_array(root, RECORDS, count + added.len(), mkref(rb, ro));
    Ok(())
}

/// The points of light of `models` taken out of a class manifest. Most add-on parts have none, and some have no record.
/// Their lamps stay in the table, with none: the game looks up each lamp it lights, and one that isn't there can get
/// another lamp's points. Seen in the game (2026-12-21): a converted willard whose table had no bootlight_m (a lamp the
/// game keeps on) showed its third brake light's point at all times, engine off too; with bootlight_m kept, with no
/// points, it didn't, though that point was still point 4 and still the first slot of bootlight_m's group.
fn unlight(p: &mut Psin, models: &[String]) -> Result<()> {
    if models.is_empty() {
        return Ok(());
    }
    let names: std::collections::BTreeSet<u64> = models.iter().map(|m| name64(m)).collect();
    let root = p.block_of(MANIFEST_ROOT).context("not a vehicle class manifest (vehicles_<class>.zmt)")?;
    let (count, r) = p.array(root, RECORDS)?;
    let (rb, ro) = deref(r)?;
    for k in 0..count {
        let (b, o) = deref(u64_at(&p.blocks[rb], ro + 8 * k)?)?;
        if p.types[b] == LOD_RECORD.0 && names.contains(&u64_at(&p.blocks[b], o + 8)?) {
            ensure!(o + LOD_RECORD.1 <= p.blocks[b].len(), "a record past its block");
            let dark: Vec<(u32, u16, u16)> = lamps_of(p, b, o)?.into_iter().map(|l| (l.0, 0, 0)).collect();
            p.set_array(b, o + LIGHT_POINTS, 0, 0);
            p.set_array(b, o + LIGHT_LAMPS, 0, 0);
            if !dark.is_empty() {
                let tb = p.types.iter().position(|&t| t == LAMP_TABLE_BLOCK).context("a table of lamps outside its block")?;
                put_lamps(p, b, o, tb, &dark)?;
            }
        }
    }
    Ok(())
}

/// The lamps of the table of a LOD set (`b`, `o`), by where their points start: (joaat of the bone, first, how many).
fn lamps_of(p: &Psin, b: usize, o: usize) -> Result<Vec<(u32, u16, u16)>> {
    let groups = u32_at(&p.blocks[b], o + LIGHT_LAMPS)? as usize;
    if groups == 0 {
        return Ok(Vec::new());
    }
    let (tb, to) = deref(u64_at(&p.blocks[b], o + LIGHT_LAMPS + 8)?)?;
    let t = p.blocks[tb].get(to..to + groups * 272).context("a table of lamps past its block")?;
    let mut out: Vec<(u32, u16, u16)> = (0..groups * 16)
        .filter(|&k| t[k / 16 * 272 + k % 16] != 0x80)
        .map(|k| {
            let at = k / 16 * 272 + 16 + 16 * (k % 16);
            (u32::from_le_bytes(t[at..at + 4].try_into().unwrap()), u16::from_le_bytes([t[at + 8], t[at + 9]]), u16::from_le_bytes([t[at + 10], t[at + 11]]))
        })
        .collect();
    out.sort_by_key(|l| l.1);
    Ok(out)
}

/// `lamps` (see `lamp_table`) the table of the LOD set (`b`, `o`), written at the end of block `tb`.
fn put_lamps(p: &mut Psin, b: usize, o: usize, tb: usize, lamps: &[(u32, u16, u16)]) -> Result<()> {
    let table = lamp_table(lamps)?;
    let groups = (table.len() / 272) as u32;
    let to = p.append(tb, &table, 16);
    let d = &mut p.blocks[b];
    d[o + LIGHT_LAMPS..o + LIGHT_LAMPS + 4].copy_from_slice(&groups.to_le_bytes());
    d[o + LIGHT_LAMPS + 4..o + LIGHT_LAMPS + 8].copy_from_slice(&(lamps.len() as u32).to_le_bytes());
    d[o + LIGHT_LAMPS + 8..o + LIGHT_LAMPS + 16].copy_from_slice(&mkref(tb, to).to_le_bytes());
    Ok(())
}

/// The blocks (by type) of a class list's points of light and of its tables of lamps.
const POINT_BLOCK: u32 = 0x34;
const LAMP_TABLE_BLOCK: u32 = 0x101;

/// `model`'s points of light those of `lamps`: each lamp's points, x, y, z in the model's space, with the share of the lamp
/// they light ((i + 0.5) / n, as the game's), and a table of the lamps by the joaat of their bones, which says where each
/// one's points start and how many. The table is a hash table of groups of 16: 16 bytes of tags (the key's low 7 bits,
/// 0x80 for an empty slot), then 16 slots of { u32 key, u32 0, u16 first, u16 count, u32 0 }; a key's group is the next
/// bits, `(key >> 7) & (groups - 1)`, or the one after when that is full (4,358 of the 4,361 lamps of 15 class lists are
/// in theirs, the other three of a full one in the next). The table is never more than 7/8 full: 2 groups for up to 27
/// lamps, then 4, then 8 (all 426 tables of those lists).
fn light(p: &mut Psin, model: &str, lamps: &[(String, Vec<[f32; 3]>)]) -> Result<()> {
    let name = name64(model);
    let root = p.block_of(MANIFEST_ROOT).context("not a vehicle class manifest (vehicles_<class>.zmt)")?;
    let (count, r) = p.array(root, RECORDS)?;
    let (rb, ro) = deref(r)?;
    let mut sets = Vec::new();
    for k in 0..count {
        let (b, o) = deref(u64_at(&p.blocks[rb], ro + 8 * k)?)?;
        if p.types[b] == LOD_RECORD.0 && u64_at(&p.blocks[b], o + 8)? == name {
            ensure!(o + LOD_RECORD.1 <= p.blocks[b].len(), "a record past its block");
            sets.push((b, o));
        }
    }
    ensure!(!sets.is_empty(), "no LOD set of {model} here");
    let first_of = |ty: u32| p.types.iter().position(|&t| t == ty).with_context(|| format!("the class list has no block of type {ty:x}: no car in it has points of light"));
    let (pb, tb) = (first_of(POINT_BLOCK)?, first_of(LAMP_TABLE_BLOCK)?);
    let mut points = Vec::new();
    let mut slots: Vec<(u32, u16, u16)> = Vec::new();
    for (bone, own) in lamps {
        let key = joaat(&bone.to_ascii_lowercase());
        ensure!(!slots.iter().any(|s| s.0 == key), "the lamp {bone} twice");
        slots.push((key, (points.len() / 16) as u16, own.len() as u16));
        for (i, q) in own.iter().enumerate() {
            for c in [q[0], q[1], q[2], (i as f32 + 0.5) / own.len() as f32] {
                points.extend_from_slice(&c.to_le_bytes());
            }
        }
    }
    ensure!(points.len() / 16 <= u16::MAX as usize, "{} points", points.len() / 16);
    // the lamps it had stay, with none (see `unlight`)
    for &(b, o) in &sets {
        for (key, _, _) in lamps_of(p, b, o)? {
            if !slots.iter().any(|s| s.0 == key) {
                slots.push((key, (points.len() / 16) as u16, 0));
            }
        }
    }
    let table = lamp_table(&slots)?;
    let groups = (table.len() / 272) as u32;
    let po = p.append(pb, &points, 16);
    let to = p.append(tb, &table, 16);
    for (b, o) in sets {
        p.set_array(b, o + LIGHT_POINTS, points.len() / 16, mkref(pb, po));
        let d = &mut p.blocks[b];
        d[o + LIGHT_LAMPS..o + LIGHT_LAMPS + 4].copy_from_slice(&groups.to_le_bytes());
        d[o + LIGHT_LAMPS + 4..o + LIGHT_LAMPS + 8].copy_from_slice(&(slots.len() as u32).to_le_bytes());
        d[o + LIGHT_LAMPS + 8..o + LIGHT_LAMPS + 16].copy_from_slice(&mkref(tb, to).to_le_bytes());
    }
    Ok(())
}

/// The game's table of lamps (see `light`) of (joaat of the bone, first point, how many), in that order.
fn lamp_table(slots: &[(u32, u16, u16)]) -> Result<Vec<u8>> {
    let groups = (1..=12).map(|k| 1usize << k).find(|&g| slots.len() < 14 * g).context("too many lamps for a table")?;
    let mut t = vec![0u8; groups * 272];
    for g in 0..groups {
        t[g * 272..g * 272 + 16].fill(0x80);
    }
    for &(key, first, count) in slots {
        let home = (key >> 7) as usize & (groups - 1);
        let (g, s) = (0..groups)
            .map(|step| (home + step) & (groups - 1))
            .find_map(|g| (0..16).find(|&s| t[g * 272 + s] == 0x80).map(|s| (g, s)))
            .context("a full table")?;
        t[g * 272 + s] = (key & 0x7F) as u8;
        let at = g * 272 + 16 + 16 * s;
        t[at..at + 4].copy_from_slice(&key.to_le_bytes());
        t[at + 8..at + 10].copy_from_slice(&first.to_le_bytes());
        t[at + 10..at + 12].copy_from_slice(&count.to_le_bytes());
    }
    Ok(t)
}

/// Every occurrence of `old` in `d` made `new`; how many. `aligned`: only at offsets that are multiples of
/// the length.
fn swap(d: &mut [u8], old: &[u8], new: &[u8], aligned: bool) -> usize {
    debug_assert_eq!(old.len(), new.len());
    let (n, mut i, mut c) = (old.len(), 0, 0);
    while i + n <= d.len() {
        if (!aligned || i % n == 0) && &d[i..i + n] == old {
            d[i..i + n].copy_from_slice(new);
            c += 1;
            i += n;
        } else {
            i += 1;
        }
    }
    c
}

fn count(d: &[u8], x: &[u8]) -> usize {
    d.windows(x.len()).filter(|w| *w == x).count()
}

/// The tags an added resource ends with: `VCSLIKE` (the entry it is like) and `VCSVIRT`.
fn tagged(mut bytes: Vec<u8>, like: u64, virt: u64) -> Vec<u8> {
    bytes.extend_from_slice(write::LIKE_TAG);
    bytes.extend_from_slice(&like.to_le_bytes());
    if virt > 0 {
        bytes.extend_from_slice(write::VIRTUAL_TAG);
        bytes.extend_from_slice(&virt.to_le_bytes());
    }
    bytes
}

/// Is `name` usable as a vehicle's model name?
pub fn check_name(name: &str, donor: &str) -> Result<()> {
    ensure!(!name.is_empty() && name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_'), "{name}: a model name is lower-case letters, digits and _");
    ensure!(name.as_bytes()[0].is_ascii_lowercase(), "{name}: a model name starts with a letter");
    ensure!(!name.ends_with("_hi") && !name.ends_with("_mid"), "{name}: _hi and _mid are the endings of a model's other details");
    // the model name is written over the donor's in its vehicleinfo
    ensure!(name.len() <= donor.len(), "{name}: at most {} letters, as many as the donor's name ({donor}) has", donor.len());
    ensure!(name != donor, "{name} is the donor's own name");
    Ok(())
}

/// Writes the files of add-on vehicle `name`, a copy of `like`, into the mod folder `out` (laid out as for
/// `mod pack`). `models`: a folder holding built fragments of the donor (`<like>.zft`, `_mid`, `_hi`, as the
/// Part Editor writes them, tags kept) to use in place of the donor's own. Returns the files written,
/// relative to `out`.
///
/// `changes`: a `.vcsadd` file of what the new car has otherwise than its donor (wheels, lamps), by the names the donor's
/// vehicleinfo has (`pso::items::apply`). `info_only`: only the vehicleinfo is made, for a new car that is in `out` already.
#[allow(clippy::too_many_arguments)]
pub fn make(ctx: &Ctx, game: &Path, like: &str, name: &str, models: Option<&Path>, changes: Option<&Path>, info_only: bool, sound: Option<&str>, title: Option<(&str, &str)>, out: &Path) -> Result<Vec<String>> {
    let like = like.to_ascii_lowercase();
    check_name(name, &like)?;
    let g = game.to_string_lossy().replace('\\', "/");
    let g = g.trim_end_matches('/');
    let meta = format!("{g}/{METADATA}");
    let read = |path: &str| -> Result<Option<(Vec<u8>, u64)>> {
        match ctx.open(path) {
            Ok((a, Some(e))) => Ok(Some((a.read(&ctx.exe, &e)?, e.virt))),
            Ok((_, None)) => bail!("{path} is an archive"),
            Err(err) if err.downcast_ref::<crate::NoEntry>().is_some() => Ok(None),
            Err(err) => Err(err),
        }
    };
    ensure!(read(&format!("{meta}/{name}/vehicleinfo.zmt"))?.is_none(), "the game has a vehicle named {name}");
    let (vi, vi_virt) = read(&format!("{meta}/{like}/vehicleinfo.zmt"))?.with_context(|| format!("the game has no vehicle {like} (no {like}/vehicleinfo.zmt)"))?;

    // the donor's class: the vehicle archive its base fragment is in
    let (levels, _) = ctx.open(&format!("{g}/levels.rpf"))?;
    let class = class_of(ctx, &levels, &like)?.with_context(|| format!("no vehicle archive holds {like}.zft"))?;
    let class_dir = format!("levels.rpf/{class}.rpf");
    let class_name = class.rsplit('/').next().unwrap().to_string();

    let mut written = Vec::new();
    let mut put = |rel: String, bytes: &[u8]| -> Result<()> {
        let p = out.join(&rel);
        std::fs::create_dir_all(p.parent().unwrap())?;
        std::fs::write(&p, bytes).with_context(|| format!("writing {}", p.display()))?;
        written.push(rel);
        Ok(())
    };
    let (old_key, new_key) = (name64(&like).to_le_bytes(), name64(name).to_le_bytes());

    // the donor's add-on parts among the built models (`<donor>_<part>`: the Part Editor writes those it hides or
    // changes), made the new car's own (`<new>_<part>`) so that the donor's stay as they are; its vehicleinfo names
    // them by their keys, its class manifest has a LOD set each
    let mut parts: Vec<String> = Vec::new();
    let made = out.join(&class_dir);
    if info_only {
        ensure!(out.join(format!("{METADATA}/{name}/vehicleinfo.zmt")).is_file(), "{} has no new car {name}", out.display());
        for f in std::fs::read_dir(&made).with_context(|| format!("reading {}", made.display()))? {
            let stem = f?.path().file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let base = stem.strip_suffix("_hi").or(stem.strip_suffix("_mid")).unwrap_or(&stem);
            if let Some(part) = base.strip_prefix(&format!("{name}_")).map(|p| format!("{like}_{p}")).filter(|p| !parts.contains(p)) {
                parts.push(part);
            }
        }
    } else if let Some(m) = models {
        for f in std::fs::read_dir(m).with_context(|| format!("reading {}", m.display()))? {
            let p = f?.path();
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("zft") || x.eq_ignore_ascii_case("zdr")) || !stem.starts_with(&format!("{like}_")) {
                continue;
            }
            let base = stem.strip_suffix("_hi").or(stem.strip_suffix("_mid")).unwrap_or(&stem).to_string();
            if base != like && !parts.contains(&base) {
                parts.push(base);
            }
        }
    }
    parts.sort();
    let part_name = |p: &str| format!("{name}{}", &p[like.len()..]);

    // vehicleinfo
    let (mut v, vi_virt) = match changes {
        None => (vi.clone(), vi_virt),
        Some(f) => {
            let text = std::fs::read_to_string(f).with_context(|| format!("reading {}", f.display()))?;
            let v = crate::pso::items::apply(&vi, vi_virt, &[(f.display().to_string(), false, text)])?.context("no changes were read")?;
            let virt = v.len() as u64 - (vi.len() as u64 - vi_virt);
            (v, virt)
        }
    };
    let names = record_names(&v, vi_virt)?;
    let mut old_s = like.as_bytes().to_vec();
    old_s.push(0);
    let mut new_s = name.as_bytes().to_vec();
    new_s.resize(old_s.len(), 0);
    let mut strings = 0;
    let mut i = 0;
    // the game has some names in capitals (DOMINATOR9, Willard)
    while let Some(k) = v[i..].windows(old_s.len()).position(|w| w.eq_ignore_ascii_case(&old_s)) {
        let at = i + k;
        // a whole string: at a block's start (16 bytes each) or after another's end
        if at % 16 == 0 || v[at - 1] == 0 {
            v[at..at + old_s.len()].copy_from_slice(&new_s);
            strings += 1;
        }
        i = at + old_s.len();
    }
    ensure!(strings > 0, "{like}/vehicleinfo.zmt does not hold its model's name");
    let keys = swap(&mut v, &old_key, &new_key, false);
    ensure!(keys > 0, "{like}/vehicleinfo.zmt does not hold its model's key");
    for f in &OWN_FILES[..3] {
        let (o, n) = (joaat(&format!("{like}/{f}")).to_le_bytes(), joaat(&format!("{name}/{f}")).to_le_bytes());
        let c = count(&v, &o);
        // a list that got longer is in a new place, and what stood there before is still in the file, named by nothing
        ensure!(c <= 1 || changes.is_some(), "{like}/vehicleinfo.zmt holds joaat({like}/{f}) {c} times");
        swap(&mut v, &o, &n, false);
    }
    for &n in &names {
        let m = joaat(&format!("{name}_{n:08x}"));
        ensure!(count(&v, &m.to_le_bytes()) == 0, "a record name of {name} is in {like}'s vehicleinfo already");
        swap(&mut v, &n.to_le_bytes(), &m.to_le_bytes(), true);
    }
    // some 250 names in 32 bits, beside the 176,000 the game has in its list of all vehicles: one car in a hundred meets one, and the
    // install would refuse it
    let all = if info_only { None } else { read(&format!("{meta}/lights_and_vehicleinfo.zmt"))? };
    if let Some((all, virt)) = all {
        let met = crate::pso::items::same_records((&all, virt), (&v, vi_virt))?;
        ensure!(met.is_empty(), "the game has something of that name inside already ({:08X}), so a car can't be called {name}: any other name will do, one with a digit at the end too", met[0]);
    }
    for p in &parts {
        swap(&mut v, &name64(p).to_le_bytes(), &name64(&part_name(p)).to_le_bytes(), false);
    }
    // whose sound it has: the one asked for, else the one it had
    let info = out.join(format!("{METADATA}/{name}/vehicleinfo.zmt"));
    let had = if info_only {
        let (had, virt) = write::virtual_tag(std::fs::read(&info).with_context(|| format!("reading {}", info.display()))?);
        virt.map(|virt| (write::like_tag(had).0, virt))
    } else {
        None
    };
    let sound = match (sound, &had) {
        (Some(s), _) => Some(crate::pso::handling::id(s)?),
        (None, Some((had, virt))) => crate::pso::handling::sound(had, *virt)?.map(|s| s.1),
        _ => None,
    };
    // its names: the title's, else those it had
    let label = ["maker", "full", "name"].map(|k| joaat(&format!("vcs_{k}_{name}")));
    let had_labels = had.as_ref().map(|(had, virt)| crate::pso::handling::labels(had, *virt)).transpose()?;
    let texts_now: [Option<String>; 3] = match title {
        Some((maker, model)) => [Some(maker.to_owned()).filter(|m| !m.is_empty()), Some(format!("{maker} {model}").trim().to_owned()), Some(model.to_owned())],
        None => Default::default(),
    };
    for (k, place) in crate::pso::handling::labels(&v, vi_virt)?.into_iter().enumerate() {
        let keep = title.is_none() && had_labels.is_some_and(|h| h[k].is_some_and(|h| h.1 == label[k]));
        match place {
            Some((at, _)) if keep || texts_now[k].is_some() => v[at..at + 4].copy_from_slice(&label[k].to_le_bytes()),
            None if k == 2 && title.is_some() => bail!("{like}'s vehicleinfo names no text for its name"),
            _ => {}
        }
    }
    if let (Some(s), Some((at, _))) = (sound, crate::pso::handling::sound(&v, vi_virt)?) {
        v[at..at + 4].copy_from_slice(&s.to_le_bytes());
    }
    // a handling of its own, as the donor's until a tune changes it (pso/handling.rs); a mod's own numbers stay when its
    // vehicleinfo is written again
    if let (Some((donor, places)), Some((game, _))) = (crate::pso::handling::named(&v, vi_virt)?, read(&format!("{g}/{HANDLING}"))?) {
        use crate::pso::handling::has;
        if has(&game, donor)? && !has(&game, joaat(name))? {
            for at in places {
                v[at..at + 4].copy_from_slice(&joaat(name).to_le_bytes());
            }
            let rel = format!("{HANDLING}.{EXT}");
            if !(info_only && out.join(&rel).is_file()) {
                let own = serde_json::json!({ "handling": [{ "like": format!("0x{donor:08X}"), "name": name }] });
                put(rel, &serde_json::to_vec_pretty(&own).unwrap())?;
            }
        }
    }
    put(format!("{METADATA}/{name}/vehicleinfo.zmt"), &tagged(v, name64(&format!("{like}/vehicleinfo")), vi_virt))?;
    // the game's list of all vehicles, for what goes by it; what the mod changes of other vehicles there stays
    let rel = format!("{METADATA}/lights_and_vehicleinfo.zmt.{EXT}");
    let mut list: serde_json::Value = match std::fs::read(out.join(&rel)) {
        Ok(b) => serde_json::from_slice(&b).with_context(|| format!("reading {rel}"))?,
        Err(_) => serde_json::json!({}),
    };
    list["records"] = serde_json::json!([format!("{name}/vehicleinfo.zmt")]);
    put(rel, &serde_json::to_vec_pretty(&list).unwrap())?;
    // written anew whenever a car is made; what only changes its numbers leaves its names
    if title.is_some() || !info_only {
        for l in LANGUAGES {
            // beside what else the mod says there; a name it no longer has goes
            let rel = format!("data.rpf/data/lang/{l}_final.rpf/global.zldbmt.json");
            let mut texts: serde_json::Map<String, serde_json::Value> = match std::fs::read(out.join(&rel)) {
                Ok(b) => serde_json::from_slice(&b).with_context(|| format!("reading {rel}"))?,
                Err(_) => Default::default(),
            };
            let had = label.iter().filter(|l| texts.remove(&format!("0x{l:08X}")).is_some()).count() > 0;
            for (l, text) in label.iter().zip(&texts_now) {
                if let Some(text) = text {
                    texts.insert(format!("0x{l:08X}"), text.as_str().into());
                }
            }
            if title.is_some() || had {
                put(rel, &serde_json::to_vec_pretty(&texts).unwrap())?;
            }
        }
    }
    if info_only {
        return Ok(written);
    }
    if let Some((config, _)) = read(&format!("{g}/{CONFIG}"))? {
        let words: Vec<_> = pools(&config).into_iter().map(|(at, was)| (at, was, MODELS)).collect();
        if !words.is_empty() {
            put(format!("{CONFIG}.{EXT}"), &serde_json::to_vec(&serde_json::json!({ "words": words })).unwrap())?;
        }
    }

    // the vehicle's other files
    for f in OWN_FILES {
        let Some((mut b, virt)) = read(&format!("{meta}/{like}/{f}.zmt"))? else { continue };
        let c = count(&b, &old_key);
        ensure!(c <= 1, "{like}/{f}.zmt holds the model's key {c} times");
        swap(&mut b, &old_key, &new_key, false);
        put(format!("{METADATA}/{name}/{f}.zmt"), &tagged(b, name64(&format!("{like}/{f}")), virt))?;
    }

    // fragments (a part can be a plain model, .zdr): each detail the game has of the model, built or the game's own
    let mut fragments = |from: &str, to: &str| -> Result<()> {
        let mut any = false;
        for (d, x) in DETAILS.iter().flat_map(|d| [(d, "zft"), (d, "zdr")]) {
            let stock = read(&format!("{g}/{class_dir}/{from}{d}.{x}"))?;
            let built = models.map(|m| m.join(format!("{from}{d}.{x}"))).filter(|p| p.is_file());
            let (bytes, virt) = match (built, stock) {
                (Some(p), Some((_, stock_virt))) => {
                    let (b, virt) = write::virtual_tag(std::fs::read(&p).with_context(|| format!("reading {}", p.display()))?);
                    let (mut b, _) = write::like_tag(b);
                    let virt = virt.unwrap_or(stock_virt);
                    // its bones can be in other places than the donor's
                    crate::model::own_skeletons(&mut b, virt as usize, to)?;
                    (b, virt)
                }
                (None, Some(s)) => s,
                (Some(p), None) => bail!("{}: the game has no {from}{d}.{x} in {class} for it to stand in for", p.display()),
                (None, None) => continue,
            };
            put(format!("{class_dir}/{to}{d}.{x}"), &tagged(bytes, name64(&format!("{from}{d}")), virt))?;
            any = true;
        }
        ensure!(any, "the game has no {from}.zft in {class}");
        Ok(())
    };
    fragments(&like, name)?;
    for p in &parts {
        fragments(p, &part_name(p))?;
    }

    let json = |v: serde_json::Value| serde_json::to_vec_pretty(&v).unwrap();
    let mut models_added = vec![serde_json::json!({ "like": like, "name": name })];
    models_added.extend(parts.iter().map(|p| serde_json::json!({ "like": p, "name": part_name(p) })));
    put(format!("{METADATA}/vehiclecontent.zmt.{EXT}"), &json(serde_json::json!({ "root_files": [format!("{name}/vehicleinfo")] })))?;
    put(format!("{class_dir}/{class_name}.zmt.{EXT}"), &json(serde_json::json!({ "models": models_added })))?;
    Ok(written)
}

/// Where the game's settings have the sizes of `POOLS`, and what they are, of those smaller than `MODELS`.
fn pools(config: &[u8]) -> Vec<(usize, u32)> {
    let one = |key: [u8; 4]| {
        let at = config.windows(4).position(|w| w == key)? + 4;
        let was = u32_at(config, at).ok()?;
        (count(config, &key) == 1 && (1..MODELS).contains(&was)).then_some((at, was))
    };
    POOLS.iter().filter_map(|k| one(k.to_le_bytes())).collect()
}

/// The vehicle archive (`levels/americas/vehicles/vehicles_<class>`) that holds `like.zft`.
fn class_of(ctx: &Ctx, levels: &Archive, like: &str) -> Result<Option<String>> {
    for e in &levels.entries {
        if !levels.is_archive(e) {
            continue;
        }
        let shown = ctx.name(e);
        let Some(stem) = shown.strip_suffix(".rpf") else { continue };
        if !stem.starts_with(CLASSES) {
            continue;
        }
        let inner = levels.nested(&ctx.exe, e, &shown)?;
        if inner.entries.iter().any(|m| ctx.names_entry(&format!("{like}.zft"), m)) {
            return Ok(Some(stem.to_string()));
        }
    }
    Ok(None)
}

/// The names of a vehicleinfo's records: the values of its members `name` (joaat), as convert shows them.
fn record_names(d: &[u8], virt: u64) -> Result<Vec<u32>> {
    let name = joaat("name");
    let lookup = move |h: u32| (h == name).then(|| "name".to_string());
    let xml = crate::pso::to_xml(d, virt, &crate::psin::Dict(&lookup))?.context("the vehicleinfo does not read as a PSO resource")?;
    let mut out = Vec::new();
    for part in xml.split("<name>").skip(1) {
        let text = part.split("</name>").next().unwrap_or("");
        let h = match text.strip_prefix("0x") {
            Some(hex) => u32::from_str_radix(hex, 16).with_context(|| format!("a record name {text}"))?,
            None => joaat(text),
        };
        if h != 0 && !out.contains(&h) {
            out.push(h);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pools_of_models_are_found_once() {
        let words = |w: &[u32]| w.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        assert_eq!(pools(&words(&[7, 0x5659_2A7C, 100, 9, 0x1C65_2231, 50])), [(8, 100), (20, 50)]);
        // big enough, there twice, or not there: left as it is
        assert_eq!(pools(&words(&[0x5659_2A7C, 9000])), []);
        assert_eq!(pools(&words(&[0x5659_2A7C, 100, 0x5659_2A7C, 100])), []);
        assert_eq!(pools(&words(&[1, 2])), []);
    }

    #[test]
    fn halves_are_rounded() {
        for (v, h) in [(0.0, 0), (1.0, 0x3C00), (-1.0, 0xBC00), (0.25, 0x3400), (3.914_062_5, 0x43D4), (31.3125, 0x4FD4), (0.461_914_06, 0x3764), (1000.0, 0x63D0), (0.37, 0x35EC)] {
            assert_eq!(half(v), h, "{v}");
        }
    }

    /// Two places, the second with two shapes: one more made after its second shape, twice under one name.
    #[test]
    fn a_sticker_place_is_added() {
        let shape = |n: u32, v: u8| [&n.to_le_bytes()[..], &[v; 36]].concat();
        let shapes = [shape(1, 1), shape(2, 2), shape(3, 3)].concat();
        let place = |n: u32, count: u32, at: usize| {
            let mut d = vec![0u8; 24];
            d[..4].copy_from_slice(&n.to_le_bytes());
            put_array(&mut d, 8, count, mkref(1, at));
            d
        };
        let places = [place(0xA, 1, 0), place(0xB, 2, 40)].concat();
        let mut root = vec![0u8; 16];
        put_array(&mut root, 0, 2, mkref(0, 0));
        let d = psin(&[(PLACE.0, places), (SHAPE.0, shapes.clone()), (PLACES_ROOT, root)]);
        let add = |x: &str| vec![(format!(r#"{{"sticker_places":[{{"like":"0000000B","shape":"00000003","name":"000000CC","at":{x},"size":[0.5,0.125]}}]}}"#), PathBuf::from("a.vcsadd"))];
        let out = apply(&d, &d, &[add("[0.25,0.5]"), add("[0.75,0.5]")].concat()).unwrap();
        let p = Psin::read(&out).unwrap();
        assert_eq!(p.array(2, 0).unwrap().0, 3);
        assert_eq!(p.blocks[1][..120], shapes);
        assert_eq!(u32_at(&p.blocks[0], 48).unwrap(), 0xCC);
        let (n, r) = p.array(0, 48 + 8).unwrap();
        let (b, o) = deref(r).unwrap();
        let mut want = shape(3, 3);
        want[12..20].copy_from_slice(&[0x00, 0x40, 0x00, 0x48, 0x00, 0xB4, 0x00, 0x00]);
        assert_eq!((n, b, &p.blocks[1][o..o + 40]), (1, 1, &want[..]));
        for bad in ["[0.25]", "[9,0]"] {
            assert!(apply(&d, &d, &add(bad)).is_err());
        }
    }

    /// The game's own places with one more, read back as XML (VICERPF_GAME_DIR).
    #[test]
    #[ignore = "needs the game"]
    fn a_place_in_the_games_file() {
        let (dir, ctx) = crate::tests::game().unwrap();
        let (a, e) = ctx.open(&dir.join("data.rpf/data/sticker_layout_presets.zmt").to_string_lossy()).unwrap();
        let d = a.read(&ctx.exe, &e.unwrap()).unwrap();
        let add = vec![(r#"{"sticker_places":[{"like":"C8C8D94A","shape":"D3DE89B0","name":"7C5A0002","at":[0.2,0.19],"size":[0.155,0.0389]}]}"#.to_string(), PathBuf::from("a.vcsadd"))];
        let none = |_: u32| None;
        let xml = |d: &[u8]| crate::pso::to_xml(d, 0, &crate::psin::Dict(&none)).unwrap().unwrap();
        let (was, now) = (xml(&d), xml(&apply(&d, &d, &add).unwrap()));
        let more = now.len() - was.len();
        let i = now.find("7C5A0002").unwrap();
        println!("{}", &now[i - 60..]);
        assert!(more < 1200 && now[..i - 60].replace("n=\"2303\"", "n=\"2302\"") == was[..i - 60], "{more}");
    }

    /// A small vehicle index: block 1 strings (two root files), block 2 chars, block 3 the root.
    fn index() -> Vec<u8> {
        let mut strings = Vec::new();
        for s in ["common_vehicle", "lights_and_veh"] {
            let mut r = s.as_bytes()[..s.len().min(14)].to_vec();
            r.resize(15, 0);
            r.push(0x80 | s.len().min(14) as u8);
            strings.extend(r);
        }
        let chars = b"x\0".to_vec();
        let mut root = vec![0u8; 0x90];
        put_array(&mut root, ROOT_FILES, 2, mkref(0, 0));
        psin(&[(0x44u32, strings), (CHARS, chars), (INDEX_ROOT, root)])
    }

    fn put_array(d: &mut [u8], at: usize, count: u32, r: u64) {
        d[at..at + 4].copy_from_slice(&count.to_le_bytes());
        d[at + 4..at + 8].copy_from_slice(&count.to_le_bytes());
        d[at + 8..at + 16].copy_from_slice(&r.to_le_bytes());
    }

    /// The lamps of every LOD set of `manifest`: a boot light with one point, a headlight with two.
    fn donor_lamps() -> Vec<(u32, u16, u16)> {
        vec![(joaat("bootlight_m"), 0, 1), (joaat("headlight_l"), 1, 2)]
    }

    /// A small class manifest: a LOD set with points of light for each of `names`.
    fn manifest(names: &[&str]) -> Vec<u8> {
        let (mut fragments, mut holders, mut sets, mut records) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (k, n) in names.iter().enumerate() {
            fragments.extend(name64(n).to_le_bytes());
            let mut h = vec![0u8; 24];
            put_array(&mut h, 8, 1, mkref(0, 8 * k));
            holders.extend(h);
            let mut s = vec![0u8; LOD_RECORD.1];
            s[8..16].copy_from_slice(&name64(n).to_le_bytes());
            s[0x18..0x20].copy_from_slice(&mkref(1, 24 * k).to_le_bytes());
            put_array(&mut s, LIGHT_POINTS, 3, mkref(4, 0));
            put_array(&mut s, LIGHT_LAMPS, 2, mkref(5, 0));
            sets.extend(s);
            records.extend(mkref(2, LOD_RECORD.1 * k).to_le_bytes());
        }
        let mut root = vec![0u8; 0x38];
        put_array(&mut root, RECORDS, names.len() as u32, mkref(3, 0));
        psin(&[(0x13, fragments), (0xA735_68B2, holders), (LOD_RECORD.0, sets), (0x7, records), (0x34, vec![1; 48]), (0x101, lamp_table(&donor_lamps()).unwrap()), (MANIFEST_ROOT, root)])
    }

    /// The lamps of the first LOD set of `d` as `lamps_of` reads them.
    fn lamps(d: &[u8]) -> Vec<(u32, u16, u16)> {
        let p = Psin::read(d).unwrap();
        lamps_of(&p, 2, 0).unwrap()
    }

    /// The LOD sets of a class manifest: the model's key, its points of light and the lamps that have them.
    fn lit(d: &[u8]) -> Vec<(u64, usize, usize)> {
        let p = Psin::read(d).unwrap();
        let root = p.block_of(MANIFEST_ROOT).unwrap();
        let (count, r) = p.array(root, RECORDS).unwrap();
        let (rb, ro) = deref(r).unwrap();
        (0..count)
            .map(|k| deref(u64_at(&p.blocks[rb], ro + 8 * k).unwrap()).unwrap())
            .filter(|(b, _)| p.types[*b] == LOD_RECORD.0)
            .map(|(b, o)| (u64_at(&p.blocks[b], o + 8).unwrap(), p.array(b, o + LIGHT_POINTS).unwrap().0, p.array(b, o + LIGHT_LAMPS).unwrap().0))
            .collect()
    }

    #[test]
    fn a_car_with_another_body_has_no_points_of_light_of_the_one_before() {
        let d = manifest(&["donor", "other", "donor_hood"]);
        // a mod that puts another body on the donor, one that makes a new car of it with another body, one that makes a
        // new car that is as the donor
        let a = (r#"{"unlit":["donor","donor_hood","donor_none"]}"#.to_string(), PathBuf::from("a.vcsadd"));
        let b = (r#"{"models":[{"like":"donor","name":"new"}],"unlit":["new"]}"#.to_string(), PathBuf::from("b.vcsadd"));
        let c = (r#"{"models":[{"like":"donor","name":"same"}]}"#.to_string(), PathBuf::from("c.vcsadd"));
        // no points, but the lamps (two groups of them) stay
        let on = |n: &str| (name64(n), 3, 2);
        let off = |n: &str| (name64(n), 0, 2);
        assert_eq!(lit(&apply(&[], &d, &[b.clone()]).unwrap()), [on("donor"), on("other"), on("donor_hood"), off("new")]);
        let out = apply(&d, &d, &[a, b, c]).unwrap();
        assert_eq!(lit(&out), [off("donor"), on("other"), off("donor_hood"), off("new"), on("same")]);
        assert_eq!(lamps(&out), [(joaat("bootlight_m"), 0, 0), (joaat("headlight_l"), 0, 0)]);
        assert!(apply(&[], &index(), &[(r#"{"unlit":["donor"]}"#.into(), "a".into())]).is_err());
    }

    #[test]
    fn a_car_gets_its_own_points_of_light() {
        let d = manifest(&["donor", "other"]);
        let a = (r#"{"unlit":["donor"],"lit":{"donor":{"headlight_l":[[-0.6,2.0,0.1]],"taillight_r":[[0.6,-2.0,0.2],[0.5,-2.0,0.2]]}}}"#.to_string(), PathBuf::from("a.vcsadd"));
        let out = apply(&d, &d, &[a]).unwrap();
        assert_eq!(lit(&out), [(name64("donor"), 3, 2), (name64("other"), 3, 2)]);
        let p = Psin::read(&out).unwrap();
        let (b, o) = (2, 0);
        let (n, r) = p.array(b, o + LIGHT_POINTS).unwrap();
        let (pb, po) = deref(r).unwrap();
        let f = |k: usize| f32::from_le_bytes(p.blocks[pb][po + 4 * k..po + 4 * k + 4].try_into().unwrap());
        assert_eq!((n, (0..4).map(f).collect::<Vec<_>>()), (3, vec![-0.6, 2.0, 0.1, 0.5]));
        assert_eq!((f(7), f(11)), (0.25, 0.75));
        let groups = u32_at(&p.blocks[b], o + LIGHT_LAMPS).unwrap();
        let (tb, to) = deref(u64_at(&p.blocks[b], o + LIGHT_LAMPS + 8).unwrap()).unwrap();
        assert_eq!((groups, u32_at(&p.blocks[b], o + LIGHT_LAMPS + 4).unwrap()), (2, 3));
        // headlight_l (8F403980) and taillight_r (367D8298) both have bit 7: the second group, in their order; the boot
        // light (5645A41E) it had stays in the first, with no points
        let t = &p.blocks[tb][to..to + 544];
        assert_eq!((t[0], t[1], t[272], t[273], t[274]), (0x1E, 0x80, 0x00, 0x18, 0x80));
        assert_eq!((u32_at(t, 16).unwrap(), &t[24..28]), (0x5645_A41E, &[3u8, 0, 0, 0][..]));
        assert_eq!((u32_at(t, 272 + 16).unwrap(), &t[272 + 24..272 + 28]), (0x8F40_3980, &[0u8, 0, 1, 0][..]));
        assert_eq!((u32_at(t, 272 + 32).unwrap(), &t[272 + 40..272 + 44]), (0x367D_8298, &[1u8, 0, 2, 0][..]));
        assert!(apply(&[], &d, &[(r#"{"lit":{"none":{"headlight_l":[[0,0,0]]}}}"#.into(), "b".into())]).is_err());
    }

    /// The tables of lamps of a class list of the game, made again from what they hold: the same bytes. Run with
    /// VICERPF_CLASS_LIST set to an extracted `vehicles_<class>.zmt`.
    #[test]
    #[ignore]
    fn lamp_tables_are_as_the_games() {
        let Ok(path) = std::env::var("VICERPF_CLASS_LIST") else { return };
        let p = Psin::read(&std::fs::read(path).unwrap()).unwrap();
        let (mut same, mut other) = (0, 0);
        for (b, &ty) in p.types.iter().enumerate().filter(|t| *t.1 == LOD_RECORD.0) {
            for o in (0..p.blocks[b].len() / LOD_RECORD.1).map(|k| k * LOD_RECORD.1) {
                let groups = u32_at(&p.blocks[b], o + LIGHT_LAMPS).unwrap() as usize;
                if groups == 0 || ty != LOD_RECORD.0 {
                    continue;
                }
                let (tb, to) = deref(u64_at(&p.blocks[b], o + LIGHT_LAMPS + 8).unwrap()).unwrap();
                // with the bytes between the numbers clear: the game leaves what was in its memory there
                let mut theirs = p.blocks[tb][to..to + groups * 272].to_vec();
                for k in 0..groups * 16 {
                    let at = k / 16 * 272 + 16 + 16 * (k % 16);
                    theirs[at + 4..at + 8].fill(0);
                    theirs[at + 12..at + 16].fill(0);
                    if theirs[k / 16 * 272 + k % 16] == 0x80 {
                        theirs[at..at + 16].fill(0);
                    }
                }
                let theirs = theirs.as_slice();
                let mut slots: Vec<(u32, u16, u16)> = (0..groups * 16)
                    .filter(|&k| theirs[k / 16 * 272 + k % 16] != 0x80)
                    .map(|k| {
                        let at = k / 16 * 272 + 16 + 16 * (k % 16);
                        (u32_at(theirs, at).unwrap(), u16::from_le_bytes([theirs[at + 8], theirs[at + 9]]), u16::from_le_bytes([theirs[at + 10], theirs[at + 11]]))
                    })
                    .collect();
                slots.sort_by_key(|s| s.1);
                if lamp_table(&slots).unwrap() == theirs { same += 1 } else { other += 1 }
            }
        }
        eprintln!("{same} tables the same, {other} not");
        assert!(same > 0);
    }

    /// A `.vcsadd` applied to a class list of the game (VICERPF_CLASS_LIST, VICERPF_VCSADD), written to VICERPF_OUT.
    #[test]
    #[ignore]
    fn apply_a_vcsadd() {
        let (Ok(list), Ok(add), Ok(out)) = (std::env::var("VICERPF_CLASS_LIST"), std::env::var("VICERPF_VCSADD"), std::env::var("VICERPF_OUT")) else { return };
        let text = std::fs::read_to_string(&add).unwrap();
        std::fs::write(out, apply(&[], &std::fs::read(list).unwrap(), &[(text, add.into())]).unwrap()).unwrap();
    }

    /// A PSIN file of `blocks`, each of its type.
    fn psin(blocks: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut d = b"PSIN\0\0\0\0".to_vec();
        for (t, b) in blocks {
            d.extend(t.to_le_bytes());
            d.extend((b.len() as u32).to_le_bytes());
            d.extend([0xAA; 8]);
        }
        d.resize((d.len() + 15) & !15, b'p');
        for (_, b) in blocks {
            d.extend(b);
            d.resize((d.len() + 15) & !15, 0);
        }
        let n = d.len() as u32;
        d[4..8].copy_from_slice(&n.to_be_bytes());
        d.extend(b"CHKS\0\0\0\x10\0\0\0\0\0\0\0\0");
        crate::pso::checksum(&mut d);
        d
    }

    #[test]
    fn a_psin_reads_and_writes_back_the_same() {
        let d = index();
        assert_eq!(Psin::read(&d).unwrap().write(), d);
    }

    #[test]
    fn root_files_are_added_once_by_each_mod() {
        let d = index();
        let a = (r#"{"root_files":["vcsamb/vehicleinfo"]}"#.to_string(), PathBuf::from("a.vcsadd"));
        let b = (r#"{"root_files":["vcsother/vehicleinfo","VCSAMB/vehicleinfo"]}"#.to_string(), PathBuf::from("b.vcsadd"));
        let out = apply(&d, &d, &[a, b]).unwrap();
        let p = Psin::read(&out).unwrap();
        let (count, r) = p.array(2, ROOT_FILES).unwrap();
        let (sb, off) = deref(r).unwrap();
        let names: Vec<String> = (0..count).map(|k| p.string(sb, off + 16 * k).unwrap()).collect();
        assert_eq!(names, ["common_vehicle", "lights_and_veh", "vcsamb/vehicleinfo", "vcsother/vehicleinfo"]);
        // long names went into the char block, the checksum was written again
        assert!(p.blocks[1].windows(19).any(|w| w == b"vcsamb/vehicleinfo\0"));
        let mut z = out.clone();
        crate::pso::checksum(&mut z);
        assert_eq!(z, out);
    }

    /// The game's vehicle index and ambulance class manifest with vcsamb added give what the game ran in Vice City
    /// Studio's runs ad16 to ad19. VCS_ADDON_TEST: a folder of vc.bin and vamb.zmt (the game's), vc_ad18.zmt and
    /// vamb_ad18.zmt (what ran).
    #[test]
    #[ignore]
    fn the_additions_the_game_ran() {
        let dir = PathBuf::from(std::env::var("VCS_ADDON_TEST").expect("VCS_ADDON_TEST"));
        let rd = |f: &str| std::fs::read(dir.join(f)).unwrap();
        let vc = apply(&[], &rd("vc.bin"), &[(r#"{"root_files":["vcsamb/vehicleinfo"]}"#.into(), "a".into())]).unwrap();
        assert!(vc == rd("vc_ad18.zmt"), "vehiclecontent differs");
        let m = apply(&[], &rd("vamb.zmt"), &[(r#"{"models":[{"like":"ambulance","name":"vcsamb"}]}"#.into(), "a".into())]).unwrap();
        assert!(m == rd("vamb_ad18.zmt"), "manifest differs");
        // a second mod's car goes on after the first
        let twice = apply(&[], &rd("vamb.zmt"), &[(r#"{"models":[{"like":"ambulance","name":"vcsamb"}]}"#.into(), "a".into()), (r#"{"models":[{"like":"ambulance","name":"vcsam2"},{"like":"ambulance","name":"vcsamb"}]}"#.into(), "b".into())]).unwrap();
        let p = Psin::read(&twice).unwrap();
        let root = p.block_of(MANIFEST_ROOT).unwrap();
        assert_eq!(p.array(root, RECORDS).unwrap().0, 65);
    }

    #[test]
    fn names_that_cannot_be_written_in_place_are_refused() {
        assert!(check_name("vcsamb", "ambulance").is_ok());
        assert!(check_name("vcs_ambulance", "ambulance").is_err());
        assert!(check_name("VCS", "ambulance").is_err());
        assert!(check_name("vcs_hi", "ambulance").is_err());
        assert!(check_name("ambulance", "ambulance").is_err());
    }
}
