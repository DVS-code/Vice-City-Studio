//! Handling of an add-on vehicle's own (Vice City Studio): a copy of a vehicle's entry in `vehiclehandling.zmt` under a new
//! name, at the end of the list (which is in no order), with numbers of its own. A vehicleinfo names its entry in member
//! 0xEC41BD9C (`addon.rs`). What the entry points at is copied too (but lists of ids), so a changed number is no other vehicle's.
//!
//! `{"handling": [{"like": "bogan", "name": "bgn2", "values": [{"at": "88D3A1A3/81B322E1", "now": 480}]}]}`: a path is a
//! block by its type, then members; `[2]` an item of a list (`6FDD2F18/15ADD5EF[1]`, the first gear), `[]` none.
//!
//! Entries are copied from the game's own data, not from what other mods' XMLs made of it: a tuned donor stays the donor's.

use super::items::Reader;
use super::{Doc, Member};
use anyhow::{bail, ensure, Context, Result};
use vicerpf_core::hash::joaat;

const LIST: u32 = 0xD7D2_768D;
const NAME: u32 = 0x93DB_5464;
const BLOCKS: u32 = 0x41C8_DEC7;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub like: String,
    pub name: String,
    pub values: Vec<(String, f64)>,
}

impl Entry {
    pub fn parse(v: &serde_json::Value) -> Result<Entry> {
        let o = v.as_object().context("a handling is not an object")?;
        ensure!(o.keys().all(|k| matches!(k.as_str(), "like" | "name" | "values")), "a handling holds more than like, name and values");
        let get = |k: &str| o.get(k).and_then(|x| x.as_str()).filter(|x| !x.is_empty()).map(str::to_string).with_context(|| format!("a handling has no {k}"));
        let mut values = Vec::new();
        for x in o.get("values").map(|x| x.as_array().context("values is not a list")).transpose()?.into_iter().flatten() {
            let at = x.get("at").and_then(|x| x.as_str()).context("a value has no at")?;
            let now = x.get("now").and_then(|x| x.as_f64()).filter(|x| x.is_finite()).with_context(|| format!("{at}: now is not a number"))?;
            values.push((at.to_string(), now));
        }
        Ok(Entry { like: get("like")?, name: get("name")?, values })
    }
}

/// A name as the file has it: `0x` and the hash, or the text the hash is of.
pub fn id(s: &str) -> Result<u32> {
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).with_context(|| format!("{s}: not a hash")),
        None => Ok(joaat(s)),
    }
}

/// The bytes to be put at the end of each block; `base`: how long the blocks are before them.
struct Copy<'a> {
    doc: &'a Doc<'a>,
    base: Vec<usize>,
    add: Vec<Vec<u8>>,
}

impl Copy<'_> {
    fn block(r: u64) -> usize {
        (r & 0xF_FFFF) as usize - 1
    }

    /// `bytes` at the end of block `b`; the reference `r` pointing at them. A block of structs has nothing between them.
    fn put(&mut self, r: u64, bytes: &[u8]) -> Result<u64> {
        let b = Self::block(r);
        let mut o = self.base[b] + self.add[b].len();
        if self.doc.structs.contains_key(&self.doc.blocks[b].0) {
            ensure!(o.is_multiple_of(self.doc.unit(b)) && bytes.len().is_multiple_of(self.doc.unit(b)), "block {} is not a whole number of its structs", b + 1);
        } else {
            let to = o.next_multiple_of(16);
            let long = self.add[b].len() + to - o;
            self.add[b].resize(long, 0);
            o = to;
        }
        self.add[b].extend_from_slice(bytes);
        Ok(r & 0xFF00_0000_0000_0000 | (o as u64) << 20 | r & 0xF_FFFF)
    }

    /// The struct `t` at `at` of the game's data, what it points at copied.
    fn object(&mut self, t: u32, at: usize, depth: usize) -> Result<Vec<u8>> {
        ensure!(depth < 32, "nested too deep");
        let doc = self.doc;
        let (size, members) = doc.structs.get(&t).context("a struct that is not in the schema")?;
        let mut out = doc.d.get(at..at + *size as usize).context("a struct past the end")?.to_vec();
        for m in members.iter().filter(|m| m.name != 0x100) {
            self.member(m, members, at + m.off as usize, m.off as usize, &mut out, depth)?;
        }
        Ok(out)
    }

    /// The value `m` at `at` of the game's data, which is at `o` of `out`: its references made ones to copies.
    fn member(&mut self, m: &Member, members: &[Member], at: usize, o: usize, out: &mut [u8], depth: usize) -> Result<()> {
        let doc = self.doc;
        match m.ty {
            5 => {
                let x = self.object(m.extra, at, depth + 1)?;
                out.get_mut(o..o + x.len()).context("a struct past its holder")?.copy_from_slice(&x);
            }
            7 => {
                let r = doc.ref_at(at)?;
                if let Some((t, p, _)) = doc.reference(r)? {
                    let x = self.object(t, p, depth + 1)?;
                    let r = self.put(r, &x)?;
                    out[o..o + 8].copy_from_slice(&r.to_le_bytes());
                }
            }
            80 | 82 | 92 | 113 => {
                let (count, held) = match m.ty {
                    80 => (m.extra as usize, None),
                    82 => (doc.num(at + 8, 2)? as usize, Some(0)),
                    92 => (doc.num(at, 4)? as usize, Some(8)),
                    _ => (doc.num(at + 16, 2)? as usize, Some(8)),
                };
                if count == 0 {
                    return Ok(());
                }
                let r = held.map(|h| doc.ref_at(at + h)).transpose()?;
                let to = r.map(|r| doc.reference(r)?.context("a list that is nowhere")).transpose()?;
                let el = match to {
                    Some(to) if m.ty == 113 => Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: to.0 },
                    _ => members.get(m.refi as usize).filter(|e| e.name == 0x100).copied().context("a list of nothing known")?,
                };
                let Some(stride) = doc.stride(&el) else {
                    // lists of ids (types 77 and 79), whose items' size isn't known: the copy names the donor's, which no value changes
                    ensure!(matches!(el.ty, 77 | 79) && r.is_some(), "{:08X}: a list of items without a size (type {})", m.name, el.ty);
                    return Ok(());
                };
                let from = to.map_or(at, |x| x.1);
                let mut items = doc.d.get(from..from + count * stride).context("a list past the end")?.to_vec();
                for i in 0..count {
                    self.member(&el, members, from + i * stride, i * stride, &mut items, depth + 1)?;
                }
                match (r, held) {
                    (Some(r), Some(h)) => {
                        let r = self.put(r, &items)?;
                        out[o + h..o + h + 8].copy_from_slice(&r.to_le_bytes());
                    }
                    _ => out.get_mut(o..o + items.len()).context("a list past its holder")?.copy_from_slice(&items),
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Where the list of entries is, and each one's name, struct and place.
fn entries(doc: &Doc) -> Result<(super::items::Items, Vec<(u32, u32, usize)>)> {
    let r = Reader::new(doc);
    let (t, at, _) = doc.root.context("not the vehicles' handling")?;
    let (m, at) = r.member(t, at, LIST).context("not the vehicles' handling (vehiclehandling.zmt)")?;
    let list = r.items(t, &m, at)?;
    let mut all = Vec::with_capacity(list.count);
    for i in 0..list.count {
        let (t, p) = r.inside(&list.el, list.base + i * list.stride)?;
        let (_, n) = r.member(t, p, NAME)?;
        all.push((doc.num(n, 4)? as u32, t, p));
    }
    Ok((list, all))
}

/// Whether the game's handling has an entry of the name `n`.
pub fn has(game: &[u8], n: u32) -> Result<bool> {
    let doc = Doc::parse(game, 0)?.context("not the vehicles' handling")?;
    Ok(entries(&doc)?.1.iter().any(|e| e.0 == n))
}

/// The handling a vehicleinfo names, and every place it does; none when it has no such member.
/// Its body comes from the one member 0xEC41BD9C names, its engine from what its upgrades' records name (0xFB1F80FF):
/// with the first alone changed, an add-on had its own weight and its donor's torque (seen in the game, 2026-12-21).
pub fn named(info: &[u8], virt: u64) -> Result<Option<(u32, Vec<usize>)>> {
    let doc = Doc::parse(info, virt)?.context("not a vehicleinfo")?;
    let r = Reader::new(&doc);
    let (t, at, _) = doc.root.context("a vehicleinfo without a root")?;
    let (m, at) = r.member(t, at, 0xB411_FA7E)?;
    let list = r.items(t, &m, at)?;
    let (mut own, mut upgrades) = (None, Vec::new());
    for i in 0..list.count {
        let Ok((t, p)) = r.inside(&list.el, list.base + i * list.stride) else { continue };
        if let (0xE59A_A857, Ok((_, at))) = (t, r.member(t, p, 0xEC41_BD9C)) {
            own = Some((at, doc.num(at, 4)? as u32));
        } else if let Ok((_, at)) = r.member(t, p, 0xFB1F_80FF) {
            upgrades.push((at, doc.num(at, 4)? as u32));
        }
    }
    Ok(own.map(|(at, n)| (n, std::iter::once(at).chain(upgrades.iter().filter(|u| u.1 == n).map(|u| u.0)).collect())))
}

/// Where a vehicleinfo names the car whose sound the vehicle has (0x120E5836, beside the handling's), and that car.
pub fn sound(info: &[u8], virt: u64) -> Result<Option<(usize, u32)>> {
    word(info, virt, 0x120E_5836)
}

/// Where a vehicleinfo names the texts of the vehicle, and those labels: its maker (0x3DB8DF3E, beside its sound's), its
/// name with the maker's (0x27B00DC1 there), and the name the game shows when one gets in (0x120E5836 of its 0x78814510
/// record: not the sound's, which has the same hash in the game's own cars).
pub fn labels(info: &[u8], virt: u64) -> Result<[Option<(usize, u32)>; 3]> {
    Ok([word_of(info, virt, 0xE59A_A857, 0x3DB8_DF3E)?, word_of(info, virt, 0xE59A_A857, 0x27B0_0DC1)?, word_of(info, virt, 0x7881_4510, 0x120E_5836)?])
}

/// A hash of the vehicle's own record.
fn word(info: &[u8], virt: u64, name: u32) -> Result<Option<(usize, u32)>> {
    word_of(info, virt, 0xE59A_A857, name)
}

/// A hash of the first record laid out as `of`.
fn word_of(info: &[u8], virt: u64, of: u32, name: u32) -> Result<Option<(usize, u32)>> {
    let doc = Doc::parse(info, virt)?.context("not a vehicleinfo")?;
    let r = Reader::new(&doc);
    let (t, at, _) = doc.root.context("a vehicleinfo without a root")?;
    let (m, at) = r.member(t, at, 0xB411_FA7E)?;
    let list = r.items(t, &m, at)?;
    for i in 0..list.count {
        if let Some((_, p)) = r.inside(&list.el, list.base + i * list.stride).ok().filter(|x| x.0 == of) {
            let Ok((_, at)) = r.member(of, p, name) else { return Ok(None) };
            return Ok(Some((at, doc.num(at, 4)? as u32)));
        }
    }
    Ok(None)
}

/// The value at `path` of the entry at `(t, p)`: its place and type.
fn find(doc: &Doc, t: u32, p: usize, path: &str) -> Result<(usize, u8)> {
    let r = Reader::new(doc);
    let hex = |s: &str| u32::from_str_radix(s, 16).with_context(|| format!("{path}: {s} is not a hash"));
    let mut steps = path.split('/');
    let block = hex(steps.next().unwrap_or(""))?;
    let (m, at) = r.member(t, p, BLOCKS)?;
    let list = r.items(t, &m, at)?;
    let mut here = None;
    for i in 0..list.count {
        let x = r.inside(&list.el, list.base + i * list.stride)?;
        if x.0 == block {
            here = Some(x);
            break;
        }
    }
    let (mut t, mut p) = here.with_context(|| format!("{path}: the entry has no such block of its own"))?;
    let mut steps = steps.peekable();
    while let Some(s) = steps.next() {
        let (s, item) = match s.strip_suffix(']').and_then(|s| s.split_once('[')) {
            Some((s, i)) => (s, Some(i.parse::<usize>().with_context(|| format!("{path}: [{i}]"))?)),
            None => (s, None),
        };
        let (mut m, mut at) = r.member(t, p, hex(s)?).with_context(|| path.to_string())?;
        if let Some(i) = item {
            let list = r.items(t, &m, at).with_context(|| path.to_string())?;
            ensure!(i < list.count, "{path}: the list has {} items", list.count);
            (m, at) = (list.el, list.base + i * list.stride);
        }
        if steps.peek().is_none() {
            return Ok((at, m.ty));
        }
        (t, p) = r.inside(&m, at).with_context(|| path.to_string())?;
    }
    bail!("{path}: a block, not a value")
}

/// `now` (the file as the mods before made it) with `adds`: copies of entries of `game`, unless one of the name is there.
pub fn add(game: &[u8], now: Vec<u8>, adds: &[Entry]) -> Result<Vec<u8>> {
    let mut now = now;
    for a in adds {
        now = one(game, &now, a).with_context(|| format!("the handling of {}", a.name))?;
    }
    Ok(now)
}

fn one(game: &[u8], now: &[u8], a: &Entry) -> Result<Vec<u8>> {
    let (like, name) = (id(&a.like)?, id(&a.name)?);
    let cur = Doc::parse(now, 0)?.context("not the vehicles' handling")?;
    let old = Doc::parse(game, 0)?.context("not the vehicles' handling")?;
    ensure!(!cur.be && !old.be && now.starts_with(b"PSIN"), "the handling is of an older kind");
    ensure!(cur.blocks.len() == old.blocks.len() && cur.blocks.iter().zip(&old.blocks).all(|(a, b)| a.0 == b.0), "the blocks of the handling are others than the game's");
    let (list, have) = entries(&cur)?;
    if have.iter().any(|e| e.0 == name) {
        return Ok(now.to_vec());
    }
    let (_, all) = entries(&old)?;
    let &(_, t, p) = all.iter().find(|e| e.0 == like).with_context(|| format!("the game has no handling of {}", a.like))?;
    let mut c = Copy { doc: &old, base: cur.blocks.iter().map(|b| b.2).collect(), add: vec![Vec::new(); cur.blocks.len()] };
    // the list again, longer: its items are entries themselves, or references to them
    let mut items = now.get(list.base..list.base + list.count * list.stride).context("the list past the end")?.to_vec();
    let mut e = c.object(t, p, 0)?;
    let at = Reader::new(&old).member(t, p, NAME)?.1 - p;
    e[at..at + 4].copy_from_slice(&name.to_le_bytes());
    match list.el.ty {
        7 => {
            let r = u64::from_le_bytes(items[..8].try_into().unwrap());
            let r = r & 0xFF00_0000_0000_0000 | (old.blocks.iter().position(|b| p >= b.1 && p < b.1 + b.2).context("an entry in no block")? as u64 + 1);
            items.extend_from_slice(&c.put(r, &e)?.to_le_bytes());
        }
        _ => items.extend_from_slice(&e),
    }
    let refr = c.put(list.refr, &items)?;
    let header = list.header(list.count + 1, (refr >> 20 & 0xF_FFFF_FFFF) as usize)?;
    let header_at = list.header;
    let add = c.add;
    let mut now = now.to_vec();
    now[header_at..header_at + header.len()].copy_from_slice(&header);
    let mut out = crate::addon::longer(&now, &add)?;

    if !a.values.is_empty() {
        let doc = Doc::parse(&out, 0)?.context("not the vehicles' handling")?;
        let (_, all) = entries(&doc)?;
        let &(_, t, p) = all.iter().find(|e| e.0 == name).context("the new entry is not there")?;
        let places = a.values.iter().map(|(path, v)| find(&doc, t, p, path).map(|x| (x, *v, path))).collect::<Result<Vec<_>>>()?;
        for ((at, ty), v, path) in places {
            match ty {
                33 => out[at..at + 4].copy_from_slice(&(v as f32).to_le_bytes()),
                20 | 21 if v.fract() == 0.0 => out[at..at + 4].copy_from_slice(&(v as i64 as u32).to_le_bytes()),
                _ => bail!("{path}: not a number that can be set (type {ty})"),
            }
        }
        super::checksum(&mut out);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_handling_is_read_from_its_json() {
        let v = serde_json::json!({ "like": "bogan", "name": "bgn2", "values": [{ "at": "88D3A1A3/81B322E1", "now": 480 }] });
        assert_eq!(Entry::parse(&v).unwrap(), Entry { like: "bogan".into(), name: "bgn2".into(), values: vec![("88D3A1A3/81B322E1".into(), 480.0)] });
        assert!(Entry::parse(&serde_json::json!({ "like": "bogan" })).is_err());
        assert!(Entry::parse(&serde_json::json!({ "like": "a", "name": "b", "other": 1 })).is_err());
    }

    /// The game's handling (VCS_HANDLING: vehiclehandling.zmt) with entries added: every entry the game has reads as before, the
    /// new one as its donor but for its name and the numbers given, and none of what it points at is another entry's.
    #[test]
    #[ignore]
    fn entries_added_to_the_games() {
        let game = std::fs::read(std::env::var("VCS_HANDLING").expect("VCS_HANDLING")).unwrap();
        let none = crate::psin::Dict(&|_| None);
        let xml = |d: &[u8]| crate::pso::to_xml(d, 0, &none).unwrap().unwrap();
        let split = |x: &str| x.split("\n    <Item type=\"_0x90779A14\">").skip(1).map(|s| s.split("\n  </_0xD7D2768D>").next().unwrap().to_string()).collect::<Vec<_>>();
        let was = split(&xml(&game));
        // every entry of the game copied once: whatever a vehicle's holds can be copied
        let doc = Doc::parse(&game, 0).unwrap().unwrap();
        let names: Vec<u32> = entries(&doc).unwrap().1.iter().map(|e| e.0).collect();
        let hash = |n: u32| format!("0x{n:08X}");
        let mut failed = 0;
        for (i, n) in names.iter().enumerate().filter(|(i, n)| names[..*i].iter().all(|m| m != *n)).step_by(7) {
            let a = Entry { like: hash(*n), name: "vcs_copy".into(), values: vec![] };
            let out = match one(&game, &game, &a) { Ok(o) => o, Err(e) => { println!("{i} {n:08X}: {e:#}"); failed += 1; continue } };
            let is = split(&xml(&out));
            assert_eq!(is.len(), was.len() + 1);
            assert!(is[..was.len()] == was[..], "entry {i}: another changed");
            let body = |s: &str| s.split_once("</_0x93DB5464>").unwrap().1.to_string();
            assert!(body(is.last().unwrap()) == body(&was[i]), "entry {i}: the copy differs");
        }
        assert_eq!(failed, 0);
        // two, one with numbers of its own; the donor keeps its own
        let set = vec![("88D3A1A3/81B322E1".to_string(), 480.0), ("6FDD2F18/15ADD5EF[1]".to_string(), 3.0)];
        let out = add(&game, game.clone(), &[Entry { like: "bogan".into(), name: "bgn2".into(), values: set }, Entry { like: "futo".into(), name: "fut2".into(), values: vec![] }]).unwrap();
        let is = split(&xml(&out));
        assert!(is[..was.len()] == was[..]);
        let (new, own) = (&is[was.len()], was.iter().find(|x| x.contains("<_0x93DB5464>0xFF2CD77B<")).unwrap());
        let differ: Vec<(&str, &str)> = own.lines().zip(new.lines()).filter(|(a, b)| a != b).map(|(a, b)| (a.trim(), b.trim())).collect();
        println!("{differ:?}");
        assert_eq!(differ.len(), 3);
        assert_eq!(add(&game, out.clone(), &[Entry { like: "futo".into(), name: "bgn2".into(), values: vec![] }]).unwrap(), out);
        println!("{} -> {} bytes", game.len(), out.len());
    }
}
