//! The outfits of a character: its `.zkit` file (packs.rpf, character_kits_streamed.rpf), read and written back.
//!
//! The file is a resource that carries its own schema (sixng's meta7a.rs, vicerpf's pso/resource.rs): structures lie
//! in regions, one for each type, and point at each other with `region number | offset << 20`. Two structures matter:
//!
//! - an item (`f795e8ba`): its id, the item it is a variant of, what kind of thing it is, the palette and the three
//!   rows that colour it, a garment preset, tags, and its states (worn plainly, sleeves rolled up, ...), each with the
//!   id of its model, its textures and a flat colour;
//! - an outfit (`a9d57751`): a list of links, each the id of an item and of one of its states. A link may also name
//!   another outfit of the file: the head, the body and the brows are sets of their own, shared by many outfits.
//!
//! A model's id is `asset_id` of its name, so what an item looks like is known for sure.
//!
//! To change an outfit, items are copied in from the files of other characters with all they hold, and the links are
//! set to them. What is there already is left as it is, for other outfits may use it. A region that grows is written
//! anew at the end of the virtual block, as vicerpf does (`append` in its pso.rs).
//!
//! The game dresses people from `data/character_kits_streamed.zmt` (packs.rpf): all their items and outfits in one
//! PSIN file, with the same structures and the same root. Its blocks are the regions, `LSCH` the schemas and `LRSC`
//! the root (`Kit::read_psin`). A change made to a character's file has to be made to it too: an item that is only in
//! the character's file is left out when the game puts the outfit on.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result, bail, ensure};

const VIRT: u64 = 0x5000_0000;
const PHYS: u64 = 0x6000_0000;

const ITEM: u32 = 0xf795_e8ba;
const STATE: u32 = 0x37e5_2277;
const OUTFIT: u32 = 0xa9d5_7751;
const LINK: u32 = 0x67e5_4cb2;

/// Where things are in these structures, which have had this layout in every file of the game (`check_layout`).
const ITEM_PARENT: usize = 4;
const ITEM_STATES: usize = 8;
const ITEM_ZONE: usize = 24;
const ITEM_PALETTE: usize = 28;
const ITEM_ROWS: usize = 32;
const ITEM_PRESET: usize = 36;
const ITEM_TAGS: usize = 40;
const STATE_COLOUR: usize = 4;
const STATE_MODEL: usize = 8;
const STATE_PICTURE: usize = 16;
const STATE_MORE: usize = 40;
const STATE_HIDES: usize = 88;
const OUTFIT_LINKS: usize = 56;
const LAYOUT: [(u32, u32, usize); 4] = [(ITEM, 0x17d8_961c, 88), (STATE, 0xb57e_21fe, 184), (OUTFIT, 0xc82a_0f7c, 80), (LINK, 0xbd6f_225b, 8)];

/// The picture, the folds and the surface of an item that has none of its own: its model's are used. Over a hundred
/// garments of the game are worn this way.
const MODELS_OWN: [u64; 3] = [0xd228_8f45_8ac8_c7e2, 0x13b3_a5b9_16ac_7f30, 0x8dc9_0d48_0524_5ed9];

/// The tag that says an item's colour in a word.
const TAG_COLOUR: u32 = 0xe606_17ae;
/// The tag that holds the preset of a hair's colour.
pub const TAG_HAIR: u32 = 0xf7b1_4eb8;

#[derive(Clone)]
struct Member {
    name: u32,
    off: usize,
    ty: u8,
    refi: usize,
    extra: u32,
    raw: [u8; 16],
}

#[derive(Clone)]
struct Shape {
    sig: u32,
    size: usize,
    raw: [u8; 32],
    members: Vec<Member>,
}

#[derive(Clone)]
struct Region {
    ty: u32,
    data: Vec<u8>,
    changed: bool,
}

/// A place in a region: (region, offset).
type At = (usize, usize);

/// The file a kit was read from.
#[derive(Clone)]
enum Form {
    /// a resource: `d` and `virt` are it
    Resource,
    /// a PSIN file: its sections after PSIN, in order, without their headers
    Psin(Vec<([u8; 4], Vec<u8>)>),
}

#[derive(Clone)]
pub struct Kit {
    form: Form,
    d: Vec<u8>,
    virt: usize,
    /// in the file's order
    shapes: Vec<(u32, Shape)>,
    regions: Vec<Region>,
    root: At,
    /// structure types and regions the file had when it was read
    had: (usize, usize),
}

#[derive(Debug, Clone)]
pub struct State {
    pub name: u32,
    /// ARGB; 0: none
    pub colour: u32,
    pub model: u64,
    pub picture: u64,
    /// what it hides of others who wear it over them: (layer, a bit for each region of that layer's meshes)
    pub hides: Vec<(u32, [u8; 32])>,
}

/// The layer of heads, teeth and the caps of eyes.
pub const HEAD_LAYER: u32 = 0xC318_70ED;
/// The layers of the bodies: trunk, arms and hands; the hair on them; hips, legs and feet.
pub const UPPER_LAYER: u32 = 0xB4D9_D470;
pub const BODY_HAIR_LAYER: u32 = 0xD23C_8F39;
pub const LOWER_LAYER: u32 = 0xE062_2B84;

#[derive(Debug, Clone)]
pub struct Item {
    /// which clothes it is laid out like, for the game's prints on them (decor.rs); 0: none, or as the one it is a variant of
    pub zone: u32,
    pub id: u32,
    pub parent: u32,
    pub palette: u32,
    pub rows: [u8; 3],
    pub preset: u32,
    pub states: Vec<State>,
    pub tags: BTreeMap<u32, Vec<u32>>,
    at: At,
}

#[derive(Debug, Clone)]
pub struct Outfit {
    pub id: u32,
    /// (item or outfit, state)
    pub links: Vec<(u32, u32)>,
    at: At,
}

fn le<const N: usize>(d: &[u8], o: usize) -> Result<[u8; N]> {
    Ok(d.get(o..o + N).context("read past the end")?.try_into()?)
}
fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(le(d, o)?))
}
fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(le(d, o)?))
}
fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(le(d, o)?))
}
fn put(d: &mut [u8], o: usize, v: &[u8]) {
    d[o..o + v.len()].copy_from_slice(v);
}

/// How many bytes one element of a plain array takes.
fn plain_size(ty: u8) -> Option<usize> {
    Some(match ty {
        1 | 16 | 17 | 96 => 1,
        18 | 19 | 32 | 97 => 2,
        20 | 21 | 33 | 74 | 75 | 98 => 4,
        22 | 23 | 48 | 79 => 8,
        _ => return None,
    })
}

/// A structure type whose name is only a number in this file: the same one has another number in the next.
fn numbered(ty: u32) -> bool {
    (0x100..0x1_0000).contains(&ty)
}

impl Kit {
    /// `d`: the resource's bytes, the first `virt` of them its virtual block.
    pub fn read(d: Vec<u8>, virt: usize) -> Result<Kit> {
        ensure!(d.get(0x10..0x15) == Some(b"0DRP\x7a"), "this isn't an outfit file");
        let ptr = |o: usize| -> Result<usize> {
            let p = u64_at(&d, o)?;
            let at = match p {
                VIRT..PHYS if p - VIRT < virt as u64 => (p - VIRT) as usize,
                PHYS..0x7000_0000 => (p - PHYS) as usize + virt,
                _ => bail!("a pointer out of the file"),
            };
            ensure!(at < d.len(), "a pointer past the end");
            Ok(at)
        };
        let mut shapes = Vec::new();
        for i in 0..u16_at(&d, 0x48)? as usize {
            let s = ptr(0x28)? + 32 * i;
            let n = u16_at(&d, s + 30)? as usize;
            let mut members = Vec::with_capacity(n);
            for k in 0..n {
                let m = ptr(s + 16)? + 16 * k;
                members.push(Member {
                    name: u32_at(&d, m)?,
                    off: u32_at(&d, m + 4)? as usize,
                    ty: *d.get(m + 8).context("read past the end")?,
                    refi: u16_at(&d, m + 10)? as usize,
                    extra: u32_at(&d, m + 12)?,
                    raw: le(&d, m)?,
                });
            }
            shapes.push((u32_at(&d, s)?, Shape { sig: u32_at(&d, s + 4)?, size: u32_at(&d, s + 24)? as usize, raw: le(&d, s)?, members }));
        }
        let mut regions = Vec::new();
        for i in 0..u16_at(&d, 0x4c)? as usize {
            let r = ptr(0x38)? + 16 * i;
            let (ty, n) = (u32_at(&d, r)?, u32_at(&d, r + 4)? as usize);
            let at = if n > 0 { ptr(r + 8)? } else { 0 };
            regions.push(Region { ty, data: d.get(at..at + n).context("a region past the end")?.to_vec(), changed: false });
        }
        let root = u64_at(&d, 0x20)?;
        let mut kit = Kit { form: Form::Resource, virt, had: (shapes.len(), regions.len()), shapes, regions, root: (0, 0), d };
        kit.root = kit.place(root)?.context("the file has no root")?;
        kit.check_layout()?;
        Ok(kit)
    }

    /// The game's index of items and outfits, a PSIN file.
    pub fn read_psin(d: Vec<u8>) -> Result<Kit> {
        ensure!(d.starts_with(b"PSIN"), "this isn't a PSIN file");
        let mut sections = Vec::new();
        let mut p = 0;
        while p + 8 <= d.len() {
            let n = u32::from_be_bytes(le(&d, p + 4)?) as usize;
            ensure!(n >= 8 && p + n <= d.len(), "a section of the file ends too late");
            sections.push((<[u8; 4]>::try_from(&d[p..p + 4])?, d[p + 8..p + n].to_vec()));
            p += n;
        }
        ensure!(p == d.len(), "the file has bytes after its last section");
        let psin = sections.remove(0).1;
        let mut sizes = Vec::new();
        let mut q = 0;
        while psin.get(q + 8..q + 16) == Some(&[0xAA; 8]) {
            sizes.push((u32_at(&psin, q)?, u32_at(&psin, q + 4)? as usize));
            q += 16;
        }
        // offsets in the section, which starts 8 bytes into the file
        let mut at = (8 + q).next_multiple_of(16) - 8;
        let mut regions = Vec::new();
        for (ty, n) in sizes {
            regions.push(Region { ty, data: psin.get(at..at + n).context("a block ends too late")?.to_vec(), changed: false });
            at = (at + 8 + n).next_multiple_of(16) - 8;
        }
        let section = |tag: &[u8; 4]| sections.iter().find(|s| &s.0 == tag).map(|s| &s.1);
        let schema = section(b"LSCH").context("the file has no schemas")?;
        let mut heads = Vec::new();
        let mut q = 0;
        while schema.get(q + 16..q + 24) == Some(&[0xAA; 8]) {
            heads.push(le::<32>(schema, q)?);
            q += 32;
        }
        let mut shapes = Vec::new();
        for raw in heads {
            let n = u16_at(&raw, 30)? as usize;
            let mut members = Vec::with_capacity(n);
            for k in 0..n {
                let m = q + 16 * k;
                members.push(Member {
                    name: u32_at(schema, m)?,
                    off: u32_at(schema, m + 4)? as usize,
                    ty: *schema.get(m + 8).context("read past the end")?,
                    refi: u16_at(schema, m + 10)? as usize,
                    extra: u32_at(schema, m + 12)?,
                    raw: le(schema, m)?,
                });
            }
            q += 16 * n;
            shapes.push((u32_at(&raw, 0)?, Shape { sig: u32_at(&raw, 4)?, size: u32_at(&raw, 24)? as usize, raw, members }));
        }
        ensure!(q == schema.len(), "the schemas end in a way that isn't known");
        let root = u64_at(section(b"LRSC").context("the file has no root")?, 0x10)?;
        let mut kit = Kit { form: Form::Psin(sections), d: Vec::new(), virt: 0, had: (shapes.len(), regions.len()), shapes, regions, root: (0, 0) };
        kit.root = kit.place(root)?.context("the file has no root")?;
        kit.check_layout()?;
        Ok(kit)
    }

    /// The PSIN file with what was changed.
    pub fn finish_psin(self) -> Result<Vec<u8>> {
        let Form::Psin(sections) = &self.form else { bail!("this kit isn't a PSIN file") };
        ensure!(self.regions.len() <= 0xFFFF && self.shapes.len() <= 0xFFFF, "too many structures");
        // what the game strides through (`push`)
        for r in &self.regions {
            if let Some(s) = self.shape(r.ty) {
                ensure!(s.size == 0 || r.data.len() % s.size == 0, "a block of {:08x} isn't whole structures", r.ty);
            }
        }
        let sections = sections.clone();
        let mut v = b"PSIN\0\0\0\0".to_vec();
        for r in &self.regions {
            v.extend_from_slice(&r.ty.to_le_bytes());
            v.extend_from_slice(&(r.data.len() as u32).to_le_bytes());
            v.extend_from_slice(&[0xAA; 8]);
        }
        // the game fills the gap after the table with 'p', and those between blocks with 0
        v.resize(v.len().next_multiple_of(16), 0x70);
        for r in &self.regions {
            v.resize(v.len().next_multiple_of(16), 0);
            v.extend_from_slice(&r.data);
        }
        v.resize(v.len().next_multiple_of(16), 0);
        let n = v.len() as u32;
        put(&mut v, 4, &n.to_be_bytes());
        for (tag, mut body) in sections {
            match &tag {
                b"LSCH" if self.shapes.len() > self.had.0 => {
                    body = Vec::new();
                    for (_, s) in &self.shapes {
                        let mut raw = s.raw;
                        put(&mut raw, 16, &[0xAA; 8]);
                        body.extend_from_slice(&raw);
                    }
                    for (_, s) in &self.shapes {
                        body.extend(s.members.iter().flat_map(|m| m.raw));
                    }
                }
                // the numbers of schemas and of blocks, where a resource's header has them
                b"LRSC" if body.len() >= 0x40 => {
                    put(&mut body, 0x38, &(self.shapes.len() as u16).to_le_bytes());
                    put(&mut body, 0x3c, &(self.regions.len() as u16).to_le_bytes());
                }
                _ => {}
            }
            v.extend_from_slice(&tag);
            v.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
            v.extend_from_slice(&body);
        }
        crate::presets::checksum(&mut v);
        Ok(v)
    }

    fn check_layout(&self) -> Result<()> {
        for (ty, sig, size) in LAYOUT {
            if let Some(s) = self.shape(ty) {
                ensure!(s.sig == sig && s.size == size, "the game's outfit files have changed (structure {ty:08x}): this version can't write them yet");
            }
        }
        Ok(())
    }

    fn shape(&self, ty: u32) -> Option<&Shape> {
        self.shapes.iter().find(|s| s.0 == ty).map(|s| &s.1)
    }

    /// Where a reference points; None for null.
    fn place(&self, r: u64) -> Result<Option<At>> {
        if r << 8 == 0 {
            return Ok(None);
        }
        let (bi, off) = ((r & 0xF_FFFF) as usize, (r >> 20 & 0xF_FFFF_FFFF) as usize);
        let region = self.regions.get(bi.wrapping_sub(1)).with_context(|| format!("no region {bi}"))?;
        ensure!(off <= region.data.len(), "a reference past its region");
        Ok(Some((bi - 1, off)))
    }

    fn bytes(&self, at: At, n: usize) -> Result<&[u8]> {
        self.regions[at.0].data.get(at.1..at.1 + n).context("read past a region")
    }

    /// The elements of the array (type 92) whose header is at `at`: where they start, and how many.
    fn array(&self, at: At) -> Result<Option<(At, usize)>> {
        let h = self.bytes(at, 16)?;
        let n = u32_at(h, 0)? as usize;
        if n == 0 {
            return Ok(None);
        }
        Ok(self.place(u64_at(h, 8)?)?.map(|p| (p, n)))
    }

    /// The same of a map (type 113).
    fn map(&self, at: At) -> Result<Option<(At, usize)>> {
        let h = self.bytes(at, 24)?;
        let n = u16_at(h, 16)? as usize;
        if n == 0 {
            return Ok(None);
        }
        Ok(self.place(u64_at(h, 8)?)?.map(|p| (p, n)))
    }

    /// The headers of the lists of items, and of outfits: the file has two of each, the first for people and the second
    /// for animals.
    fn lists(&self) -> [[At; 2]; 2] {
        let (r, o) = self.root;
        [[(r, o + 8), (r, o + 56)], [(r, o + 104), (r, o + 152)]]
    }

    /// Of the two lists of items (0) or outfits (1), the one that is in use.
    fn used(&self, kind: usize) -> At {
        let lists = self.lists()[kind];
        lists.into_iter().find(|l| matches!(self.array(*l), Ok(Some(_)))).unwrap_or(lists[0])
    }

    pub fn items(&self) -> Result<Vec<Item>> {
        let mut out = Vec::new();
        for list in self.lists()[0] {
            let Some((from, n)) = self.array(list)? else { continue };
            for i in 0..n {
                let at = (from.0, from.1 + 88 * i);
                let b = self.bytes(at, 88)?;
                let mut states = Vec::new();
                if let Some((s, n)) = self.array((at.0, at.1 + ITEM_STATES))? {
                    for k in 0..n {
                        let b = self.bytes((s.0, s.1 + 184 * k), 184)?;
                        let mut hides = Vec::new();
                        if let Some((h, n)) = self.map((s.0, s.1 + 184 * k + STATE_HIDES))? {
                            for c in self.bytes(h, 36 * n)?.chunks_exact(36) {
                                hides.push((u32_at(c, 0)?, le(c, 4)?));
                            }
                        }
                        states.push(State { hides, name: u32_at(b, 0)?, colour: u32_at(b, STATE_COLOUR)?, model: u64_at(b, STATE_MODEL)?, picture: u64_at(b, STATE_PICTURE)? });
                    }
                }
                let mut tags = BTreeMap::new();
                if let Some((t, n)) = self.map((at.0, at.1 + ITEM_TAGS))? {
                    for k in 0..n {
                        let here = (t.0, t.1 + 24 * k);
                        let key = u32_at(self.bytes(here, 4)?, 0)?;
                        let mut values = Vec::new();
                        if let Some((v, n)) = self.array((here.0, here.1 + 8))? {
                            values = self.bytes(v, 4 * n)?.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect();
                        }
                        tags.insert(key, values);
                    }
                }
                out.push(Item {
                    id: u32_at(b, 0)?,
                    parent: u32_at(b, ITEM_PARENT)?,
                    zone: u32_at(b, ITEM_ZONE)?,
                    palette: u32_at(b, ITEM_PALETTE)?,
                    rows: le(b, ITEM_ROWS)?,
                    preset: u32_at(b, ITEM_PRESET)?,
                    states,
                    tags,
                    at,
                });
            }
        }
        Ok(out)
    }

    pub fn outfits(&self) -> Result<Vec<Outfit>> {
        let mut out = Vec::new();
        for list in self.lists()[1] {
            let Some((from, n)) = self.array(list)? else { continue };
            for i in 0..n {
                let at = (from.0, from.1 + 80 * i);
                let id = u32_at(self.bytes(at, 80)?, 0)?;
                let mut links = Vec::new();
                if let Some((l, n)) = self.array((at.0, at.1 + OUTFIT_LINKS))? {
                    links = self.bytes(l, 8 * n)?.chunks_exact(8).map(|c| (u32::from_le_bytes(c[..4].try_into().unwrap()), u32::from_le_bytes(c[4..].try_into().unwrap()))).collect();
                }
                out.push(Outfit { id, links, at });
            }
        }
        Ok(out)
    }

    // ---- writing ----

    /// `bytes` at the end of region `r`; where they start. A region is an array of its type, in a resource as in a PSIN
    /// file, and the game fixes the references of each element by striding through it at the type's size (0x140C0F8E0
    /// lists where they are in a type, 0x144E95360 walks a resource): what is added starts where an element would.
    fn push(&mut self, r: usize, bytes: &[u8]) -> At {
        let plain = if matches!(self.form, Form::Resource) { 16 } else { 8 };
        let unit = self.shape(self.regions[r].ty).map_or(plain, |s| s.size.max(1));
        let region = &mut self.regions[r];
        region.changed = true;
        region.data.resize(region.data.len().next_multiple_of(unit), 0);
        let at = region.data.len();
        region.data.extend_from_slice(bytes);
        (r, at)
    }

    fn write(&mut self, at: At, bytes: &[u8]) {
        let region = &mut self.regions[at.0];
        region.changed = true;
        put(&mut region.data, at.1, bytes);
    }

    fn reference(at: At) -> u64 {
        (at.1 as u64) << 20 | (at.0 as u64 + 1)
    }

    fn region(&mut self, ty: u32) -> usize {
        if let Some(i) = self.regions.iter().rposition(|r| r.ty == ty) {
            return i;
        }
        self.regions.push(Region { ty, data: Vec::new(), changed: true });
        self.regions.len() - 1
    }

    /// The type `ty` of `from` as this file calls it; its schema is added when this file has none.
    fn same_type(&mut self, from: &Kit, ty: u32) -> Result<u32> {
        let Some(theirs) = from.shape(ty) else { return Ok(ty) };
        let mine = if numbered(ty) { self.shapes.iter().find(|s| numbered(s.0) && s.1.sig == theirs.sig).map(|s| s.0) } else { self.shape(ty).map(|_| ty) };
        if let Some(mine) = mine {
            let (a, b) = (self.shape(mine).unwrap(), theirs);
            ensure!(a.sig == b.sig && a.size == b.size, "the two outfit files keep {ty:08x} differently");
            return Ok(mine);
        }
        let name = if numbered(ty) { (0x100..0x1_0000).find(|n| self.shape(*n).is_none()).unwrap() } else { ty };
        let mut shape = theirs.clone();
        put(&mut shape.raw, 0, &name.to_le_bytes());
        // its place is held before its members are looked at: they may name it
        self.shapes.push((name, shape.clone()));
        for m in &mut shape.members {
            if m.ty == 5 {
                m.extra = self.same_type(from, m.extra)?;
                put(&mut m.raw, 12, &m.extra.to_le_bytes());
            }
        }
        let i = self.shapes.iter().position(|s| s.0 == name).unwrap();
        self.shapes[i].1 = shape;
        Ok(name)
    }

    /// The bytes of `n` structures of type `ty` at `at` in `from`, with copies in this file of all they point at.
    fn bring(&mut self, from: &Kit, ty: u32, at: At, n: usize, depth: usize) -> Result<Vec<u8>> {
        ensure!(depth < 24, "an item nested too deep");
        let shape = from.shape(ty).with_context(|| format!("no schema for {ty:08x}"))?;
        let mut b = from.bytes(at, shape.size * n)?.to_vec();
        for i in 0..n {
            let here = shape.size * i;
            for m in shape.members.iter().filter(|m| m.name != 0x100) {
                let (to, src) = (here + m.off, (at.0, at.1 + here + m.off));
                match m.ty {
                    5 => {
                        let inner = self.bring(from, m.extra, src, 1, depth + 1)?;
                        put(&mut b, to, &inner);
                    }
                    7 => {
                        let r = u64_at(from.bytes(src, 8)?, 0)?;
                        if let Some(p) = from.place(r)? {
                            let new = self.bring_run(from, p, 1, 7, depth)?;
                            put(&mut b, to, &(r & 0xFF00_0000_0000_0000 | Self::reference(new)).to_le_bytes());
                        }
                    }
                    92 => {
                        let Some((p, n)) = from.array(src)? else { continue };
                        let element = shape.members.get(m.refi).filter(|e| e.name == 0x100).context("an array without an element")?;
                        let new = self.bring_run(from, p, n, element.ty, depth)?;
                        put(&mut b, to, &[(n as u32).to_le_bytes(), (n as u32).to_le_bytes()].concat());
                        put(&mut b, to + 8, &Self::reference(new).to_le_bytes());
                    }
                    113 => {
                        let Some((p, n)) = from.map(src)? else { continue };
                        let new = self.bring_run(from, p, n, 5, depth)?;
                        put(&mut b, to + 8, &Self::reference(new).to_le_bytes());
                        put(&mut b, to + 16, &[(n as u16).to_le_bytes(), (n as u16).to_le_bytes()].concat());
                    }
                    80 | 82 | 83 | 115 | 117 => bail!("an item holds a kind of list ({}) that isn't known", m.ty),
                    _ => {}
                }
            }
        }
        Ok(b)
    }

    /// `n` elements at `at` in `from`, copied into the region of their type here.
    fn bring_run(&mut self, from: &Kit, at: At, n: usize, element: u8, depth: usize) -> Result<At> {
        let ty = from.regions[at.0].ty;
        let (here, bytes) = if from.shape(ty).is_some() {
            (self.same_type(from, ty)?, self.bring(from, ty, at, n, depth + 1)?)
        } else {
            let size = plain_size(element).with_context(|| format!("a list of a kind ({element}) that isn't known"))?;
            (ty, from.bytes(at, size * n)?.to_vec())
        };
        let region = self.region(here);
        Ok(self.push(region, &bytes))
    }

    /// Adds `bytes` (one element) to the list whose header is at `at`.
    fn grow(&mut self, at: At, ty: u32, size: usize, bytes: &[u8]) -> Result<()> {
        // a list at the end of its region grows where it is
        if let Some((from, n)) = self.array(at)?
            && from.1 + size * n == self.regions[from.0].data.len()
        {
            self.regions[from.0].changed = true;
            self.regions[from.0].data.extend_from_slice(bytes);
            self.set_list(at, from, n + 1);
            return Ok(());
        }
        let (mut all, n) = match self.array(at)? {
            Some((from, n)) => (self.bytes(from, size * n)?.to_vec(), n),
            None => (Vec::new(), 0),
        };
        all.extend_from_slice(bytes);
        let region = self.region(ty);
        let new = self.push(region, &all);
        self.set_list(at, new, n + 1);
        Ok(())
    }

    fn set_list(&mut self, at: At, to: At, n: usize) {
        let count = (n as u32).to_le_bytes();
        self.write(at, &[count, count].concat());
        self.write((at.0, at.1 + 8), &Self::reference(to).to_le_bytes());
    }

    /// Takes item `id` of `from` over, with the items it is a variant of. `new`: the id it gets here, when it isn't to
    /// be shared with other outfits. An item that is here already under that id stays as it is.
    pub fn take(&mut self, from: &Kit, id: u32, new: Option<u32>) -> Result<u32> {
        let theirs = from.items()?;
        let item = theirs.iter().find(|i| i.id == id).with_context(|| format!("no item {id:08x} in the outfits it is from"))?;
        let name = new.unwrap_or(id);
        if self.items()?.iter().any(|i| i.id == name) {
            return Ok(name);
        }
        let mut next = item.parent;
        let mut seen = vec![id];
        while next != 0 && !seen.contains(&next) {
            seen.push(next);
            let Some(parent) = theirs.iter().find(|i| i.id == next) else { break };
            if self.items()?.iter().all(|i| i.id != next) {
                let bytes = self.bring(from, ITEM, parent.at, 1, 0)?;
                self.grow(self.used(0), ITEM, 88, &bytes)?;
            }
            next = parent.parent;
        }
        let mut bytes = self.bring(from, ITEM, item.at, 1, 0)?;
        put(&mut bytes, 0, &name.to_le_bytes());
        self.grow(self.used(0), ITEM, 88, &bytes)?;
        Ok(name)
    }

    fn item(&self, id: u32) -> Result<Item> {
        self.items()?.into_iter().find(|i| i.id == id).with_context(|| format!("no item {id:08x}"))
    }

    pub fn set_tint(&mut self, id: u32, palette: u32, rows: [u8; 3]) -> Result<()> {
        let at = self.item(id)?.at;
        self.write((at.0, at.1 + ITEM_PALETTE), &palette.to_le_bytes());
        self.write((at.0, at.1 + ITEM_ROWS), &rows);
        Ok(())
    }

    /// The flat colour of each state (ARGB; 0 takes it away).
    pub fn set_colour(&mut self, id: u32, argb: u32) -> Result<()> {
        self.each_state(id, |kit, at| kit.write((at.0, at.1 + STATE_COLOUR), &argb.to_le_bytes()))
    }

    /// The garment preset: 0 takes it away.
    pub fn set_preset(&mut self, id: u32, preset: u32) -> Result<()> {
        let at = self.item(id)?.at;
        self.write((at.0, at.1 + ITEM_PRESET), &preset.to_le_bytes());
        Ok(())
    }

    /// Tag `key` of an item, with these values in place of any it had.
    pub fn set_tag(&mut self, id: u32, key: u32, values: &[u32]) -> Result<()> {
        let at = self.item(id)?.at;
        let head = (at.0, at.1 + ITEM_TAGS);
        let mut all: Vec<Vec<u8>> = match self.map(head)? {
            Some((from, n)) => (0..n).map(|k| Ok(self.bytes((from.0, from.1 + 24 * k), 24)?.to_vec())).collect::<Result<_>>()?,
            None => Vec::new(),
        };
        // tags and their values go where those of any item are
        let (from, held) = self
            .items()?
            .iter()
            .find_map(|i| {
                let (from, n) = self.map((i.at.0, i.at.1 + ITEM_TAGS)).ok()??;
                Some((from, (0..n).find_map(|k| self.array((from.0, from.1 + 24 * k + 8)).ok().flatten())?))
            })
            .context("no item of the file has tags")?;
        let held = self.region(self.regions[held.0.0].ty);
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        let list = self.push(held, &bytes);
        let mut new = vec![0u8; 24];
        put(&mut new, 0, &key.to_le_bytes());
        put(&mut new, 8, &[(values.len() as u32).to_le_bytes(); 2].concat());
        put(&mut new, 16, &Self::reference(list).to_le_bytes());
        let key_of = |e: &[u8]| u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
        all.retain(|e| key_of(e) != key);
        all.push(new);
        // the game's are in this order
        all.sort_by_key(|e| key_of(e));
        let region = self.region(self.regions[from.0].ty);
        let to = self.push(region, &all.concat());
        self.write((head.0, head.1 + 8), &Self::reference(to).to_le_bytes());
        self.write((head.0, head.1 + 16), &[(all.len() as u16).to_le_bytes(); 2].concat());
        Ok(())
    }

    /// In each of `states` the item is `model`, with the textures that has itself.
    pub fn set_plain(&mut self, id: u32, model: u64, states: &[u32]) -> Result<()> {
        self.each_state(id, |kit, at| {
            if u32_at(&kit.regions[at.0].data, at.1).is_ok_and(|s| states.contains(&s)) {
                kit.write((at.0, at.1 + STATE_MODEL), &model.to_le_bytes());
                kit.write((at.0, at.1 + STATE_PICTURE), &MODELS_OWN.map(u64::to_le_bytes).concat());
                kit.write((at.0, at.1 + STATE_MORE), &[0; 24]);
            }
        })
    }

    /// Item `id` hides these regions of the layers named, and no others of them. What says so is mostly an item it is a variant of, which
    /// others are too: it gets copies of those of its own. A list of regions with none in it is what some of the game's hats have. A layer
    /// of which it says nothing stays so.
    pub fn hide(&mut self, id: u32, regions: &[(u32, [u8; 32])]) -> Result<()> {
        let hides = |i: &Item| i.states.iter().flat_map(|s| &s.hides).any(|h| regions.iter().any(|r| h.0 == r.0 && h.1 != r.1));
        let items: HashMap<u32, Item> = self.items()?.into_iter().map(|i| (i.id, i)).collect();
        let mut line = vec![items.get(&id).with_context(|| format!("no item {id:08x}"))?.clone()];
        while let Some(up) = items.get(&line[line.len() - 1].parent).filter(|i| line.iter().all(|l| l.id != i.id)) {
            line.push(up.clone());
        }
        let Some(last) = line.iter().rposition(hides) else { return Ok(()) };
        let stock = self.clone();
        let name = |i: &Item| sixng_core::meta7a::joaat(&format!("vcs hides {:08x} {regions:x?}", i.id));
        for up in line[1..=last].iter().filter(|i| !items.contains_key(&name(i))) {
            let mut bytes = self.bring(&stock, ITEM, up.at, 1, 0)?;
            put(&mut bytes, 0, &name(up).to_le_bytes());
            self.grow(self.used(0), ITEM, 88, &bytes)?;
        }
        for (k, was) in line[..=last].iter().enumerate() {
            let own = if k == 0 { id } else { name(was) };
            if k < last {
                let at = self.item(own)?.at;
                self.write((at.0, at.1 + ITEM_PARENT), &name(&line[k + 1]).to_le_bytes());
            }
            let mut lists = Vec::new();
            let at = self.item(own)?.at;
            if let Some((from, n)) = self.array((at.0, at.1 + ITEM_STATES))? {
                for i in 0..n {
                    lists.extend(self.map((from.0, from.1 + 184 * i + STATE_HIDES))?);
                }
            }
            for (from, n) in lists {
                for i in 0..n {
                    let at = (from.0, from.1 + 36 * i);
                    let layer = u32_at(self.bytes(at, 4)?, 0)?;
                    if let Some(r) = regions.iter().find(|r| r.0 == layer) {
                        self.write((at.0, at.1 + 4), &r.1);
                    }
                }
            }
        }
        Ok(())
    }

    fn each_state(&mut self, id: u32, set: impl Fn(&mut Kit, At)) -> Result<()> {
        let at = self.item(id)?.at;
        if let Some((from, n)) = self.array((at.0, at.1 + ITEM_STATES))? {
            for i in 0..n {
                set(self, (from.0, from.1 + 184 * i));
            }
        }
        Ok(())
    }

    fn outfit(&self, id: u32) -> Result<Outfit> {
        self.outfits()?.into_iter().find(|o| o.id == id).with_context(|| format!("no outfit {id:08x} in this file"))
    }

    /// The links from outfit `id` down to the outfit that itself links `item`: empty when that is `id`.
    fn path_to(&self, all: &HashMap<u32, Outfit>, id: u32, item: u32, seen: &mut Vec<u32>) -> Option<Vec<u32>> {
        if seen.contains(&id) {
            return None;
        }
        seen.push(id);
        let o = all.get(&id)?;
        if o.links.iter().any(|l| l.0 == item) {
            return Some(Vec::new());
        }
        o.links.iter().filter(|l| all.contains_key(&l.0)).find_map(|l| {
            let mut rest = self.path_to(all, l.0, item, seen)?;
            rest.insert(0, l.0);
            Some(rest)
        })
    }

    /// In outfit `id` only: link `was` becomes `now` (None: it goes). When the link is in a set that other outfits
    /// wear too (a body, a head), this outfit gets a copy of the set first.
    pub fn relink(&mut self, id: u32, was: u32, now: Option<(u32, u32)>) -> Result<()> {
        let all: HashMap<u32, Outfit> = self.outfits()?.into_iter().map(|o| (o.id, o)).collect();
        ensure!(all.contains_key(&id), "no outfit {id:08x} in this file");
        let path = self.path_to(&all, id, was, &mut Vec::new()).with_context(|| format!("outfit {id:08x} doesn't wear {was:08x}"))?;
        let mut holder = id;
        for set in path {
            // the set's copy, unless that number is another set's: a copy still has links of what it was made of
            let links = &all[&set].links;
            let of_it = |c: &u32| all.get(c).is_none_or(|o| links.is_empty() || o.links.iter().any(|l| links.iter().any(|m| m.0 == l.0)));
            let first = own_id(id, set);
            let copy = if first == set { set } else { (0..256).map(|n| next_id(first, n)).find(of_it).context("the outfit has no number left for a copy")? };
            if set != copy && !all.contains_key(&copy) {
                let from = self.clone();
                let mut bytes = self.bring(&from, OUTFIT, all[&set].at, 1, 0)?;
                put(&mut bytes, 0, &copy.to_le_bytes());
                self.grow(self.used(1), OUTFIT, 80, &bytes)?;
            }
            if set != copy {
                self.set_links(holder, |links| {
                    for l in links.iter_mut().filter(|l| l.0 == set) {
                        l.0 = copy;
                    }
                })?;
            }
            holder = copy;
        }
        self.set_links(holder, |links| match now {
            Some(now) => {
                for l in links.iter_mut().filter(|l| l.0 == was) {
                    *l = now;
                }
            }
            None => links.retain(|l| l.0 != was),
        })
    }

    /// Outfit `id` wears `item` too.
    pub fn link(&mut self, id: u32, item: u32, state: u32) -> Result<()> {
        self.set_links(id, |links| {
            if !links.iter().any(|l| l.0 == item) {
                links.push((item, state));
            }
        })
    }

    fn set_links(&mut self, id: u32, change: impl Fn(&mut Vec<(u32, u32)>)) -> Result<()> {
        let o = self.outfit(id)?;
        let mut links = o.links.clone();
        change(&mut links);
        let bytes: Vec<u8> = links.iter().flat_map(|l| [l.0.to_le_bytes(), l.1.to_le_bytes()].concat()).collect();
        let region = self.region(LINK);
        let new = self.push(region, &bytes);
        self.set_list((o.at.0, o.at.1 + OUTFIT_LINKS), new, links.len());
        Ok(())
    }

    /// The whole resource with what was changed, and the size of its virtual block.
    pub fn finish(self) -> Result<(Vec<u8>, usize)> {
        ensure!(matches!(self.form, Form::Resource), "this kit is a PSIN file");
        ensure!(self.regions.len() <= 0xFFFF && self.shapes.len() <= 0xFFFF, "too many structures");
        for region in self.regions.iter().filter(|r| r.changed) {
            let size = self.shape(region.ty).map_or(1, |s| s.size.max(1));
            ensure!(region.data.len().is_multiple_of(size), "the {:08x} of the outfit file would not be whole; the game would crash reading them", region.ty);
        }
        let mut v = self.d[..self.virt].to_vec();
        let add = |v: &mut Vec<u8>, bytes: &[u8]| -> usize {
            v.resize(v.len().next_multiple_of(16), 0);
            let at = v.len();
            v.extend_from_slice(bytes);
            at
        };
        // the two tables, which move when they are longer
        let table = |v: &[u8], o: usize| -> Result<usize> {
            let p = u64_at(v, o)?;
            ensure!((VIRT..PHYS).contains(&p), "a table outside the virtual block");
            Ok((p - VIRT) as usize)
        };
        if self.shapes.len() > self.had.0 {
            let mut rows = v[table(&v, 0x28)?..][..32 * self.had.0].to_vec();
            for (_, shape) in &self.shapes[self.had.0..] {
                let members: Vec<u8> = shape.members.iter().flat_map(|m| m.raw).collect();
                let at = add(&mut v, &members);
                let mut raw = shape.raw;
                put(&mut raw, 16, &(VIRT + at as u64).to_le_bytes());
                rows.extend_from_slice(&raw);
            }
            let at = add(&mut v, &rows);
            put(&mut v, 0x28, &(VIRT + at as u64).to_le_bytes());
            put(&mut v, 0x48, &(self.shapes.len() as u16).to_le_bytes());
        }
        let mut rows = v[table(&v, 0x38)?..][..16 * self.had.1].to_vec();
        rows.resize(16 * self.regions.len(), 0);
        for (i, region) in self.regions.iter().enumerate().filter(|r| r.1.changed) {
            let at = add(&mut v, &region.data);
            put(&mut rows, 16 * i, &region.ty.to_le_bytes());
            put(&mut rows, 16 * i + 4, &(region.data.len() as u32).to_le_bytes());
            put(&mut rows, 16 * i + 8, &(VIRT + at as u64).to_le_bytes());
        }
        if self.regions.len() > self.had.1 {
            let at = add(&mut v, &rows);
            put(&mut v, 0x38, &(VIRT + at as u64).to_le_bytes());
            put(&mut v, 0x4c, &(self.regions.len() as u16).to_le_bytes());
        } else {
            let at = table(&v, 0x38)?;
            put(&mut v, at, &rows);
        }
        // whole 64 KiB: the game has the rest in another piece of memory, and crashes on a list across the two. What lies
        // past the used size is freed (vicerpf's `one_block` and `append`)
        let size = v.len().next_multiple_of(0x1_0000);
        v.resize(size, 0);
        put(&mut v, 0x4e, &[0, 0]);
        v.extend_from_slice(&self.d[self.virt..]);
        Ok((v, size))
    }
}

/// The `n`th number after an own copy's, still the outfit's.
fn next_id(id: u32, n: u32) -> u32 {
    id & 0xFFF0_0FFF | ((id >> 12 & 0xFF) + n & 0xFF) << 12
}

/// The id of outfit `outfit`'s own copy of `what`.
fn own_id(outfit: u32, what: u32) -> u32 {
    // a copy made earlier is the outfit's own already: it is known by its top bits
    let mark = 0x5C50_0000 | sixng_core::meta7a::joaat(&format!("{outfit:08x}")) & 0xFFF;
    if what & 0xFFF0_0FFF == mark {
        return what;
    }
    mark | (sixng_core::meta7a::joaat(&format!("{what:08x}")) & 0xFF) << 12
}

/// An item, then the items it is a variant of.
pub fn chain(items: &HashMap<u32, Item>, id: u32) -> Vec<&Item> {
    let mut out: Vec<&Item> = Vec::new();
    let mut next = id;
    while let Some(item) = items.get(&next).filter(|i| !out.iter().any(|o| o.id == i.id)) {
        out.push(item);
        next = if item.parent != 0 { item.parent } else { item.preset };
        if out.len() == 8 {
            break;
        }
    }
    out
}

/// What an item looks like in one of its states.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct Look {
    pub model: u64,
    pub picture: u64,
    /// ARGB, 0: none
    pub colour: u32,
    /// palette (0: the usual one) and rows
    pub tint: Option<(u32, [u8; 3])>,
    pub preset: u32,
    pub word: u32,
    pub hair: u32,
}

pub fn look(chain: &[&Item], state: u32) -> Look {
    let state = |i: &&Item| i.states.iter().find(|s| s.name == state).or(i.states.first()).cloned();
    let tag = |t: u32| chain.iter().find_map(|i| i.tags.get(&t)?.first().copied()).unwrap_or(0);
    let of: Vec<sixng_core::pedtint::ChainItem> = chain.iter().map(|i| (i.id, i.palette, i.rows)).collect();
    Look {
        model: chain.iter().filter_map(state).map(|s| s.model).find(|m| *m != 0).unwrap_or(0),
        picture: chain.iter().filter_map(state).map(|s| s.picture).find(|m| *m != 0).unwrap_or(0),
        colour: chain.iter().filter_map(state).map(|s| s.colour).find(|m| *m != 0).unwrap_or(0),
        tint: sixng_core::pedtint::resolve(&of).map(|t| (t.palette, t.rows)),
        preset: chain.iter().map(|i| i.preset).find(|p| *p != 0).unwrap_or(0),
        word: tag(TAG_COLOUR),
        hair: tag(TAG_HAIR),
    }
}
