//! The game's audio banks (`.awc`): the recordings in them, read and replaced.
//!
//! A bank is `ADAT`, u32 flags, u32 how many recordings, u32 where the header ends; then u32 (flag 0x400000), u16 a
//! recording (0x10000) and u32 + u32 a recording (0x200000); then u32 a recording: its name's hash (29 bits) and how many
//! tags it has; then the tags: u64 = type << 56 | size << 28 | offset. The tags that matter here:
//!
//! - 0x76, 32 bytes: samples (u32), where it loops from (u32, all ones: it doesn't), rate (u16), peak (i16, hundredths of
//!   a decibel), samples that are heard (u32), at +0x1C the codec (0: plain, 5: XMA2, 11: Opus), then the channels.
//! - 0x55: the sound. XMA2: packets of 2 KiB. Opus: pages of 2 KiB of u16 length + packet.
//! - 0xA3: the first sample of each page. 0x36: the peak of every 4,096 samples after the first 4,096 (u16).
//! - 0x5A: the engine's turns in a recording that goes through its speeds, see `grains`. 0xD9: the turns that can be gone
//!   round and round at one speed.
//!
//! How a bank is laid out again (`Bank::write`) is vicerpf's (third_party/vicerpf/src/awc.rs, MIT, Ethan Aldrich).

use std::collections::BTreeMap;

use anyhow::{Context, Result, bail, ensure};

use crate::{opus, xma};

pub const PLAIN: u8 = 0;
pub const XMA2: u8 = 5;
pub const OPUS: u8 = 11;

/// The bits an XMA2 frame of ours gets: 150 kbit/s at 32 kHz. The game's own engine recordings have about 900 (55 to 65
/// kbit/s); at 1,600 Forza's Integra came 31 dB clean of coding noise and only 7 to 9 dB in its quiet top bands (a hiss), at
/// 2,400 39 and 15 to 16 dB. The game's engine banks go up to 15 MB; ours are 1 to 3 MB.
pub const XMA_BITS: usize = 2400;
const PAGE: usize = 2048;
const NO_LOOP: u32 = u32::MAX;

/// Type, size, offset, and where the tag itself is.
type Tag = (u8, usize, usize, usize);

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("the bank ends too soon")?.try_into()?))
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("the bank ends too soon")?.try_into()?))
}

/// A turn of the engine in a recording: two rounds of its shaft, in which each cylinder fires once.
#[derive(Clone, Debug, PartialEq)]
pub struct Grain {
    /// Where it starts, in samples that are heard.
    pub at: u32,
    /// Turns a second.
    pub pitch: f32,
    /// How loud it is and how loud the sound is around there, as peaks of 0 to 1.
    pub peak: f32,
    pub around: f32,
}

/// The turns of a recording, and the runs of them that can go round and round.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Grains {
    pub grains: Vec<Grain>,
    /// Each with the u32 before it and the name after it, which are the same in all of the game's.
    pub loops: Vec<Vec<u32>>,
}

const GRAINS: u32 = 12_345_678;
const LOOP_NAME: u32 = 0x4C63_3D07;

#[derive(Clone, Copy, Debug)]
pub struct Head {
    pub codec: u8,
    pub channels: u8,
    /// The rate it is played at. An Opus recording's is always 48,000.
    pub rate: u32,
    pub heard: u32,
    pub looped: bool,
}

impl Head {
    pub fn seconds(&self) -> f64 {
        f64::from(self.heard) / f64::from(self.rate.max(1))
    }
}

pub struct Bank {
    data: Vec<u8>,
    tags: Vec<(u32, Vec<Tag>)>,
    /// New bytes for a tag, by the place of the tag.
    new: BTreeMap<usize, Vec<u8>>,
    /// How loud each changed recording is over time, before it was coded (`course`).
    courses: BTreeMap<u32, Vec<f32>>,
}

/// A recording in the game's form: new bytes, by the places of the tags they are for, and its name with its course.
pub struct Encoded(Vec<(usize, Vec<u8>)>, u32, Vec<f32>);

/// How loud a sound is over time: the level of each 2,048 samples about their own middle, for some forms take an offset away.
fn course(samples: &[f32]) -> Vec<f32> {
    let level = |c: &[f32]| {
        let middle = c.iter().sum::<f32>() / c.len() as f32;
        (c.iter().map(|v| (v - middle) * (v - middle)).sum::<f32>() / c.len() as f32).sqrt()
    };
    samples.chunks(2048).map(level).collect()
}

/// Whether a sound that was coded and read again is still the one that went in: as long, and as loud all along. The samples themselves
/// can't be compared, for noise comes back as other noise.
fn same_course(before: &[f32], after: &[f32]) -> bool {
    let top = before.iter().fold(0f32, |a, b| a.max(*b));
    // the last piece is cut where the form allows
    let n = before.len().saturating_sub(1).max(1);
    if after.len() < n {
        return false;
    }
    let of = |a: f32| before[..n].iter().zip(after).filter(move |(b, _)| **b > top * a);
    let loud = of(0.1).count();
    let near = of(0.1).filter(|(b, a)| **a > **b * 0.5 && **a < **b * 2.0).count();
    // and nothing loud where it was quiet
    let bursts = before[..n].iter().zip(after).filter(|(b, a)| **b <= top * 0.1 && **a > top * 0.3).count();
    near * 10 >= loud * 9 && bursts == 0
}

impl Bank {
    pub fn new(data: Vec<u8>) -> Result<Self> {
        ensure!(data.starts_with(b"ADAT"), "not an audio bank");
        let flags = u32_at(&data, 4)?;
        ensure!(flags & 0xFF00_FFFF == 0xFF00_0001, "an audio bank of a kind that isn't known ({flags:08x})");
        let (n, end) = (u32_at(&data, 8)? as usize, u32_at(&data, 12)? as usize);
        ensure!(n <= end / 4 && end <= data.len(), "the bank's header is broken");
        let skip = |flag: u32, by: usize| if flags & flag != 0 { by } else { 0 };
        let at = 16 + skip(0x40_0000, 4) + skip(0x1_0000, 2 * n) + skip(0x20_0000, 4 + 4 * n);
        let mut t = at + 4 * n;
        let mut tags = Vec::with_capacity(n);
        for i in 0..n {
            let v = u32_at(&data, at + 4 * i)?;
            let list = (0..v >> 29)
                .map(|k| {
                    let o = t + 8 * k as usize;
                    let v = u64::from_le_bytes(data.get(o..o + 8).context("the bank's header is broken")?.try_into()?);
                    let tag: Tag = ((v >> 56) as u8, (v >> 28 & 0xFFF_FFFF) as usize, (v & 0xFFF_FFFF) as usize, o);
                    ensure!(tag.2 + tag.1 <= data.len(), "the bank's header is broken");
                    Ok(tag)
                })
                .collect::<Result<Vec<_>>>()?;
            t += 8 * list.len();
            tags.push((v & 0x1FFF_FFFF, list));
        }
        ensure!(t <= end, "the bank's header is broken");
        Ok(Self { data, tags, new: BTreeMap::new(), courses: BTreeMap::new() })
    }

    pub fn names(&self) -> impl Iterator<Item = u32> + '_ {
        self.tags.iter().map(|t| t.0)
    }

    fn tag(&self, name: u32, ty: u8) -> Option<Tag> {
        self.tags.iter().find(|t| t.0 == name)?.1.iter().find(|t| t.0 == ty).copied()
    }

    /// The bytes of a recording's tag, as they are in the file.
    pub fn raw(&self, name: u32, ty: u8) -> Option<&[u8]> {
        self.bytes(name, ty)
    }

    /// How large the bank was, before any change.
    pub fn size(&self) -> usize {
        self.data.len()
    }

    /// A recording as it was in the game's bank, before any change.
    pub fn decode_original(&self, name: u32) -> Result<(Head, Vec<f32>)> {
        Bank::new(self.data.clone())?.decode(name)
    }

    /// How many bytes of the sound a recording had in the game's bank, before any change.
    pub fn room(&self, name: u32) -> Option<usize> {
        Some(self.tag(name, 0x55)?.1)
    }

    /// How many bytes of the sound a recording has now.
    pub fn sound_bytes(&self, name: u32) -> Option<usize> {
        Some(self.bytes(name, 0x55)?.len())
    }

    /// The bytes of a recording's sound, as coded.
    #[cfg(test)]
    pub fn sound(&self, name: u32) -> Option<&[u8]> {
        self.bytes(name, 0x55)
    }

    fn bytes(&self, name: u32, ty: u8) -> Option<&[u8]> {
        let t = self.tag(name, ty)?;
        Some(self.new.get(&t.3).map_or(&self.data[t.2..t.2 + t.1], Vec::as_slice))
    }

    /// None for what is in a bank but no recording.
    pub fn head(&self, name: u32) -> Option<Head> {
        let h = self.bytes(name, 0x76).filter(|h| h.len() >= 30)?;
        self.bytes(name, 0x55)?;
        let codec = h[0x1C];
        let rate = if codec == OPUS { 48_000 } else { u32::from(u16_at(h, 8).ok()?) };
        Some(Head { codec, channels: h[0x1D].max(1), rate, heard: u32_at(h, 12).ok()?, looped: u32_at(h, 4).ok()? != NO_LOOP })
    }

    /// A recording's samples (-1..1), as they are heard, channels side by side.
    pub fn decode(&self, name: u32) -> Result<(Head, Vec<f32>)> {
        let head = self.head(name).context("there is no such recording in the bank")?;
        let data = self.bytes(name, 0x55).unwrap();
        let mut out = match head.codec {
            PLAIN => data.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect(),
            XMA2 => {
                let (mut x, packets) = xma::decode(data, head.rate)?;
                x.drain(..(packets.first().and_then(|p| p.first()).map_or(0, |f| f.trim_start as usize)).min(x.len()));
                x
            }
            OPUS => opus::decode(&packets(data), head.channels)?,
            c => bail!("a recording in a form that can't be read ({c})"),
        };
        out.truncate(head.heard.max(1) as usize * usize::from(head.channels));
        Ok((head, out))
    }

    pub fn grains(&self, name: u32) -> Result<Option<Grains>> {
        let Some(g) = self.bytes(name, 0x5A) else { return Ok(None) };
        ensure!(u32_at(g, 0)? == GRAINS && g.len() >= 8 && (g.len() - 8) % 20 == 0, "the engine's turns are in a form that isn't known");
        let grains = g[4..g.len() - 4]
            .chunks_exact(20)
            .map(|r| {
                Ok(Grain {
                    at: u32_at(r, 0)?,
                    pitch: f32::from_bits(u32_at(r, 4)?),
                    peak: f32::from(u16_at(r, 16)?) / 32767.0,
                    around: f32::from(u16_at(r, 18)?) / 32767.0,
                })
            })
            .collect::<Result<_>>()?;
        let mut loops = Vec::new();
        if let Some(l) = self.bytes(name, 0xD9) {
            let mut at = 4;
            for _ in 0..u32_at(l, 0)? {
                let n = u32_at(l, at + 4)? as usize;
                ensure!(u32_at(l, at)? == 2 && u32_at(l, at + 8)? == LOOP_NAME, "the engine's loops are in a form that isn't known");
                loops.push((0..n).map(|i| u32_at(l, at + 12 + 4 * i)).collect::<Result<_>>()?);
                at += 12 + 4 * n;
            }
        }
        Ok(Some(Grains { grains, loops }))
    }

    /// Puts another sound in place of a recording: `samples` at its rate and with its channels, and for an engine that goes
    /// through its speeds the turns in them.
    pub fn replace(&mut self, name: u32, samples: &[f32], grains: Option<&Grains>) -> Result<()> {
        self.replace_sized(name, samples, grains, None)
    }

    /// The largest Opus packet of a recording in the game's bank (its packets are of varying size; this is the most).
    pub fn opus_packet(&self, name: u32) -> Option<usize> {
        let t = self.tag(name, 0x55)?;
        packets(&self.data[t.2..t.2 + t.1]).iter().map(Vec::len).max()
    }

    /// The most bytes a packet can have for `frames` samples of one channel to take no more pages than the recording has now. The game has room
    /// for some banks as large as they are and no larger: a larger one isn't heard at all, whatever is in it.
    pub fn fitting_packet(&self, name: u32, frames: usize) -> Option<usize> {
        let pages = self.tag(name, 0x55)?.1 / PAGE;
        let packets = (frames + opus::AHEAD).div_ceil(opus::FRAME);
        let each = packets.div_ceil(pages.max(1));
        ((PAGE - 2) / each).checked_sub(2).filter(|n| *n >= 20)
    }

    /// `replace`, with Opus packets of `size` bytes (a lower bit rate) in place of the size they had in the game's bank, or
    /// XMA2 frames of about `size` bits in place of `XMA_BITS`.
    pub fn replace_sized(&mut self, name: u32, samples: &[f32], grains: Option<&Grains>, size: Option<usize>) -> Result<()> {
        let new = self.encoded(name, samples, grains, size)?;
        self.take(new);
        Ok(())
    }

    /// Puts in what `encoded` made.
    pub fn take(&mut self, new: Encoded) {
        self.new.extend(new.0);
        self.courses.insert(new.1, new.2);
    }

    /// Whether `written`, this bank as it was written, plays a changed recording as it was before it was coded.
    pub fn check(&self, written: &Bank, name: u32) -> Result<()> {
        let (_, back) = written.decode(name)?;
        ensure!(self.courses.get(&name).is_none_or(|was| same_course(was, &course(&back))), "it came out of the game's form as another sound, so it was not saved");
        Ok(())
    }

    /// What `replace_sized` puts in, made apart from it: the slow part, which can be done for several recordings at once.
    pub fn encoded(&self, name: u32, samples: &[f32], grains: Option<&Grains>, size: Option<usize>) -> Result<Encoded> {
        let head = self.head(name).context("there is no such recording in the bank")?;
        let channels = usize::from(head.channels);
        ensure!(samples.len() >= channels, "there is no sound in it");
        ensure!(self.tag(name, 0x5A).is_some() == grains.is_some(), "only a recording of an engine's speeds has turns, and it must have them");
        let mut h = self.bytes(name, 0x76).unwrap().to_vec();
        let set = |h: &mut Vec<u8>, at: usize, v: &[u8]| h[at..at + v.len()].copy_from_slice(v);
        let frames = samples.len() / channels;
        let peak = samples.iter().fold(0f32, |a, b| a.max(b.abs()));
        let mut put = BTreeMap::new();
        let (total, heard) = match head.codec {
            XMA2 => {
                ensure!(channels == 1, "a recording in a form that can't be written (XMA2 in stereo)");
                // a loop is gone round in whole blocks
                let heard = if head.looped { (frames / 128).max(1) * 128 } else { frames };
                let e = xma::encode(&samples[..heard.min(samples.len())], size.unwrap_or(XMA_BITS))?;
                let blocks = heard.div_ceil(128) as u32;
                set(&mut h, 8, &(xma::RATE as u16).to_le_bytes());
                set(&mut h, 16, &blocks.to_le_bytes());
                if head.looped {
                    // blocks, counted from where the sound starts in the first frame
                    set(&mut h, 22, &3u16.to_le_bytes());
                    set(&mut h, 24, &(blocks as u16).wrapping_add(3).to_le_bytes());
                }
                if let Some(g) = grains {
                    let (turns, loops) = grain_tables(g, &e.starts);
                    put.insert(0x5A, turns);
                    if self.tag(name, 0xD9).is_some() {
                        put.insert(0xD9, loops);
                    }
                }
                put.insert(0xA3, e.starts.iter().flat_map(|v| v.to_le_bytes()).collect());
                put.insert(0x55, e.data);
                (e.samples, heard)
            }
            OPUS => {
                // packets of the size it had in the game's bank (not of an earlier change)
                let t = self.tag(name, 0x55).unwrap();
                let size = size.unwrap_or_else(|| packets(&self.data[t.2..t.2 + t.1]).iter().map(Vec::len).max().unwrap_or(160).clamp(80, 1275));
                let packets = opus::encode(samples, head.channels, size)?;
                let (data, starts) = paged(&packets)?;
                put.insert(0x55, data);
                put.insert(0xA3, starts.iter().flat_map(|v| v.to_le_bytes()).collect());
                if head.looped {
                    set(&mut h, 22, &0u16.to_le_bytes());
                    set(&mut h, 24, &(frames.saturating_sub(1).min(65_535) as u16).to_le_bytes());
                }
                (frames, frames)
            }
            PLAIN => {
                put.insert(0x55, samples.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).collect());
                (frames, frames)
            }
            c => bail!("a recording in a form that can't be written ({c})"),
        };
        // its last sample (vicerpf's `last_sample`)
        if head.codec != XMA2 && !head.looped && u32_at(&h, 0)?.wrapping_sub(1) as u16 == u16_at(&h, 24)? {
            set(&mut h, 24, &(total.wrapping_sub(1) as u16).to_le_bytes());
        }
        set(&mut h, 0, &(total as u32).to_le_bytes());
        if head.looped {
            set(&mut h, 4, &0u32.to_le_bytes());
        }
        set(&mut h, 10, &((2000.0 * peak.max(1e-4).log10()) as i16).to_le_bytes());
        set(&mut h, 12, &(heard as u32).to_le_bytes());
        put.insert(0x76, h);
        put.insert(
            0x36,
            (1..total / 4096)
                .flat_map(|k| {
                    let part = samples.get(k * 4096 * channels..).unwrap_or(&[]);
                    let peak = part[..part.len().min(4096 * channels)].iter().fold(0f32, |a, b| a.max(b.abs()));
                    ((peak * 65535.0).min(65535.0) as u16).to_le_bytes()
                })
                .collect(),
        );
        Ok(Encoded(put.into_iter().filter_map(|(ty, bytes)| Some((self.tag(name, ty)?.3, bytes))).collect(), name, course(&samples[..(heard * channels).min(samples.len())])))
    }

    /// The file as it was, each changed part written where it was (it may not be larger), so that the file keeps its size
    /// and every part its place. The game's audio metadata keeps a resident bank's size and the part of it held in memory
    /// (core.metadata `85428c98e5b4a8a6`: vehicles.extras 2,948,832 bytes, header 26,624, 2,314,368 in memory): a bank laid
    /// out again, larger or smaller, stopped its sounds.
    pub fn write_in_place(&self) -> Result<Vec<u8>> {
        let mut out = self.data.clone();
        for t in self.tags.iter().flat_map(|(_, l)| l.iter()) {
            let Some(bytes) = self.new.get(&t.3) else { continue };
            ensure!(bytes.len() <= t.1, "a changed part is larger than the room it had ({} bytes, room {})", bytes.len(), t.1);
            out[t.2..t.2 + t.1].fill(0);
            out[t.2..t.2 + bytes.len()].copy_from_slice(bytes);
            let v = u64::from(t.0) << 56 | (bytes.len() as u64) << 28 | t.2 as u64;
            out[t.3..t.3 + 8].copy_from_slice(&v.to_le_bytes());
        }
        Ok(out)
    }

    /// Whether every changed part fits the room it had.
    pub fn fits(&self) -> bool {
        self.tags.iter().flat_map(|(_, l)| l.iter()).all(|t| self.new.get(&t.3).is_none_or(|b| b.len() <= t.1))
    }

    /// The file: the header, then each tag's bytes in the order they had, with the space between them that they had.
    pub fn write(&self) -> Result<Vec<u8>> {
        let end = u32_at(&self.data, 12)? as usize;
        let list: Vec<Tag> = self.tags.iter().flat_map(|(_, l)| l.iter().copied()).collect();
        let mut kept: Vec<Tag> = list.iter().copied().filter(|t| t.1 > 0).collect();
        kept.sort_by_key(|t| (t.2, t.3));
        // what had no bytes and now has some goes last
        let more = list.iter().copied().filter(|t| t.1 == 0 && self.new.get(&t.3).is_some_and(|b| !b.is_empty()));
        let mut out = self.data[..end].to_vec();
        let mut was = end;
        for (old, t) in kept.iter().map(|t| (Some(t.2), *t)).chain(more.map(|t| (None, t))) {
            let bytes = self.new.get(&t.3).map_or(&self.data[t.2..t.2 + t.1], Vec::as_slice);
            let at = out.len();
            let off = match old {
                Some(o) => {
                    ensure!(o >= was, "the bank's parts overlap, so it can't be written again");
                    let align = [2usize, 4, 16, 2048].into_iter().find(|&a| was.next_multiple_of(a) == o);
                    let gap = o - was;
                    was = o + t.1;
                    align.map_or(at + gap, |a| at.next_multiple_of(a))
                }
                None => at.next_multiple_of(2),
            };
            ensure!(bytes.len() < 1 << 28 && off < 1 << 28, "the bank would be larger than 256 MB");
            out.resize(off, 0);
            out.extend_from_slice(bytes);
            let v = u64::from(t.0) << 56 | (bytes.len() as u64) << 28 | off as u64;
            out[t.3..t.3 + 8].copy_from_slice(&v.to_le_bytes());
        }
        Ok(out)
    }
}

/// The Opus packets of a recording.
fn packets(data: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for page in data.chunks(PAGE) {
        let mut o = 0;
        while o + 2 <= page.len() {
            let n = u16::from_le_bytes([page[o], page[o + 1]]) as usize;
            if n == 0 || o + 2 + n > page.len() {
                break;
            }
            out.push(page[o + 2..o + 2 + n].to_vec());
            o += 2 + n;
        }
    }
    out
}

/// Opus packets in pages, and the table of them: each page's first sample, then the last packet's.
fn paged(packets: &[Vec<u8>]) -> Result<(Vec<u8>, Vec<u32>)> {
    let (mut data, mut starts, mut used) = (Vec::new(), Vec::new(), PAGE);
    for (i, p) in packets.iter().enumerate() {
        ensure!(!p.is_empty() && p.len() + 4 <= PAGE, "an Opus packet that does not fit a page");
        if used + 2 + p.len() + 2 > PAGE {
            data.resize(data.len().next_multiple_of(PAGE), 0);
            starts.push((i * opus::FRAME) as u32);
            used = 0;
        }
        data.extend_from_slice(&(p.len() as u16).to_le_bytes());
        data.extend_from_slice(p);
        used += 2 + p.len();
    }
    data.resize(data.len().next_multiple_of(PAGE), 0);
    starts.push(((packets.len() - 1) * opus::FRAME) as u32);
    Ok((data, starts))
}

/// The tables 0x5A and 0xD9, for a recording whose pages start at `starts`.
fn grain_tables(g: &Grains, starts: &[u32]) -> (Vec<u8>, Vec<u8>) {
    let peak = |v: f32| ((v * 32767.0).clamp(1.0, 32767.0) as u16).to_le_bytes();
    let mut t = GRAINS.to_le_bytes().to_vec();
    for x in &g.grains {
        // The blocks begin a quarter of a thousand samples later than the sound: hence what is added here. A turn also
        // needs what it fades into the next one with.
        let page = starts.partition_point(|s| *s <= x.at + 256).max(1) - 1;
        let last = x.at as f32 + 32_000.0 / x.pitch + 896.0;
        let end = starts.partition_point(|s| (*s as f32) <= last).max(page + 1);
        t.extend_from_slice(&x.at.to_le_bytes());
        t.extend_from_slice(&x.pitch.to_le_bytes());
        t.extend_from_slice(&starts[page].to_le_bytes());
        t.extend_from_slice(&(page as u16).to_le_bytes());
        t.extend_from_slice(&(end as u16).to_le_bytes());
        t.extend_from_slice(&peak(x.peak));
        t.extend_from_slice(&peak(x.around));
    }
    t.extend_from_slice(&(32f32 / 48.0).to_le_bytes());
    let mut l = (g.loops.len() as u32).to_le_bytes().to_vec();
    for x in &g.loops {
        for v in [2, x.len() as u32, LOOP_NAME].iter().chain(x) {
            l.extend_from_slice(&v.to_le_bytes());
        }
    }
    (t, l)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_coded_sound_is_known_again_and_another_is_not() {
        // an engine's beats and then noise, that dies away
        let mut seed = 7u32;
        let x: Vec<f32> = (0..96_000)
            .map(|i| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                let noise = (seed >> 16 & 0x7FFF) as f32 / 16384.0 - 1.0;
                if i < 48_000 { (i as f32 * 0.03).sin() * (i as f32 * 0.002).cos() * 0.6 } else { noise * 0.5 * (1.0 - (i - 48_000) as f32 / 48_000.0) }
            })
            .collect();
        for size in [80, 160] {
            let back = opus::decode(&opus::encode(&x, 1, size).unwrap(), 1).unwrap();
            assert!(same_course(&course(&x), &course(&back)), "{size}");
        }
        for bits in [1000, XMA_BITS] {
            let e = xma::encode(&x, bits).unwrap();
            let (mut back, packets) = xma::decode(&e.data, xma::RATE).unwrap();
            back.drain(..(packets[0][0].trim_start as usize).min(back.len()));
            assert!(same_course(&course(&x), &course(&back)), "{bits}");
        }
        // an offset is no part of how loud it is
        assert!(same_course(&course(&x.iter().map(|v| v * 0.3 + 0.4).collect::<Vec<_>>()), &course(&x.iter().map(|v| v * 0.3).collect::<Vec<_>>())));
        let was = course(&x);
        let bad = |y: Vec<f32>| assert!(!same_course(&was, &course(&y)));
        bad(vec![0.0; x.len()]);
        bad(x[..60_000].to_vec());
        bad(x.iter().rev().copied().collect());
        bad(x.iter().map(|v| v * 0.3).collect());
        assert!(same_course(&course(&vec![0.0; 9000]), &course(&vec![0.0; 9000])));
    }

    /// With GTA6_BANKS (files, separated by ;): written again unchanged they are the same bytes, and so are the tables of
    /// the engine's turns made again from what was read of them.
    #[test]
    #[ignore]
    fn real_banks() {
        let files = std::env::var("GTA6_BANKS").unwrap();
        let (mut n, mut turns, mut off) = (0, 0, 0);
        for f in files.split(';').filter(|f| !f.is_empty()) {
            let data = std::fs::read(f).unwrap();
            let bank = Bank::new(data.clone()).unwrap();
            assert!(bank.write().unwrap() == data, "{f}");
            for name in bank.names().collect::<Vec<_>>() {
                let Some(head) = bank.head(name) else { continue };
                if let Err(e) = bank.decode(name) { println!("BAD {f} {name:08x}: {e:#}"); }
                n += 1;
                if let Some(g) = bank.grains(name).unwrap() {
                    assert_eq!(head.codec, XMA2);
                    let starts: Vec<u32> = bank.bytes(name, 0xA3).unwrap().chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
                    let (t, l) = grain_tables(&g, &starts);
                    let was = bank.bytes(name, 0x5A).unwrap();
                    assert_eq!(t.len(), was.len());
                    for (a, b) in t[4..t.len() - 4].chunks(20).zip(was[4..].chunks(20)) {
                        turns += 1;
                        off += usize::from(a[..16] != b[..16]);
                    }
                    if let Some(was) = bank.bytes(name, 0xD9) {
                        assert_eq!(l, was, "{f} {name:08x}");
                    }
                }
            }
        }
        println!("{n} recordings, {turns} turns, {off} of them in other pages");
    }

    /// With GTA6_BANKS: the turns of the game's engines, found again knowing only the first and the last speed.
    #[test]
    #[ignore]
    fn real_engines() {
        let files = std::env::var("GTA6_BANKS").unwrap();
        let mut all = Vec::new();
        for f in files.split(';').filter(|f| f.contains("engines")).step_by(7) {
            let bank = Bank::new(std::fs::read(f).unwrap()).unwrap();
            for name in bank.names().collect::<Vec<_>>() {
                let Some(was) = bank.grains(name).unwrap().filter(|g| g.grains.len() > 60) else { continue };
                let (_, x) = bank.decode(name).unwrap();
                let speeds = crate::grains::Speeds { from: was.grains[0].pitch, to: was.grains.last().unwrap().pitch };
                let found = crate::grains::find(&x, speeds, &was).unwrap();
                let mut off: Vec<f32> = found.grains.iter().map(|g| {
                    let i = was.grains.partition_point(|w| w.at <= g.at).max(1) - 1;
                    (g.pitch / was.grains[i].pitch - 1.0).abs()
                }).collect();
                off.sort_by(f32::total_cmp);
                all.push((off[off.len() / 2], found.grains.len() as f32 / was.grains.len() as f32, speeds, name));
            }
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        println!("{} engines; off by: half of them {:.3}, nine tenths {:.3}, worst {:?}", all.len(), all[all.len() / 2].0, all[all.len() * 9 / 10].0, all.last());
        for a in all.iter().rev().take(12) { println!("{:.3} count {:.2} {:?} {:08x}", a.0, a.1, a.2, a.3); }
    }
}
