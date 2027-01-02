//! The engine sounds of GTA V cars, the kind made for FiveM: a `.awc` of the car's `sfx` folder, for forza_sound.rs.
//!
//! It is the same kind of bank as GTA VI's (bank.rs), with other tags: 0xFA says what a recording is (samples, u32; rate, u16
//! at +8; codec, u8 at +0x13: 0 plain, 4 IMA ADPCM in blocks of 2 KiB), 0x55 has the sound, and 0x5A the engine's turns: 12
//! bytes each (where it starts, u32; turns a second, f32; two peaks, u16), then an f32, with no mark and no number of them.
//! The names of the recordings are kept as hashes: `engine_accel`, `exhaust_idle` and so on.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use sixng_core::meta7a::joaat;

use crate::audio_file::Sound;
use crate::bank::Bank;

const PLAIN: u8 = 0;
const ADPCM: u8 = 4;
/// A block of ADPCM: its first step and sample, then two samples a byte.
const BLOCK: usize = 2048;
/// More than any engine's bank has.
const LARGEST: u64 = 256 << 20;

/// One recording of an engine going through its speeds, or staying at one.
struct Turns {
    name: u32,
    starts: Vec<u32>,
    /// turns a second at its start and its end
    from: f32,
    to: f32,
}

pub struct Pack {
    bank: Bank,
    turns: Vec<Turns>,
    /// the exhaust's recordings, not the engine's
    exhaust: bool,
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

/// What 0xFA says: samples, rate, codec.
fn head(b: &Bank, name: u32) -> Option<(usize, u32, u8)> {
    let h = b.raw(name, 0xFA).filter(|h| h.len() >= 20)?;
    Some((u32_at(h, 0)? as usize, u32::from(u16::from_le_bytes([h[8], h[9]])), h[19]))
}

pub fn hash(name: &str) -> u32 {
    joaat(name) & 0x1FFF_FFFF
}

pub fn is_file(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("awc"))
}

/// One recording of a GTA V bank.
pub fn recording(bank: &Bank, name: u32) -> Result<Sound> {
    let (samples, rate, codec) = head(bank, name).context("a recording that says nothing of itself")?;
    let data = bank.raw(name, 0x55).context("a recording without a sound")?;
    let mut x: Vec<f32> = match codec {
        PLAIN => data.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect(),
        ADPCM => adpcm(data),
        c => bail!("a recording in a form that isn't read ({c})"),
    };
    x.truncate(samples.max(1));
    ensure!(rate > 0, "a recording that says nothing of itself");
    Ok(Sound { rate, channels: 1, samples: x })
}

impl Pack {
    pub fn open(path: &Path, exhaust: bool) -> Result<Self> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        ensure!(std::fs::metadata(path).with_context(|| format!("opening {name}"))?.len() <= LARGEST, "{name} is too large for an engine's sounds");
        let data = std::fs::read(path).with_context(|| format!("reading {name}"))?;
        ensure!(data.starts_with(b"ADAT"), "{name} is locked by its maker, so it can't be read");
        ensure!(u32_at(&data, 4).is_some_and(|f| f & 0xA_0000 == 0), "{name} is locked by its maker, so it can't be read");
        let bank = Bank::new(data).with_context(|| name.clone())?;
        let mut turns = Vec::new();
        for n in bank.names() {
            let (Some((samples, rate, _)), Some(g)) = (head(&bank, n), bank.raw(n, 0x5A)) else { continue };
            let mut starts: Vec<u32> = Vec::new();
            for r in g[..g.len() / 12 * 12].chunks_exact(12) {
                let at = u32_at(r, 0).unwrap_or(0);
                // a turn takes 1/200 to 1/2 of a second; what isn't after the last one is no turn
                if starts.last().is_none_or(|l| at > *l && at - l >= rate / 400) && at as usize <= samples {
                    starts.push(at);
                }
            }
            if starts.len() < 10 || rate < 8000 {
                continue;
            }
            // over ten turns, as one alone is uneven
            let speed = |w: &[u32]| rate as f32 * (w.len() - 1) as f32 / (w[w.len() - 1] - w[0]) as f32;
            let ten = starts.len().min(11);
            let (from, to) = (speed(&starts[..ten]), speed(&starts[starts.len() - ten..]));
            turns.push(Turns { name: n, starts, from, to });
        }
        ensure!(!turns.is_empty(), "there is no engine in {name}");
        Ok(Self { bank, turns, exhaust })
    }

    /// The recording for a part: by its name, else the first (the engine's) or the second (the exhaust's) that goes the way it does.
    fn find(&self, throttle: &str) -> Option<&Turns> {
        let word = match throttle { "acc" => "accel", "dec" => "decel", _ => "idle" };
        let named = |part: &str| self.turns.iter().find(|t| t.name == hash(&format!("{part}_{word}")));
        let part = if self.exhaust { "exhaust" } else { "engine" };
        if let Some(t) = named(part) {
            return Some(t);
        }
        let any_named = ["engine", "exhaust"].iter().any(|p| ["accel", "decel", "idle"].iter().any(|w| self.turns.iter().any(|t| t.name == hash(&format!("{p}_{w}")))));
        // one with names has only the other part of the car
        if any_named {
            return named(if self.exhaust { "engine" } else { "exhaust" });
        }
        let is = |t: &&Turns| match throttle {
            "acc" => t.to > t.from * 1.25,
            "dec" => t.to < t.from * 0.8,
            _ => (0.8..=1.25).contains(&(t.to / t.from)),
        };
        let all: Vec<&Turns> = self.turns.iter().filter(is).collect();
        all.get(usize::from(self.exhaust)).or(all.first()).copied()
    }

    fn sound(&self, name: u32) -> Result<Sound> {
        recording(&self.bank, name)
    }

    /// The engine going through its speeds: the sound, and where its turns start.
    pub fn sweep(&self, throttle: &str) -> Result<Option<(Sound, Vec<u32>)>> {
        self.find(throttle).map(|t| Ok((self.sound(t.name)?, t.starts.clone()))).transpose()
    }

    /// The engine idling, and how fast, in rounds a minute: a turn is two of them.
    pub fn idle(&self) -> Result<Option<(Sound, f32)>> {
        self.find("idle").map(|t| Ok((self.sound(t.name)?, (t.from + t.to) / 2.0 * 120.0))).transpose()
    }
}

/// IMA ADPCM as the game has it: blocks of 2 KiB, each starting with the step's number (u8, one byte unused) and the sample
/// before the first (i16).
fn adpcm(data: &[u8]) -> Vec<f32> {
    const NEXT: [i32; 8] = [-1, -1, -1, -1, 2, 4, 6, 8];
    // each step is a tenth more than the one before it, as the standard has them
    const STEPS: [i32; 89] = [
        7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66, 73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449, 494, 544, 598, 658, 724, 796, 876, 963, 1060,
        1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272, 2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493, 10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
    ];
    let mut out = Vec::with_capacity(data.len() * 2);
    for b in data.chunks(BLOCK).filter(|b| b.len() > 4) {
        let mut at = i32::from(b[0]).min(88);
        let mut v = i32::from(i16::from_le_bytes([b[2], b[3]]));
        for n in b[4..].iter().flat_map(|b| [b & 15, b >> 4]) {
            let step = STEPS[at as usize];
            let d = (step >> 3) + if n & 1 != 0 { step >> 2 } else { 0 } + if n & 2 != 0 { step >> 1 } else { 0 } + if n & 4 != 0 { step } else { 0 };
            v = (v + if n & 8 != 0 { -d } else { d }).clamp(-32768, 32767);
            at = (at + NEXT[usize::from(n & 7)]).clamp(0, 88);
            out.push(v as f32 / 32768.0);
        }
    }
    out
}

/// The engines' banks in a folder: (name, file). What other cars are heard with from afar (`_npc`) isn't as good.
pub fn packs(folder: &Path) -> Vec<(String, PathBuf)> {
    fn walk(at: &Path, deep: usize, out: &mut Vec<PathBuf>) {
        for p in std::fs::read_dir(at).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_dir() && deep > 0 {
                walk(&p, deep - 1, out);
            } else if is_file(&p) && out.len() < 2000 {
                out.push(p);
            }
        }
    }
    let mut all = Vec::new();
    walk(folder, 6, &mut all);
    all.sort();
    all.into_iter().filter(|p| Pack::open(p, false).is_ok()).map(|p| (p.file_stem().unwrap_or_default().to_string_lossy().into_owned(), p)).filter(|p| !p.0.to_lowercase().ends_with("npc")).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A bank as GTA V's: each recording's name, samples, rate, codec and turns.
    pub fn bank(of: &[(&str, &[f32], u32, u8, &[u32])]) -> Vec<u8> {
        let tags: Vec<[(u8, Vec<u8>); 3]> = of
            .iter()
            .map(|(_, x, rate, codec, turns)| {
                let mut h = vec![0u8; 20];
                h[..4].copy_from_slice(&(x.len() as u32).to_le_bytes());
                h[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
                h[8..10].copy_from_slice(&(*rate as u16).to_le_bytes());
                h[19] = *codec;
                let sound = if *codec == ADPCM { coded(x) } else { x.iter().flat_map(|v| ((v * 32767.0) as i16).to_le_bytes()).collect() };
                let mut g: Vec<u8> = turns.iter().flat_map(|t| [t.to_le_bytes(), 30f32.to_le_bytes(), [0xFF; 4]].concat()).collect();
                g.extend(0.666f32.to_le_bytes());
                [(0xFA, h), (0x5A, g), (0x55, sound)]
            })
            .collect();
        let end = 16 + of.len() * (4 + 8 * 3);
        let mut d = b"ADAT".to_vec();
        d.extend([0xFF00_0001u32, of.len() as u32, end as u32].iter().flat_map(|v| v.to_le_bytes()));
        of.iter().for_each(|r| d.extend((3 << 29 | hash(r.0)).to_le_bytes()));
        let mut at = end;
        for (ty, b) in tags.iter().flatten() {
            d.extend((u64::from(*ty) << 56 | (b.len() as u64) << 28 | at as u64).to_le_bytes());
            at += b.len();
        }
        tags.into_iter().flatten().for_each(|t| d.extend(t.1));
        d
    }

    /// The plainest coder there is: each time the change that comes nearest.
    fn coded(x: &[f32]) -> Vec<u8> {
        let mut out = Vec::new();
        for part in x.chunks((BLOCK - 4) * 2) {
            let first = (part[0] * 32767.0) as i16;
            let mut b = vec![40, 0];
            b.extend(first.to_le_bytes());
            let mut nibbles: Vec<u8> = Vec::new();
            // decoding what there is so far again and again would be slow: the decoder's state is kept beside it
            let (mut at, mut v) = (40i32, f32::from(first) / 32768.0);
            for s in part {
                let one = |n: u8| { let r = adpcm(&[at as u8, 0, ((v * 32768.0) as i16).to_le_bytes()[0], ((v * 32768.0) as i16).to_le_bytes()[1], n]); r[0] };
                let n = (0..16u8).min_by(|a, b| (one(*a) - s).abs().total_cmp(&(one(*b) - s).abs())).unwrap();
                v = one(n);
                at = (at + [-1, -1, -1, -1, 2, 4, 6, 8][usize::from(n & 7)]).clamp(0, 88);
                nibbles.push(n);
            }
            nibbles.resize(nibbles.len().next_multiple_of(2), 0);
            b.extend(nibbles.chunks(2).map(|n| n[0] | n[1] << 4));
            out.extend(b);
        }
        out
    }

    /// An engine from `from` to `to` turns a second, and where its turns start.
    pub fn engine(from: f32, to: f32, rate: u32) -> (Vec<f32>, Vec<u32>) {
        let (mut x, mut starts) = (Vec::new(), vec![0]);
        for i in 0..60 {
            let n = (rate as f32 / (from + (to - from) * i as f32 / 59.0)) as usize;
            x.extend((0..n).map(|k| 0.4 * (k as f32 / n as f32 * std::f32::consts::TAU * 4.0).sin()));
            starts.push(x.len() as u32);
        }
        (x, starts)
    }

    #[test]
    fn an_engine_of_gta_v_is_read() {
        let dir = std::env::temp_dir().join(format!("vcs-gtav-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (up, down, idle, exhaust) = (engine(8.0, 60.0, 32_000), engine(60.0, 8.0, 32_000), engine(7.5, 7.5, 32_000), engine(8.0, 60.0, 24_000));
        let file = dir.join("mycar.awc");
        std::fs::write(&file, bank(&[("engine_accel", &up.0, 32_000, ADPCM, &up.1), ("engine_decel", &down.0, 32_000, PLAIN, &down.1), ("engine_idle", &idle.0, 32_000, PLAIN, &idle.1), ("exhaust_accel", &exhaust.0, 24_000, PLAIN, &exhaust.1)])).unwrap();
        let p = Pack::open(&file, false).unwrap();
        let (x, starts) = p.sweep("acc").unwrap().unwrap();
        assert_eq!((x.rate, x.samples.len(), &starts), (32_000, up.0.len(), &up.1));
        // what was coded comes back, but for the coding's noise
        let off = x.samples.iter().zip(&up.0).map(|(a, b)| (a - b).powi(2)).sum::<f32>() / up.0.len() as f32;
        assert!(off.sqrt() < 0.01, "{}", off.sqrt());
        assert!((p.idle().unwrap().unwrap().1 - 900.0).abs() < 5.0);
        // the exhaust has its own, and the engine's where it has none
        let e = Pack::open(&file, true).unwrap();
        assert_eq!((e.sweep("acc").unwrap().unwrap().0.rate, e.sweep("dec").unwrap().unwrap().0.rate), (24_000, 32_000));
        // without names: by which way they go
        std::fs::write(dir.join("b.awc"), bank(&[("x1", &down.0, 32_000, PLAIN, &down.1), ("x2", &up.0, 32_000, PLAIN, &up.1)])).unwrap();
        let b = Pack::open(&dir.join("b.awc"), false).unwrap();
        assert_eq!((b.sweep("acc").unwrap().unwrap().1, b.idle().unwrap().is_none()), (up.1, true));
        assert_eq!(packs(&dir).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["b", "mycar"]);
        // a locked one says so
        let mut d = std::fs::read(&file).unwrap();
        d[6] |= 2;
        std::fs::write(dir.join("c.awc"), &d).unwrap();
        assert!(format!("{:#}", Pack::open(&dir.join("c.awc"), false).err().unwrap()).contains("locked"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
