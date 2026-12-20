//! The Sound Editor: which recordings each car is heard with, and other ones in their place.
//!
//! `audio.rpf/core.metadata.rpf` has the game's sounds as two files of objects: what things sound like
//! (`GAME_OBJECTS`), and the sounds themselves (`SOUNDS`), which end at recordings in banks. Both are: u32 schema, u32
//! length of the objects, the objects; two tables of text (u32 length each); u32 count of (hash, where the object is);
//! u32 count of (64-bit name, where); lists of places (u32 count, u32 each); the table of references (u32 count of (hash,
//! what kinds it can be)); one more list of places. An object names another one by its row in the table of references, and
//! the lists of places say where in the objects such rows are.
//!
//! A car is an object with its model's name, which leads to a collection: u32, u32 count, then (slot's name, row) each. So
//! a car sounds like another one in some way when its collection has the other's row there.
//!
//! An engine's sound leads to its recordings through groups, one for each part it plays (byte 5: `ROLES`).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};
use sixng_core::meta7a::joaat;

use crate::audio_file::{self, Sound};
use crate::bank::{Bank, Grain, Grains, OPUS, PLAIN, XMA2};
use crate::{grains, toc};

const ARCHIVE: &str = "audio.rpf";
const METADATA: &str = "core.metadata";
const GAME_OBJECTS: u64 = 0x1f59_393d_72ae_05bb;
const SOUNDS: u64 = 0xeea9_04ba_cae4_1bbe;
/// Archives of banks that cars are heard from.
const BANKS: [&str; 3] = ["core.vehicles.engines", "core.vehicles", "core.resident"];
/// The object that lists every car.
const CARS: u32 = 0xfe43_d92c;
const ENGINE_GROUP: u8 = 68;
/// What a slot has that makes no sound.
const NOTHING: u32 = 0x04d1_d670;
/// Grows when the index holds something else.
const VERSION: u32 = 2;

/// What a car's slots are for, as far as their names are known.
const SLOTS: [&str; 33] = [
    "engine", "horn", "siren", "alarm", "brakes", "doors", "wheels", "suspension", "collision", "damage", "transmission", "turbo", "supercharger", "wind", "rain",
    "water", "interior", "clatter", "windows", "lights", "wipers", "radio", "passby", "occlusion", "reflections", "fire", "explosion", "enginedamage", "enginecooling",
    "electricengine", "convertibleroof", "bicycledrivetrain", "reversewarning",
];

fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("the game's sound tables end too soon")?.try_into()?))
}

fn hex(v: u32) -> String {
    format!("{v:08x}")
}

fn unhex(s: &str) -> Result<u32> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).with_context(|| format!("{s} isn't an id"))
}

/// One of the two files of objects.
struct Objects {
    d: Vec<u8>,
    /// Hash → where the object starts and ends in the file.
    at: HashMap<u32, (usize, usize)>,
    /// (hash, kinds)
    references: Vec<(u32, u32)>,
    /// Where in the file rows of `references` are, in order.
    places: Vec<usize>,
    /// Where in the file recordings are named (bank, recording), in order. Only in `SOUNDS`.
    recordings: Vec<usize>,
}

fn other_layout() -> anyhow::Error {
    anyhow::anyhow!("the game's sound tables are laid out in another way")
}

impl Objects {
    fn new(d: Vec<u8>, sounds: bool) -> Result<Self> {
        let end = 8 + u32_at(&d, 4)? as usize;
        let mut p = end;
        for _ in 0..2 {
            p += 4 + u32_at(&d, p)? as usize;
        }
        let rows = |p: &mut usize, size: usize| -> Result<Vec<usize>> {
            let n = u32_at(&d, *p)? as usize;
            let from = *p + 4;
            *p = n.checked_mul(size).and_then(|b| b.checked_add(from)).filter(|e| *e <= d.len()).ok_or_else(other_layout)?;
            Ok((0..n).map(|i| from + i * size).collect())
        };
        let list = |p: &mut usize| -> Result<Vec<usize>> { rows(p, 4)?.into_iter().map(|o| Ok(u32_at(&d, o)? as usize)).collect() };
        let index = rows(&mut p, 8)?.into_iter().map(|o| Ok((u32_at(&d, o)?, 8 + u32_at(&d, o + 4)? as usize))).collect::<Result<Vec<_>>>()?;
        rows(&mut p, 12)?;
        let mut lists = (0..if sounds { 2 } else { 3 }).map(|_| list(&mut p)).collect::<Result<Vec<_>>>()?;
        let references = rows(&mut p, 8)?.into_iter().map(|o| Ok((u32_at(&d, o)?, u32_at(&d, o + 4)?))).collect::<Result<Vec<_>>>()?;
        let mut places = list(&mut p)?;
        ensure!(p == d.len(), other_layout());
        places.append(&mut lists.pop().unwrap());
        places.sort_unstable();
        let mut recordings = if sounds { lists.swap_remove(0) } else { Vec::new() };
        recordings.sort_unstable();
        ensure!(places.iter().chain(&recordings).all(|o| *o >= 8 && *o + 4 <= end), other_layout());
        let mut starts: Vec<usize> = index.iter().map(|i| i.1).collect();
        starts.push(end);
        starts.sort_unstable();
        starts.dedup();
        let at = index
            .into_iter()
            .map(|(h, o)| {
                let next = starts.get(starts.partition_point(|s| *s <= o)).copied().filter(|e| *e <= end);
                Ok((h, (o, next.ok_or_else(other_layout)?)))
            })
            .collect::<Result<_>>()?;
        Ok(Self { d, at, references, places, recordings })
    }

    fn within<'a>(&self, list: &'a [usize], object: u32) -> &'a [usize] {
        let (from, to) = self.at.get(&object).copied().unwrap_or((0, 0));
        &list[list.partition_point(|p| *p < from)..list.partition_point(|p| *p < to)]
    }

    /// What an object names: where in the file, its hash and what kinds it can be.
    fn named(&self, object: u32) -> impl Iterator<Item = (usize, u32, u32)> + '_ {
        self.within(&self.places, object).iter().filter_map(|p| {
            let (hash, kinds) = *self.references.get(u32_at(&self.d, *p).ok()? as usize)?;
            Some((*p, hash, kinds))
        })
    }

    /// The recordings an object names itself: bank and recording.
    fn plays(&self, object: u32) -> impl Iterator<Item = (u32, u32)> + '_ {
        self.within(&self.recordings, object).iter().filter_map(|p| Some((u32_at(&self.d, *p).ok()?, u32_at(&self.d, p + 4).ok()? & 0x1FFF_FFFF)))
    }

    fn cars(&self) -> Result<Vec<u32>> {
        let o = self.at.get(&CARS).context("the game's list of cars isn't where it was")?.0;
        (0..u32_at(&self.d, o + 4)? as usize).map(|i| u32_at(&self.d, o + 8 + 8 * i)).collect()
    }

    fn car(&self, car: u32) -> Result<Car> {
        let start = self.at.get(&car).context("the game has no sounds for this car")?.0;
        let collection = self.named(car).find(|n| n.0 == start + 12).context("the car's sounds are laid out in another way")?.1;
        let (o, end) = *self.at.get(&collection).context("the car's sounds are missing")?;
        let n = u32_at(&self.d, o + 4)? as usize;
        ensure!(o + 8 + 8 * n <= end, "the car's sounds are laid out in another way");
        let named: HashMap<usize, u32> = self.named(collection).map(|(p, hash, _)| (p, hash)).collect();
        let slots = (0..n)
            .filter_map(|i| {
                let p = o + 12 + 8 * i;
                Some((u32_at(&self.d, p - 4).ok()?, (p, *named.get(&p)?)))
            })
            .collect();
        Ok(Car { collection, slots })
    }
}

/// A car's slots: name → where its row is in the file, and the object it names.
struct Car {
    collection: u32,
    slots: BTreeMap<u32, (usize, u32)>,
}

struct Tables {
    objects: Objects,
    sounds: Objects,
}

/// What an engine's group of recordings is for; more than these: extras.
pub const ROLES: [&str; 6] = ["engine_accel", "exhaust_accel", "engine_decel", "exhaust_decel", "engine_idle", "exhaust_idle"];

impl Tables {
    /// Everything that a slot's object is heard with: (bank, recording) → the part it plays in an engine, if any.
    fn heard(&self, object: u32) -> BTreeMap<(u32, u32), Option<u8>> {
        let mut out = BTreeMap::new();
        let mut seen = HashSet::new();
        let mut todo: Vec<(u32, Option<u8>)> = self.objects.named(object).filter(|n| n.2 & 2 != 0).map(|n| (n.1, None)).collect();
        while let Some((sound, mut role)) = todo.pop() {
            if !seen.insert((sound, role)) {
                continue;
            }
            if let Some(r) = self.sounds.at.get(&sound).filter(|r| self.sounds.d[r.0] == ENGINE_GROUP) {
                role = self.sounds.d.get(r.0 + 5).copied();
            }
            for r in self.sounds.plays(sound) {
                let known = out.entry(r).or_insert(role);
                *known = known.or(role);
            }
            todo.extend(self.sounds.named(sound).filter(|n| n.2 & 2 != 0).map(|n| (n.1, role)));
        }
        out
    }
}

/// The archives of `audio.rpf` this needs.
pub struct Audio {
    reader: toc::Reader,
    archive: vicerpf_core::rpf::Archive,
}

impl Audio {
    pub fn open(game: &Path, names: Option<PathBuf>) -> Result<Self> {
        let reader = toc::Reader::new(game, names)?;
        let archive = reader.open(&game.join(ARCHIVE))?;
        Ok(Self { reader, archive })
    }

    fn inner(&self, name: &str) -> Result<vicerpf_core::rpf::Archive> {
        let e = self.archive.entries.iter().find(|e| self.reader.name(e) == Some(name));
        self.reader.nested(&self.archive, e.with_context(|| format!("{name} isn't in {ARCHIVE}, or the names of the game's files are missing"))?)
    }

    fn tables(&self) -> Result<Tables> {
        let metadata = self.inner(METADATA)?;
        let read = |name: u64| -> Result<Vec<u8>> {
            let e = metadata.entries.iter().find(|e| e.name == name).context("the game's sound tables aren't where they were")?;
            self.reader.read(&metadata, e)
        };
        Ok(Tables { objects: Objects::new(read(GAME_OBJECTS)?, false)?, sounds: Objects::new(read(SOUNDS)?, true)? })
    }

    /// The bank at `core.vehicles.engines/xls.awc`, as the index spells them.
    pub fn bank(&self, path: &str) -> Result<Bank> {
        let (archive, name) = path.split_once('/').context("a bank is archive/name")?;
        ensure!(BANKS.contains(&archive), "{archive} isn't an archive of car sounds");
        let inner = self.inner(&format!("sfx/{archive}"))?;
        let e = inner.entries.iter().find(|e| self.reader.shown(e) == name).with_context(|| format!("the bank {path} isn't in the game"))?;
        Bank::new(self.reader.read(&inner, e)?)
    }
}

fn status(text: &str) {
    eprintln!("{}", json!({ "status": text }));
}

/// The names recordings have in the banks, as far as they are known.
fn recording_names() -> HashMap<u32, String> {
    let mut out = HashMap::new();
    for name in ROLES.iter().copied().chain(["start_up", "shut_down", "startup", "shutdown"]) {
        for s in std::iter::once(name.to_owned()).chain((1..=12).map(|i| format!("{name}_{i:02}"))) {
            out.insert(joaat(&s) & 0x1FFF_FFFF, s);
        }
    }
    out
}

/// What cars are heard from in an archive where other things are too.
fn of_cars(archive: &str, name: &str) -> bool {
    archive != "core.resident" || ["vehicle", "horn", "veh_"].iter().any(|s| name.starts_with(s))
}

fn rpm(g: Option<&Grain>) -> Option<f32> {
    g.map(|g| (g.pitch * 120.0).round())
}

/// Every car's slots, what is heard in each, and the recordings. Made once for each version of the game's archive.
pub fn index(game: &Path, names: Option<PathBuf>, folder: &Path) -> Result<Value> {
    let meta = std::fs::metadata(game.join(ARCHIVE)).with_context(|| format!("{ARCHIVE} isn't in the game's folder"))?;
    let changed = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let key = format!("{VERSION}:{}:{changed}", meta.len());
    let cache = folder.join("sounds.json");
    if let Some(v) = std::fs::read(&cache).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).filter(|v| v["key"] == key.as_str()) {
        return Ok(v);
    }
    status("Reading which car sounds how...");
    let audio = Audio::open(game, names)?;
    let tables = audio.tables()?;

    // the banks, and which hash the sounds know each by
    let mut banks: Vec<(String, Bank)> = Vec::new();
    let mut by_hash: HashMap<u32, usize> = HashMap::new();
    for archive in BANKS {
        status(&format!("Reading the recordings in {archive}..."));
        let inner = audio.inner(&format!("sfx/{archive}"))?;
        for e in &inner.entries {
            let named = audio.reader.name(e).map(str::to_owned);
            if !of_cars(archive, named.as_deref().unwrap_or("")) {
                continue;
            }
            let Ok(bank) = audio.reader.read(&inner, e).and_then(Bank::new) else { continue };
            if let Some(n) = named {
                by_hash.insert(joaat(&format!("{archive}/{}", n.trim_end_matches(".awc"))), banks.len());
            }
            banks.push((format!("{archive}/{}", audio.reader.shown(e)), bank));
        }
    }
    status("Finding what each car is heard with...");
    // those whose names aren't known are known by their recordings
    let mut wanted: HashMap<u32, HashSet<u32>> = HashMap::new();
    for p in &tables.sounds.recordings {
        wanted.entry(u32_at(&tables.sounds.d, *p)?).or_default().insert(u32_at(&tables.sounds.d, p + 4)? & 0x1FFF_FFFF);
    }
    let has: Vec<HashSet<u32>> = banks.iter().map(|b| b.1.names().collect()).collect();
    let known: HashSet<usize> = by_hash.values().copied().collect();
    let guesses: Vec<(u32, usize)> = wanted
        .par_iter()
        .filter(|(c, _)| !by_hash.contains_key(c))
        .filter_map(|(c, list)| {
            let shared = |i: usize| list.iter().filter(|w| has[i].contains(w)).count();
            let (best, n) = (0..banks.len()).filter(|i| !known.contains(i)).map(|i| (i, shared(i))).max_by_key(|b| b.1)?;
            (n > 0 && n * 10 >= list.len() * 8).then_some((*c, best))
        })
        .collect();
    by_hash.extend(guesses);

    let mut cars = Vec::new();
    let mut objects: BTreeMap<u32, BTreeMap<(usize, u32), Option<u8>>> = BTreeMap::new();
    for hash in tables.objects.cars()? {
        let Ok(car) = tables.objects.car(hash) else { continue };
        let mut slots = serde_json::Map::new();
        for name in SLOTS {
            let Some((_, object)) = car.slots.get(&joaat(name)).filter(|s| s.1 != NOTHING) else { continue };
            let heard = objects.entry(*object).or_insert_with(|| {
                let all = tables.heard(*object).into_iter().filter_map(|((bank, id), role)| Some(((*by_hash.get(&bank)?, id), role)));
                all.filter(|((bank, id), _)| banks[*bank].1.head(*id).is_some()).collect()
            });
            if !heard.is_empty() {
                slots.insert(name.to_owned(), json!(hex(*object)));
            }
        }
        cars.push(json!({ "hash": hex(hash), "collection": hex(car.collection), "slots": slots }));
    }
    objects.retain(|_, v| !v.is_empty());

    let mut roles: BTreeMap<(usize, u32), Option<u8>> = BTreeMap::new();
    for (r, role) in objects.values().flatten() {
        let known = roles.entry(*r).or_insert(*role);
        *known = known.or(*role);
    }
    let place: HashMap<(usize, u32), usize> = roles.keys().enumerate().map(|(i, r)| (*r, i)).collect();
    let words = recording_names();
    let recordings = roles
        .iter()
        .map(|((bank, id), role)| {
            let (path, b) = &banks[*bank];
            let head = b.head(*id).unwrap();
            let turns = b.grains(*id)?.unwrap_or_default().grains;
            let part = role.and_then(|r| ROLES.get(usize::from(r))).map(|r| (*r).to_owned());
            Ok(json!({
                "bank": path,
                "id": hex(*id),
                "name": words.get(id).cloned().or(part),
                "role": role,
                "seconds": (head.seconds() * 1000.0).round() / 1000.0,
                "channels": head.channels,
                "looped": head.looped,
                "canReplace": matches!(head.codec, OPUS | PLAIN) || (head.codec == XMA2 && head.channels == 1),
                "rpmFrom": rpm(turns.first()),
                "rpmTo": rpm(turns.last()),
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    let objects: serde_json::Map<String, Value> = objects.iter().map(|(h, l)| (hex(*h), json!(l.keys().map(|r| place[r]).collect::<Vec<_>>()))).collect();
    let v = json!({ "key": key, "cars": cars, "objects": objects, "recordings": recordings });
    std::fs::create_dir_all(folder)?;
    std::fs::write(&cache, serde_json::to_vec(&v)?)?;
    Ok(v)
}

/// What takes the place of a recording.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    /// `core.vehicles.engines/xls.awc`, and the recording's id in it.
    bank: String,
    id: String,
    /// None: the game's own, louder or quieter.
    file: Option<PathBuf>,
    /// Decibels on top of being as loud as the game's own.
    #[serde(default)]
    gain: f32,
    /// The part of the file, in seconds.
    #[serde(default)]
    from: f64,
    to: Option<f64>,
    /// For a recording of an engine's speeds: those at the start and the end of the file. None: as the game's own.
    rpm_from: Option<f32>,
    rpm_to: Option<f32>,
    /// For the same when the file stays at one speed: which one.
    steady: Option<f32>,
}

#[derive(Deserialize)]
struct Swap {
    car: String,
    slot: String,
    /// The car whose sound it gets.
    from: String,
}

#[derive(Deserialize)]
pub struct Plan {
    #[serde(default)]
    swaps: Vec<Swap>,
    #[serde(default)]
    sounds: Vec<Change>,
}

fn loudness(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |a, b| a.max(b.abs()))
}

/// How near to the loudest there can be a sound goes.
const TOP: f32 = 0.98;

/// What takes the place of a recording: its samples, its turns, and if it could not be as loud as asked for.
struct Made {
    samples: Vec<f32>,
    grains: Option<Grains>,
    limited: bool,
}

impl Change {
    fn make(&self, bank: &Bank) -> Result<Made> {
        let id = unhex(&self.id)?;
        let (head, old) = bank.decode(id)?;
        let was = bank.grains(id)?;
        let mut by = 10f32.powf(self.gain / 20.0);
        let Some(file) = &self.file else {
            let room = (TOP / peak(&old).max(1e-6)).max(1.0);
            let limited = by > room;
            by = by.min(room);
            return Ok(scaled(old, was, by, limited));
        };
        let channels = usize::from(head.channels);
        let rate = if head.codec == XMA2 { crate::xma::RATE } else { head.rate };
        let mut x = Sound::read(file)?.to(channels, rate, self.from, self.to)?;
        let turns = match was {
            Some(was) if !was.grains.is_empty() => {
                ensure!(channels == 1, "an engine's recording in stereo");
                let own = grains::Speeds { from: was.grains[0].pitch, to: was.grains[was.grains.len() - 1].pitch };
                let turns = |rpm: f32| -> Result<f32> {
                    ensure!((200.0..=20_000.0).contains(&rpm), "an engine's speed has to be 200 to 20,000 rpm");
                    Ok(rpm / 120.0)
                };
                let said = (self.rpm_from, self.rpm_to, self.steady) == (None, None, None);
                Some(if let Some((rate, list)) = said.then(|| audio_file::turns(file)).flatten() {
                    // those that are left of the part that is taken, counted from where it starts
                    let by = f64::from(crate::xma::RATE) / f64::from(rate);
                    let start = self.from.max(0.0) * f64::from(crate::xma::RATE);
                    let list: Vec<(u32, f32)> = list.iter().filter_map(|t| Some((f64::from(t.0) * by - start, t.1)).filter(|t| t.0 >= 0.0)).map(|t| (t.0.round() as u32, t.1)).collect();
                    grains::known(&x, &list, &was)?
                } else if let Some(v) = self.steady {
                    let (y, g) = grains::sweep(&x, turns(v)?, own, old.len() as f32 / head.rate as f32, &was)?;
                    x = y;
                    g
                } else {
                    let speeds = grains::Speeds { from: self.rpm_from.map_or(Ok(own.from), turns)?, to: self.rpm_to.map_or(Ok(own.to), turns)? };
                    grains::find(&x, speeds, &was)?
                })
            }
            was => {
                smooth_ends(&mut x, channels, rate, head.looped);
                was
            }
        };
        let (had, has) = (loudness(&old), loudness(&x));
        ensure!(has > 1e-5, "the sound is silent");
        if had > 1e-5 {
            by *= had / has;
        }
        let room = TOP / peak(&x);
        Ok(scaled(x, turns, by.min(room), by > room * 1.06))
    }
}

fn scaled(mut samples: Vec<f32>, mut grains: Option<Grains>, by: f32, limited: bool) -> Made {
    samples.iter_mut().for_each(|v| *v *= by);
    for g in grains.iter_mut().flat_map(|g| &mut g.grains) {
        g.peak *= by;
        g.around *= by;
    }
    Made { samples, grains, limited }
}

/// No clicks where the sound was cut. One that goes round and round goes from its end into its start.
fn smooth_ends(x: &mut Vec<f32>, channels: usize, rate: u32, looped: bool) {
    let frames = x.len() / channels;
    let fade = (rate as usize / if looped { 20 } else { 500 }).min(frames / 4);
    let kept = frames - fade;
    for i in 0..fade {
        let k = i as f32 / fade as f32;
        for c in 0..channels {
            let (a, b) = (i * channels + c, (kept + i) * channels + c);
            if looped {
                x[a] = x[a] * k.sqrt() + x[b] * (1.0 - k).sqrt();
            } else {
                x[a] *= k;
                x[b] *= 1.0 - k;
            }
        }
    }
    if looped {
        x.truncate(kept * channels);
    }
}

/// How loud a sound is along the way, for a picture of it.
fn outline(x: &[f32], channels: usize) -> Vec<f64> {
    let frames = x.len() / channels;
    let parts = frames.min(400);
    (0..parts).map(|i| (f64::from(peak(&x[i * frames / parts * channels..(i + 1) * frames / parts * channels])) * 1000.0).round() / 1000.0).collect()
}

/// A recording of a bank as a sound file.
pub fn put(bank: &Bank, id: u32, out: &Path) -> Result<Value> {
    let (head, x) = bank.decode(id)?;
    let turns = bank.grains(id)?.unwrap_or_default().grains;
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    let file = if turns.is_empty() || head.channels != 1 {
        audio_file::wav(&x, u16::from(head.channels), head.rate)
    } else {
        // put in another place of its kind, it needs no turns found
        audio_file::engine_wav(&x, head.rate, &turns.iter().map(|g| (g.at, g.pitch)).collect::<Vec<_>>())
    };
    std::fs::write(out, file).with_context(|| format!("writing {}", out.display()))?;
    Ok(json!({
        "seconds": head.seconds(),
        "outline": outline(&x, usize::from(head.channels)),
        "turns": turns.len(),
        "rpmFrom": rpm(turns.first()),
        "rpmTo": rpm(turns.last()),
    }))
}

/// A recording of the game as a sound file.
pub fn wav(game: &Path, names: Option<PathBuf>, bank: &str, id: &str, out: &Path) -> Result<Value> {
    put(&Audio::open(game, names)?.bank(bank)?, unhex(id)?, out)
}

/// The recordings a car's engine is heard with, as sound files with their turns in `out`: one for each part it plays.
/// `folder`: the mod the car is in, whose sounds go before the game's.
pub fn engine(game: &Path, names: Option<PathBuf>, index_dir: &Path, car: &str, folder: Option<&Path>, out: &Path) -> Result<Value> {
    #[derive(Deserialize)]
    struct Kept {
        #[serde(default)]
        swaps: Vec<Swap>,
    }
    let index = index(game, names.clone(), index_dir)?;
    let own = hex(joaat(&car.to_ascii_lowercase()));
    let kept = folder.map(|f| f.join("sounds.json")).filter(|f| f.is_file());
    let swaps = match &kept {
        Some(f) => serde_json::from_slice::<Kept>(&std::fs::read(f)?).with_context(|| f.display().to_string())?.swaps,
        None => Vec::new(),
    };
    let heard = swaps.iter().find(|s| s.car == own && s.slot == "engine").map_or(own.as_str(), |s| s.from.as_str());
    let object = index["cars"].as_array().into_iter().flatten().find(|c| c["hash"] == heard).and_then(|c| c["slots"]["engine"].as_str());
    let mut best: BTreeMap<u8, &Value> = BTreeMap::new();
    let width = |r: &Value| (r["rpmTo"].as_f64().unwrap_or(0.0) - r["rpmFrom"].as_f64().unwrap_or(0.0)).abs();
    for (role, r) in object.map(|o| crate::forza_sound::ramps(&index, o)).unwrap_or_default() {
        let to = best.entry(role).or_insert(r);
        if width(r) > width(to) {
            *to = r;
        }
    }
    let audio = Audio::open(game, names)?;
    let mut banks: HashMap<String, (Bank, bool)> = HashMap::new();
    let mut parts = Vec::new();
    for (role, r) in best {
        let (path, id) = (r["bank"].as_str().unwrap_or_default(), r["id"].as_str().unwrap_or_default());
        if !banks.contains_key(path) {
            let changed = folder.zip(path.split_once('/')).map(|(f, (archive, name))| f.join(ARCHIVE).join("sfx").join(format!("{archive}.rpf")).join(name)).filter(|f| f.is_file());
            let bank = match &changed {
                Some(f) => Bank::new(std::fs::read(f)?).with_context(|| f.display().to_string())?,
                None => audio.bank(path)?,
            };
            banks.insert(path.to_owned(), (bank, changed.is_some()));
        }
        let (bank, changed) = &banks[path];
        let to = out.join(format!("{}.wav", ROLES[usize::from(role)]));
        put(bank, unhex(id)?, &to)?;
        parts.push(json!({ "role": ROLES[usize::from(role)], "file": to, "changed": changed }));
    }
    Ok(json!({ "parts": parts, "swapped": heard != own }))
}

/// What takes the place of a recording, as the game will have it: through the game's own form and back.
pub fn attempt(game: &Path, names: Option<PathBuf>, change: &Change, out: &Path) -> Result<Value> {
    let mut bank = Audio::open(game, names)?.bank(&change.bank)?;
    let id = unhex(&change.id)?;
    let made = change.make(&bank)?;
    bank.replace(id, &made.samples, made.grains.as_ref())?;
    let mut v = put(&bank, id, out)?;
    v["limited"] = json!(made.limited);
    Ok(v)
}

/// A sound file as it is: how long, and its outline.
pub fn look(file: &Path) -> Result<Value> {
    let x = Sound::read(file)?.to(1, 8000, 0.0, None)?;
    Ok(json!({ "seconds": x.len() as f64 / 8000.0, "outline": outline(&x, 1) }))
}

/// The mod's files: the changed table of which car sounds how, and the banks with other recordings.
pub fn build(game: &Path, names: Option<PathBuf>, plan: &Plan, out: &Path) -> Result<Value> {
    ensure!(!plan.swaps.is_empty() || !plan.sounds.is_empty(), "nothing was changed");
    let audio = Audio::open(game, names)?;
    let mut files = Vec::new();
    let mut missing: Vec<Value> = Vec::new();
    let mut write = |path: String, data: &[u8]| -> Result<()> {
        let to = out.join(path.split('/').collect::<PathBuf>());
        std::fs::create_dir_all(to.parent().unwrap())?;
        std::fs::write(&to, data).with_context(|| format!("writing {}", to.display()))?;
        files.push(path);
        Ok(())
    };
    if !plan.swaps.is_empty() {
        status("Changing which car sounds how...");
        let objects = audio.tables()?.objects;
        let mut words = BTreeMap::new();
        for s in &plan.swaps {
            ensure!(SLOTS.contains(&s.slot.as_str()), "{} isn't a sound of cars", s.slot);
            let slot = joaat(&s.slot);
            let (car, from) = (objects.car(unhex(&s.car)?)?, objects.car(unhex(&s.from)?)?);
            match (car.slots.get(&slot), from.slots.get(&slot)) {
                // from the game's own table, not from what a swap before this one has changed
                (Some(a), Some(b)) => {
                    words.insert(a.0, (u32_at(&objects.d, a.0)?, u32_at(&objects.d, b.0)?));
                }
                _ => missing.push(json!({ "car": s.car, "slot": s.slot })),
            }
        }
        // what is already so stays out
        words.retain(|_, w| w.0 != w.1);
        let mut d = objects.d;
        for (at, w) in &words {
            d[*at..at + 4].copy_from_slice(&w.1.to_le_bytes());
        }
        let back = Objects::new(d, false)?;
        for s in &plan.swaps {
            back.car(unhex(&s.car)?).context("the changed table doesn't read back")?;
        }
        // only the rows that change, so that several mods can each change some (vicerpf, unconvert.rs)
        let words: Vec<Value> = words.iter().map(|(at, w)| json!([at, w.0, w.1])).collect();
        if !words.is_empty() {
            write(format!("{ARCHIVE}/{METADATA}.rpf/{GAME_OBJECTS:016x}.vcsadd"), &serde_json::to_vec(&json!({ "words": words }))?)?;
        }
    }
    let mut limited = Vec::new();
    let banks: BTreeSet<&str> = plan.sounds.iter().map(|s| s.bank.as_str()).collect();
    for path in banks {
        let mut bank = audio.bank(path)?;
        let changes: Vec<&Change> = plan.sounds.iter().filter(|s| s.bank == path).collect();
        for s in &changes {
            let file = s.file.as_ref().and_then(|f| f.file_name()).map_or_else(|| format!("recording {}", s.id), |f| f.to_string_lossy().into_owned());
            status(&format!("Putting {file} into {path}..."));
            let made = s.make(&bank).with_context(|| file.clone())?;
            bank.replace(unhex(&s.id)?, &made.samples, made.grains.as_ref()).with_context(|| file.clone())?;
            if made.limited {
                limited.push(json!({ "bank": path, "id": s.id }));
            }
        }
        let data = bank.write()?;
        let back = Bank::new(data.clone())?;
        for s in &changes {
            back.decode(unhex(&s.id)?).context("the changed bank doesn't read back")?;
        }
        let Some((archive, name)) = path.split_once('/') else { bail!("a bank is archive/name") };
        write(format!("{ARCHIVE}/sfx/{archive}.rpf/{name}"), &data)?;
    }
    Ok(json!({ "files": files, "missing": missing, "limited": limited }))
}
