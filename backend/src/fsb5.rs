//! Sounds of FMOD banks (Forza Horizon 6's `mediapc/audio/FMODBanks/*.assets.bank`): a RIFF file that holds an FSB5
//! bank, whose sounds are Vorbis.
//!
//! FSB5: "FSB5", version, count of sounds, size of their headers, size of the names, size of the data, codec (15:
//! Vorbis); the header is 0x3c bytes. Each sound's header is a u64 (bit 0: chunks follow, 4 bits rate, 1 bit stereo,
//! 28 bits where its data starts in 16 bytes, 30 bits its length in samples), then chunks: u32 (bit 0: another follows,
//! 24 bits size, 7 bits kind) and the chunk. Kind 11 is the Vorbis one: the CRC-32 of the Vorbis setup header the sound
//! was made with. The names: a u32 offset for each sound, then the names, each ended by a zero.
//!
//! The Vorbis data is packets, each after its size as a u16. FMOD keeps the setup headers (the codebooks) in its own
//! code, so they are read from Forza's program, where FMOD has a table of (u64 pointer, u32 size, u32 CRC-32) for them.
//! Nothing of Forza's is kept here: the headers are read from the owner's copy each time.
use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_VORBIS, CodecParameters, DecoderOptions};
use symphonia::core::formats::Packet;

pub const VORBIS: u32 = 15;
const HEADER: usize = 0x3c;
const RATES: [u32; 10] = [0, 8000, 11000, 11025, 16000, 22050, 24000, 32000, 44100, 48000];

/// One sound of a bank.
pub struct Sample {
    pub name: String,
    pub rate: u32,
    pub channels: usize,
    /// How long, in samples (of each channel).
    pub length: usize,
    /// The CRC-32 of its Vorbis setup header.
    pub setup: u32,
    /// What it is packed with: 1 to 5 plain, 15 Vorbis.
    pub codec: u32,
    pub data: Vec<u8>,
}

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("the bank ends too soon")?.try_into()?))
}

/// The sounds of an FSB5 bank (or of a file that holds one, such as FMOD's `.assets.bank`).
pub fn samples(file: &[u8]) -> Result<Vec<Sample>> {
    let at = file.windows(4).position(|w| w == b"FSB5").context("no FSB5 bank in the file")?;
    let (all, _) = one(&file[at..])?;
    if let Some(s) = all.iter().find(|s| s.codec != VORBIS) {
        bail!("the bank's sounds are of kind {}, not Vorbis", s.codec);
    }
    Ok(all)
}

/// The sounds of every FSB5 bank in a file.
pub fn all(file: &[u8]) -> Result<Vec<Sample>> {
    let (mut out, mut from) = (Vec::new(), 0);
    while let Some(at) = file[from..].windows(4).position(|w| w == b"FSB5") {
        let (some, size) = one(&file[from + at..])?;
        out.extend(some);
        from += at + size;
    }
    Ok(out)
}

/// The sounds of the FSB5 bank that `d` starts with, and how long it is.
fn one(d: &[u8]) -> Result<(Vec<Sample>, usize)> {
    let (count, heads, names, data, codec) = (u32_at(d, 8)? as usize, u32_at(d, 12)? as usize, u32_at(d, 16)? as usize, u32_at(d, 20)? as usize, u32_at(d, 24)?);
    ensure!(u32_at(d, 4)? == 1, "an FMOD bank of a version that isn't known");
    let start = HEADER + heads + names;
    ensure!(d.len() >= start + data, "the bank ends too soon");
    let mut p = HEADER;
    let mut out: Vec<(Sample, usize)> = Vec::new();
    for _ in 0..count {
        let v = u64::from_le_bytes(d.get(p..p + 8).context("the bank ends too soon")?.try_into()?);
        p += 8;
        let (mut more, rate, stereo) = (v & 1 != 0, ((v >> 1) & 0xf) as usize, (v >> 5) & 1 != 0);
        let (offset, length) = (((v >> 6) & 0x0fff_ffff) as usize * 16, (v >> 34) as usize);
        let mut s = Sample { name: String::new(), rate: *RATES.get(rate).unwrap_or(&0), channels: if stereo { 2 } else { 1 }, length, setup: 0, codec, data: Vec::new() };
        while more {
            let c = u32_at(d, p)?;
            let (size, kind) = (((c >> 1) & 0x00ff_ffff) as usize, c >> 25);
            more = c & 1 != 0;
            match kind {
                1 => s.channels = usize::from(*d.get(p + 4).context("the bank ends too soon")?),
                2 => s.rate = u32_at(d, p + 4)?,
                11 => s.setup = u32_at(d, p + 4)?,
                _ => {}
            }
            p += 4 + size;
        }
        ensure!(s.rate > 0 && s.channels > 0, "a sound of the bank has no rate");
        out.push((s, offset));
    }
    // the data of each sound runs to where the next one's starts
    let mut ends: Vec<usize> = out.iter().map(|o| o.1).chain([data]).collect();
    ends.sort_unstable();
    for (i, (s, offset)) in out.iter_mut().enumerate() {
        let end = ends.iter().copied().find(|e| e > offset).unwrap_or(data);
        ensure!(*offset <= end, "the bank ends too soon");
        s.data = d[start + *offset..start + end].to_vec();
        if names > 0 {
            let n = HEADER + heads + u32_at(d, HEADER + heads + 4 * i)? as usize;
            ensure!(n <= d.len(), "the bank ends too soon");
            let len = d[n..].iter().position(|&b| b == 0).unwrap_or(0);
            s.name = String::from_utf8_lossy(&d[n..n + len]).into_owned();
        } else {
            s.name = format!("sound {}", i + 1);
        }
    }
    Ok((out.into_iter().map(|o| o.0).collect(), start + data))
}

/// A sound that isn't packed.
pub fn plain(s: &Sample) -> Result<Vec<f32>> {
    let d = &s.data;
    let mut x: Vec<f32> = match s.codec {
        1 => d.iter().map(|b| f32::from(*b as i8) / 128.0).collect(),
        2 => d.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect(),
        3 => d.chunks_exact(3).map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0).collect(),
        4 => d.chunks_exact(4).map(|b| i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f32 / 2_147_483_648.0).collect(),
        5 => d.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).map(|v| if v.is_finite() { v } else { 0.0 }).collect(),
        c => bail!("it is packed as {}, which can't be read: save it as WAV", match c { 6 => "GameCube ADPCM", 7 => "IMA ADPCM", 10 => "XMA", 11 => "MP3", 13 => "ATRAC9", 14 => "XWMA", 16 => "FADPCM", _ => "a kind that isn't known" }),
    };
    x.truncate(s.length.saturating_mul(s.channels));
    Ok(x)
}

/// Where in a PE file a virtual address is.
fn file_offset(exe: &[u8], va: u64) -> Option<usize> {
    let pe = u32::from_le_bytes(exe.get(0x3c..0x40)?.try_into().ok()?) as usize;
    let sections = usize::from(u16::from_le_bytes(exe.get(pe + 6..pe + 8)?.try_into().ok()?));
    let optional = usize::from(u16::from_le_bytes(exe.get(pe + 20..pe + 22)?.try_into().ok()?));
    let base = u64::from_le_bytes(exe.get(pe + 48..pe + 56)?.try_into().ok()?);
    let rva = va.checked_sub(base)? as usize;
    (0..sections).find_map(|i| {
        let s = exe.get(pe + 24 + optional + 40 * i..pe + 64 + optional + 40 * i)?;
        let (size, at, raw) = (u32::from_le_bytes(s[8..12].try_into().ok()?) as usize, u32::from_le_bytes(s[12..16].try_into().ok()?) as usize, u32::from_le_bytes(s[20..24].try_into().ok()?) as usize);
        (at..at + size).contains(&rva).then(|| rva - at + raw)
    })
}

fn crc32(d: &[u8]) -> u32 {
    let mut c = flate2::Crc::new();
    c.update(d);
    c.sum()
}

/// The Vorbis setup headers with these CRC-32s, from FMOD's table in a program (Forza's).
pub fn setup_headers(exe: &Path, wanted: &[u32]) -> Result<HashMap<u32, Vec<u8>>> {
    let out = find_headers(exe, wanted)?;
    if let Some(crc) = wanted.iter().find(|c| !out.contains_key(c)) {
        bail!("the Vorbis setup header {crc:08x} isn't in {}", exe.display());
    }
    Ok(out)
}

/// Those of them that are there.
pub fn find_headers(exe: &Path, wanted: &[u32]) -> Result<HashMap<u32, Vec<u8>>> {
    let d = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let mut out = HashMap::new();
    for &crc in wanted {
        let key = crc.to_le_bytes();
        let found = d.windows(4).enumerate().filter(|(i, w)| *w == key && i % 4 == 0 && *i >= 12).find_map(|(i, _)| {
            let ptr = u64::from_le_bytes(d[i - 12..i - 4].try_into().ok()?);
            let size = u32::from_le_bytes(d[i - 4..i].try_into().ok()?) as usize;
            let at = file_offset(&d, ptr)?;
            let h = d.get(at..at + size)?;
            (h.starts_with(b"\x05vorbis") && crc32(h) == crc).then(|| h.to_vec())
        });
        if let Some(h) = found {
            out.insert(crc, h);
        }
    }
    Ok(out)
}

/// A Vorbis identification header: FMOD's sounds use blocks of 256 and 2048 samples.
fn identification(channels: usize, rate: u32) -> Vec<u8> {
    let mut h = b"\x01vorbis".to_vec();
    h.extend_from_slice(&0u32.to_le_bytes());
    h.push(channels as u8);
    h.extend_from_slice(&rate.to_le_bytes());
    h.extend_from_slice(&[0; 12]);
    h.push(0xb8);
    h.push(1);
    h
}

/// The sound's samples (channels interleaved), with the setup header it was made with.
pub fn decode(s: &Sample, setup: &[u8]) -> Result<Vec<f32>> {
    let mut params = CodecParameters::new();
    params.for_codec(CODEC_TYPE_VORBIS).with_sample_rate(s.rate).with_channels(match s.channels {
        1 => symphonia::core::audio::Channels::FRONT_LEFT,
        2 => symphonia::core::audio::Channels::FRONT_LEFT | symphonia::core::audio::Channels::FRONT_RIGHT,
        n => bail!("a sound with {n} channels"),
    });
    let mut extra = identification(s.channels, s.rate);
    extra.extend_from_slice(setup);
    params.with_extra_data(extra.into_boxed_slice());
    let mut decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).context("no Vorbis decoder")?;
    let mut out = Vec::with_capacity(s.length.saturating_mul(s.channels).min(s.data.len().saturating_mul(64)));
    let mut p = 0;
    let mut ts = 0;
    while p + 2 <= s.data.len() {
        let size = usize::from(u16::from_le_bytes([s.data[p], s.data[p + 1]]));
        p += 2;
        if size == 0 || p + size > s.data.len() {
            break;
        }
        let packet = Packet::new_from_slice(0, ts, 0, &s.data[p..p + size]);
        p += size;
        let decoded = decoder.decode(&packet).with_context(|| format!("{}: a packet that can't be read", s.name))?;
        let mut buf = SampleBuffer::<f32>::new(decoded.capacity() as u64, *decoded.spec());
        buf.copy_interleaved_ref(decoded);
        ts += (buf.samples().len() / s.channels) as u64;
        out.extend_from_slice(buf.samples());
    }
    ensure!(!out.is_empty(), "{}: no sound in it", s.name);
    out.truncate(s.length * s.channels);
    Ok(out)
}
