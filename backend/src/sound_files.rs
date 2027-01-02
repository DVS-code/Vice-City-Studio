//! Sound files people have, as plain WAV: audio files of any kind audio_file.rs reads, and banks that hold many sounds (FMOD's `.bank` and
//! `.fsb`, and the `.awc` of GTA V and VI).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::audio_file::{self, Sound};
use crate::bank::Bank;
use crate::{fsb5, gtav_sound};

/// More than any bank a mod has.
const LARGEST: u64 = 1 << 30;

/// Names of an engine's recordings in an `.awc`, which has them as hashes.
const NAMES: [&str; 12] = [
    "engine_accel", "engine_decel", "engine_idle", "exhaust_accel", "exhaust_decel", "exhaust_idle", "startup", "shutdown", "engine_idle_01", "limiter", "turbo", "dump_valve",
];

fn safe(name: &str) -> String {
    let mut s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).take(80).collect();
    s.truncate(s.trim_end_matches([' ', '.']).len());
    // names Windows keeps for itself
    let stem = s.split('.').next().unwrap_or("").to_ascii_uppercase();
    let own = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str()) || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")));
    if s.is_empty() || own { format!("sound {s}").trim_end().to_owned() } else { s }
}

/// Writes each sound of `file` into `out` as a WAV file. `exe`: Forza's program, which has what FMOD's Vorbis sounds need.
pub fn unpack(file: &Path, out: &Path, exe: Option<&Path>) -> Result<Value> {
    let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let long = std::fs::metadata(file).with_context(|| format!("{name} can't be opened"))?.len();
    ensure!(long <= LARGEST, "{name} is too large");
    let ext = file.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    ensure!(!["bnk", "wem", "pck"].contains(&ext.as_str()), "{name} is a sound of Wwise, which can't be read: save it as WAV");
    let mut start = [0u8; 12];
    {
        use std::io::Read;
        let n = std::fs::File::open(file)?.read(&mut start)?;
        start[n..].fill(0);
    }
    let fmod = ["bank", "fsb"].contains(&ext.as_str()) || start.starts_with(b"FSB5") || (start.starts_with(b"RIFF") && &start[8..] == b"FEV ");
    let (kind, all) = if fmod {
        ("FMOD bank", of_fmod(&std::fs::read(file)?, &name, exe)?)
    } else if ext == "awc" || start.starts_with(b"ADAT") {
        ("game's sound bank", of_awc(std::fs::read(file)?, &name)?)
    } else {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        ("sound", vec![(stem, Sound::read(file))])
    };
    std::fs::create_dir_all(out)?;
    let (mut list, mut missing, mut used) = (Vec::new(), Vec::new(), HashSet::new());
    let single = all.len() == 1;
    for (title, sound) in all {
        let sound = match sound {
            Ok(s) if !s.samples.is_empty() => s,
            Ok(_) => { missing.push(json!({ "name": title, "why": "it is empty" })); continue }
            Err(e) if single => return Err(e),
            Err(e) => { missing.push(json!({ "name": title, "why": format!("{e:#}") })); continue }
        };
        let plain = safe(&title);
        let to = (1..).map(|i| if i == 1 { plain.clone() } else { format!("{plain} ({i})") }).find(|n| used.insert(n.to_lowercase())).unwrap();
        let to = out.join(to + ".wav");
        std::fs::write(&to, audio_file::wav(&sound.samples, sound.channels as u16, sound.rate)).with_context(|| format!("writing {}", to.display()))?;
        list.push(json!({ "name": title, "file": to, "seconds": (sound.samples.len() / sound.channels) as f64 / f64::from(sound.rate), "channels": sound.channels, "rate": sound.rate }));
    }
    if list.is_empty() {
        bail!("none of the {} sounds in {name} can be read: {}", missing.len(), missing.first().and_then(|m| m["why"].as_str()).unwrap_or("it is empty"));
    }
    Ok(json!({ "kind": kind, "sounds": list, "missing": missing }))
}

type Sounds = Vec<(String, Result<Sound>)>;

fn of_fmod(d: &[u8], name: &str, exe: Option<&Path>) -> Result<Sounds> {
    let all = fsb5::all(d).with_context(|| name.to_owned())?;
    ensure!(!all.is_empty(), "{name} holds no recordings, or is locked: with FMOD they are often in a file beside it that ends in .assets.bank or .streams.bank");
    let wanted: Vec<u32> = all.iter().filter(|s| s.codec == fsb5::VORBIS).map(|s| s.setup).collect::<BTreeSet<_>>().into_iter().collect();
    let headers = match exe {
        Some(exe) if !wanted.is_empty() => fsb5::find_headers(exe, &wanted)?,
        _ => HashMap::new(),
    };
    Ok(all
        .iter()
        .map(|s| {
            let samples = if s.codec == fsb5::VORBIS {
                headers.get(&s.setup).with_context(|| if exe.is_some() { "its compression isn't one Forza Horizon 6 has" } else { "its compression can only be read with Forza Horizon 6 on this PC" }).and_then(|h| fsb5::decode(s, h))
            } else {
                fsb5::plain(s)
            };
            (s.name.clone(), samples.map(|samples| Sound { rate: s.rate, channels: s.channels, samples }))
        })
        .collect())
}

fn of_awc(d: Vec<u8>, name: &str) -> Result<Sounds> {
    ensure!(d.starts_with(b"ADAT"), "{name} is locked by its maker, so it can't be read");
    let bank = Bank::new(d).with_context(|| name.to_owned())?;
    let known: HashMap<u32, &str> = NAMES.iter().map(|n| (gtav_sound::hash(n), *n)).collect();
    let all: Sounds = bank
        .names()
        .filter(|n| bank.raw(*n, 0x55).is_some())
        .map(|n| {
            let sound = if bank.head(n).is_some() {
                bank.decode(n).map(|(h, samples)| Sound { rate: h.rate, channels: usize::from(h.channels), samples })
            } else {
                gtav_sound::recording(&bank, n)
            };
            (known.get(&n).map_or_else(|| format!("{n:08x}"), |n| (*n).to_owned()), sound)
        })
        .collect();
    ensure!(!all.is_empty(), "{name} holds no recordings");
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An FSB5 bank of plain 16-bit sounds.
    pub fn bank(sounds: &[(&str, &[i16])], codec: u32) -> Vec<u8> {
        let (mut heads, mut names, mut data) = (Vec::new(), Vec::new(), Vec::new());
        let mut text = Vec::new();
        for (name, x) in sounds {
            heads.extend(((8u64 << 1) | ((data.len() as u64 / 16) << 6) | ((x.len() as u64) << 34)).to_le_bytes());
            names.extend(((4 * sounds.len() + text.len()) as u32).to_le_bytes());
            text.extend(name.bytes().chain([0]));
            data.extend(x.iter().flat_map(|v| v.to_le_bytes()));
            data.resize(data.len().next_multiple_of(16), 0);
        }
        names.extend(text);
        let mut d = b"FSB5".to_vec();
        for v in [1, sounds.len() as u32, heads.len() as u32, names.len() as u32, data.len() as u32, codec] {
            d.extend(v.to_le_bytes());
        }
        d.resize(0x3c, 0);
        [d, heads, names, data].concat()
    }

    #[test]
    fn every_sound_of_a_bank_becomes_a_file() {
        let dir = std::env::temp_dir().join(format!("vcs-unpack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // two banks in one file, with names that Windows wouldn't take, and twice the same
        let (a, b): (Vec<i16>, Vec<i16>) = ((0..4410).map(|i| (i % 100) * 200).collect(), vec![1000; 441]);
        let mut d = b"RIFF\0\0\0\0FEV ".to_vec();
        d.extend(bank(&[("bov/large", &a), ("idle", &b)], 2));
        d.extend(bank(&[("idle", &b)], 2));
        let file = dir.join("mod.bank");
        std::fs::write(&file, d).unwrap();
        let got = unpack(&file, &dir.join("out"), None).unwrap();
        let names: Vec<String> = got["sounds"].as_array().unwrap().iter().map(|s| Path::new(s["file"].as_str().unwrap()).file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["bov_large.wav", "idle.wav", "idle (2).wav"]);
        let back = Sound::read(&dir.join("out").join("bov_large.wav")).unwrap();
        assert!(back.rate == 44_100 && back.samples.len() == 4410 && (back.samples[99] * 32_767.0 - 19_800.0).abs() < 2.0);
        // one of a kind that can't be read says so, and so does a bank without recordings
        std::fs::write(&file, bank(&[("x", &b)], 16)).unwrap();
        assert!(format!("{:#}", unpack(&file, &dir.join("out"), None).unwrap_err()).contains("FADPCM"));
        std::fs::write(&file, b"RIFF\0\0\0\0FEV nothing").unwrap();
        assert!(format!("{:#}", unpack(&file, &dir.join("out"), None).unwrap_err()).contains(".assets.bank"));
        // one that ends too soon is an error, not a crash
        let whole = bank(&[("x", &a)], 2);
        for n in (0..whole.len()).step_by(97) {
            std::fs::write(&file, &whole[..n]).unwrap();
            assert!(unpack(&file, &dir.join("out"), None).is_err());
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn names_are_ones_windows_takes() {
        assert_eq!((safe("a/b:c. ").as_str(), safe("").as_str(), safe("con").as_str(), safe("..").as_str()), ("a_b_c", "sound", "sound con", "sound"));
    }

    #[test]
    fn a_wav_by_another_name_and_opus_are_read() {
        let dir = std::env::temp_dir().join(format!("vcs-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let x: Vec<f32> = (0..48_000).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect();
        std::fs::write(dir.join("a.wave"), audio_file::wav(&x, 1, 48_000)).unwrap();
        std::fs::write(dir.join("b.opus"), crate::opus::ogg(&crate::opus::encode(&x, 1, 160).unwrap(), 1, x.len())).unwrap();
        for n in ["a.wave", "b.opus"] {
            let s = Sound::read(&dir.join(n)).unwrap();
            assert!(s.rate == 48_000 && s.channels == 1 && s.samples.len().abs_diff(48_000) < 1000, "{n} {}", s.samples.len());
            let strong = (s.samples.iter().map(|v| v * v).sum::<f32>() / s.samples.len() as f32).sqrt();
            assert!((strong - 0.283).abs() < 0.02, "{n} {strong}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
