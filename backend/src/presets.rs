//! The colours of clothes. A garment's item names a garment preset, and `data/pedgarmentpresets_v2.zmt` says what that
//! is: for each of up to eight materials of the garment a fabric, and numbers and colours that differ from it. Colour 0
//! of `tiletint` is what people see as the colour of the material.
//!
//! The file is a PSIN document. Its presets are in an open hash table of groups: 16 tags of one byte (0x80: free, else
//! the key's low seven bits), then 16 slots of key and preset. A key belongs in the group of its next bits, and goes
//! to the one after when that is full. Here a preset is added as a copy of another with colours of its own: it takes a
//! free slot, and its list of colours goes to the end of the last block of such lists. References count from the start
//! of their block, so what comes behind only moves.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::toc;

pub const ARCHIVE: &str = "data.rpf";
pub const FILE: &str = "data/pedgarmentpresets_v2.zmt";

/// The colour of a material (entry 0 is the one seen).
const TILE_TINT: u32 = 0xf574_261b;
/// The table of presets in the root, its slot's size, and where the colours are in a preset.
const TABLE: usize = 48;
const SLOT: usize = 176;
const GROUP: usize = 16 + 16 * SLOT;
const FREE: u8 = 0x80;
const COLOURS: usize = 120;
/// A colour: parameter, RGBA, index, material.
const COLOUR: usize = 12;
/// Blocks are kept under a megabyte.
const BLOCK: usize = 0x10_0000;

/// A PSIN file by its blocks: lists of one kind of structure, which references name by number and place.
pub struct Blocks {
    pub d: Vec<u8>,
    /// where each block starts, and its length
    pub blocks: Vec<(usize, usize)>,
    /// what each is a list of
    pub kinds: Vec<u32>,
}

pub struct Presets(Blocks);

impl std::ops::Deref for Presets {
    type Target = Blocks;
    fn deref(&self) -> &Blocks {
        &self.0
    }
}

impl std::ops::DerefMut for Presets {
    fn deref_mut(&mut self) -> &mut Blocks {
        &mut self.0
    }
}

pub fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("the presets end too early")?.try_into()?))
}

pub fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("the presets end too early")?.try_into()?))
}

type Colour = (u32, [u8; 4], u8, u8);

impl Blocks {
    pub fn read(d: Vec<u8>) -> Result<Self> {
        ensure!(d.starts_with(b"PSIN"), "the presets aren't a PSIN file");
        let (mut sizes, mut kinds) = (Vec::new(), Vec::new());
        let mut p = 8;
        while d.get(p + 8..p + 16) == Some(&[0xAA; 8]) {
            kinds.push(u32_at(&d, p)?);
            sizes.push(u32_at(&d, p + 4)? as usize);
            p += 16;
        }
        let mut at = p.next_multiple_of(16);
        let mut blocks = Vec::new();
        for n in sizes {
            ensure!(at + n <= d.len(), "a block of the presets ends too late");
            blocks.push((at, n));
            at = (at + n).next_multiple_of(16);
        }
        Ok(Self { d, blocks, kinds })
    }

    /// Where a reference leads: block and place.
    pub fn place(&self, r: u64) -> Result<(usize, usize)> {
        let (block, off) = ((r & 0xF_FFFF) as usize, (r >> 20) as usize);
        let (at, n) = *block.checked_sub(1).and_then(|b| self.blocks.get(b)).context("a reference to no block")?;
        ensure!(off <= n, "a reference past its block");
        Ok((block - 1, at + off))
    }

    /// A reference to what `grow` would add to a block next.
    pub fn end(&self, block: usize) -> u64 {
        ((self.blocks[block].1 as u64) << 20) | (block as u64 + 1)
    }

    /// Adds `raw` to the end of a block. References count from the start of their block, so what lies behind only moves.
    pub fn grow(&mut self, block: usize, raw: &[u8]) -> Result<()> {
        let (at, n) = self.blocks[block];
        let (end, new_end) = ((at + n).next_multiple_of(16), (at + n + raw.len()).next_multiple_of(16));
        let mut tail = raw.to_vec();
        tail.resize(new_end - at - n, 0);
        self.d.splice(at + n..end, tail);
        self.blocks[block].1 += raw.len();
        for b in &mut self.blocks[block + 1..] {
            b.0 += new_end - end;
        }
        let size = 8 + 16 * block + 4;
        self.d[size..size + 4].copy_from_slice(&((n + raw.len()) as u32).to_le_bytes());
        let len = u32::from_be_bytes(self.d[4..8].try_into()?) + (new_end - end) as u32;
        self.d[4..8].copy_from_slice(&len.to_be_bytes());
        Ok(())
    }

    /// The file, its checksum made anew.
    pub fn finish(mut self) -> Vec<u8> {
        checksum(&mut self.d);
        self.d
    }
}

impl Presets {
    pub fn open(game: &Path, names: Option<PathBuf>) -> Result<Self> {
        let reader = toc::Reader::new(game, names)?;
        Self::read(toc::read(&reader, &game.join(ARCHIVE), FILE)?)
    }

    pub fn read(d: Vec<u8>) -> Result<Self> {
        let new = Self(Blocks::read(d)?);
        let (groups, at) = new.table()?;
        ensure!(groups.is_power_of_two() && at + groups * GROUP <= new.d.len(), "the presets are laid out in another way");
        // the first preset has to be where its key says
        ensure!((0..groups).any(|g| new.d[at + g * GROUP] != FREE), "there are no presets");
        Ok(new)
    }

    fn table(&self) -> Result<(usize, usize)> {
        let root = self.blocks.first().context("no blocks")?.0 + TABLE;
        Ok((u32_at(&self.d, root)? as usize, self.place(u64_at(&self.d, root + 8)?)?.1))
    }

    /// The place of a preset's slot, or of the first free one for it.
    fn slot(&self, key: u32) -> Result<(Option<usize>, Option<(usize, usize)>)> {
        let (groups, at) = self.table()?;
        for step in 0..groups {
            let g = at + ((key as usize >> 7) + step) % groups * GROUP;
            for i in 0..16 {
                let slot = g + 16 + i * SLOT;
                if self.d[g + i] == (key & 0x7f) as u8 && u32_at(&self.d, slot)? == key {
                    return Ok((Some(slot), None));
                }
            }
            if let Some(i) = (0..16).find(|i| self.d[g + i] == FREE) {
                return Ok((None, Some((g + i, g + 16 + i * SLOT))));
            }
        }
        Ok((None, None))
    }

    fn colours_at(&self, preset: usize) -> Result<Vec<Colour>> {
        let n = u32_at(&self.d, preset + COLOURS + 4)? as usize;
        if n == 0 {
            return Ok(Vec::new());
        }
        let at = self.place(u64_at(&self.d, preset + COLOURS + 8)?)?.1;
        let all = self.d.get(at..at + n * COLOUR).context("a list of colours ends too late")?;
        Ok(all.chunks_exact(COLOUR).map(|c| (u32::from_le_bytes([c[0], c[1], c[2], c[3]]), [c[4], c[5], c[6], c[7]], c[8], c[9])).collect())
    }

    /// The colours a preset gives its materials itself.
    pub fn own(&self, key: u32) -> Result<[Option<[u8; 3]>; 8]> {
        let slot = self.slot(key)?.0.with_context(|| format!("there is no preset {key:08x}"))?;
        let mut out = [None; 8];
        for (name, [r, g, b, _], index, material) in self.colours_at(slot + 8)? {
            if name == TILE_TINT && index == 0 {
                if material == 255 {
                    out.iter_mut().for_each(|c| *c = Some(c.unwrap_or([r, g, b])));
                } else if let Some(c) = out.get_mut(material as usize) {
                    *c = Some([r, g, b]);
                }
            }
        }
        Ok(out)
    }

    /// Adds `new`: preset `from` with other colours for the materials that have one in `colours`.
    pub fn add(&mut self, from: u32, new: u32, colours: &[Option<[u8; 3]>]) -> Result<()> {
        ensure!(colours.len() <= 8, "a garment has no more than 8 materials");
        let from = self.slot(from)?.0.with_context(|| format!("there is no preset {from:08x}"))? + 8;
        let (None, Some((tag, slot))) = self.slot(new)? else { anyhow::bail!("there is a preset {new:08x} already, or no room for it") };

        let mut list = self.colours_at(from)?;
        for (material, colour) in colours.iter().enumerate() {
            let Some([r, g, b]) = *colour else { continue };
            let material = material as u8;
            list.retain(|c| !(c.0 == TILE_TINT && c.2 == 0 && c.3 == material));
            list.push((TILE_TINT, [r, g, b, 255], 0, material));
        }
        // the game's lists are in this order
        list.sort_by_key(|c| (c.0, c.3, c.2));
        let mut raw = Vec::new();
        for (name, colour, index, material) in &list {
            raw.extend_from_slice(&name.to_le_bytes());
            raw.extend_from_slice(colour);
            raw.extend_from_slice(&[*index, *material, 0, 0]);
        }

        let mut preset = self.d[from..from + SLOT - 8].to_vec();
        let (groups, _) = self.table()?;
        self.d[tag] = (new & 0x7f) as u8;
        self.d[slot..slot + 4].copy_from_slice(&new.to_le_bytes());
        let count = self.blocks[0].0 + TABLE + 4;
        let n = u32_at(&self.d, count)? + 1;
        ensure!((n as usize) < groups * 15, "there is no room for more presets");
        self.d[count..count + 4].copy_from_slice(&n.to_le_bytes());

        // written before anything moves: the table may be behind the lists
        let block = self.lists()?;
        let place = self.end(block);
        preset[COLOURS..COLOURS + 4].copy_from_slice(&(list.len() as u32).to_le_bytes());
        preset[COLOURS + 4..COLOURS + 8].copy_from_slice(&(list.len() as u32).to_le_bytes());
        preset[COLOURS + 8..COLOURS + 16].copy_from_slice(&place.to_le_bytes());
        self.d[slot + 8..slot + SLOT].copy_from_slice(&preset);
        ensure!(self.blocks[block].1 + raw.len() <= BLOCK, "there is no room for more colours");
        self.grow(block, &raw)
    }

    /// The last block of lists of colours: the one with room.
    fn lists(&self) -> Result<usize> {
        let (groups, at) = self.table()?;
        let mut last = None;
        for g in 0..groups {
            for i in 0..16 {
                let g = at + g * GROUP;
                let preset = g + 16 + i * SLOT + 8;
                if self.d[g + i] != FREE && u32_at(&self.d, preset + COLOURS + 4)? > 0 {
                    last = last.max(Some(self.place(u64_at(&self.d, preset + COLOURS + 8)?)?.0));
                }
            }
        }
        last.context("no preset has colours")
    }

    /// The file, its checksum made anew.
    pub fn finish(self) -> Vec<u8> {
        self.0.finish()
    }
}

/// The checksum of a PSIN file (its CHKS section) made anew.
pub fn checksum(d: &mut [u8]) {
    if let Some(i) = d.windows(4).rposition(|w| w == b"CHKS").filter(|i| i + 16 <= d.len()) {
        d[i + 8..i + 16].fill(0);
        let mut h: u32 = 0x3FAC_7125;
        for &c in d.iter() {
            h = h.wrapping_add(c as i8 as i32 as u32);
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h = h.wrapping_add(h << 15);
        let len = d.len() as u32;
        d[i + 8..i + 12].copy_from_slice(&len.to_be_bytes());
        d[i + 12..i + 16].copy_from_slice(&h.to_be_bytes());
    }
}

/// Nothing changed has to give the file of the game; a preset added has to be there with its colours, and all others
/// as they were.
pub fn check(game: &Path, names: Option<PathBuf>) -> Result<serde_json::Value> {
    let reader = toc::Reader::new(game, names)?;
    let stock = toc::read(&reader, &game.join(ARCHIVE), FILE)?;
    ensure!(Presets::read(stock.clone())?.finish() == stock, "the file changes by being read");
    let was = Presets::read(stock.clone())?;
    let keys = was.keys()?;
    let mut new = Presets::read(stock)?;
    let added = 200u32;
    for i in 0..added {
        new.add(keys[i as usize * 50], 0x5643_5300 + i * 977, &[Some([i as u8, 2, 3]), None, Some([4, 5, i as u8])])?;
    }
    let back = Presets::read(new.finish())?;
    ensure!(back.keys()?.len() == keys.len() + added as usize, "another number of presets");
    for &k in &keys {
        let (a, b) = (was.slot(k)?.0.unwrap() + 8, back.slot(k)?.0.context("a preset is lost")? + 8);
        ensure!(was.colours_at(a)? == back.colours_at(b)? && was.d[a..a + SLOT - 8] == back.d[b..b + SLOT - 8], "preset {k:08x} changed");
    }
    for i in 0..added {
        let own = back.own(0x5643_5300 + i * 977)?;
        ensure!(own[0] == Some([i as u8, 2, 3]) && own[2] == Some([4, 5, i as u8]), "a colour isn't set");
    }
    Ok(serde_json::json!({ "presets": keys.len(), "added": added }))
}

impl Presets {
    fn keys(&self) -> Result<Vec<u32>> {
        let (groups, at) = self.table()?;
        let mut out = Vec::new();
        for g in 0..groups {
            for i in (0..16).filter(|i| self.d[at + g * GROUP + i] != FREE) {
                out.push(u32_at(&self.d, at + g * GROUP + 16 + i * SLOT)?);
            }
        }
        Ok(out)
    }
}
