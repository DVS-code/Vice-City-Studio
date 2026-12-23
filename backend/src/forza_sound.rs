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
    fn sweep(&mut self, throttle: &str) -> Result<Option<Vec<u8>>> {
        let Some(s) = self.sweeps.iter().find(|s| s.throttle == throttle) else { return Ok(None) };
        let (turns, sound) = (s.turns.clone(), s.sound.clone());
        let turns = read(&mut self.zip, &turns)?;
        let starts: Vec<u32> = String::from_utf8_lossy(&turns).split_ascii_whitespace().map(|w| w.parse().context("the list of turns isn't numbers")).collect::<Result<_>>()?;
        let x = Sound::of_wav(&read(&mut self.zip, &sound)?).with_context(|| sound.clone())?;
        Ok(Some(ready(&x, &starts, throttle)?))
    }

    /// The engine idling: the sound, and how fast.
    fn idle(&mut self) -> Result<Option<(Vec<u8>, f32)>> {
        for (rpm, name) in self.idle.clone() {
            let d = read(&mut self.zip, &name)?;
            let x = Sound::of_wav(&d).with_context(|| name.clone())?.to(1, RATE, 0.0, None)?;
            if x.len() as f32 > RATE as f32 * 0.6 {
                return Ok(Some((audio_file::wav(&x, 1, RATE), rpm)));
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

    fn sweep(&mut self, throttle: &str) -> Result<Option<Vec<u8>>> {
        match self {
            Recorded::Forza(p) => p.sweep(throttle),
            Recorded::GtaV(p) => p.sweep(throttle)?.map(|(x, starts)| ready(&x, &starts, throttle)).transpose(),
        }
    }

    fn idle(&mut self) -> Result<Option<(Vec<u8>, f32)>> {
        match self {
            Recorded::Forza(p) => p.idle(),
            Recorded::GtaV(p) => p.idle()?.map(|(x, rpm)| Ok((audio_file::wav(&x.to(1, RATE, 0.0, None)?, 1, RATE), rpm))).transpose(),
        }
    }
}

/// An engine going through its speeds, as a file for the game's place of that kind; `starts` are where its turns start.
fn ready(x: &Sound, starts: &[u32], throttle: &str) -> Result<Vec<u8>> {
    let (y, turns) = in_order(&x.to(1, x.rate, 0.0, None)?, starts, x.rate, throttle != "dec")?;
    let step = f64::from(x.rate) / f64::from(RATE);
    let turns: Vec<(u32, f32)> = turns.iter().map(|t| ((f64::from(t.0) / step).round() as u32, t.1)).collect();
    Ok(audio_file::engine_wav(&audio_file::resample(&y, step), RATE, &turns))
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

/// Where packs can be: the folder the user chose, the one that sound mods go into, and the game's own.
fn folders(media: &[&Path], chosen: Option<&Path>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = chosen.map(|c| ["", "enginesynth", "audio/enginesynth", "mediapc/audio/enginesynth"].iter().filter_map(|p| if p.is_empty() { Some(c.to_path_buf()) } else { inside(c, p) }).collect()).unwrap_or_default();
    out.extend(media.iter().filter_map(|m| inside(m.parent()?, "mediapc/audio/enginesynth")));
    out.extend(media.iter().filter_map(|m| inside(m, "Audio/EngineSynth")));
    out.retain(|f| f.is_dir());
    out
}

/// What a car is heard with and where that is, and every pack there is. `cars`: the folder of the game's cars; `beside`: the
/// folder with the sounds of a GTA V car.
pub fn look(car: &Path, chosen: Option<&Path>, cars: Option<&Path>, beside: Option<&Path>) -> Result<Value> {
    let media = media(car, cars);
    let of = |name: &str| media.iter().find_map(|m| inside(m, &format!("Audio/ModularCars/{name}-Engine.xml")));
    // a mod's zip can have any name; its scene has the car's
    let list = of(&car.file_stem().context("--car")?.to_string_lossy()).or_else(|| of(&crate::forza_parts::Car::open(car).ok()?.name));
    let xml = match &list {
        Some(f) => String::from_utf8_lossy(&std::fs::read(f)?).into_owned(),
        None => String::new(),
    };
    let named = channels(&xml);
    // of those with one name, the first folder's: a sound mod's goes before the game's
    let mut packs: BTreeMap<String, (String, PathBuf)> = BTreeMap::new();
    for folder in folders(&media, chosen) {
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
    // the exhaust at each of Forza's upgrades, for the game's (when it changes at all): a level Forza leaves empty sounds
    // as the one below it
    let levels = upgrades(&xml).remove("Exhaust").unwrap_or_default();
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
    Ok(json!({ "engine": engine, "exhaust": exhaust, "exhaustLevels": differ.then_some(levels), "packs": packs }))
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
pub fn plan(game: &Path, names: Option<PathBuf>, index: &Path, donor: &str, engine: Option<&Path>, exhaust: Option<&Path>, levels: &[Option<&Path>], taken: &HashSet<String>, new_car: bool, out: &Path) -> Result<Value> {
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
    for (first, level, pack) in parts {
        let Some(path) = pack else { continue };
        // one of GTA V has both the engine and the exhaust
        let key = (path.to_path_buf(), first);
        if !read.contains_key(&key) {
            let title = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            eprintln!("{}", json!({ "status": format!("Reading {title}...") }));
            let mut p = Recorded::open(path, first == 1)?;
            let mut got = BTreeMap::new();
            let n = read.len();
            for (role, throttle) in [(first, "acc"), (first + 2, "dec")] {
                if let Some(d) = p.sweep(throttle).with_context(|| title.clone())? {
                    got.insert(role, (put(&format!("{}-{n}.wav", ROLES[usize::from(role)]), &d)?, format!("{title} {throttle}"), None));
                }
            }
            if let Some((d, rpm)) = p.idle().with_context(|| title.clone())? {
                let role = first + 4;
                got.insert(role, (put(&format!("{}-{n}.wav", ROLES[usize::from(role)]), &d)?, format!("{title} idle"), Some(rpm)));
            }
            read.insert(key.clone(), got);
        }
        for (role, made) in &read[&key] {
            new.insert((*role, level), made.clone());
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
        let change = |file: &Path, title: &str, rpm: Option<f32>| json!({ "bank": r["bank"], "id": r["id"], "file": file, "title": title, "rpmFrom": rpm, "rpmTo": rpm });
        let level = r["level"].as_u64().unwrap_or(0);
        if let Some((file, title, rpm)) = new.get(&(role, level)).or_else(|| new.get(&(role, 0))) {
            list.push(change(file, title, *rpm));
        } else if moved {
            let of: Vec<&Value> = mine.iter().filter(|m| m.0 == role).map(|m| m.1).collect();
            ensure!(!of.is_empty(), "the game car's engine has no {}", ROLES[usize::from(role)]);
            let from = of[nth[usize::from(role)] % of.len()];
            nth[usize::from(role)] += 1;
            list.push(change(&copy(from)?, &format!("the game car's own {}", ROLES[usize::from(role)]), None));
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
        std::fs::write(&f, up).unwrap();
        let (_, a) = audio_file::turns(&f).unwrap();
        std::fs::write(&f, down).unwrap();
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
