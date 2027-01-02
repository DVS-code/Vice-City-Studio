//! The engine of a Forza Horizon 6 car in the place of a game car's: its recordings, and whose sounds they go into.
//!
//! `media/Audio/ModularCars/<car>-Engine.xml` names what a car is heard with: a pack for its engine, one for its exhaust
//! and one for its intake. A pack is `EngineSynth/<name>.zip`: for each of `ThrottleLevel,Acc` and `Dec` a text with the
//! recording of the engine going through all of its speeds (`Granular,<turns>.dat,<sound>.wav`), and loops at one speed
//! (`Loop,<rpm>,<wav>,<turns>`). The `.dat` has where each turn (two rounds of the shaft) starts, in samples, as text.
//!
//! Forza's own packs are locked (zip method 22, forza_lock.rs); those of sound mods are plain files.
//!
//! A GTA V car's sounds do as well (gtav_sound.rs): one file with both its engine and its exhaust.
//!
//! Most of the game's recordings of engines are heard from several cars. So that only one car changes, the recordings go
//! into an engine that one car alone has (`host`), and the two cars change engines: the converted one gets the host's, the
//! host gets the donor's.

use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sixng_core::meta7a::joaat;

use crate::audio_file::{self, Sound};
use crate::{forza_lock, gtav_sound};
use crate::sounds::{self, ROLES};
use crate::xma::RATE;

/// Engines of their own that aren't for a car: a tank's, one that is electric, and those of motorbikes and scooters.
const NO_HOSTS: [&str; 6] = ["rhino", "schutzen", "cliffhanger", "alvinov1", "ragno", "nimbe"];
/// A recording of an engine's speeds isn't longer, in seconds: the game's own aren't either.
const LONGEST: f32 = 20.0;

type Zip = zip::ZipArchive<std::io::BufReader<std::fs::File>>;

/// The folder in `at` with a name, in any letter case.
fn inside(at: &Path, path: &str) -> Option<PathBuf> {
    path.split('/').try_fold(at.to_path_buf(), |at, name| {
        let straight = at.join(name);
        if straight.exists() {
            return Some(straight);
        }
        std::fs::read_dir(&at).ok()?.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name)).map(|e| e.path())
    })
}

/// The value of an attribute in an XML tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let at = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[at..].split('"').next()
}

/// Forza's upgrades of a part, from none to the most.
pub const LEVELS: [&str; 4] = ["Stock", "Street", "Sport", "Race"];

/// What a car is heard with at each upgrade: (Engine, Exhaust, Intake ...) → the pack's name at Stock, Street, Sport and
/// Race (none where the list leaves it empty). Of Forza's 725 cars 515 sound otherwise with each exhaust upgrade (and 558
/// with each intake); the engine doesn't change.
fn upgrades(xml: &str) -> BTreeMap<String, [Option<String>; 4]> {
    let tags = xml.split('<').filter(|t| t.starts_with("Channel "));
    tags.filter_map(|t| Some((attribute(t, "Name")?.to_owned(), LEVELS.map(|l| attribute(t, l).filter(|v| !v.is_empty()).map(str::to_owned)))))
        .filter(|(_, l)| l.iter().any(Option::is_some))
        .collect()
}

/// What a car is heard with: (Engine, Exhaust, Intake ...) → the pack's name. The exhaust is the one of its most upgrade
/// (the owner's choice: a converted car sounds as tuned as Forza lets it), the rest stock.
fn channels(xml: &str) -> BTreeMap<String, String> {
    upgrades(xml)
        .into_iter()
        .filter_map(|(name, levels)| {
            let pick = if name == "Exhaust" { levels.iter().rev().flatten().next() } else { levels[0].as_ref() };
            Some((name, pick?.clone()))
        })
        .collect()
}

/// One of a pack's recordings of an engine going through its speeds.
struct Sweep {
    /// "acc" or "dec"
    throttle: String,
    turns: String,
    sound: String,
}

/// A pack of an engine's recordings.
struct Pack {
    zip: Zip,
    sweeps: Vec<Sweep>,
    /// (rounds a minute, file), the engine idling first.
    idle: Vec<(f32, String)>,
}

fn read(zip: &mut Zip, name: &str) -> Result<Vec<u8>> {
    let i = zip.index_for_name(name).with_context(|| format!("{name} isn't in the pack"))?;
    let mut out = Vec::new();
    let mut raw = zip.by_index_raw(i)?;
    if matches!(raw.compression(), zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated) {
        drop(raw);
        zip.by_index(i)?.take(64 << 20).read_to_end(&mut out)?;
        return Ok(out);
    }
    let sum = raw.crc32();
    raw.by_ref().take(64 << 20).read_to_end(&mut out)?;
    let plain = forza_lock::open(&out).with_context(|| name.to_owned())?;
    ensure!(crc32fast::hash(&plain) == sum, "{name} is locked in a way that isn't known");
    Ok(plain)
}

/// Whether a file looks like a pack of an engine, without reading what is in it.
fn is_pack(path: &Path) -> bool {
    let Ok(zip) = std::fs::File::open(path).map_err(anyhow::Error::from).and_then(|f| Ok(zip::ZipArchive::new(std::io::BufReader::new(f))?)) else { return false };
    let has = |end: &str| zip.file_names().any(|n| n.to_ascii_lowercase().ends_with(end));
    has(".txt") && has(".dat") && has(".wav")
}

impl Pack {
    fn open(path: &Path) -> Result<Self> {
        let file = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(file)).with_context(|| format!("{} is no zip", path.display()))?;
        let names: BTreeMap<String, String> = zip.file_names().map(|n| (n.to_ascii_lowercase(), n.to_owned())).collect();
        let (mut sweeps, mut loops) = (Vec::new(), Vec::new());
        for text in names.values().filter(|n| n.to_ascii_lowercase().ends_with(".txt")).cloned().collect::<Vec<_>>() {
            let text = read(&mut zip, &text)?;
            let mut throttle = String::new();
            for line in String::from_utf8_lossy(&text).lines() {
                let words: Vec<&str> = line.trim().split(',').map(str::trim).collect();
                match words[..] {
                    ["ThrottleLevel", v, ..] => throttle = v.to_ascii_lowercase(),
                    ["Granular", turns, sound, ..] => {
                        if let (Some(t), Some(s)) = (names.get(&turns.to_ascii_lowercase()), names.get(&sound.to_ascii_lowercase())) {
                            sweeps.push(Sweep { throttle: throttle.clone(), turns: t.clone(), sound: s.clone() });
                        }
                    }
                    ["Loop", rpm, sound, ..] => {
                        if let (Ok(rpm), Some(s)) = (rpm.parse::<f32>(), names.get(&sound.to_ascii_lowercase()))
                            && throttle != "acc"
                        {
                            loops.push((rpm, s.clone()));
                        }
                    }
                    _ => {}
                }
            }
        }
        // Idle_Dec_893_ADPCM.wav
        let mut idle: Vec<(f32, String)> = names
            .iter()
            .filter(|(n, _)| n.starts_with("idle") && n.ends_with(".wav"))
            .filter_map(|(n, file)| Some((n.trim_end_matches(".wav").split('_').rev().find_map(|w| w.parse::<f32>().ok().filter(|v| *v >= 200.0))?, file.clone())))
            .collect();
        // without one, the slowest of the loops
        loops.sort_by(|a, b| a.0.total_cmp(&b.0));
        idle.extend(loops);
        ensure!(!sweeps.is_empty(), "{} has no engine in it", path.display());
        Ok(Self { zip, sweeps, idle })
    }

    /// The engine going through its speeds, up (`acc`) or down (`dec`), as a file for the game's place of that kind.
    fn sweep(&mut self, throttle: &str) -> Result<Option<Turning>> {
        let Some(s) = self.sweeps.iter().find(|s| s.throttle == throttle) else { return Ok(None) };
        let (turns, sound) = (s.turns.clone(), s.sound.clone());
        let turns = read(&mut self.zip, &turns)?;
        let starts: Vec<u32> = String::from_utf8_lossy(&turns).split_ascii_whitespace().map(|w| w.parse().context("the list of turns isn't numbers")).collect::<Result<_>>()?;
        let x = Sound::of_wav(&read(&mut self.zip, &sound)?).with_context(|| sound.clone())?;
        Ok(Some(ready(&x, &starts, throttle)?))
    }

    /// The engine idling: the sound, and how fast.
    fn idle(&mut self) -> Result<Option<(Vec<f32>, f32)>> {
        for (rpm, name) in self.idle.clone() {
            let d = read(&mut self.zip, &name)?;
            let x = Sound::of_wav(&d).with_context(|| name.clone())?.to(1, RATE, 0.0, None)?;
            if x.len() as f32 > RATE as f32 * 0.6 {
                return Ok(Some((x, rpm)));
            }
        }
        Ok(None)
    }
}

/// What an engine's recordings come from.
enum Recorded {
    Forza(Pack),
    GtaV(gtav_sound::Pack),
}

impl Recorded {
    fn open(path: &Path, exhaust: bool) -> Result<Self> {
        Ok(if gtav_sound::is_file(path) { Recorded::GtaV(gtav_sound::Pack::open(path, exhaust)?) } else { Recorded::Forza(Pack::open(path)?) })
    }

    fn sweep(&mut self, throttle: &str) -> Result<Option<Turning>> {
        match self {
            Recorded::Forza(p) => p.sweep(throttle),
            Recorded::GtaV(p) => p.sweep(throttle)?.map(|(x, starts)| ready(&x, &starts, throttle)).transpose(),
        }
    }

    fn idle(&mut self) -> Result<Option<(Vec<f32>, f32)>> {
        match self {
            Recorded::Forza(p) => p.idle(),
            Recorded::GtaV(p) => p.idle()?.map(|(x, rpm)| Ok((x.to(1, RATE, 0.0, None)?, rpm))).transpose(),
        }
    }
}

/// An engine going through its speeds: its sound at `RATE`, and where each turn starts with how many there are a second.
struct Turning {
    x: Vec<f32>,
    turns: Vec<(u32, f32)>,
}

impl Turning {
    fn end(&self, i: usize) -> usize {
        self.turns.get(i + 1).map_or(self.x.len(), |t| t.0 as usize).min(self.x.len())
    }

    /// Each turn as loud as `by` says for its rounds a minute.
    fn shape(&mut self, by: impl Fn(f32) -> f32) {
        for i in 0..self.turns.len() {
            let (from, to) = (self.turns[i].0 as usize, self.end(i));
            let (a, b) = (by(self.turns[i].1 * 120.0), by(self.turns[(i + 1).min(self.turns.len() - 1)].1 * 120.0));
            let n = to.saturating_sub(from).max(1) as f32;
            self.x[from..to].iter_mut().enumerate().for_each(|(k, v)| *v *= a + (b - a) * k as f32 / n);
        }
    }

    /// Another part of the same engine put on top (its intake): turn by turn, each from where the other is as fast, so the pulses of the
    /// two stay together. Where the other doesn't go that slow or fast, its nearest.
    fn put_on(&mut self, other: &Turning) {
        if other.turns.len() < 4 {
            return;
        }
        let up = |t: &[(u32, f32)]| t[0].1 <= t[t.len() - 1].1;
        let mut order: Vec<usize> = (0..other.turns.len() - 1).collect();
        if up(&self.turns) != up(&other.turns) {
            order.reverse();
        }
        let (mut at, fade) = (0usize, RATE as usize / 400);
        for i in 0..self.turns.len() {
            let (from, to, hz) = (self.turns[i].0 as usize, self.end(i), self.turns[i].1);
            let off = |k: usize| (other.turns[order[k]].1 - hz).abs();
            // the next one each time while it is about as fast, so that no turn is heard twice in a row
            let mut k = (at + usize::from(i > 0)).min(order.len() - 1);
            while k + 1 < order.len() && off(k + 1) < off(k) {
                k += 1;
            }
            while k > 0 && off(k) > hz * 0.03 && off(k - 1) < off(k) {
                k -= 1;
            }
            at = k;
            let (a, b) = (other.turns[order[k]].0 as usize, other.end(order[k]));
            let step = (b - a) as f64 / (to - from).max(1) as f64;
            for n in 0..to - from {
                // turned down for a moment at its ends: the one before it didn't always lead into it
                let edge = (n.min(to - from - 1 - n) as f32 / fade as f32).min(1.0);
                self.x[from + n] += audio_file::at(&other.x, a as f64 + n as f64 * step, step) * (0.5 + 0.5 * edge);
            }
        }
    }

    /// A blow-off valve on an engine off the throttle, as strong as `strong`: the game plays the turns of the speed the engine has, so from its
    /// highest speeds down each has the next bit of the valve, and lifting off up there plays it from its start as the engine slows down.
    fn blow(&mut self, valve: &[f32], strong: f32) {
        blow(&mut self.x, &self.turns, RATE, valve, strong);
    }

    fn file(&self, faster: f32) -> Vec<u8> {
        let turns: Vec<(u32, f32)> = self.turns.iter().map(|t| (t.0, t.1 * faster)).collect();
        audio_file::engine_wav(&self.x, RATE, &turns)
    }
}

/// Big cams on a V8: at idle its eight firings are uneven, some hardly fire at all, and every few rounds it surges and sags (the "chop"). It
/// smooths out as the revs rise.
struct Cams {
    /// 0: as it comes, to 1
    much: f32,
}

impl Cams {
    /// How strong each firing of a round is, one after the other round the engine: the overlap of the valves spoils some of them.
    const FIRES: [f32; 8] = [1.0, 0.42, 0.86, 0.30, 0.95, 0.55, 0.22, 0.74];
    /// How strong whole rounds are, and how long: it surges, then falls back and nearly dies.
    const ROUNDS: [(f32, f32); 7] = [(1.0, 0.93), (0.52, 1.07), (0.78, 1.0), (0.34, 1.10), (0.96, 0.94), (0.60, 1.05), (0.44, 1.02)];
    /// The low thump that comes with a strong round, and up to where it goes, Hz.
    const THUMP: (f32, f32) = (0.9, 140.0);
    /// Over how many rounds a minute above the idle it is gone.
    const GONE: f32 = 1400.0;

    /// Where in a round (0 to 1 eighth) the firings of an engine lie, from how strong its sound is.
    fn first(x: &[f32], long: f64) -> f64 {
        let (mut a, mut b) = (0f64, 0f64);
        for (n, v) in x.iter().enumerate() {
            let (s, c) = (n as f64 / long * 8.0 * std::f64::consts::TAU).sin_cos();
            (a, b) = (a + f64::from(v * v) * c, b + f64::from(v * v) * s);
        }
        (b.atan2(a) / std::f64::consts::TAU).rem_euclid(1.0) / 8.0
    }

    /// What makes the uneven firings as loud on the whole as the even ones were.
    fn back(&self) -> f32 {
        let all = Self::ROUNDS.iter().flat_map(|r| Self::FIRES.iter().map(|f| (r.0 * f).powf(2.0 * self.much)));
        ((Self::ROUNDS.len() * Self::FIRES.len()) as f32 / all.sum::<f32>()).sqrt()
    }

    /// How strong the engine is at `at` (0 to 1) of round `round`, its firings lying `first` in.
    fn strong(&self, round: usize, at: f64, first: f64) -> f32 {
        let of = |k: i64| {
            let (r, f) = ((round as i64 + k.div_euclid(8)).rem_euclid(Self::ROUNDS.len() as i64) as usize, k.rem_euclid(8) as usize);
            // another cylinder is the weak one the next time round
            (Self::ROUNDS[r].0 * Self::FIRES[(f + 3 * r) % 8]).powf(self.much)
        };
        let p = (at - first) * 8.0;
        let (k, along) = (p.round(), p - p.round());
        let (here, there) = (of(k as i64), of(k as i64 + if along < 0.0 { -1 } else { 1 }));
        // each firing keeps its strength, and goes over to the next one's halfway between them
        let t = ((along.abs() as f32 - 0.3) / 0.4).clamp(0.0, 0.5);
        here + (there - here) * t
    }

    fn low(x: &[f32]) -> Vec<f32> {
        let k = 1.0 - (-std::f32::consts::TAU * Self::THUMP.1 / RATE as f32).exp();
        let (mut a, mut b) = (0f32, 0f32);
        x.iter()
            .map(|v| {
                a += (v - a) * k;
                b += (a - b) * k;
                b
            })
            .collect()
    }

    /// The engine idling at `rpm`.
    fn idle(&self, x: &[f32], rpm: f32) -> Vec<f32> {
        let long = f64::from(RATE as f32 * 120.0 / rpm);
        let rounds = (x.len() as f64 / long) as usize;
        if self.much <= 0.0 || rounds < 2 {
            return x.to_vec();
        }
        let (first, low, back) = (Self::first(x, long), Self::low(x), self.back());
        // whole patterns, so that it goes round without a jump
        let many = rounds.div_ceil(Self::ROUNDS.len()).max(3) * Self::ROUNDS.len();
        let mut out = Vec::with_capacity((many as f64 * long * 1.1) as usize);
        let fade = (RATE as usize / 200).min(long as usize / 4);
        let mut tail: Vec<f32> = Vec::new();
        for r in 0..many {
            let time = 1.0 + f64::from(self.much * (Self::ROUNDS[r % Self::ROUNDS.len()].1 - 1.0));
            let (from, n) = ((r % rounds) as f64 * long, (long * time) as usize);
            let one = |i: usize| {
                let at = i as f64 / n as f64;
                let (s, p) = (self.strong(r, at, first) * back, from + at * long);
                audio_file::at(x, p, 1.0 / time) * s + audio_file::at(&low, p, 1.0 / time) * Self::THUMP.0 * self.much * s
            };
            for i in 0..n {
                let mut v = one(i);
                // where the recording starts over, or a round is another length, the one before dies away under it
                if let Some(t) = tail.get(i) {
                    let w = i as f32 / fade as f32;
                    v = v * w + t * (1.0 - w);
                }
                out.push(v);
            }
            tail = (n..n + fade).map(one).collect();
        }
        for (i, t) in tail.iter().enumerate() {
            let w = i as f32 / fade as f32;
            out[i] = out[i] * w + t * (1.0 - w);
        }
        out
    }

    /// The engine going through its speeds: what is just over `idle` rounds a minute has some of it still.
    fn sweep(&self, d: &mut Turning, idle: f32) {
        let low = Self::low(&d.x);
        for i in 0..d.turns.len() {
            let much = self.much * (1.0 - (d.turns[i].1 * 120.0 - idle) / Self::GONE).clamp(0.0, 1.0);
            let (from, to) = (d.turns[i].0 as usize, d.end(i));
            if much <= 0.0 || to <= from + 8 {
                continue;
            }
            let (now, long) = (Cams { much }, (to - from) as f64);
            let (first, back) = (Self::first(&d.x[from..to], long), now.back());
            for n in from..to {
                let s = now.strong(i, (n - from) as f64 / long, first);
                d.x[n] = ((d.x[n] + low[n] * Self::THUMP.0 * much) * s * back).clamp(-0.98, 0.98);
            }
        }
    }
}

/// `Turning::blow` on any recording of an engine off the throttle, by where its turns start and how fast each is.
pub fn blow(x: &mut [f32], turns: &[(u32, f32)], rate: u32, valve: &[f32], strong: f32) {
    let most = turns.iter().map(|t| t.1).fold(0f32, f32::max);
    let long = valve.len().min((rate as f32 * BLOW_LONG) as usize);
    let has = strength(&valve[..long.min(rate as usize / 2)]);
    if most <= 0.0 || has < 1e-5 {
        return;
    }
    let (by, fade) = (strong / has, rate as usize / 400);
    for i in 0..turns.len() {
        let along = (1.0 - turns[i].1 / most) / BLOW_DOWN;
        if along >= 1.0 {
            continue;
        }
        let to = turns.get(i + 1).map_or(x.len(), |t| t.0 as usize).min(x.len());
        let from = (turns[i].0 as usize).min(to);
        let start = (along * long as f32) as usize;
        // it dies away towards the speed it ends at
        let level = by * (1.0 - along).sqrt();
        for n in 0..to - from {
            let Some(v) = valve.get(start + n) else { break };
            let edge = (n.min(to - from - 1 - n) as f32 / fade as f32).min(1.0);
            x[from + n] += v * level * edge;
        }
    }
}

/// How much of a blow-off valve is heard, in seconds, over how much of the engine's speeds: from the highest down to this share under it.
const BLOW_LONG: f32 = 1.0;
const BLOW_DOWN: f32 = 0.45;
/// How strong it is against the engine on the throttle: 12 dB under it to the ear, as Forza plays it (42 blow-offs in the owner's videos, found by
/// their recordings and measured, 2026-12-23).
pub const BLOW: f32 = 0.21;
/// How much quieter an engine gets off the throttle than the game's do, at most, decibels: Forza's are some 11 to 16 under what they are on it, the
/// game's 2.
const COAST: f32 = 8.0;
pub const GAME_COAST: f32 = 2.0;

/// How loud Forza plays a pack, by the text beside it (`EngineSynth/<name>.xml`): on the throttle, off it, and by the engine's speed. A
/// sound mod often has that text alone and leaves the recordings as they are.
#[derive(Clone)]
struct Loud {
    on: f32,
    off: f32,
    /// (rounds a minute over the most there are, how loud)
    speed: Vec<(f32, f32)>,
    most: f32,
}

impl Default for Loud {
    fn default() -> Self {
        Self { on: 1.0, off: 1.0, speed: Vec::new(), most: 10_000.0 }
    }
}

fn along(curve: &[(f32, f32)], at: f32) -> f32 {
    match curve.iter().position(|p| p.0 >= at) {
        None => curve.last().map_or(1.0, |p| p.1),
        Some(0) => curve[0].1,
        Some(i) => {
            let (a, b) = (curve[i - 1], curve[i]);
            a.1 + (b.1 - a.1) * (at - a.0) / (b.0 - a.0).max(1e-6)
        }
    }
}

impl Loud {
    fn of(xml: &str) -> Self {
        let mut to = Self::default();
        let mut master = 1.0;
        let mut curves: BTreeMap<String, Vec<(f32, f32)>> = BTreeMap::new();
        let mut now: Option<String> = None;
        let number = |t: &str, name: &str| attribute(t, name).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite());
        for tag in xml.split('<') {
            if tag.starts_with("Channel ") {
                master = number(tag, "MasterVolume").unwrap_or(1.0);
                to.most = number(tag, "MaxRPM").filter(|v| *v > 1000.0).unwrap_or(to.most);
            } else if tag.starts_with("VolumeCurve ") {
                now = attribute(tag, "InputType").map(str::to_owned);
            } else if tag.starts_with("/VolumeCurve") {
                now = None;
            } else if tag.starts_with("Point ")
                && let (Some(c), Some(k), Some(v)) = (&now, number(tag, "Key"), number(tag, "Value"))
            {
                curves.entry(c.clone()).or_default().push((k, v.max(0.0)));
            }
        }
        if let Some(c) = curves.get("Throttle") {
            (to.on, to.off) = (along(c, 1.0), along(c, 0.0));
        }
        (to.on, to.off) = (to.on * master, to.off * master);
        to.speed = curves.remove("NormEngineRPM").unwrap_or_default();
        to
    }

    /// That of a pack, from the first of `folders` that has it.
    fn find(pack: &Path, folders: &[PathBuf]) -> Self {
        let name = format!("{}.xml", pack.file_stem().unwrap_or_default().to_string_lossy());
        let text = folders.iter().map(PathBuf::as_path).chain(pack.parent()).find_map(|f| std::fs::read(inside(f, &name)?).ok());
        text.map(|t| Self::of(&String::from_utf8_lossy(&t))).unwrap_or_default()
    }

    fn at(&self, on: bool, rpm: f32) -> f32 {
        (if on { self.on } else { self.off }) * if self.speed.is_empty() { 1.0 } else { along(&self.speed, rpm / self.most) }
    }
}

/// How loud a sound is over all of it.
fn strength(x: &[f32]) -> f32 {
    (x.iter().map(|v| f64::from(v * v)).sum::<f64>() / x.len().max(1) as f64).sqrt() as f32
}

/// How far apart in loudness the engine and its exhaust go from the game's own balance, at most, decibels.
const APART: f32 = 6.0;

/// Whether a pack is of an engine with a turbo, by its name: `G_I4TC_...`, `G_V6TTM_...` (I4NM: without, V8SCM: supercharged).
fn has_turbo(name: &str) -> bool {
    let kind = name.split('_').nth(1).unwrap_or_default();
    kind.trim_start_matches(|c: char| c.is_ascii_uppercase()).trim_start_matches(|c: char| c.is_ascii_digit()).starts_with('T')
}

/// An engine going through its speeds, for the game's place of that kind; `starts` are where its turns start.
fn ready(x: &Sound, starts: &[u32], throttle: &str) -> Result<Turning> {
    let (y, turns) = in_order(&x.to(1, x.rate, 0.0, None)?, starts, x.rate, throttle != "dec")?;
    let step = f64::from(x.rate) / f64::from(RATE);
    let turns: Vec<(u32, f32)> = turns.iter().map(|t| ((f64::from(t.0) / step).round() as u32, t.1)).collect();
    Ok(Turning { x: audio_file::resample(&y, step), turns })
}

/// An engine going through its speeds the way the game has it: upwards (`up`) or downwards, and not too long. `starts` are
/// where its turns start. Returns the sound and its turns (where, and turns a second).
fn in_order(x: &[f32], starts: &[u32], rate: u32, up: bool) -> Result<(Vec<f32>, Vec<(u32, f32)>)> {
    let ok = starts.windows(2).all(|w| w[0] < w[1] && (40..=rate).contains(&(w[1] - w[0])));
    ensure!(ok && starts.len() > 8 && starts[starts.len() - 1] as usize <= x.len() + rate as usize / 10, "the list of turns doesn't fit the recording");
    let mut turns: Vec<(usize, usize)> = starts.windows(2).map(|w| (w[0] as usize, w[1] as usize)).filter(|t| t.1 <= x.len()).collect();
    ensure!(turns.len() > 8, "the list of turns doesn't fit the recording");
    let speed = |t: &(usize, usize)| rate as f32 / (t.1 - t.0) as f32;
    let (a, b) = (speed(&turns[0]), speed(&turns[turns.len() - 1]));
    // the same speeds with fewer turns of each
    let all = turns.iter().map(|t| t.1 - t.0).sum::<usize>() as f32 / rate as f32;
    if all > LONGEST {
        let mut left = 0.0;
        turns.retain(|_| {
            left += LONGEST / all;
            let keep = left >= 1.0;
            left -= f32::from(u8::from(keep));
            keep
        });
    }
    if (a < b) != up {
        turns.reverse();
    }
    // each goes on a little over the start of the one after it when that isn't the one that followed
    let fade = rate as usize / 400;
    let mut y: Vec<f32> = Vec::new();
    let mut out = Vec::new();
    let mut over: Vec<f32> = Vec::new();
    for t in &turns {
        let at = y.len();
        y.extend_from_slice(&x[t.0..t.1]);
        for (i, v) in over.iter().enumerate().take(t.1 - t.0) {
            let k = i as f32 / over.len() as f32;
            y[at + i] = y[at + i] * k + v * (1.0 - k);
        }
        over = x[t.1..(t.1 + fade).min(x.len())].to_vec();
        out.push((at as u32, speed(t)));
    }
    Ok((y, out))
}

/// The game's folders: that of a car's zip (`<game>/media/Cars/<car>.zip`), and that of its cars, for a modified car that lies
/// elsewhere.
fn media<'a>(car: &'a Path, cars: Option<&'a Path>) -> Vec<&'a Path> {
    let mut all: Vec<&Path> = car.parent().and_then(Path::parent).into_iter().chain(cars.and_then(Path::parent)).collect();
    all.dedup();
    all
}

/// Forza's folders of sounds (with `EngineSynth`, `ModularCars`, `Cars`, `FMODBanks` in them): the one the user chose, those that sound mods go
/// into (`mediapc/audio`, a modified car's beside it first), and the game's own. `original`: only the last.
fn sounds_of(media: &[&Path], chosen: Option<&Path>, original: bool) -> Vec<PathBuf> {
    let own = media.iter().filter_map(|m| inside(m, "Audio"));
    let mut out: Vec<PathBuf> = if original {
        // a modified car's folder can be called mediapc too
        own.filter(|f| !f.parent().and_then(Path::file_name).is_some_and(|n| n.eq_ignore_ascii_case("mediapc"))).collect()
    } else {
        let chosen = chosen.into_iter().flat_map(|c| [Some(c.to_path_buf()), inside(c, "audio"), inside(c, "mediapc/audio"), c.parent().map(Path::to_path_buf)]).flatten();
        let chosen = chosen.filter(|c| inside(c, "ModularCars").is_some() || inside(c, "FMODBanks").is_some());
        let mods = media.iter().filter_map(|m| inside(m.parent()?, "mediapc/audio"));
        chosen.chain(mods).chain(own).collect()
    };
    let mut seen = HashSet::new();
    out.retain(|f| f.is_dir() && seen.insert(f.to_string_lossy().to_lowercase().replace('\\', "/")));
    out
}

/// What a sound list's name for a turbo's valve or a backfire stands for at each of Forza's upgrades (`Cars/ModularCarConfig.xml`:
/// `<PartLevelProfile Name="JDM" Stock="BOV_Stock_Medium" .../>`), those whose banks start with `kind`, of middle size where there are sizes.
fn profile(config: &str, name: &str, kind: &str) -> Option<[Option<String>; 4]> {
    let mut found: Vec<[Option<String>; 4]> = config
        .split('<')
        .filter(|t| t.starts_with("PartLevelProfile ") && attribute(t, "Name").is_some_and(|n| n.eq_ignore_ascii_case(name)))
        .map(|t| LEVELS.map(|l| attribute(t, l).and_then(|v| v.strip_prefix(kind)).filter(|v| !v.is_empty()).map(str::to_owned)))
        .filter(|l| l[0].is_some())
        .collect();
    let middle = found.iter().position(|l| l[0].as_ref().is_some_and(|n| n.ends_with("_Medium"))).unwrap_or(0);
    (!found.is_empty()).then(|| found.swap_remove(middle))
}

/// The value of one of a sound list's `<Property Name="TurboBOV" Value="JDM" />`.
fn property(xml: &str, name: &str) -> Option<String> {
    xml.split('<').filter(|t| t.starts_with("Property ")).find(|t| attribute(t, "Name") == Some(name)).and_then(|t| attribute(t, "Value")).filter(|v| !v.is_empty() && *v != "None").map(str::to_owned)
}

/// Where packs can be: the folder the user chose, the one that sound mods go into, and the game's own.
fn folders(media: &[&Path], chosen: Option<&Path>, original: bool) -> Vec<PathBuf> {
    if original {
        return sounds_of(media, None, true).iter().filter_map(|a| inside(a, "EngineSynth")).collect();
    }
    let mut out: Vec<PathBuf> = chosen.map(|c| ["", "enginesynth", "audio/enginesynth", "mediapc/audio/enginesynth"].iter().filter_map(|p| if p.is_empty() { Some(c.to_path_buf()) } else { inside(c, p) }).collect()).unwrap_or_default();
    out.extend(media.iter().filter_map(|m| inside(m.parent()?, "mediapc/audio/enginesynth")));
    out.extend(media.iter().filter_map(|m| inside(m, "Audio/EngineSynth")));
    out.retain(|f| f.is_dir());
    out
}

/// What a car is heard with and where that is, and every pack there is. `cars`: the folder of the game's cars; `beside`: the
/// folder with the sounds of a GTA V car. `original`: without what sound mods change.
pub fn look(car: &Path, chosen: Option<&Path>, cars: Option<&Path>, beside: Option<&Path>, original: bool) -> Result<Value> {
    let media = media(car, cars);
    let audio = sounds_of(&media, chosen, original);
    let of = |name: &str| audio.iter().find_map(|a| inside(a, &format!("ModularCars/{name}-Engine.xml")));
    // a mod's zip can have any name; its scene has the car's
    let list = of(&car.file_stem().context("--car")?.to_string_lossy()).or_else(|| of(&crate::forza_parts::Car::open(car).ok()?.name));
    let xml = match &list {
        Some(f) => String::from_utf8_lossy(&std::fs::read(f)?).into_owned(),
        None => String::new(),
    };
    let named = channels(&xml);
    // of those with one name, the first folder's: a sound mod's goes before the game's
    let mut packs: BTreeMap<String, (String, PathBuf)> = BTreeMap::new();
    for folder in folders(&media, chosen, original) {
        for f in std::fs::read_dir(&folder)?.flatten().map(|e| e.path()) {
            let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let key = stem.to_ascii_lowercase();
            if !f.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) || packs.contains_key(&key) || key.ends_with("_tbo") || key.starts_with("supercharger") {
                continue;
            }
            if is_pack(&f) {
                packs.insert(key, (stem, f));
            }
        }
    }
    let part = |channel: &str| {
        named.get(channel).map(|n| json!({ "name": n, "file": packs.get(&n.to_ascii_lowercase()).map(|f| &f.1) }))
    };
    let (engine, exhaust) = (part("Engine"), part("Exhaust"));
    let intake = part("Intake").filter(|i| !i["file"].is_null());
    // its valve, its backfire and its turbo, as the list of profiles beside it has them: at Race, as a turbo is alike at every upgrade here. The
    // owner's videos of an upgraded Supra (2026-12-23) have that valve: JDM's Street, small to large by the boost
    let config = audio.iter().find_map(|a| std::fs::read(inside(a, "Cars/ModularCarConfig.xml")?).ok()).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
    let bank = |name: &str, kind: &str| property(&xml, name).and_then(|p| profile(&config, &p, kind).map(|l| l[3].clone().or(l[2].clone()).or(l[0].clone())).unwrap_or(Some(p)));
    let (valve, backfire) = (bank("TurboBOV", crate::backfire::VALVES), bank("Backfire", crate::backfire::POPS));
    let turbine = xml.split('<').find(|t| t.starts_with("Channel ") && attribute(t, "Name") == Some("Turbo")).and_then(|t| attribute(t, "Profile"));
    let turbine = turbine.and_then(|p| profile(&config, p, TURBINES)).and_then(|l| l[3].clone().or(l[2].clone()).or(l[0].clone())).map(|n| n.trim_end_matches("_Tbo").to_owned());
    let scale = xml.split('<').find(|t| t.starts_with("Parameter ") && attribute(t, "Name") == Some("RPMScalar")).and_then(|t| attribute(t, "Stock")?.parse::<f32>().ok()).filter(|v| (0.5..=1.5).contains(v));
    // the exhaust at each of Forza's upgrades, for the game's (when it changes at all): a level Forza leaves empty sounds
    // as the one below it
    let mut levels = upgrades(&xml).remove("Exhaust").unwrap_or_default();
    // an engine with a turbo doesn't get the exhaust of one without: sound mods name such at Stock for what their mix makes of it in Forza,
    // and here it is a V8's beat with no turbo to be heard (the owner's Silvia, 2026-12-23: I4NM_Asian_Street_8, eight pulses a cycle)
    if named.get("Engine").is_some_and(|e| has_turbo(e)) {
        // Forza's own at that upgrade first
        let stem = list.as_ref().and_then(|l| l.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let own = sounds_of(&media, None, true).iter().find_map(|a| std::fs::read(inside(a, &format!("ModularCars/{stem}"))?).ok());
        let own = own.map(|t| upgrades(&String::from_utf8_lossy(&t)).remove("Exhaust").unwrap_or_default()).unwrap_or_default();
        let next = |from: usize, l: &[Option<String>; 4]| own[from].iter().chain(l[from..].iter().flatten()).chain(l[..from].iter().rev().flatten()).find(|n| has_turbo(n)).cloned();
        for i in 0..levels.len() {
            if levels[i].as_ref().is_some_and(|n| !has_turbo(n)) {
                levels[i] = next(i, &levels).or(levels[i].take());
            }
        }
    }
    let mut last: Option<String> = None;
    let levels: Vec<Value> = LEVELS
        .iter()
        .zip(levels)
        .map(|(level, n)| {
            last = n.or(last.take());
            json!({ "level": level, "name": last, "file": last.as_ref().and_then(|n| packs.get(&n.to_ascii_lowercase()).map(|f| &f.1)) })
        })
        .collect();
    let differ = levels.iter().map(|l| &l["name"]).collect::<HashSet<_>>().len() > 1;
    let mut packs: Vec<Value> = packs.values().map(|(n, f)| json!({ "name": n, "file": f })).collect();
    // a GTA V car's own come first, then those of the folder the user chose
    let own = beside.map(gtav_sound::packs).unwrap_or_default();
    let (engine, exhaust) = match own.first() {
        Some((n, f)) => { let it = json!({ "name": n, "file": f }); (Some(it.clone()), Some(it)) }
        None => (engine, exhaust),
    };
    for (n, f) in own.into_iter().chain(chosen.map(gtav_sound::packs).unwrap_or_default()) {
        packs.push(json!({ "name": n, "file": f, "gtaV": true }));
    }
    Ok(json!({ "engine": engine, "exhaust": exhaust, "exhaustLevels": differ.then_some(levels), "packs": packs, "intake": intake, "scale": scale, "valve": valve, "turbo": turbine, "backfire": backfire, "folder": audio.first() }))
}

/// What the packs of Forza's turbos are called before their kind: `Turbo_Turbine_SportsCar_Tbo.zip`.
const TURBINES: &str = "Turbo_Turbine_";

/// The kinds of turbo there are beside the game's cars `cars`; or the whistle of `kind` at full speed, as a sound that goes round and round.
pub fn turbines(cars: &Path, chosen: Option<&Path>, original: bool, kind: Option<&str>, out: Option<&Path>) -> Result<Value> {
    let media = media(&cars.join("any.zip"), Some(cars)).into_iter().map(Path::to_path_buf).collect::<Vec<_>>();
    let media: Vec<&Path> = media.iter().map(PathBuf::as_path).collect();
    let mut all: BTreeMap<String, PathBuf> = BTreeMap::new();
    for folder in folders(&media, chosen, original) {
        for f in std::fs::read_dir(&folder)?.flatten().map(|e| e.path()) {
            let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
            if let Some(k) = name.strip_prefix(TURBINES).and_then(|n| n.strip_suffix("_Tbo.zip")) {
                all.entry(k.to_owned()).or_insert(f);
            }
        }
    }
    let (Some(kind), Some(out)) = (kind, out) else { return Ok(json!({ "turbos": all.keys().collect::<Vec<_>>() })) };
    let file = all.get(kind).with_context(|| format!("Forza has no turbo named {kind}"))?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(file)?))?;
    // Acc_07_Acc_24706_ADPCM.wav: under load, at so many turns a minute
    let speed = |n: &str| n.strip_prefix("Acc_").and_then(|r| r.split('_').nth(2)).and_then(|v| v.parse::<f32>().ok());
    let (name, rpm) = z.file_names().filter_map(|n| Some((n.to_owned(), speed(n)?))).max_by(|a, b| a.1.total_cmp(&b.1)).with_context(|| format!("{} has no turbo in it", file.display()))?;
    let x = Sound::of_wav(&read(&mut z, &name)?)?.to(1, 48_000, 0.0, None)?;
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(out, audio_file::wav(&x, 1, 48_000))?;
    Ok(json!({ "file": out, "rpm": rpm }))
}

fn number(v: &Value) -> usize {
    v.as_u64().unwrap_or(0) as usize
}

/// The engine recordings of an object, by the part they play.
pub fn ramps<'a>(index: &'a Value, object: &str) -> Vec<(u8, &'a Value)> {
    let rows = index["objects"][object].as_array().into_iter().flatten().map(|r| &index["recordings"][number(r)]);
    rows.filter(|r| !r["rpmFrom"].is_null()).filter_map(|r| Some((r["role"].as_u64()? as u8, r))).filter(|r| usize::from(r.0) < ROLES.len()).collect()
}

/// Whether an engine has the game's three exhaust upgrades (`level` 1 to 3 in the index) for accel, decel and idle.
fn upgradable(index: &Value, object: &str) -> bool {
    let has: HashSet<(u8, u64)> = ramps(index, object).iter().filter_map(|(role, r)| Some((*role, r["level"].as_u64()?))).collect();
    [1u8, 3, 5].iter().all(|role| (1..=3).all(|l| has.contains(&(*role, l))))
}

/// How Forza plays a car's engine besides its two packs.
#[derive(Default)]
pub struct How {
    /// The pack of its intake: where most of a turbo is heard.
    pub intake: Option<PathBuf>,
    /// Which of a pack's speeds is heard at a speed of the engine (`RPMScalar`: 0.9 is a deeper engine).
    pub scale: Option<f32>,
    /// The sound of its turbo's blow-off valve.
    pub valve: Option<PathBuf>,
    /// How big its cams are: 0 as it comes, to 1 (`Cams`).
    pub cams: f32,
    /// Where the texts are that say how loud a pack is, the first that has one goes.
    folders: Vec<PathBuf>,
}

impl How {
    pub fn new(intake: Option<PathBuf>, scale: Option<f32>, valve: Option<PathBuf>, chosen: Option<&Path>, cars: Option<&Path>, original: bool) -> Self {
        let media: Vec<&Path> = cars.and_then(Path::parent).into_iter().collect();
        Self { intake, valve, cams: 0.0, scale: scale.filter(|s| (0.5..=1.5).contains(s)), folders: sounds_of(&media, chosen, original).iter().filter_map(|a| inside(a, "EngineSynth")).collect() }
    }
}

/// Whose engine takes the recordings.
enum Host {
    /// The donor's own.
    Own,
    /// Another car's, which gets the donor's in turn.
    Car(String),
    /// An engine no car has (`sounds::spare_engines`): its group, as other mods name it in `taken`.
    Spare(String),
}

/// Car sounds that no vehicle of the game names (0x120E5836 of its vehicleinfo; five of the 260 cars' sounds, these three with an
/// engine and what else a car has). A new car takes one, so that its donor keeps its own. Seen in the game (2026-12-22): 632797ff.
const VOICES: [&str; 3] = ["632797ff", "fb7576cb", "5deaa6b8"];
/// How `taken` names one that another mod uses.
const VOICE: &str = "voice:";

/// Whose engine takes the recordings: the donor's own when no other car has any of it, else a spare one that no car has,
/// else one that a single car has. `levels`: one with the exhaust's upgrades first (16 of the 19 engines a single car has,
/// those of the fewest recordings have none, as have all spares but one group). `taken`: cars and spare groups other mods use.
/// `apart`: the donor is to stay as it is. Returns that and the engine's hash.
fn host(index: &Value, donor: &str, taken: &HashSet<String>, levels: bool, apart: bool) -> Result<(Host, String)> {
    let cars = index["cars"].as_array().context("the list of sounds")?;
    let engine = |c: &Value| c["slots"]["engine"].as_str().map(str::to_owned);
    let mut users: BTreeMap<usize, HashSet<&str>> = BTreeMap::new();
    for (o, rows) in index["objects"].as_object().context("the list of sounds")? {
        for r in rows.as_array().into_iter().flatten() {
            users.entry(number(r)).or_default().insert(o);
        }
    }
    let mut owners: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for c in cars {
        if let Some(e) = engine(c) {
            owners.entry(e).or_default().push(c["hash"].as_str().unwrap_or_default().to_owned());
        }
    }
    let own = cars.iter().find(|c| c["hash"] == donor).and_then(engine).context("the game car has no engine sound that can be changed")?;
    let alone = |object: &str| {
        let rows = index["objects"][object].as_array().map(|r| r.iter().map(number).collect::<Vec<_>>()).unwrap_or_default();
        let ramp = |r: &usize| !index["recordings"][*r]["rpmFrom"].is_null();
        let roles: HashSet<u8> = ramps(index, object).iter().map(|r| r.0).collect();
        owners.get(object).is_some_and(|o| o.len() == 1)
            && roles.len() == ROLES.len()
            && rows.iter().filter(|r| ramp(r)).all(|r| users[r].len() == 1 && index["recordings"][*r]["canReplace"] == true)
    };
    if !apart && alone(&own) && (!levels || upgradable(index, &own)) {
        return Ok((Host::Own, own));
    }
    let not: HashSet<String> = NO_HOSTS.iter().map(|n| format!("{:08x}", joaat(n))).collect();
    let cars = owners
        .iter()
        .filter(|(object, cars)| alone(object) && !not.contains(&cars[0]) && !taken.contains(&cars[0]) && !(apart && cars[0] == donor))
        .map(|(object, cars)| (Host::Car(cars[0].clone()), object.clone()));
    let spare = |object: &str| {
        let roles: HashSet<u8> = ramps(index, object).iter().map(|r| r.0).collect();
        roles.len() == ROLES.len() && ramps(index, object).iter().all(|r| r.1["canReplace"] == true)
    };
    let spares = index["spares"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| Some((format!("{}{}", sounds::SPARE, s["group"].as_str()?), s["object"].as_str()?.to_owned())))
        .filter(|(group, object)| !taken.contains(group) && spare(object))
        .map(|(group, object)| (Host::Spare(group), object));
    spares
        .chain(cars)
        .min_by_key(|(host, object)| (levels && !upgradable(index, object), matches!(host, Host::Car(_)), ramps(index, object).len(), object.clone()))
        .context("every engine that only one car has is taken by other mods. Remove one of them, or keep the game car's own sound")
}

/// The changes to the game's sounds (as the Sound Editor has them) that give `donor` the engine of a car of Forza. `out`
/// gets the sound files. `taken`: cars whose engines other mods use. `levels`: the exhaust at Forza's Stock, Street, Sport
/// and Race, for the game's stock exhaust and its three upgrades (then `exhaust` is only what a level without one gets).
/// `new_car`: for a car made of `donor`, which gets a car's sound of its own while there is one (`voice`).
#[allow(clippy::too_many_arguments)]
pub fn plan(game: &Path, names: Option<PathBuf>, index: &Path, donor: &str, engine: Option<&Path>, exhaust: Option<&Path>, levels: &[Option<&Path>], how: &How, taken: &HashSet<String>, new_car: bool, out: &Path) -> Result<Value> {
    let exhaust = levels.first().copied().flatten().or(exhaust);
    ensure!(engine.is_some() || exhaust.is_some(), "no engine sound was chosen");
    let upgrades: Vec<&Path> = levels.iter().skip(1).take(3).map(|l| l.or(exhaust)).collect::<Option<Vec<_>>>().unwrap_or_default();
    let upgrades = if upgrades.len() == 3 && upgrades.iter().any(|u| Some(*u) != exhaust) { upgrades } else { Vec::new() };
    let index = sounds::index(game, names.clone(), index)?;
    let donor = format!("{:08x}", joaat(&donor.to_ascii_lowercase()));
    let voice = if new_car { voice(&index, taken) } else { None };
    let (host, object) = host(&index, &donor, taken, !upgrades.is_empty(), voice.is_some())?;
    let moved = !matches!(host, Host::Own);
    std::fs::create_dir_all(out)?;
    let mut list: Vec<Value> = Vec::new();
    let put = |name: &str, data: &[u8]| -> Result<PathBuf> {
        let to = out.join(name);
        std::fs::write(&to, data).with_context(|| format!("writing {}", to.display()))?;
        Ok(to)
    };
    // the sound for each part that an engine's recordings play (and level of the exhaust's upgrades, 0: stock), with the
    // speed of one that stays at it
    let mut new: BTreeMap<(u8, u64), (PathBuf, String, Option<f32>)> = BTreeMap::new();
    let parts = [(0u8, 0u64, engine), (1, 0, exhaust)].into_iter().chain(upgrades.iter().enumerate().map(|(i, p)| (1u8, i as u64 + 1, Some(*p))));
    let mut read: BTreeMap<(PathBuf, u8), BTreeMap<u8, (PathBuf, String, Option<f32>)>> = BTreeMap::new();
    let faster = 1.0 / how.scale.unwrap_or(1.0);
    // how loud each part is in Forza, on the throttle: the engine (with its intake) and its exhaust go as far from the game's balance
    let mut loud: BTreeMap<(u8, u64), f32> = BTreeMap::new();
    let mut strengths: BTreeMap<(PathBuf, u8), f32> = BTreeMap::new();
    // and how much quieter each gets off it than the game's do
    let mut coasts: BTreeMap<(u8, u64), f32> = BTreeMap::new();
    let mut coasting: BTreeMap<(PathBuf, u8), f32> = BTreeMap::new();
    for (first, level, pack) in parts {
        let Some(path) = pack else { continue };
        // one of GTA V has both the engine and the exhaust
        let key = (path.to_path_buf(), first);
        if !read.contains_key(&key) {
            let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            eprintln!("{}", json!({ "status": format!("Reading {title}...") }));
            let mut p = Recorded::open(path, first == 1)?;
            let forza = matches!(p, Recorded::Forza(_));
            let volume = if forza { Loud::find(path, &how.folders) } else { Loud::default() };
            let mut intake = match how.intake.as_deref().filter(|_| first == 0 && forza) {
                Some(i) => Some((Pack::open(i)?, Loud::find(i, &how.folders))),
                None => None,
            };
            let mut got = BTreeMap::new();
            let n = read.len();
            let idling = p.idle().with_context(|| title.clone())?;
            let cams = Cams { much: how.cams.clamp(0.0, 1.0) };
            for (role, throttle) in [(first, "acc"), (first + 2, "dec")] {
                if let Some(mut d) = p.sweep(throttle).with_context(|| title.clone())? {
                    let on = throttle == "acc";
                    d.shape(|rpm| volume.at(on, rpm));
                    if let Some((pack, volume)) = &mut intake
                        && let Some(mut i) = pack.sweep(throttle)?
                    {
                        i.shape(|rpm| volume.at(on, rpm));
                        d.put_on(&i);
                    }
                    if cams.much > 0.0 {
                        cams.sweep(&mut d, idling.as_ref().map_or(800.0, |i| i.1));
                    }
                    if on {
                        strengths.insert(key.clone(), strength(&d.x));
                    } else if let Some(s) = strengths.get(&key).copied().filter(|s| *s > 1e-6) {
                        // in the exhaust too: from behind the car, where the player is, little else of it is heard
                        if let Some(f) = how.valve.as_deref().filter(|_| forza) {
                            d.blow(&Sound::read(f)?.to(1, RATE, 0.0, None)?, s * BLOW);
                        }
                        if forza {
                            coasting.insert(key.clone(), (20.0 * (strength(&d.x) / s).max(1e-6).log10() + GAME_COAST).clamp(-COAST, 0.0));
                        }
                    }
                    // room for what is louder than before: the loudness is set when it goes into the game's place
                    let top = d.x.iter().fold(0f32, |a, b| a.max(b.abs()));
                    if top > 0.95 {
                        d.x.iter_mut().for_each(|v| *v *= 0.95 / top);
                    }
                    got.insert(role, (put(&format!("{}-{n}.wav", ROLES[usize::from(role)]), &d.file(faster))?, format!("{title} {throttle}"), None));
                }
            }
            if let Some((mut d, rpm)) = idling {
                if cams.much > 0.0 {
                    d = cams.idle(&d, rpm);
                    let top = d.iter().fold(0f32, |a, b| a.max(b.abs()));
                    if top > 0.95 {
                        d.iter_mut().for_each(|v| *v *= 0.95 / top);
                    }
                }
                let role = first + 4;
                got.insert(role, (put(&format!("{}-{n}.wav", ROLES[usize::from(role)]), &audio_file::wav(&d, 1, RATE))?, format!("{title} idle"), Some(rpm * faster)));
            }
            read.insert(key.clone(), got);
        }
        for (role, made) in &read[&key] {
            new.insert((*role, level), made.clone());
        }
        if let Some(s) = strengths.get(&key) {
            loud.insert((first, level), *s);
        }
        if let Some(c) = coasting.get(&key) {
            coasts.insert((first, level), *c);
        }
    }
    ensure!(!new.is_empty(), "there is no engine in the pack");
    let own = index["cars"].as_array().and_then(|c| c.iter().find(|c| c["hash"] == donor.as_str())).and_then(|c| c["slots"]["engine"].as_str()).context("the game car has no engine")?;
    let mine = ramps(&index, own);
    let audio = if moved { Some(sounds::Audio::open(game, names)?) } else { None };
    let mut copied: BTreeMap<(String, String), PathBuf> = BTreeMap::new();
    // what isn't Forza's is the donor's, not the host's
    let mut copy = |r: &Value| -> Result<PathBuf> {
        let (bank, id) = (r["bank"].as_str().unwrap_or_default(), r["id"].as_str().unwrap_or_default());
        let key = (bank.to_owned(), id.to_owned());
        if let Some(f) = copied.get(&key) {
            return Ok(f.clone());
        }
        let to = out.join(format!("{}-{id}.wav", bank.replace('/', "-")));
        sounds::put(&audio.as_ref().context("the game's sounds")?.bank(bank)?, u32::from_str_radix(id, 16)?, &to)?;
        copied.insert(key, to.clone());
        Ok(to)
    };
    let mut nth = [0usize; ROLES.len()];
    for (role, r) in ramps(&index, &object) {
        let level = r["level"].as_u64().unwrap_or(0);
        // half of what the exhaust is over the engine in Forza goes to it, half off the engine
        let gain = {
            let exhaust = loud.get(&(1, if role % 2 == 1 { level } else { 0 })).or_else(|| loud.get(&(1, 0)));
            let apart = exhaust.zip(loud.get(&(0, 0))).map_or(0.0, |(x, e)| (20.0 * (x / e.max(1e-6)).max(1e-6).log10()).clamp(-APART, APART));
            let coast = if role / 2 == 1 { coasts.get(&(role % 2, if role % 2 == 1 { level } else { 0 })).or_else(|| coasts.get(&(role % 2, 0))).copied().unwrap_or(0.0) } else { 0.0 };
            coast + if role % 2 == 1 { apart / 2.0 } else { -apart / 2.0 }
        };
        let change = |file: &Path, title: &str, rpm: Option<f32>| json!({ "bank": r["bank"], "id": r["id"], "file": file, "title": title, "rpmFrom": rpm, "rpmTo": rpm, "gain": (gain * 10.0).round() / 10.0 });
        if let Some((file, title, rpm)) = new.get(&(role, level)).or_else(|| new.get(&(role, 0))) {
            list.push(change(file, title, *rpm));
        } else if moved {
            let of: Vec<&Value> = mine.iter().filter(|m| m.0 == role).map(|m| m.1).collect();
            ensure!(!of.is_empty(), "the game car's engine has no {}", ROLES[usize::from(role)]);
            let from = of[nth[usize::from(role)] % of.len()];
            nth[usize::from(role)] += 1;
            let mut own = change(&copy(from)?, &format!("the game car's own {}", ROLES[usize::from(role)]), None);
            own["gain"] = json!(0.0);
            list.push(own);
        }
    }
    // starting and stopping too
    if moved {
        let game_audio = audio.as_ref().context("the game's sounds")?;
        let mine = shots(&index, own, |r| centre(game_audio, r))?;
        for (stops, r) in shots(&index, &object, |r| centre(game_audio, r))? {
            if let Some((_, from)) = mine.iter().find(|m| m.0 == stops) {
                let what = if stops { "stopping" } else { "starting" };
                list.push(json!({ "bank": r["bank"], "id": r["id"], "file": copy(from)?, "title": format!("the game car's own {what}") }));
            }
        }
    }
    let who = voice.as_deref().unwrap_or(&donor);
    let mut swaps = match &host {
        Host::Own => vec![],
        Host::Car(host) => vec![json!({ "car": who, "slot": "engine", "from": host }), json!({ "car": host, "slot": "engine", "from": donor })],
        Host::Spare(_) => vec![json!({ "car": who, "slot": "engine", "from": format!("{}{object}", sounds::SPARE) })],
    };
    // the rest of a new car's sound is its donor's
    if let Some(v) = &voice {
        let slots = |hash: &str| index["cars"].as_array().into_iter().flatten().find(|c| c["hash"] == hash).and_then(|c| c["slots"].as_object().cloned()).unwrap_or_default();
        let have = slots(v);
        swaps.extend(slots(&donor).keys().filter(|s| *s != "engine" && have.contains_key(*s)).map(|s| json!({ "car": v, "slot": s, "from": donor })));
    }
    let shared: Vec<&str> = index["cars"].as_array().into_iter().flatten().filter(|c| c["hash"] != donor.as_str() && c["slots"]["engine"] == own).filter_map(|c| c["hash"].as_str()).collect();
    let parts: std::collections::BTreeSet<&str> = new.keys().map(|r| ROLES[usize::from(r.0)]).collect();
    let (spare, host) = match host {
        Host::Spare(group) => (Some(group), None),
        Host::Car(car) => (None, Some(car)),
        Host::Own => (None, None),
    };
    Ok(json!({ "swaps": swaps, "sounds": list, "host": host, "spare": spare, "voice": voice, "shared": shared, "parts": parts, "levels": !upgrades.is_empty() && upgradable(&index, &object) }))
}

/// The car's sound that a new car takes: one no vehicle names and no other mod uses.
fn voice(index: &Value, taken: &HashSet<String>) -> Option<String> {
    let cars = index["cars"].as_array()?;
    VOICES
        .iter()
        .find(|v| !taken.contains(&format!("{VOICE}{v}")) && cars.iter().any(|c| c["hash"] == **v && c["slots"]["engine"].is_string()))
        .map(|v| (*v).to_owned())
}

/// Where the middle of a recording's loudness is, 0 to 1.
fn centre(audio: &sounds::Audio, r: &Value) -> Result<f32> {
    let bank = audio.bank(r["bank"].as_str().unwrap_or_default())?;
    let (_, x) = bank.decode(u32::from_str_radix(r["id"].as_str().unwrap_or_default(), 16)?)?;
    let (mut sum, mut all) = (0f64, 1e-9f64);
    for (i, v) in x.iter().enumerate() {
        let e = f64::from(v * v);
        sum += e * i as f64;
        all += e;
    }
    Ok((sum / all / x.len().max(1) as f64) as f32)
}

/// The engine starting (false) and stopping (true): the two short recordings that only this engine has. Some have no name
/// that is known: an engine that stops dies away, so its loudness lies further to the front.
fn shots<'a>(index: &'a Value, object: &str, centre: impl Fn(&Value) -> Result<f32>) -> Result<Vec<(bool, &'a Value)>> {
    let banks: HashSet<&str> = ramps(index, object).iter().filter_map(|r| r.1["bank"].as_str()).collect();
    let rows = index["objects"][object].as_array().into_iter().flatten().map(|r| &index["recordings"][number(r)]);
    let all: Vec<&Value> = rows.filter(|r| r["rpmFrom"].is_null() && r["canReplace"] == true && r["looped"] != true && r["bank"].as_str().is_some_and(|b| banks.contains(b))).collect();
    let named: Vec<(bool, &Value)> = all.iter().filter_map(|r| r["name"].as_str().map(|n| (n.starts_with("shut"), *r)).filter(|_| r["role"].is_null())).collect();
    if !named.is_empty() {
        return Ok(named);
    }
    let [a, b] = all[..] else { return Ok(Vec::new()) };
    let first = centre(a)? < centre(b)?;
    Ok(vec![(first, a), (!first, b)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_car_names_its_packs() {
        let xml = r#"<GranularEngine><Parameter Name="RPMScalar" Stock="0.95"/><Channel Name="Engine" Stock="G_A_Eng" Street="G_B_Eng" /><Channel Name="InternalL" /><Channel Name="Exhaust" Stock="G_A_Exh"/></GranularEngine>"#;
        let c = channels(xml);
        assert_eq!(c.len(), 2);
        assert_eq!((c["Engine"].as_str(), c["Exhaust"].as_str()), ("G_A_Eng", "G_A_Exh"));
    }

    #[test]
    fn the_exhaust_is_its_most_upgraded() {
        let xml = r#"<Channel Name="Engine" Stock="E" Street="E" Sport="E" Race="E"/><Channel Name="Exhaust" Stock="S" Street="S" Sport="P" Race="R"/><Channel Name="Intake" Stock="I" Race=""/>"#;
        let c = channels(xml);
        assert_eq!((c["Engine"].as_str(), c["Exhaust"].as_str(), c["Intake"].as_str()), ("E", "R", "I"));
        let u = upgrades(xml);
        assert_eq!(u["Exhaust"], [Some("S".to_owned()), Some("S".to_owned()), Some("P".to_owned()), Some("R".to_owned())]);
        assert_eq!(channels(r#"<Channel Name="Exhaust" Stock="S" Street="" Sport="P" Race=""/>"#)["Exhaust"], "P");
    }

    #[test]
    fn a_turbo_is_in_the_name() {
        assert!(["G_I4TC_Asian_Sport_1_Eng", "G_V6TTM_Euro_1_Exh", "G_R2TC_A_Eng"].iter().all(|n| has_turbo(n)));
        assert!(!["G_I4NM_Asian_Street_8_Exh", "G_V8SCM_Euro_1_Exh", "Turbo_Turbine", ""].iter().any(|n| has_turbo(n)));
    }

    #[test]
    fn a_pack_is_as_loud_as_its_text_says() {
        let l = Loud::of(
            r#"<Channel MaxRPM="8000" MasterVolume="0.5"><VolumeCurve InputType="Throttle"><Point Key="0" Value="0.4"/><Point Key="1" Value="1"/></VolumeCurve>
               <VolumeCurve InputType="NormEngineRPM"><Point Key="0" Value="1"/><Point Key="1" Value="2"/></VolumeCurve></Channel>"#,
        );
        assert!((l.at(true, 4000.0) - 0.75).abs() < 1e-5 && (l.at(false, 8000.0) - 0.4).abs() < 1e-5 && (l.at(true, 20_000.0) - 1.0).abs() < 1e-5);
        assert_eq!(Loud::default().at(true, 3000.0), 1.0);
    }

    #[test]
    fn cams_make_an_idle_uneven_and_leave_the_high_revs_alone() {
        // a V8 at 800: eight like pulses each round of 0.15 s
        let long = (RATE as f32 * 0.15) as usize;
        let pulse = |n: usize, long: usize| (-((n * 8 % long) as f32 / long as f32) * 5.0).exp() * 0.4 * if n % 2 == 0 { 1.0 } else { -0.6 };
        let x: Vec<f32> = (0..long * 10).map(|n| pulse(n, long)).collect();
        let firings = |x: &[f32], long: usize| -> Vec<f32> { x.chunks_exact(long / 8).map(strength).collect() };
        let spread = |v: &[f32]| v.iter().fold(0f32, |a, b| a.max(*b)) / v.iter().fold(f32::MAX, |a, b| a.min(*b)).max(1e-6);
        assert!(spread(&firings(&x, long)) < 1.2);
        assert_eq!(Cams { much: 0.0 }.idle(&x, 800.0), x);
        let y = Cams { much: 1.0 }.idle(&x, 800.0);
        assert!(spread(&firings(&y, long)) > 4.0, "{}", spread(&firings(&y, long)));
        assert!(y.iter().all(|v| v.is_finite()) && y.len() > x.len());
        assert!((strength(&y) / strength(&x) - 1.0).abs() < 0.35, "{}", strength(&y) / strength(&x));
        // it ends where it starts: no louder step there than within
        let step = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
        assert!((y[0] - y[y.len() - 1]).abs() <= step);
        // and on the throttle: at 6000 the same as before, just over the idle not
        let fast = RATE as usize / 50;
        let mut d = Turning { x: x[..long * 4].iter().copied().chain((0..fast * 4).map(|n| pulse(n, fast))).collect(), turns: (0..4).map(|i| ((i * long) as u32, 1.0 / 0.15)).chain((0..4).map(|i| ((4 * long + i * fast) as u32, 50.0))).collect() };
        let was = d.x.clone();
        Cams { much: 1.0 }.sweep(&mut d, 800.0);
        assert_eq!(d.x[4 * long..], was[4 * long..]);
        assert!(spread(&firings(&d.x[..long * 4], long)) > 3.0);
    }

    #[test]
    fn a_valve_blows_from_the_highest_speeds_down() {
        let turns: Vec<(u32, f32)> = (0..60).map(|i| (i * 500, 60.0 - i as f32)).collect();
        let mut d = Turning { x: vec![0.0; 30_000], turns };
        d.blow(&[0.2f32; 40_000], 0.1);
        let at = |i: usize| d.x[i * 500 + 250].abs();
        assert!((at(0) - 0.1).abs() < 0.01 && at(10) < at(0) && at(20) < at(10) && at(20) > 0.0);
        // nothing under the speed it ends at, and no clicks between the turns
        assert!(at(28) == 0.0 && d.x[500] == 0.0 && d.x[499] == 0.0);
    }

    #[test]
    fn an_intake_goes_on_where_the_engine_is_as_fast() {
        let part = |amount: f32| {
            let turns: Vec<(u32, f32)> = (0..30).map(|i| (i * 1000, 10.0 + i as f32)).collect();
            Turning { x: (0..30_000).map(|i| (i / 1000) as f32 * amount).collect(), turns }
        };
        let (mut engine, intake) = (part(0.0), part(0.01));
        engine.put_on(&intake);
        // the middle of each turn has what the other has at that speed
        assert!((1..28).all(|i| (engine.x[i * 1000 + 500] - i as f32 * 0.01).abs() < 0.002));
        let mut back = part(0.0);
        back.turns = (0..30).map(|i| (i * 1000, 39.0 - i as f32)).collect();
        back.put_on(&intake);
        assert!(back.x[1500] > back.x[27_500]);
    }

    /// Turns that get shorter, each with its number as its loudness.
    fn rising() -> (Vec<f32>, Vec<u32>) {
        let (mut x, mut starts) = (Vec::new(), vec![0]);
        for i in 0..40u32 {
            x.extend(std::iter::repeat_n(i as f32 / 100.0, (4000 - 60 * i) as usize));
            starts.push(x.len() as u32);
        }
        (x, starts)
    }

    #[test]
    fn an_engine_that_slows_down_is_turned_round() {
        let (x, starts) = rising();
        let (same, up) = in_order(&x, &starts, 48_000, true).unwrap();
        assert!(same.len() == x.len() && same.iter().zip(&x).all(|(a, b)| (a - b).abs() < 1e-6));
        assert!(up.windows(2).all(|w| w[0].1 < w[1].1));
        let (back, down) = in_order(&x, &starts, 48_000, false).unwrap();
        assert_eq!((back.len(), down.len()), (x.len(), 40));
        assert!(down.windows(2).all(|w| w[0].1 > w[1].1));
        // the fastest first, and each sounds as it did
        assert!((back[1000] - 0.39).abs() < 1e-6 && (back[back.len() - 1000]).abs() < 1e-6);
        assert!(in_order(&x[..9000], &starts, 48_000, true).is_err());
    }

    #[test]
    fn a_long_one_loses_turns_and_no_speeds() {
        let starts: Vec<u32> = (0..=2000).map(|i| i * 960).collect();
        let (y, turns) = in_order(&vec![0.1; 1_920_000], &starts, 48_000, true).unwrap();
        assert!((y.len() as f32 / 48_000.0 - LONGEST).abs() < 0.2 && turns.len() == y.len() / 960);
    }

    /// Research: what the steady loops of the turbines hold (VCS_FORZA, VCS_OUT).
    #[test]
    #[ignore = "needs Forza Horizon 6"]
    fn turbines() {
        let (Ok(forza), Ok(out)) = (std::env::var("VCS_FORZA"), std::env::var("VCS_OUT")) else { return };
        for f in std::fs::read_dir(PathBuf::from(forza).join("media/Audio/EngineSynth")).unwrap().flatten().map(|e| e.path()).filter(|f| f.to_string_lossy().ends_with("_Tbo.zip")) {
            let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(&f).unwrap())).unwrap();
            for n in z.file_names().filter(|n| n.starts_with("Acc_") || n.starts_with("Dec_")).map(str::to_owned).collect::<Vec<_>>() {
                let x = Sound::of_wav(&read(&mut z, &n).unwrap()).unwrap();
                let stem = f.file_stem().unwrap().to_string_lossy().replace("Turbo_Turbine_", "").replace("_Tbo", "");
                std::fs::write(Path::new(&out).join(format!("fz_{stem}_{}.wav", n.replace("_ADPCM.wav", ""))), audio_file::wav(&x.to(1, 48_000, 0.0, None).unwrap(), 1, 48_000)).unwrap();
            }
        }
    }

    /// Every pack of an install (VCS_FORZA: its folder) opens and gives its engine's sounds.
    #[test]
    #[ignore = "needs Forza Horizon 6"]
    fn every_pack_of_the_game_opens() {
        use rayon::prelude::*;
        let folder = PathBuf::from(std::env::var("VCS_FORZA").unwrap()).join("media/Audio/EngineSynth");
        let packs: Vec<PathBuf> = std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|e| e == "zip")).filter(|f| is_pack(f) && !f.file_name().is_some_and(|n| n.to_string_lossy().starts_with("Supercharger"))).collect();
        let try_it = |f: &PathBuf| -> Result<(bool, bool, bool)> {
            let mut p = Pack::open(f)?;
            Ok((p.sweep("acc")?.is_some(), p.sweep("dec")?.is_some(), p.idle()?.is_some()))
        };
        let all: Vec<_> = packs.par_iter().map(|f| (f, try_it(f))).collect();
        let bad: Vec<String> = all.iter().filter_map(|(f, r)| r.as_ref().err().map(|e| format!("{}: {e:#}", f.display()))).collect();
        let count = |pick: fn(&(bool, bool, bool)) -> bool| all.iter().filter_map(|a| a.1.as_ref().ok()).filter(|r| pick(r)).count();
        println!("{} packs: {} fail; acc {}, dec {}, idle {}", packs.len(), bad.len(), count(|r| r.0), count(|r| r.1), count(|r| r.2));
        bad.iter().take(20).for_each(|b| println!("{b}"));
        assert!(!packs.is_empty() && bad.is_empty());
    }

    #[test]
    fn packs_are_read_when_they_are_plain() {
        let dir = std::env::temp_dir().join(format!("vcs-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (x, starts) = rising();
        let path = dir.join("G_A_Exh.zip");
        let mut z = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
        let mut add = |n: &str, d: &[u8]| {
            z.start_file(n, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(d).unwrap();
        };
        let wav = audio_file::wav(&x, 1, 48_000);
        for t in ["Acc", "Dec"] {
            add(&format!("Exh_{t}.txt"), format!("ThrottleLevel,{t}\r\nGranular,{t}.DAT,{t}.wav\r\n").as_bytes());
            add(&format!("{t}.dat"), starts.iter().map(|s| format!("{s}\r\n")).collect::<String>().as_bytes());
            add(&format!("{t}.wav"), &wav);
        }
        add("Idle_Dec_900_ADPCM.wav", &wav);
        z.finish().unwrap();
        let mut p = Pack::open(&path).unwrap();
        let (up, down) = (p.sweep("acc").unwrap().unwrap(), p.sweep("dec").unwrap().unwrap());
        let (_, rpm) = p.idle().unwrap().unwrap();
        // what isn't locked the way Forza does it isn't read as if it were
        let mut d = std::fs::read(&path).unwrap();
        for i in 0..d.len() - 12 {
            if d[i..].starts_with(b"PK\x03\x04") {
                d[i + 8] = 22;
            } else if d[i..].starts_with(b"PK\x01\x02") {
                d[i + 10] = 22;
            }
        }
        std::fs::write(&path, d).unwrap();
        let wrong = Pack::open(&path).is_err() && is_pack(&path);
        let f = dir.join("a.wav");
        std::fs::write(&f, up.file(1.0)).unwrap();
        let (_, a) = audio_file::turns(&f).unwrap();
        std::fs::write(&f, down.file(1.0)).unwrap();
        let (_, b) = audio_file::turns(&f).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(a[0].1 < a[39].1 && b[0].1 > b[39].1);
        assert_eq!(rpm, 900.0);
        assert!(wrong);
    }

    #[test]
    fn an_engine_that_stops_dies_away() {
        let ramp = json!({ "bank": "b", "id": "1", "role": 0, "rpmFrom": 900.0, "canReplace": true });
        let shot = |id: &str, name: Option<&str>| json!({ "bank": "b", "id": id, "name": name, "canReplace": true });
        let other = json!({ "bank": "elsewhere", "id": "9", "canReplace": true });
        let index = |a: Value, b: Value| json!({ "objects": { "A": [0, 1, 2, 3] }, "recordings": [ramp, a, b, other] });
        let middle = |r: &Value| Ok(if r["id"] == "2" { 0.5 } else { 0.3 });
        let i = index(shot("2", None), shot("3", None));
        let found: Vec<(bool, &str)> = shots(&i, "A", middle).unwrap().iter().map(|s| (s.0, s.1["id"].as_str().unwrap())).collect();
        assert_eq!(found, [(false, "2"), (true, "3")]);
        let i = index(shot("2", Some("shut_down_01")), shot("3", Some("start_up_01")));
        let found: Vec<(bool, &str)> = shots(&i, "A", middle).unwrap().iter().map(|s| (s.0, s.1["id"].as_str().unwrap())).collect();
        assert_eq!(found, [(true, "2"), (false, "3")]);
    }

    #[test]
    fn an_engine_that_others_have_moves_to_one_that_is_alone() {
        let ramp = |role: u8| json!({ "bank": "b", "id": format!("{role}"), "role": role, "rpmFrom": 900.0, "canReplace": true });
        let recordings: Vec<Value> = (0..18).map(|i| ramp(i % 6)).collect();
        let cars = json!([{ "hash": "a", "slots": { "engine": "A" } }, { "hash": "b", "slots": { "engine": "B" } }, { "hash": "c", "slots": { "engine": "C" } }, { "hash": "d", "slots": { "engine": "D" } }]);
        // a and b share theirs
        let objects = json!({ "A": [0, 1, 2, 3, 4, 5], "B": [0, 1, 2, 3, 4, 5], "C": [6, 7, 8, 9, 10, 11], "D": [12, 13, 14, 15, 16, 17] });
        let index = json!({ "cars": cars, "objects": objects, "recordings": recordings });
        let who = |index: &Value, donor: &str, taken: &[&str]| {
            host(index, donor, &taken.iter().map(|t| (*t).to_owned()).collect(), false, false).map(|(h, o)| {
                let h = match h {
                    Host::Own => "own".to_owned(),
                    Host::Car(c) => c,
                    Host::Spare(g) => g,
                };
                (h, o)
            })
        };
        assert_eq!(who(&index, "a", &[]).unwrap(), ("c".to_owned(), "C".to_owned()));
        assert_eq!(who(&index, "a", &["c"]).unwrap().0, "d");
        assert_eq!(who(&index, "d", &[]).unwrap().0, "own");
        assert!(who(&index, "a", &["c", "d"]).is_err());
        // a spare engine comes before any car's; one of a group another mod has is taken
        let mut with = index.clone();
        with["objects"]["S"] = json!([12, 13, 14, 15, 16, 17]);
        with["spares"] = json!([{ "object": "S", "group": "S", "word": 7 }]);
        assert_eq!(who(&with, "a", &[]).unwrap(), (format!("{}S", sounds::SPARE), "S".to_owned()));
        assert_eq!(who(&with, "a", &[&format!("{}S", sounds::SPARE)]).unwrap().0, "c");
        // a new car leaves its donor's engine alone, own or not
        let (h, o) = host(&index, "d", &HashSet::new(), false, true).unwrap();
        assert!(matches!(h, Host::Car(c) if c == "c") && o == "C");
        // and has a car's sound that no other mod's new car has
        let voices = json!({ "cars": [{ "hash": VOICES[0], "slots": { "engine": "A" } }, { "hash": VOICES[2], "slots": { "engine": "A" } }] });
        let taken = |t: &[&str]| t.iter().map(|v| format!("{VOICE}{v}")).collect::<HashSet<_>>();
        assert_eq!(voice(&voices, &taken(&[])).as_deref(), Some(VOICES[0]));
        assert_eq!(voice(&voices, &taken(&[VOICES[0]])).as_deref(), Some(VOICES[2]));
        assert_eq!(voice(&voices, &taken(&[VOICES[0], VOICES[2]])), None);
    }
}
