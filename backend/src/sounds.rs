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
use crate::{forza_sound, grains, toc};

const ARCHIVE: &str = "audio.rpf";
const METADATA: &str = "core.metadata";
const GAME_OBJECTS: u64 = 0x1f59_393d_72ae_05bb;
const SOUNDS: u64 = 0xeea9_04ba_cae4_1bbe;
/// The game's places in memory for sounds, and which bank goes into which kind of them.
const PLACES: u64 = 0xb421_088d_dbc8_9176;
/// Archives of banks that cars are heard from.
const BANKS: [&str; 3] = ["core.vehicles.engines", "core.vehicles", "core.resident"];
/// The object that lists every car.
const CARS: u32 = 0xfe43_d92c;
const ENGINE_GROUP: u8 = 68;
/// What an engine group of the exhaust's upgrades has at +6, where the others have a hash of their own. Every car's engine
/// has two sets of exhaust recordings: one for each of accel, decel and idle, and a group of three for each (this hash),
/// three exhausts of the one engine over the same speeds: read as the three levels of the shop's exhaust upgrade
/// (`power_mod_exhaust_1` to `_3`), in the group's order. Not seen in the game.
const UPGRADES: u32 = 0x5654_b6fa;
/// What a slot has that makes no sound.
const NOTHING: u32 = 0x04d1_d670;
/// Grows when the index holds something else.
const VERSION: u32 = 4;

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

    /// The recordings of an object's exhaust upgrades (`UPGRADES`): (bank, recording) to level, 1 to 3.
    fn levels(&self, object: u32) -> BTreeMap<(u32, u32), u8> {
        let mut out = BTreeMap::new();
        let mut seen = HashSet::new();
        let mut todo: Vec<u32> = self.objects.named(object).filter(|n| n.2 & 2 != 0).map(|n| n.1).collect();
        while let Some(sound) = todo.pop() {
            if !seen.insert(sound) {
                continue;
            }
            let group = self.sounds.at.get(&sound).filter(|r| self.sounds.d[r.0] == ENGINE_GROUP);
            if group.is_some_and(|r| u32_at(&self.sounds.d, r.0 + 6).ok() == Some(UPGRADES)) {
                for (i, (_, child, _)) in self.sounds.named(sound).enumerate() {
                    let mut under = vec![child];
                    let mut been = HashSet::new();
                    while let Some(s) = under.pop() {
                        if been.insert(s) {
                            out.extend(self.sounds.plays(s).map(|r| (r, (i + 1).min(255) as u8)));
                            under.extend(self.sounds.named(s).map(|n| n.1));
                        }
                    }
                }
                continue;
            }
            todo.extend(self.sounds.named(sound).filter(|n| n.2 & 2 != 0).map(|n| n.1));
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

    /// The most bytes a bank of an engine's sounds can have. The game reads it whole into one of a number of places in memory, all of a
    /// kind as large as the game's largest bank that goes there: 1,196,032 bytes for an engine's own recordings, 2,586,624 for those of
    /// its exhaust upgrades. One that is larger isn't heard at all: the owner's Silvia had no exhaust with 5,584,896 (2026-12-22).
    /// `size`: how large the game's own is. None: the table doesn't have it.
    fn room(&self, size: usize) -> Result<Option<usize>> {
        let metadata = self.inner(METADATA)?;
        let e = metadata.entries.iter().find(|e| e.name == PLACES).context("the game's sound tables aren't where they were")?;
        Ok(largest(&self.reader.read(&metadata, e)?, size))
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

/// The largest of the banks that share a kind of place with one of `size` bytes: rows of a bank's hash, its size twice, 0x800, the
/// kind and 1, for the game's 151 banks of engines.
fn largest(places: &[u8], size: usize) -> Option<usize> {
    let words: Vec<u32> = places.chunks_exact(4).map(|w| u32::from_le_bytes(w.try_into().unwrap())).collect();
    let rows: Vec<(usize, u32)> = words.windows(6).filter(|w| w[1] == w[2] && w[1] > 0 && w[3] == 0x800 && w[5] == 1).map(|w| (w[1] as usize, w[4])).collect();
    // two kinds can have a bank of the same size: the smaller of the two then
    rows.iter().filter(|r| r.0 == size).map(|r| rows.iter().filter(|o| o.1 == r.1).map(|o| o.0).max().unwrap_or(size)).min()
}

/// Says on stderr what is being done, as `{"status": ...}` (the app shows it).
pub(crate) fn status(text: &str) {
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
/// An engine that no car names, and whose recordings no car plays: a converted car can be heard with it and take no car's
/// (2026-12-21, KNOWLEDGE: a car's slot pointed at 0b8fc706 played its recordings in the game).
struct Spare {
    object: u32,
    /// The first of the spares it shares recordings with: two mods can't each have one of the same group.
    group: u32,
    /// Its row in the table of references, which a car's slot names it by.
    word: u32,
}

/// The spare engines: of the type and size cars' engines are, with recordings of every part an engine plays, those in banks
/// that are known (`bank` gives a bank's place). Each needs a row in the table of references as cars' engines have.
fn spare_engines(
    objects: &Objects, engines: &HashSet<u32>, of_cars: &HashSet<u32>, heard: impl Fn(u32) -> BTreeMap<(u32, u32), Option<u8>>, bank: impl Fn(u32) -> Option<usize>,
) -> Vec<Spare> {
    let shape: HashSet<(u8, usize)> = engines.iter().filter_map(|o| objects.at.get(o)).map(|r| (objects.d[r.0], r.1 - r.0)).collect();
    let kinds: HashSet<u32> = objects.references.iter().filter(|r| engines.contains(&r.0)).map(|r| r.1).collect();
    let played: HashSet<(u32, u32)> = of_cars.iter().flat_map(|o| heard(*o).into_keys()).collect();
    let mut found: Vec<(u32, BTreeSet<(u32, u32)>, u32)> = objects
        .at
        .iter()
        .filter(|(h, r)| !engines.contains(h) && shape.contains(&(objects.d[r.0], r.1 - r.0)))
        .filter_map(|(h, _)| {
            let all = heard(*h);
            let roles: BTreeSet<u8> = all.values().flatten().copied().collect();
            let mine: BTreeSet<(u32, u32)> = all.iter().filter(|r| r.1.is_some()).map(|r| *r.0).collect();
            let fine = roles.len() == ROLES.len() && mine.iter().all(|r| !played.contains(r) && bank(r.0).is_some());
            let word = objects.references.iter().position(|r| r.0 == *h && kinds.contains(&r.1))?;
            fine.then(|| (*h, mine, word as u32))
        })
        .collect();
    found.sort_by_key(|f| f.0);
    let mut out: Vec<Spare> = Vec::new();
    for (i, (object, mine, word)) in found.iter().enumerate() {
        let group = found[..i].iter().zip(&out).find(|(f, _)| !f.1.is_disjoint(mine)).map_or(*object, |(_, s)| s.group);
        out.push(Spare { object: *object, group, word: *word });
    }
    out
}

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
    let guesses: Vec<(u32, usize, bool)> = wanted
        .par_iter()
        .filter(|(c, _)| !by_hash.contains_key(c))
        .filter_map(|(c, list)| {
            let shared = |i: usize| list.iter().filter(|w| has[i].contains(w)).count();
            let all: Vec<(usize, usize)> = (0..banks.len()).filter(|i| !known.contains(i)).map(|i| (i, shared(i))).collect();
            let (best, n) = *all.iter().max_by_key(|b| b.1)?;
            let tied = all.iter().filter(|b| b.1 == n).count() > 1;
            (n > 0 && n * 10 >= list.len() * 8).then_some((*c, best, tied))
        })
        .collect();
    // a bank that another holds the same recordings as: which one the game plays isn't known
    let unsure: HashSet<u32> = guesses.iter().filter(|g| g.2).map(|g| g.0).collect();
    by_hash.extend(guesses.into_iter().map(|g| (g.0, g.1)));

    let mut cars = Vec::new();
    let mut objects: BTreeMap<u32, BTreeMap<(usize, u32), Option<u8>>> = BTreeMap::new();
    let mut levels: HashMap<(usize, u32), u8> = HashMap::new();
    let (mut engines, mut of_cars) = (HashSet::new(), HashSet::new());
    for hash in tables.objects.cars()? {
        let Ok(car) = tables.objects.car(hash) else { continue };
        of_cars.extend(car.slots.values().map(|s| s.1));
        engines.extend(car.slots.get(&joaat("engine")).map(|s| s.1));
        let mut slots = serde_json::Map::new();
        for name in SLOTS {
            let Some((_, object)) = car.slots.get(&joaat(name)).filter(|s| s.1 != NOTHING) else { continue };
            if name == "engine" && !objects.contains_key(object) {
                levels.extend(tables.levels(*object).into_iter().filter_map(|((bank, id), l)| Some(((*by_hash.get(&bank)?, id), l))));
            }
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
    let spares = spare_engines(&tables.objects, &engines, &of_cars, |o| tables.heard(o), |bank| by_hash.get(&bank).filter(|_| !unsure.contains(&bank)).copied());
    for spare in &spares {
        levels.extend(tables.levels(spare.object).into_iter().filter_map(|((bank, id), l)| Some(((*by_hash.get(&bank)?, id), l))));
        let all = tables.heard(spare.object).into_iter().filter_map(|((bank, id), role)| Some(((*by_hash.get(&bank)?, id), role)));
        objects.insert(spare.object, all.filter(|((bank, id), _)| banks[*bank].1.head(*id).is_some()).collect());
    }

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
                "level": levels.get(&(*bank, *id)),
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
    let spares: Vec<Value> = spares.iter().map(|s| json!({ "object": hex(s.object), "group": hex(s.group), "word": s.word })).collect();
    let v = json!({ "key": key, "cars": cars, "objects": objects, "recordings": recordings, "spares": spares });
    std::fs::create_dir_all(folder)?;
    std::fs::write(&cache, serde_json::to_vec(&v)?)?;
    Ok(v)
}

/// What takes the place of a recording.
#[derive(Clone, Deserialize)]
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
    /// A sound that is heard as the engine slows down, such as a turbo's flutter, on top of a recording of it off the throttle.
    flutter: Option<PathBuf>,
    /// Decibels over how loud a blow-off valve of Forza is.
    #[serde(default)]
    flutter_gain: f32,
}

/// What a swap's `from` starts with when it names an object rather than a car.
pub const SPARE: &str = "engine:";

#[derive(Deserialize)]
struct Swap {
    car: String,
    slot: String,
    /// The car whose sound it gets, or `SPARE` and an object's hash.
    from: String,
}

/// Where a car is heard from: the middle of its exhausts, in the model's space (x to the right, y ahead, z up).
#[derive(Deserialize)]
struct Placed {
    car: String,
    exhaust: [f32; 3],
}

/// The object of an engine: its first byte, and where in it are the places its engine and its exhaust are heard from. The engine is at
/// the bone `engine` and this on top; the exhaust is at the middle of the car and this on top, wherever its bones are (heard in the
/// game, 1.0.2.1). Most have 0; an engine for a car with it behind can have (0, -3.5, 1).
const ENGINE_OBJECT: u8 = 139;
const ENGINE_AT: usize = 16;
const EXHAUST_AT: usize = 32;

/// The changes that have cars heard from their own `places`, on top of `words`. An engine that several cars have stays as it is, as it
/// would move for all of them: returns the cars with one of those.
fn place(objects: &Objects, places: &[Placed], words: &mut BTreeMap<usize, (u32, u32)>) -> Result<Vec<String>> {
    if places.is_empty() {
        return Ok(Vec::new());
    }
    let slot = joaat("engine");
    let mut engines: HashMap<u32, u32> = HashMap::new();
    for car in objects.cars()? {
        if let Some(&(at, own)) = objects.car(car).ok().and_then(|c| c.slots.get(&slot).copied()).as_ref() {
            engines.insert(car, words.get(&at).and_then(|w| objects.references.get(w.1 as usize)).map_or(own, |r| r.0));
        }
    }
    let mut shared = Vec::new();
    for p in places {
        ensure!(p.exhaust.iter().all(|v| v.is_finite() && v.abs() < 50.0), "the exhaust's place isn't one on a car");
        let Some(engine) = engines.get(&unhex(&p.car)?) else { continue };
        let Some(&(o, end)) = objects.at.get(engine).filter(|r| objects.d[r.0] == ENGINE_OBJECT) else { continue };
        let old: Vec<f32> = (0..7).map(|i| Ok(f32::from_bits(u32_at(&objects.d, o + ENGINE_AT + 4 * i)?))).collect::<Result<_>>()?;
        ensure!(o + EXHAUST_AT + 12 <= end && old.iter().all(|v| v.is_finite() && v.abs() < 50.0), "the car's engine is laid out in another way");
        if engines.values().filter(|e| *e == engine).count() > 1 {
            shared.push(p.car.clone());
            continue;
        }
        for (from, to) in [(ENGINE_AT, [0.0; 3]), (EXHAUST_AT, p.exhaust)] {
            for (i, v) in to.into_iter().enumerate() {
                let at = o + from + 4 * i;
                words.insert(at, (u32_at(&objects.d, at)?, (v + 0.0).to_bits()));
            }
        }
    }
    Ok(shared)
}

/// What is set of a car's own sound besides its recordings.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Tune {
    car: String,
    /// The car's turbo, in decibels over the game's at its best upgrade. None: as it is.
    turbo: Option<f32>,
    /// Without the filter the game has on it.
    #[serde(default)]
    clear: bool,
    /// The spare turbo it had when it was saved before.
    spare: Option<String>,
    /// A sound that goes round and round, for its whistle at full speed; none: the game's.
    whistle: Option<PathBuf>,
    /// The user's flutter, which the turbo plays as its blow-off valve (`Valve`). The engine's recordings off the throttle have it too in the
    /// plan (`Change::flutter`), for a car that no spare turbo is left for.
    flutter: Option<PathBuf>,
    /// Decibels over how loud a blow-off valve of Forza is.
    #[serde(default)]
    flutter_gain: f32,
    /// How much quieter that flutter is to the ear than it has to be, in hundredths of a decibel (`quieter`).
    #[serde(skip)]
    quieter: i32,
}

#[derive(Deserialize)]
pub struct Plan {
    #[serde(default)]
    swaps: Vec<Swap>,
    #[serde(default)]
    places: Vec<Placed>,
    #[serde(default)]
    tunes: Vec<Tune>,
    /// Spare turbos that other mods use.
    #[serde(default)]
    taken: Vec<String>,
    #[serde(default)]
    sounds: Vec<Change>,
    /// The backfire's pops of every car, in decibels over the game's.
    #[serde(default)]
    pops: f32,
}

/// `x` (48 kHz) as the ear weighs it: the A curve of sound level meters (IEC 61672), as a filter.
fn to_the_ear(x: &[f32]) -> Vec<f32> {
    const B: [f64; 7] = [0.234_301_792_299_513, -0.468_603_584_599_026, -0.234_301_792_299_513, 0.937_207_169_198_055, -0.234_301_792_299_515, -0.468_603_584_599_025, 0.234_301_792_299_513];
    const A: [f64; 6] = [-4.113_043_408_775_872, 6.553_121_752_655_049, -4.990_849_294_163_383, 1.785_737_302_937_575, -0.246_190_595_319_488, 0.011_224_250_033_231];
    let (mut was, mut had) = ([0f64; 7], [0f64; 6]);
    x.iter()
        .map(|v| {
            was.rotate_right(1);
            was[0] = f64::from(*v);
            let y = was.iter().zip(B).map(|(w, b)| w * b).sum::<f64>() - had.iter().zip(A).map(|(h, a)| h * a).sum::<f64>();
            had.rotate_right(1);
            had[0] = y;
            y as f32
        })
        .collect()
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
    /// For a message: the file it is from.
    fn name(&self) -> String {
        self.file.as_ref().and_then(|f| f.file_name()).map_or_else(|| format!("recording {}", self.id), |f| f.to_string_lossy().into_owned())
    }

    /// What was made for this in the form it has in `bank`, `bits` a frame, and not longer than `long` of the game's own.
    fn encoded(&self, bank: &Bank, id: u32, made: &Made, bits: Option<usize>, long: Option<f64>) -> Result<crate::bank::Encoded> {
        let short = match (long, &made.grains) {
            (Some(k), Some(g)) => grains::thin(&made.samples, g, (bank.decode_original(id)?.0.seconds() * k) as f32),
            _ => None,
        };
        match short {
            Some((x, g)) => bank.encoded(id, &x, Some(&g), bits),
            None => bank.encoded(id, &made.samples, made.grains.as_ref(), bits),
        }
    }

    fn make(&self, bank: &Bank) -> Result<Made> {
        let mut made = self.plain(bank)?;
        let Some(file) = &self.flutter else { return Ok(made) };
        let head = bank.head(unhex(&self.id)?).context("the recording is missing")?;
        let rate = if self.file.is_some() && head.codec == XMA2 { crate::xma::RATE } else { head.rate };
        flutter(&mut made, rate, &Sound::read(file)?.to(1, rate, 0.0, None)?, self.flutter_gain).with_context(|| file.display().to_string())?;
        Ok(made)
    }

    /// The recording without a flutter.
    fn plain(&self, bank: &Bank) -> Result<Made> {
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
        // a pop (core.resident) as loud as asked for, its loudest moments rounded off: Forza's pops are sharp cracks whose
        // peaks are as high as the game's deep thumps', so matched by loudness and kept under their peaks they could not
        // be made louder, and the owner heard them quiet in the game
        if self.bank.starts_with("core.resident/") && by > room && turns.is_none() {
            x.iter_mut().for_each(|v| *v = TOP * (*v * by / TOP).tanh());
            return Ok(Made { samples: x, grains: None, limited: false });
        }
        // louder than its peaks allow: its loudest moments are brought down, by up to LIMIT, so that it is as loud as the game's
        // (Forza's recordings are peakier than the game's: 11 to 13 dB from loudness to peak against 7 to 9, so matched by
        // peak the Integra came 1.4 to 4.4 dB quieter than the car it replaced)
        if by > room * 1.06 {
            let rate = rate as f32;
            let want = by;
            let by = by.min(room * LIMIT);
            let mut y: Vec<f32> = x.iter().map(|v| v * by).collect();
            limit(&mut y, channels, rate);
            // what the limiting took off the loudness, given back once
            let short = (has * want) / loudness(&y).max(1e-9);
            if short > 1.01 && by * short <= room * LIMIT {
                y = x.iter().map(|v| v * by * short).collect();
                limit(&mut y, channels, rate);
            }
            let mut turns = turns;
            if let Some(g) = turns.as_mut() {
                grains::remeasure(g, &y);
            }
            let limited = loudness(&y) < has * want / 1.06;
            return Ok(Made { samples: y, grains: turns, limited });
        }
        Ok(scaled(x, turns, by.min(room), false))
    }
}

/// Puts a flutter on an engine off the throttle, `more` decibels over how loud Forza plays its blow-off valves.
fn flutter(made: &mut Made, rate: u32, x: &[f32], more: f32) -> Result<()> {
    let grains = made.grains.as_mut().filter(|g| !g.grains.is_empty()).context("a flutter only goes on an engine's recording")?;
    let top = peak(x);
    ensure!(top > 1e-4, "the sound is silent");
    // from where it starts to be heard
    let start = x.iter().position(|v| v.abs() > top * 0.03).unwrap_or(0).saturating_sub(rate as usize / 200);
    ensure!(x.len() - start > rate as usize / 10, "the sound is too short: a flutter has to be a tenth of a second at least");
    let more = if more.is_finite() { more.clamp(-24.0, 12.0) } else { 0.0 };
    // how loud the engine is on the throttle, by how much quieter the game's are off it
    let on = loudness(&made.samples) * 10f32.powf(forza_sound::GAME_COAST / 20.0);
    let turns: Vec<(u32, f32)> = grains.grains.iter().map(|g| (g.at, g.pitch)).collect();
    forza_sound::blow(&mut made.samples, &turns, rate, &x[start..], on * forza_sound::BLOW * 10f32.powf(more / 20.0));
    if peak(&made.samples) > TOP {
        limit(&mut made.samples, 1, rate as f32);
    }
    grains::remeasure(grains, &made.samples);
    Ok(())
}

/// How far the loudest moments of a sound may be brought down: 8 dB.
const LIMIT: f32 = 2.5;

/// Brings the moments of `x` that would go past `TOP` down, and only those: the gain falls 1.5 ms ahead of each and
/// comes back over 60 ms, so that it is heard as no more than the sound a little less sharp.
fn limit(x: &mut [f32], channels: usize, rate: f32) {
    let frames = x.len() / channels.max(1);
    if frames == 0 {
        return;
    }
    let ahead = ((rate * 0.0015) as usize).max(1);
    // the gain each frame needs, the least of those around it, and that smoothed over as long again
    let need: Vec<f32> = (0..frames).map(|i| x[i * channels..][..channels].iter().fold(1f32, |g, v| g.min(TOP / v.abs().max(1e-9)))).collect();
    let mut least = vec![1f32; frames];
    let mut queue = std::collections::VecDeque::<usize>::new();
    for i in 0..frames + ahead {
        if i < frames {
            while queue.back().is_some_and(|&j| need[j] >= need[i]) {
                queue.pop_back();
            }
            queue.push_back(i);
        }
        if i >= ahead {
            let c = i - ahead;
            while queue.front().is_some_and(|&j| j + ahead < c) {
                queue.pop_front();
            }
            least[c] = need[*queue.front().unwrap()];
        }
    }
    let width = 2 * ahead + 1;
    let mut sum: f64 = 0.0;
    let mut smooth = vec![1f32; frames];
    for i in 0..frames + ahead {
        sum += f64::from(least.get(i).copied().unwrap_or(1.0));
        if i >= width {
            sum -= f64::from(least.get(i - width).copied().unwrap_or(1.0));
        }
        if i >= ahead {
            // ones before the start count as no change
            let n = (i + 1).min(width);
            smooth[i - ahead] = ((sum + (width - n) as f64) / width as f64) as f32;
        }
    }
    let back = 1.0 - (-1.0 / (rate * 0.06)).exp();
    let mut g = 1f32;
    for (i, s) in smooth.iter().enumerate() {
        g = (g + (1.0 - g) * back).min(*s);
        for v in &mut x[i * channels..][..channels] {
            *v *= g;
            // what the smoothing still lets through
            *v = v.clamp(-TOP, TOP);
        }
    }
}

/// A bank the game keeps in memory all along (core.resident): the game's audio metadata has its size and layout, and one
/// laid out again stopped its sounds (Forza's pops in vehicles.extras: no pops, so no backfire flames either). What goes
/// in there gets no more room than what it replaces, and is written where that was (`Bank::write_in_place`).
fn fits_only(path: &str) -> bool {
    path.starts_with("core.resident/")
}

/// The steps an engine's bank gets smaller in until it has the room there is for it: fewer of the engine's turns first (as many as the
/// game's own recordings have are enough), then fewer bits. How much of the game's own length, and the bits a frame.
const SMALLER: [(f64, usize); 11] =
    [(2.0, 2400), (1.5, 2400), (1.2, 2400), (1.0, 2400), (1.0, 2100), (1.0, 1850), (1.0, 1600), (0.8, 1600), (0.8, 1300), (0.6, 1300), (0.5, 1000)];

/// Fits a new recording in the room of the one it replaces: no longer than it, and its sound in no more bytes. The game's
/// pops are Opus at a varying bit rate (vehicles.extras: 35 to 76 bytes a packet on average, at most 80 to 160, one 2 KiB
/// page each); written at their largest packet size all along, Forza's pops lost up to half their ring-out. So the bit
/// rate comes down first (to 24 kbit/s at the least), and only then is the sound shortened, with a fade at its end.
fn fit(bank: &mut Bank, id: u32, made: &mut Made) -> Result<()> {
    let (head, old) = bank.decode_original(id)?;
    let channels = usize::from(head.channels);
    let room = bank.room(id).context("the recording has no sound")?;
    let mut frames = (made.samples.len() / channels).min(old.len() / channels);
    if head.codec == crate::bank::XMA2 {
        // fewer bits first, as the game's own have, and only then a shorter sound
        for bits in [crate::bank::XMA_BITS, 1600, 1000] {
            bank.replace_sized(id, &made.samples[..frames * channels], made.grains.as_ref(), Some(bits))?;
            if bank.sound_bytes(id).unwrap_or(usize::MAX) <= room && bank.fits() {
                made.samples.truncate(frames * channels);
                return Ok(());
            }
        }
    }
    if head.codec == crate::bank::OPUS && made.grains.is_none() {
        let least = 60 * channels;
        let mut size = bank.opus_packet(id).unwrap_or(160).clamp(least, 1275);
        let x = &made.samples[..frames * channels];
        loop {
            bank.replace_sized(id, x, None, Some(size))?;
            if bank.sound_bytes(id).unwrap_or(usize::MAX) <= room && bank.fits() {
                made.samples = x.to_vec();
                return Ok(());
            }
            if size == least {
                break;
            }
            size = (size * 9 / 10).max(least);
        }
    }
    for _ in 0..40 {
        let mut x = made.samples[..frames * channels].to_vec();
        let fade = (head.rate as usize / 50).min(frames / 4);
        for i in 0..fade {
            let k = 1.0 - (i + 1) as f32 / fade as f32;
            for c in 0..channels {
                x[(frames - fade + i) * channels + c] *= k;
            }
        }
        let size = match head.codec {
            crate::bank::OPUS if made.grains.is_none() => Some(60 * channels),
            crate::bank::XMA2 => Some(1000),
            _ => None,
        };
        bank.replace_sized(id, &x, made.grains.as_ref(), size)?;
        if bank.sound_bytes(id).unwrap_or(usize::MAX) <= room && bank.fits() {
            made.samples = x;
            return Ok(());
        }
        frames = frames * 9 / 10;
        ensure!(frames >= 480, "it doesn't fit in the room of the recording it replaces");
    }
    bail!("it doesn't fit in the room of the recording it replaces")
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
/// `level`: with one of the game's exhaust upgrades (1 to 3) where the car has recordings for it; 0: as it comes.
pub fn engine(game: &Path, names: Option<PathBuf>, index_dir: &Path, car: &str, level: u64, folder: Option<&Path>, out: &Path) -> Result<Value> {
    let index = index(game, names.clone(), index_dir)?;
    let (object, swapped) = heard_engine(&index, car, folder)?;
    let object = object.as_deref();
    let mut best: BTreeMap<u8, &Value> = BTreeMap::new();
    let width = |r: &Value| (r["rpmTo"].as_f64().unwrap_or(0.0) - r["rpmFrom"].as_f64().unwrap_or(0.0)).abs();
    let ramps = object.map(|o| crate::forza_sound::ramps(&index, o)).unwrap_or_default();
    let of = |r: &Value| r["level"].as_u64().unwrap_or(0);
    let upgraded: HashSet<u8> = ramps.iter().filter(|(_, r)| of(r) == level).map(|r| r.0).collect();
    for (role, r) in ramps {
        // a part without recordings for this upgrade is heard as it comes
        if of(r) != if upgraded.contains(&role) { level } else { 0 } {
            continue;
        }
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
        parts.push(json!({ "role": ROLES[usize::from(role)], "file": to, "changed": changed, "bank": path, "id": id }));
    }
    Ok(json!({ "parts": parts, "swapped": swapped }))
}

/// The engine object a car is heard with (in `index`), and whether the mod in `folder` gave it another car's.
pub fn heard_engine(index: &Value, car: &str, folder: Option<&Path>) -> Result<(Option<String>, bool)> {
    #[derive(Deserialize)]
    struct Kept {
        #[serde(default)]
        swaps: Vec<Swap>,
    }
    // a new car made of `car` has a car's sound of its own (forza_sound.rs)
    #[derive(Deserialize)]
    struct Made {
        car: Option<String>,
        voice: Option<String>,
    }
    let made = folder.and_then(|f| serde_json::from_slice::<Made>(&std::fs::read(f.join("vcs-sources/engine-sound.json")).ok()?).ok());
    let voice = made.filter(|m| m.car.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(car))).and_then(|m| m.voice);
    let own = voice.unwrap_or_else(|| hex(joaat(&car.to_ascii_lowercase())));
    let kept = folder.map(|f| f.join("sounds.json")).filter(|f| f.is_file());
    let swaps = match &kept {
        Some(f) => serde_json::from_slice::<Kept>(&std::fs::read(f)?).with_context(|| f.display().to_string())?.swaps,
        None => Vec::new(),
    };
    let heard = swaps.iter().find(|s| s.car == own && s.slot == "engine").map_or(own.as_str(), |s| s.from.as_str());
    let object = match heard.strip_prefix(SPARE) {
        Some(spare) => Some(spare),
        None => index["cars"].as_array().into_iter().flatten().find(|c| c["hash"] == heard).and_then(|c| c["slots"]["engine"].as_str()),
    };
    Ok((object.map(str::to_owned), heard != own))
}

/// Recordings of one bank as the game will have them, each written to `out/<id>.wav`: those `changes` take the place
/// of, made as a mod makes them (as loud, and fitted to the room of a bank kept in memory), and the game's own `own`.
pub fn try_all(game: &Path, names: Option<PathBuf>, path: &str, changes: &[Change], own: &[&str], out: &Path) -> Result<Vec<Value>> {
    let mut bank = Audio::open(game, names)?.bank(path)?;
    let mut ids: Vec<String> = Vec::new();
    for c in changes {
        ensure!(c.bank == path, "{} isn't in {path}", c.bank);
        let id = unhex(&c.id)?;
        let mut made = c.make(&bank)?;
        bank.replace(id, &made.samples, made.grains.as_ref())?;
        if fits_only(path) {
            fit(&mut bank, id, &mut made)?;
        }
        ids.push(c.id.clone());
    }
    ids.extend(own.iter().map(|s| (*s).to_owned()));
    ids.iter()
        .map(|id| {
            let file = out.join(format!("{id}.wav"));
            let mut v = put(&bank, unhex(id)?, &file)?;
            v["id"] = json!(id);
            v["file"] = json!(file);
            Ok(v)
        })
        .collect()
}

/// What takes the place of a recording, as the game will have it: through the game's own form and back.
pub fn attempt(game: &Path, names: Option<PathBuf>, change: &Change, out: &Path) -> Result<Value> {
    let mut bank = Audio::open(game, names)?.bank(&change.bank)?;
    let id = unhex(&change.id)?;
    let mut made = change.make(&bank)?;
    bank.replace(id, &made.samples, made.grains.as_ref())?;
    if fits_only(&change.bank) {
        fit(&mut bank, id, &mut made)?;
    }
    let mut v = put(&bank, id, out)?;
    v["limited"] = json!(made.limited);
    Ok(v)
}

/// A sound file as it is: how long, and its outline.
pub fn look(file: &Path) -> Result<Value> {
    let x = Sound::read(file)?.to(1, 8000, 0.0, None)?;
    Ok(json!({ "seconds": x.len() as f64 / 8000.0, "outline": outline(&x, 1) }))
}

/// A car's turbo (slot `turbo`): what it is heard with at stock and at each of its three upgrades.
const TURBO: u8 = 174;
/// One of those: its volume in hundredths of a decibel at +12, the whistle at +16.
const WHISTLE: u8 = 90;
/// Where a sound's own volume is, in hundredths of a decibel: a wrapper (type 6) of the form the whistles have, 1,200 to 2,900 with them.
/// Not a filter in Hz, as was thought until 2026-12-23: with 16,000 there a tone of 3.3 kHz was 38 dB louder in the game and one of 7 kHz 30,
/// past the loudest there is.
const VOLUME: usize = 5;
/// Where in it the row of the sound under it is.
const BELOW: usize = 11;
/// What a turbo gets to be heard over its engine (hundredths of a decibel). Measured beside a car (2026-12-23): the game's are at about -62 dB
/// where the engine is at -47 idling and -26 at full speed.
const FORWARD: i32 = 2_200;
/// The same for one with Forza's whistle. The game plays that part only under boost. With 2,900 the whistle was at -18 dB where the engine
/// is at -26 to -30 (measured in the game, 2026-12-23).
const FORWARD_FORZA: i32 = 1_300;
/// The most of a turbo's two volumes together, whatever is asked for: the owner's ears hurt from one at some 5,300 (2026-12-23).
const LOUDEST: i32 = 3_900;

/// What a turbo's wrapper gets for its volume: the game's own `was` with `under` that of the turbo it is in, `more` decibels over it.
fn turbo_volume(was: i32, under: i32, more: f32, forward: i32) -> i16 {
    let more = if more.is_finite() { (more.clamp(-60.0, 60.0) * 100.0).round() as i32 } else { 0 };
    ((was + under + forward + more).min(LOUDEST) - under).clamp(-10_000, 10_000) as i16
}

/// Turbos that no car has, to give a car one of its own: the object, its whistle's sound, and a turbo to hang it in when the car's own
/// is shared. The game has six (2026-12-22).
fn spare_turbos(t: &Tables) -> Result<Vec<(u32, u32, u32)>> {
    let ty = |h: u32| t.objects.at.get(&h).map(|r| t.objects.d[r.0]);
    let mut live = HashSet::new();
    for car in t.objects.cars()? {
        live.extend(t.objects.car(car).ok().and_then(|c| c.slots.get(&joaat("turbo")).map(|s| s.1)));
    }
    let used: HashSet<u32> = live.iter().flat_map(|l| t.objects.named(*l)).map(|n| n.1).collect();
    let row = |h: u32| t.objects.references.iter().any(|r| r.0 == h);
    let mut idle: Vec<u32> = t.objects.at.keys().copied().filter(|h| ty(*h) == Some(TURBO) && t.objects.at[h].1 - t.objects.at[h].0 == 24 && !live.contains(h) && row(*h)).collect();
    idle.sort_unstable();
    let whistle = |h: u32| t.objects.named(h).find(|n| n.0 == t.objects.at[&h].0 + 16).map(|n| n.1);
    let all: Vec<u32> = t.objects.at.keys().copied().filter(|h| ty(*h) == Some(WHISTLE)).collect();
    let mut found: Vec<(u32, u32)> = all
        .iter()
        .filter(|h| !used.contains(h) && row(**h))
        .filter_map(|h| Some((*h, whistle(*h)?)))
        .filter(|(h, w)| t.sounds.at.get(w).is_some_and(|r| r.1 - r.0 == 23 && t.sounds.d[r.0] == 6) && !all.iter().any(|o| o != h && whistle(*o) == Some(*w)))
        .collect();
    found.sort_unstable();
    Ok(found.into_iter().zip(idle).map(|((h, w), i)| (h, w, i)).collect())
}

/// What can be set of a car's sound besides its recordings: its turbo at each upgrade (its two volumes in decibels, which add up), null when the
/// game has none for it. `spares`: how many unused turbos there are to give to cars.
pub fn set_up(game: &Path, names: Option<PathBuf>, car: &str) -> Result<Value> {
    let t = Audio::open(game, names)?.tables()?;
    let c = t.objects.car(unhex(car)?)?;
    let turbo = c.slots.get(&joaat("turbo")).map(|s| s.1).filter(|h| t.objects.at.get(h).is_some_and(|r| t.objects.d[r.0] == TURBO && r.1 - r.0 == 24));
    let level = |h: u32| -> Option<Value> {
        let r = t.objects.at.get(&h).filter(|r| t.objects.d[r.0] == WHISTLE)?;
        let w = t.objects.named(h).find(|x| x.0 == r.0 + 16)?.1;
        let s = t.sounds.at.get(&w).filter(|s| s.1 - s.0 == 23)?;
        Some(json!({ "volume": f64::from(u32_at(&t.objects.d, r.0 + 12).ok()? as i32) / 100.0, "own": f64::from(i16::from_le_bytes([t.sounds.d[s.0 + VOLUME], t.sounds.d[s.0 + VOLUME + 1]])) / 100.0 }))
    };
    let levels: Vec<(usize, Value)> = turbo.into_iter().flat_map(|h| t.objects.named(h).map(move |n| (n, h))).filter_map(|(n, h)| Some((n.0 - t.objects.at[&h].0, level(n.1)?))).collect();
    // without the last one there is nothing to take the new one from (`tune`)
    let has = levels.iter().any(|l| l.0 == 20);
    let levels: Vec<Value> = levels.into_iter().map(|l| l.1).collect();
    // how much louder a whistle from Forza is made, and the most there is (`turbo_volume`): the dyno plays it as loud
    let [forza, clear, most] = [FORWARD_FORZA, FORWARD, LOUDEST].map(|v| f64::from(v) / 100.0);
    Ok(json!({ "turbo": if has { json!(levels) } else { Value::Null }, "spares": spare_turbos(&t)?.len(), "forza": forza, "clear": clear, "most": most,
        "air": if has { turbo.and_then(|h| air(&t, h)) } else { None } }))
}

/// What a car's turbo is heard with when the game's own whistle is on it, as its last upgrade has it: the recording that goes round under boost, from
/// which revs (0 idling, 1 at the most) to which the boost comes, and how much of it comes and goes in a second.
fn air(t: &Tables, turbo: u32) -> Option<Value> {
    let (o, s) = (&t.objects, &t.sounds);
    let place = o.at.get(&turbo)?.0;
    let part = o.named(turbo).find(|n| n.0 - place == 20)?.1;
    let at = o.at.get(&part).filter(|r| o.d[r.0] == WHISTLE && r.1 - r.0 == 72)?.0;
    let whistle = o.named(part).find(|n| n.0 == at + 16)?.1;
    let mut todo = vec![s.references.get(u32_at(&s.d, blower(t, whistle)?.round).ok()? as usize)?.0];
    let mut seen = HashSet::new();
    let id = loop {
        let h = todo.pop()?;
        if !seen.insert(h) {
            continue;
        }
        if let Some(r) = s.plays(h).find(|r| r.0 == joaat(crate::backfire::POPS_BANK.trim_end_matches(".awc"))) {
            break r.1;
        }
        todo.extend(s.named(h).map(|n| n.1));
    };
    // the two curves that the game's turbos have, as read from its table of curves (`core.metadata.rpf/b60fb85319323c15`)
    let (from, to) = match o.named(part).find(|n| n.0 == at + 24)?.1 {
        0x0C74_E6F7 => (0.40, 0.75),
        ARMS => (0.22, 0.75),
        _ => return None,
    };
    let rate = |i: usize| u32_at(&o.d, at + i).ok().map(|v| f64::from(f32::from_bits(v)) * 10.0);
    Some(json!({ "bank": crate::backfire::POPS_BANK, "id": hex(id & ID), "from": from, "to": to, "rise": rate(28)?, "fall": rate(32)?, "valveFall": f64::from(FALL) * 10.0 }))
}

/// The bank that the hiss of every turbo is in, by turns one of two recordings that go round and round while it turns (not a blow-off valve, as
/// was thought until 2026-12-23: that is a sound of its own, see `DUMP`). It has room for whistles: recordings that no sound names.
const HISSES: &str = "core.vehicles/damage_core.awc";
const HISS: [u32; 2] = [0xB90B_F025, 0xC76C_0CE5];
/// What of a recording's hash the banks keep.
const ID: u32 = 0x1FFF_FFFF;

/// A turbo's sound from a file of the user's, for the dyno before it is in a mod: the whistle as the game gets it, or the part of a flutter
/// that is heard, as strong as Forza's valves are beside an engine there (EngineRecordings.cs, `ValveLevel`).
pub fn turbo_sound(file: &Path, flutter: bool, out: &Path) -> Result<Value> {
    const RATE: u32 = 48_000;
    let x = if flutter {
        // as loud to the ear as every other, so the dyno has one level for all of them
        let mut x = flutter_sound(file, (FLUTTER_SECONDS * RATE as f32) as usize)?;
        let by = 10f32.powf((quieter(&x) - QUIETEST) as f32 / 2_000.0);
        x.iter_mut().for_each(|v| *v *= by);
        x
    } else {
        whistle_sound(file, 6 * RATE as usize)?
    };
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    std::fs::write(out, audio_file::wav(&x, 1, RATE))?;
    Ok(json!({ "seconds": x.len() as f64 / f64::from(RATE) }))
}

/// A sound without the silence at its ends, and its last `most` samples when it is longer: a turbo that spins up is at its full speed there.
fn heard_part(mut x: Vec<f32>, most: usize) -> Vec<f32> {
    let low = peak(&x) * 0.01;
    let end = x.iter().rposition(|v| v.abs() > low).map_or(0, |i| i + 1);
    let start = x.iter().position(|v| v.abs() > low).unwrap_or(0).max(end.saturating_sub(most));
    x.truncate(end);
    x.drain(..start.min(end));
    x
}

/// The end of a turbo's sound (48 kHz) in which it stays as high and as loud, when the rest of it spins up: going round and round, it would
/// fall back and rise again. What slows down after that is left out too. A sound that hardly changes stays whole.
fn steady_part(mut x: Vec<f32>) -> Vec<f32> {
    const PART: usize = 12_000;
    // how strong each quarter of a second is, and how high: how often it goes through nothing
    let parts: Vec<(f32, f32)> = x
        .chunks_exact(PART)
        .map(|p| ((p.iter().map(|v| v * v).sum::<f32>() / PART as f32).sqrt(), p.windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count() as f32))
        .collect();
    let most = parts.iter().map(|p| p.0).fold(0.0, f32::max);
    let high = parts.iter().filter(|p| p.0 > most * 0.5).map(|p| p.1).fold(0.0, f32::max);
    let good = |p: &(f32, f32)| p.0 > most * 0.5 && p.1 > high * 0.92;
    let Some(last) = parts.iter().rposition(good) else { return x };
    let first = parts[..=last].iter().rposition(|p| !good(p)).map_or(0, |i| i + 1);
    let (from, to) = (first * PART, (last + 1) * PART);
    // less than a second would be heard going round
    if to - from >= 4 * PART && (to - from) * 10 < x.len() * 8 {
        x.truncate(to);
        x.drain(..from);
    }
    x
}

/// A flutter from a file as the turbo's valve plays it once: from where it starts to be heard, `frames` at most, its loudest half second as strong as
/// Forza's valves are beside an engine on the dyno (EngineRecordings.cs, `ValveLevel`).
fn flutter_sound(file: &Path, frames: usize) -> Result<Vec<f32>> {
    const RATE: usize = 48_000;
    let mut x = Sound::read(file)?.to(1, RATE as u32, 0.0, None)?;
    let low = peak(&x) * 0.03;
    ensure!(low > 3e-6, "the sound is silent");
    let start = x.iter().position(|v| v.abs() > low).unwrap_or(0).saturating_sub(RATE / 200);
    x.drain(..start);
    ensure!(x.len() > RATE / 10, "the sound is too short: a flutter has to be a tenth of a second at least");
    if x.len() > frames {
        x.truncate(frames);
        let fade = (RATE / 5).min(frames / 2);
        x[frames - fade..].iter_mut().enumerate().for_each(|(i, v)| *v *= 1.0 - (i + 1) as f32 / fade as f32);
    }
    let by = (FLUTTER_STRONG / loudest(&x)).min(TOP / peak(&x));
    x.iter_mut().for_each(|v| *v *= by);
    Ok(x)
}

/// How strong a flutter's recording is made, in its loudest half second.
const FLUTTER_STRONG: f32 = 0.23;

/// How strong the loudest half second of a sound (48 kHz) is.
fn loudest(x: &[f32]) -> f32 {
    x.chunks(24_000).map(|c| (c.iter().map(|v| v * v).sum::<f32>() / c.len().max(4_800) as f32).sqrt()).fold(0.0, f32::max)
}

/// How many hundredths of a decibel louder a flutter has to be played to be as loud to the ear as one in the middle of what the ear hears: many are
/// mostly low. At full scale they would be too loud for a recording, so the turbo's volume has it.
fn quieter(x: &[f32]) -> i32 {
    (2_000.0 * (FLUTTER_STRONG / loudest(&to_the_ear(x)).max(1e-4)).log10()).clamp(-300.0, QUIETEST as f32) as i32
}

/// The most of that.
const QUIETEST: i32 = 1_400;

/// A whistle from a file, to go round and round in a recording of `frames`: as often as it fits, a little faster or slower so it ends where
/// it starts, and as loud as the game's own (`WHISTLE_LEVEL`).
fn whistle_sound(file: &Path, frames: usize) -> Result<Vec<f32>> {
    let heard = heard_part(Sound::read(file)?.to(1, 48_000, 0.0, None)?, frames);
    let long = heard.len();
    let mut x = steady_part(heard);
    if x.len() < long {
        // of a part that stays the same, as much as goes into the recording without making it higher; `smooth_ends` takes the fade off
        const FADE: usize = 2_400;
        let times = frames.div_ceil(x.len().saturating_sub(FADE).max(1));
        let most = (frames / times + FADE).min(x.len());
        // where it is highest: what is before and after that still spins up or slows down
        let high = |from: usize| x[from..from + most].windows(2).filter(|w| (w[0] < 0.0) != (w[1] < 0.0)).count();
        let from = (0..=x.len() - most).step_by(FADE).max_by_key(|f| high(*f)).unwrap_or(0);
        x.truncate(from + most);
        x.drain(..from);
    }
    ensure!(x.len() > 9600, "the whistle is too short");
    smooth_ends(&mut x, 1, 48_000, true);
    let times = (frames as f32 / x.len() as f32).round().max(1.0) as usize;
    let step = (x.len() * times) as f64 / frames as f64;
    let n = x.len();
    let round: Vec<f32> = [&x[n - 64..], &x, &x[..64]].concat();
    let mut y: Vec<f32> = (0..frames).map(|i| audio_file::at(&round, 64.0 + (i as f64 * step) % n as f64, step)).collect();
    let has = (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt();
    ensure!(has > 1e-5, "the whistle is silent");
    let by = (WHISTLE_LEVEL / has).min(0.8 / peak(&y));
    y.iter_mut().for_each(|v| *v *= by);
    Ok(y)
}

/// How strong a whistle of Forza is made: to the ear about as loud as the game's four, which are deeper (-22 to -16 dB weighted; they are at -17
/// to -16 dB unweighted).
const WHISTLE_LEVEL: f32 = 0.09;

/// Where in a sound's end (type 12, 17 bytes) the frequency is under which it is cut; its bank and its recording come after it.
const CUT: usize = 4;
/// That frequency for Forza's whistle, in Hz.
const ROUND_FILTER: u16 = 3_800;

/// Where in the table of sounds a turbo's whistle says what is heard of it.
struct Blower {
    /// Names the sound that goes round and round under boost.
    round: usize,
    /// The volume of its hiss, which is heard all the time, idling too.
    hiss: usize,
    /// The end of the sound that goes round and round under boost, when it is this turbo's alone and has a filter in it.
    own: Option<usize>,
    /// The bank of its hiss (`HISSES`), as sounds name it.
    bank: u32,
}

fn blower(t: &Tables, whistle: u32) -> Option<Blower> {
    let s = &t.sounds;
    let (mut todo, mut seen) = (vec![whistle], HashSet::new());
    let (mut round, mut hiss, mut bank) = (None, None, None);
    while let Some(h) = todo.pop() {
        let Some(&(from, to)) = s.at.get(&h).filter(|_| seen.insert(h)) else { continue };
        if s.d[from] == 44 {
            round = Some(s.within(&s.places, h).first().copied()?);
        } else if (s.d[from], s.d[from + 1], to - from) == (6, 0x23, 23) {
            hiss = Some(from + VOLUME);
        }
        if let Some(p) = s.within(&s.recordings, h).iter().find(|p| u32_at(&s.d, **p + 4).is_ok_and(|r| HISS.contains(&r))) {
            bank = u32_at(&s.d, *p).ok();
        }
        todo.extend(s.named(h).map(|n| n.1));
    }
    let end = s.references.get(u32_at(&s.d, round?).ok()? as usize)?.0;
    let own = s.at.get(&end).filter(|a| {
        let named = s.places.iter().filter(|p| u32_at(&s.d, **p).ok().and_then(|r| s.references.get(r as usize)).is_some_and(|r| r.0 == end)).count();
        s.d[a.0] == 12 && a.1 - a.0 == 17 && s.d[a.0 + 1..a.0 + 4] == [9, 0, 0x20] && named == 1
    });
    Some(Blower { round: round?, hiss: hiss?, own: own.map(|a| a.0), bank: bank? })
}

/// The recordings of `HISSES` that go round and round and that no sound of the game names.
fn spare_rounds(t: &Tables, bank: &Bank) -> Vec<u32> {
    let s = &t.sounds;
    let used: HashSet<u32> = s.recordings.iter().filter_map(|p| u32_at(&s.d, *p + 4).ok()).map(|r| r & ID).collect();
    let like = bank.head(HISS[0] & ID);
    let fits = |n: &u32| bank.head(*n).zip(like.as_ref()).is_some_and(|(h, l)| h.codec == l.codec && h.channels == l.channels && h.looped && (2.5..20.0).contains(&h.seconds()));
    let mut out: Vec<u32> = bank.names().filter(|n| !used.contains(&(n & ID)) && fits(n)).collect();
    out.sort_unstable();
    out
}

/// A group of sounds of which one is played at a time, each a little louder or quieter.
const ONE_OF: u8 = 15;
/// The most a backfire's pops are made louder, in decibels.
pub const POPS_MOST: f32 = 12.0;

/// Where the volume of each group of backfire pops under a car's engine is in the table of sounds (an i16, hundredths of a decibel; how much it
/// varies by chance comes after it). The recordings themselves are as loud as they can be: the game turns them down by 2 dB here, and further
/// up the tree.
fn pop_volumes(t: &Tables) -> Result<Vec<usize>> {
    let (s, mut engines, mut out) = (&t.sounds, HashSet::new(), BTreeSet::new());
    for car in t.objects.cars()? {
        engines.extend(t.objects.car(car).ok().and_then(|c| c.slots.get(&joaat("engine")).map(|s| s.1)));
    }
    let pops: HashSet<u32> = crate::backfire::BANGS.iter().chain(&crate::backfire::CRACKLES).map(|i| unhex(i)).collect::<Result<_>>()?;
    let mut seen = HashSet::new();
    let mut todo: Vec<u32> = engines.iter().flat_map(|e| t.objects.named(*e)).filter(|n| n.2 & 2 != 0).map(|n| n.1).collect();
    while let Some(h) = todo.pop() {
        if !seen.insert(h) {
            continue;
        }
        todo.extend(s.named(h).filter(|n| n.2 & 2 != 0).map(|n| n.1));
        let Some(&(from, to)) = s.at.get(&h).filter(|r| s.d[r.0] == ONE_OF) else { continue };
        if s.named(h).any(|n| s.plays(n.1).any(|r| pops.contains(&r.1))) {
            // -200, 200, and 30 ms of delay by chance: after the group's flags, or after a longer head
            let head = &s.d[from..to.min(from + 24)];
            let at = head.windows(6).position(|w| w == [0x38, 0xFF, 0xC8, 0, 0x1E, 0]).context(other_layout())?;
            out.insert(from + at);
        }
    }
    ensure!(!out.is_empty(), other_layout());
    Ok(out.into_iter().collect())
}

/// Where a turbo names its blow-off valve. The turbo's code starts it once as the throttle closes after boost, 0.75 s apart at least (read in the
/// game's program, 1.0.2.1, 2027-01-02: KNOWLEDGE). All 40 turbos of the game name e38fcf16 there, which plays nothing.
const DUMP: usize = 52;
/// What each spare turbo gets for a valve, by its place among them: a wrapper (type 6, as a whistle's) and the end of a sound (type 12, 13 bytes) that only
/// engines and turbos no car has lead to, not even those that converted cars get (`spare_engines`); and a recording of `HISSES` of 3 s or more, played
/// once, that no sound of the game names.
const VALVES: [(u32, u32, u32); 4] = [
    (0x7bfa_8e69, 0x1dbd_925e, 0x14d9_1cb7),
    (0x9589_5bdc, 0x2fef_36c1, 0x1a01_6208),
    (0xdd88_9b3b, 0x4f90_5968, 0x012c_b2e9),
    (0xfddd_f674, 0x60e7_fc17, 0x0e04_4c9f),
];
/// Between a valve's wrapper and its end, a sound (type 30) that is silent while the driver has a foot on the gas: the game shuts the throttle for a
/// quarter of a second at each gear change too, and the valve would be heard there. For each of `VALVES` one that only parts no car has lead to.
const GATES: [u32; 4] = [0x15b4_88ac, 0xd473_50b7, 0x6895_f1f6, 0x537f_3d42];
/// One of the game's own that is so, from `SHUT` on: as loud as ever with the pedal up, nothing from 2% on.
const PEDAL_UP: u32 = 0x6d9c_9a01;
const SHUT: usize = 10;
/// How loud it is at the least, from `SHUT` on: 0.00001 in the game's own. A sound that starts so quiet is dropped for good, and now and then the pedal
/// comes up in the very frame the valve opens (one lift-off of 11 in a recorded run): -40 dB isn't heard either, and goes on.
const LEAST: usize = 32;
const HUSHED: f32 = 0.01;
/// How far the pedal is down, 0 to 1. It stays down in a gear change, when the throttle (0x740fcf70) doesn't.
const PEDAL: u32 = 0x02b4_e5aa;
/// How loud a flutter is at 0 dB, both of a turbo's volumes together, in hundredths of a decibel, for one in the middle of what the ear hears (`quieter`).
/// Measured in the game (2027-01-02, a converted car): this is about as loud to the ear as its engine with the throttle closed.
const FLUTTER: i32 = 1_650;
/// The most of a flutter that is played: while one plays the game starts no other, so a long one from a gear change would hold up the lift-off's.
const FLUTTER_SECONDS: f32 = 1.0;
/// What a turbo tells its sounds all the time: its boost, and how far its valve is armed. The second one is boost again in every car of the game, but falls
/// to nothing the moment a valve's sound starts: a whistle that follows it stops dead there, and with it much of what is heard of the engine.
const BOOST: u32 = 0x5ECF_02F8;
const ARMED: u32 = 0x2E05_3E74;
/// The curve that arms the valve from the boost: nothing up to 0.22. A car's own (from 0.05) arms it again after it has played, while the boost still falls.
const ARMS: u32 = 0x6BBE_C7DC;
/// How fast a turbo's boost falls at least, in tenths a second: under 0.22 in half a second. A valve that had to wait for the one before it starts no later,
/// and none plays a second time (0.75 s after the first at least).
const FALL: f32 = 0.16;

/// Where the sounds under a turbo's whistle name what they follow as `ARMED`.
fn armed(t: &Tables, whistle: u32) -> Vec<usize> {
    let s = &t.sounds;
    let (mut todo, mut seen, mut out) = (vec![whistle], HashSet::new(), Vec::new());
    while let Some(h) = todo.pop() {
        let Some(&(from, to)) = s.at.get(&h).filter(|_| seen.insert(h)) else { continue };
        // type 30: from 0 to 1 comes after the name
        if s.d[from] == 30 {
            let like = [ARMED.to_le_bytes(), 0f32.to_le_bytes(), 1f32.to_le_bytes()].concat();
            out.extend(s.d[from..to].windows(12).enumerate().filter(|w| w.1 == like).map(|w| from + w.0));
        }
        todo.extend(s.named(h).map(|n| n.1));
    }
    out
}

/// A blow-off valve for a spare turbo: the sound, where it is in the table, and what is under it.
struct Valve {
    /// The row the turbo names it by.
    row: u32,
    wrapper: usize,
    /// The row of its end, and where that is.
    end_row: u32,
    end: usize,
    recording: u32,
    /// The row of its gate, where that is, and what it becomes after its name of what is under it.
    gate_row: u32,
    gate: usize,
    shut: Vec<u8>,
}

/// The valve of the spare turbo `nth`, for one that names it where `turbo` does; None: the game has other sounds than it had.
fn valve(t: &Tables, turbo: u32, nth: usize, bank: &Bank) -> Option<Valve> {
    let &(wrapper, end, recording) = VALVES.get(nth)?;
    let (o, s) = (&t.objects, &t.sounds);
    let of = |list: &[(u32, u32)], at: usize, d: &[u8]| list.get(u32_at(d, at).ok()? as usize).map(|r| r.1);
    let row = |list: &[(u32, u32)], name: u32, kind: u32| list.iter().position(|r| *r == (name, kind)).map(|r| r as u32);
    let &(w, w_end) = s.at.get(&wrapper)?;
    let &(e, e_end) = s.at.get(&end)?;
    let fits = w_end - w == 23 && s.d[w..w + VOLUME] == [6, 11, 0, 4, 4] && e_end - e == 13 && s.d[e..e + 2] == [12, 0] && s.plays(end).count() == 1;
    let like = bank.head(HISS[0] & ID)?;
    let head = bank.head(recording).filter(|h| !h.looped && h.codec == like.codec && h.channels == 1)?;
    if !fits || head.seconds() < 2.5 {
        return None;
    }
    // the gate: what is under it is named at +2, and nothing else
    let name = *GATES.get(nth)?;
    let &(g, g_end) = s.at.get(&name)?;
    let &(m, m_end) = s.at.get(&PEDAL_UP)?;
    let mut shut = s.d[m..m_end].get(SHUT..)?.to_vec();
    if f32::from_bits(u32_at(&shut, LEAST).ok()?) != 0.000_01 {
        return None;
    }
    shut[LEAST..LEAST + 4].copy_from_slice(&HUSHED.to_le_bytes());
    let fits = s.d[g..g + 2] == [30, 0] && s.named(name).map(|n| n.0 - g).eq([2]) && s.plays(name).count() == 0 && g_end - g > 6 + shut.len() + 3;
    if !fits || s.d[m] != 30 || shut.first() != Some(&1) || u32_at(&shut, 1).ok()? != PEDAL {
        return None;
    }
    let kind = of(&o.references, o.at.get(&turbo)?.0 + DUMP, &o.d)?;
    let under = of(&s.references, w + BELOW, &s.d)?;
    Some(Valve { row: row(&o.references, wrapper, kind)?, wrapper: w, end_row: row(&s.references, end, under)?, end: e, recording, gate_row: row(&s.references, name, under)?, gate: g, shut })
}

/// A file that goes into a recording of `HISSES`.
struct Blown {
    recording: u32,
    file: PathBuf,
    /// Played once, not round and round.
    once: bool,
}

/// The changes to the two tables for the cars' `tunes`, on top of `words`, and which spare each took.
fn tune(t: &Tables, tunes: &[Tune], taken: &[String], valves: Option<&Bank>, words: &mut BTreeMap<usize, (u32, u32)>, sounds: &mut BTreeMap<usize, (u32, u32)>) -> Result<(Vec<Value>, Vec<Blown>)> {
    let mut blown = Vec::new();
    let d = &t.objects.d;
    let mut taken: HashSet<u32> = taken.iter().map(|h| unhex(h)).collect::<Result<_>>()?;
    let spares = spare_turbos(t)?;
    let mut out = Vec::new();
    // those that keep the one they had choose first
    let mut order: Vec<&Tune> = tunes.iter().collect();
    order.sort_by_key(|x| x.spare.is_none());
    for x in order {
        let car = t.objects.car(unhex(&x.car)?)?;
        // the object a slot names, after the swaps
        let named = |slot: &str| -> Result<(usize, u32)> {
            let &(at, object) = car.slots.get(&joaat(slot)).with_context(|| format!("the car has no {slot}"))?;
            let now = words.get(&at).and_then(|w| t.objects.references.get(w.1 as usize)).map_or(object, |r| r.0);
            Ok((at, now))
        };
        let turbo = named("turbo");
        let mut said = json!({ "car": x.car });
        let more = x.turbo.is_some() || x.clear || x.whistle.is_some();
        // without a turbo of its own a flutter is only in the engine's recordings
        let can = turbo.as_ref().is_ok_and(|n| t.objects.at.get(&n.1).is_some_and(|r| d[r.0] == TURBO)) && spares.iter().any(|s| !taken.contains(&s.0));
        if more || (x.flutter.is_some() && can) {
            let (slot, turbo) = turbo?;
            let place = t.objects.at.get(&turbo).filter(|r| d[r.0] == TURBO && r.1 - r.0 == 24).context("this car has no turbo in the game")?.0;
            let levels: Vec<(usize, u32)> = t.objects.named(turbo).map(|n| (n.0 - place, n.1)).collect();
            // the most upgraded one is what all of its levels become, stock too: there are too few spares for one each, and the game takes the
            // stock one for parts that say no level (seen with the last turbo of penumbraff's shop, 2026-12-22)
            let like = levels.iter().find(|l| l.0 == 20).filter(|l| t.objects.at.get(&l.1).is_some_and(|r| d[r.0] == WHISTLE)).context("this car has no turbo in the game")?.1;
            let had = x.spare.as_deref().map(unhex).transpose()?;
            // Forza's whistle needs one whose own can be filtered
            let fits = |w: u32| x.whistle.is_none() || blower(t, w).is_some_and(|b| b.own.is_some());
            let free = || spares.iter().filter(|s| !taken.contains(&s.0) && fits(s.1));
            let none = if x.whistle.is_some() { "every turbo of the game that can have another whistle is taken by other mods. Choose the game's whistle for one of them" } else { "every spare turbo of the game is taken by other mods. Set one of them back to the game's own turbo" };
            let &(spare, whistle, idle) = free().find(|s| Some(s.0) == had).or_else(|| free().next()).context(none)?;
            taken.insert(spare);
            let (from, to) = (t.objects.at[&like], t.objects.at[&spare]);
            let refs = |h: u32, at: usize| t.objects.named(h).map(|n| n.0 - at).collect::<Vec<_>>();
            ensure!(from.1 - from.0 == 72 && to.1 - to.0 == 72 && refs(like, from.0) == refs(spare, to.0), other_layout());
            for o in (4..72).step_by(4).filter(|o| *o != 16) {
                let now = u32_at(d, from.0 + o)?;
                words.insert(to.0 + o, (u32_at(d, to.0 + o)?, now));
            }
            let s = &t.sounds.d;
            let nth = spares.iter().position(|s| s.0 == spare).unwrap();
            if let (Some(file), Some(bank)) = (&x.flutter, valves) {
                if let (Some(v), Some(b)) = (valve(t, like, nth, bank), blower(t, whistle)) {
                    words.insert(to.0 + DUMP, (u32_at(d, to.0 + DUMP)?, v.row));
                    let more = if x.flutter_gain.is_finite() { (x.flutter_gain.clamp(-24.0, 12.0) * 100.0).round() as i32 } else { 0 };
                    let under = u32_at(d, from.0 + 12)? as i32;
                    ensure!((-6_000..=1_000).contains(&under), other_layout());
                    let [lo, hi] = ((FLUTTER + more + x.quieter - under) as i16).to_le_bytes();
                    for (at, now) in [
                        (v.wrapper + VOLUME - 1, u32::from_le_bytes([s[v.wrapper + VOLUME - 1], lo, hi, s[v.wrapper + VOLUME + 2]])),
                        (v.wrapper + BELOW, v.gate_row),
                        (v.gate + 2, v.end_row),
                        (v.end + 2, b.bank),
                        (v.end + 6, v.recording),
                    ] {
                        sounds.insert(at, (u32_at(s, at)?, now));
                    }
                    for (i, four) in v.shut.chunks(4).enumerate() {
                        let at = v.gate + 6 + 4 * i;
                        let mut now = s[at..at + 4].to_vec();
                        now[..four.len()].copy_from_slice(four);
                        sounds.insert(at, (u32_at(s, at)?, u32_at(&now, 0)?));
                    }
                    // the whistle goes on when the valve opens, and the valve opens once
                    let follow = armed(t, whistle);
                    let kind = t.objects.references.get(u32_at(d, to.0 + 60)? as usize).context(other_layout())?.1;
                    let arms = t.objects.references.iter().position(|r| *r == (ARMS, kind)).context(other_layout())? as u32;
                    ensure!(!follow.is_empty(), other_layout());
                    for at in follow {
                        sounds.insert(at, (ARMED, BOOST));
                    }
                    words.insert(to.0 + 60, (u32_at(d, to.0 + 60)?, arms));
                    let fall = f32::from_bits(u32_at(d, from.0 + 32)?).max(FALL);
                    words.insert(to.0 + 32, (u32_at(d, to.0 + 32)?, fall.to_bits()));
                    blown.push(Blown { recording: v.recording, file: file.clone(), once: true });
                    said["valve"] = json!(true);
                }
            }
            // the whistle, as loud as it is wanted
            let of = t.objects.named(like).find(|n| n.0 == from.0 + 16).context("the turbo has no whistle")?.1;
            let (a, b) = (*t.sounds.at.get(&of).context("the turbo's whistle is missing")?, t.sounds.at[&whistle]);
            ensure!(a.1 - a.0 == 23 && s[a.0..a.0 + VOLUME] == s[b.0..b.0 + VOLUME], other_layout());
            let mut new = s[a.0..a.1].to_vec();
            let (was, under) = (i32::from(i16::from_le_bytes([new[VOLUME], new[VOLUME + 1]])), u32_at(d, from.0 + 12)? as i32);
            ensure!((0..6_000).contains(&was) && (-6_000..=1_000).contains(&under), other_layout());
            let forward = if x.whistle.is_some() { FORWARD_FORZA } else if x.clear { FORWARD } else { 0 };
            let now = turbo_volume(was, under, x.turbo.unwrap_or(0.0), forward);
            new[VOLUME..VOLUME + 2].copy_from_slice(&now.to_le_bytes());
            // it keeps what is under the spare (`BELOW`), where the changes go, with the car's whistle in it
            for o in (3..23).step_by(4).filter(|o| *o != BELOW) {
                sounds.insert(b.0 + o, (u32_at(s, b.0 + o)?, u32_at(&new, o)?));
            }
            // the car's own turbo, or one no car has where others share the car's
            let shared = t.objects.cars()?.into_iter().filter(|c| t.objects.car(*c).is_ok_and(|c| c.slots.get(&joaat("turbo")).is_some_and(|s| s.1 == turbo))).count() > 1;
            let kind = |at: usize| -> Result<u32> { Ok(t.objects.references.get(u32_at(d, at)? as usize).context("a turbo names no row")?.1) };
            let row = |h: u32, kind: u32| -> Result<u32> { Ok(t.objects.references.iter().position(|r| r.0 == h && r.1 == kind).with_context(|| format!("{h:08x} can't be named by a car"))? as u32) };
            let into = if shared { t.objects.at[&idle].0 } else { place };
            if shared {
                ensure!(t.objects.at[&idle].1 - into == 24, other_layout());
                words.insert(into + 4, (u32_at(d, into + 4)?, u32_at(d, place + 4)?));
                words.insert(slot, (u32_at(d, slot)?, row(idle, kind(slot)?)?));
            }
            // a level without a turbo stays without
            for o in [8, 12, 16, 20] {
                let has = levels.iter().any(|l| l.0 == o && t.objects.at.get(&l.1).is_some_and(|r| d[r.0] == WHISTLE));
                let now = if has { row(spare, kind(place + o)?)? } else { u32_at(d, place + o)? };
                words.insert(into + o, (u32_at(d, into + o)?, now));
            }
            let other = "the game's turbo is made in another way";
            let (mine, cars) = (blower(t, whistle).context(other)?, blower(t, of).context(other)?);
            let mut set = |at: usize, now: u32| -> Result<()> { sounds.insert(at, (u32_at(s, at)?, now)).map_or(Ok(()), |_| bail!(other)) };
            // the hiss stays as loud as the game has it: brought forward with the whistle, the car hissed at -36 dB while it idled at -47
            let hiss = i32::from(i16::from_le_bytes([s[cars.hiss], s[cars.hiss + 1]])) - (i32::from(now) - was).max(0);
            let [a, b] = (hiss.clamp(-10_000, 0) as i16).to_le_bytes();
            set(mine.hiss, u32::from_le_bytes([a, b, s[mine.hiss + 2], s[mine.hiss + 3]]))?;
            if x.whistle.is_none() {
                set(mine.round, u32_at(s, cars.round)?)?;
            }
            // a whistle of its own, in a recording no sound names, that goes with this spare: other mods' have others
            if let (Some(bank), Some(file)) = (valves, &x.whistle) {
                let rounds = spare_rounds(t, bank);
                let own = mine.own.context(other)?;
                ensure!(rounds.len() > nth, other);
                let [a, b] = ROUND_FILTER.to_le_bytes();
                set(own + CUT - 2, u32::from_le_bytes([s[own + CUT - 2], s[own + CUT - 1], a, b]))?;
                set(own + CUT + 2, mine.bank)?;
                set(own + CUT + 6, rounds[nth])?;
                blown.push(Blown { recording: rounds[nth], file: file.clone(), once: false });
            }
            said["spare"] = json!(hex(spare));
        }
        out.push(said);
    }
    Ok((out, blown))
}

/// The mod's files: the changed table of which car sounds how, and the banks with other recordings.
pub fn build(game: &Path, names: Option<PathBuf>, plan: &Plan, out: &Path) -> Result<Value> {
    ensure!(!plan.swaps.is_empty() || !plan.sounds.is_empty() || !plan.places.is_empty() || !plan.tunes.is_empty() || plan.pops != 0.0, "nothing was changed");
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
    let (mut tuned, mut shared) = (Vec::new(), Vec::new());
    if !plan.swaps.is_empty() || !plan.places.is_empty() || !plan.tunes.is_empty() || plan.pops != 0.0 {
        status("Changing which car sounds how...");
        let tables = audio.tables()?;
        let objects = &tables.objects;
        let mut words = BTreeMap::new();
        for s in &plan.swaps {
            ensure!(SLOTS.contains(&s.slot.as_str()), "{} isn't a sound of cars", s.slot);
            let slot = joaat(&s.slot);
            // an object of its own (a spare engine, `spare_engines`): named by its row of the kind the slot names now
            if let Some(object) = s.from.strip_prefix(SPARE) {
                let (object, car) = (unhex(object)?, objects.car(unhex(&s.car)?)?);
                let Some(&(at, _)) = car.slots.get(&slot) else {
                    missing.push(json!({ "car": s.car, "slot": s.slot }));
                    continue;
                };
                let was = u32_at(&objects.d, at)?;
                let kinds = objects.references.get(was as usize).context("the car's slot names no row")?.1;
                let row = objects.references.iter().position(|r| r.0 == object && r.1 == kinds).with_context(|| format!("{object:08x} can't be named by a car"))?;
                words.insert(at, (was, row as u32));
                continue;
            }
            let (car, from) = (objects.car(unhex(&s.car)?)?, objects.car(unhex(&s.from)?)?);
            match (car.slots.get(&slot), from.slots.get(&slot)) {
                // from the game's own table, not from what a swap before this one has changed
                (Some(a), Some(b)) => {
                    words.insert(a.0, (u32_at(&objects.d, a.0)?, u32_at(&objects.d, b.0)?));
                }
                _ => missing.push(json!({ "car": s.car, "slot": s.slot })),
            }
        }
        shared = place(objects, &plan.places, &mut words)?;
        let mut others = BTreeMap::new();
        let valves = if plan.tunes.iter().any(|t| t.whistle.is_some() || t.flutter.is_some()) { Some(audio.bank(HISSES)?) } else { None };
        let blown;
        let mut tunes = plan.tunes.clone();
        for t in &mut tunes {
            if let Some(file) = &t.flutter {
                t.quieter = quieter(&flutter_sound(file, (FLUTTER_SECONDS * 48_000.0) as usize).with_context(|| file.display().to_string())?);
            }
        }
        (tuned, blown) = tune(&tables, &tunes, &plan.taken, valves.as_ref(), &mut words, &mut others)?;
        if let Some(bank) = valves {
            let (archive, name) = HISSES.split_once('/').unwrap();
            let order: Vec<u32> = bank.names().collect();
            for Blown { recording: id, file, once } in blown {
                // one file each: the installer puts those of several mods together. No more pages than the recording had: a bank larger than
                // the game's own isn't heard at all, and this one has its crashes too
                let frames = bank.head(id).map_or(0, |h| h.heard as usize);
                let size = bank.opus_packet(HISS[0] & ID).unwrap_or(160).min(bank.fitting_packet(id, frames).unwrap_or(0));
                let mut samples = if once { flutter_sound(&file, frames.min((FLUTTER_SECONDS * 48_000.0) as usize)) } else { whistle_sound(&file, frames) }.with_context(|| file.display().to_string())?;
                // one that goes round stays exactly as long as it was: the installer leaves where it does. A valve ends with its sound: the game
                // starts no other before its end, silence or not
                if !once {
                    samples.resize(frames, 0.0);
                }
                let packets = crate::opus::encode(&samples, 1, size)?;
                let nth = order.iter().position(|n| *n == id).unwrap();
                write(format!("{ARCHIVE}/sfx/{archive}.rpf/{name}/{nth:03}_{id:08x}.opus"), &crate::opus::ogg(&packets, 1, samples.len()))?;
            }
        }
        if plan.pops != 0.0 {
            ensure!(plan.pops.is_finite(), "the pops' loudness isn't a number");
            let by = (plan.pops.clamp(-POPS_MOST, POPS_MOST) * 100.0).round() as i16;
            for at in pop_volumes(&tables)? {
                let d = &tables.sounds.d;
                let [a, b] = (i16::from_le_bytes([d[at], d[at + 1]]) + by).to_le_bytes();
                others.insert(at, (u32_at(d, at)?, u32::from_le_bytes([a, b, d[at + 2], d[at + 3]])));
            }
        }
        // what is already so stays out
        words.retain(|_, w| w.0 != w.1);
        others.retain(|_, w| w.0 != w.1);
        if !others.is_empty() {
            let words: Vec<Value> = others.iter().map(|(at, w)| json!([at, w.0, w.1])).collect();
            write(format!("{ARCHIVE}/{METADATA}.rpf/{SOUNDS:016x}.vcsadd"), &serde_json::to_vec(&json!({ "words": words }))?)?;
        }
        let mut d = tables.objects.d;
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
    // a flutter that the turbo plays isn't in the engine's recordings as well, where it came late and under the engine
    let has = |car: &str| tuned.iter().any(|said: &Value| said["car"] == json!(car) && said["valve"] == json!(true));
    let mixed: HashSet<&PathBuf> = plan.tunes.iter().filter(|t| !has(&t.car)).filter_map(|t| t.flutter.as_ref()).collect();
    let by_turbo: HashSet<&PathBuf> = plan.tunes.iter().filter_map(|t| t.flutter.as_ref()).filter(|f| !mixed.contains(f)).collect();
    let mut sounds = plan.sounds.clone();
    sounds.retain_mut(|c| {
        if !c.flutter.as_ref().is_some_and(|f| by_turbo.contains(f)) {
            return true;
        }
        c.flutter = None;
        c.file.is_some() || c.gain.abs() >= 0.01
    });
    let mut limited = Vec::new();
    let banks: BTreeSet<&str> = sounds.iter().map(|s| s.bank.as_str()).collect();
    for path in banks {
        let mut bank = audio.bank(path)?;
        let changes: Vec<&Change> = sounds.iter().filter(|s| s.bank == path).collect();
        let room = if path.starts_with("core.vehicles.engines/") { audio.room(bank.size())? } else { None };
        let mut all: Vec<(&Change, u32, Made)> = Vec::new();
        // the slow part for all of them at once, each from the game's own bank: no recording is changed twice
        let encoded: Vec<Result<(u32, Made, crate::bank::Encoded)>> = changes
            .par_iter()
            .map(|s| {
                let file = s.name();
                status(&format!("Putting {file} into {path}..."));
                let made = s.make(&bank).with_context(|| file.clone())?;
                let id = unhex(&s.id)?;
                let new = bank.encoded(id, &made.samples, made.grains.as_ref(), None).with_context(|| file)?;
                Ok((id, made, new))
            })
            .collect();
        for (s, e) in changes.iter().zip(encoded) {
            let (id, mut made, new) = e?;
            let file = s.name();
            bank.take(new);
            if fits_only(path) {
                fit(&mut bank, id, &mut made).with_context(|| file.clone())?;
            }
            if made.limited {
                limited.push(json!({ "bank": path, "id": s.id }));
            }
            all.push((s, id, made));
        }
        let mut data = if fits_only(path) { bank.write_in_place()? } else { bank.write()? };
        if let Some(room) = room {
            // about how large the sounds are with `long` of the game's length at most and `bits` a frame, against now
            let game: Vec<f64> = if data.len() > room { all.par_iter().map(|(_, id, _)| bank.decode_original(*id).map_or(f64::MAX, |o| o.0.seconds())).collect() } else { Vec::new() };
            let weigh = |long: f64, bits: usize| -> f64 {
                all.iter().zip(&game).map(|((_, _, m), own)| (m.samples.len() as f64 / f64::from(crate::xma::RATE)).min(own * long) * bits as f64).sum()
            };
            let now = weigh(f64::MAX, crate::bank::XMA_BITS);
            let sizes: Vec<f64> = SMALLER.iter().map(|(long, bits)| weigh(*long, *bits) / now * data.len() as f64).collect();
            for ((long, bits), size) in SMALLER.into_iter().zip(sizes) {
                if data.len() <= room {
                    break;
                }
                // not worth making: far too large still
                if size > room as f64 * 1.08 {
                    continue;
                }
                status(&format!("Making {path} small enough for the game..."));
                let smaller: Vec<Result<crate::bank::Encoded>> =
                    all.par_iter().map(|(s, id, made)| s.encoded(&bank, *id, made, bank.head(*id).filter(|h| h.codec == XMA2).map(|_| bits), Some(long))).collect();
                for new in smaller {
                    bank.take(new?);
                }
                data = bank.write()?;
            }
            ensure!(data.len() <= room, "{path} would have {} bytes, and the game has room for {room}: use shorter sounds", data.len());
        }
        if fits_only(path) {
            ensure!(data.len() == bank.size(), "{path} changed its size ({} bytes, the game's {})", data.len(), bank.size());
        }
        let back = Bank::new(data.clone())?;
        changes.par_iter().try_for_each(|s| bank.check(&back, unhex(&s.id)?).with_context(|| s.name()))?;
        let Some((archive, name)) = path.split_once('/') else { bail!("a bank is archive/name") };
        write(format!("{ARCHIVE}/sfx/{archive}.rpf/{name}"), &data)?;
    }
    Ok(json!({ "files": files, "missing": missing, "limited": limited, "tuned": tuned, "shared": shared }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cars_exhaust_is_heard_where_it_is() {
        // three cars: 1 has engine 21, 2 and 3 share engine 22
        let (mut d, mut at, mut places) = (Vec::<u8>::new(), HashMap::new(), Vec::new());
        let references: Vec<(u32, u32)> = vec![(11, 0), (12, 0), (13, 0), (21, 0), (22, 0)];
        let word = |d: &mut Vec<u8>, v: u32| d.extend(v.to_le_bytes());
        for v in [0, 3, 1, 0, 2, 0, 3, 0] {
            word(&mut d, v);
        }
        at.insert(CARS, (0, d.len()));
        for car in 1..=3u32 {
            let o = d.len();
            for v in [0, 0, 0, car - 1] {
                word(&mut d, v);
            }
            at.insert(car, (o, o + 16));
            places.push(o + 12);
            for v in [0, 1, joaat("engine"), if car == 1 { 3 } else { 4 }] {
                word(&mut d, v);
            }
            at.insert(10 + car, (o + 16, o + 32));
            places.push(o + 28);
        }
        for engine in [21, 22] {
            let o = d.len();
            d.extend([ENGINE_OBJECT; 1]);
            d.resize(o + 64, 0);
            d[o + EXHAUST_AT + 4..o + EXHAUST_AT + 8].copy_from_slice(&(-3.5f32).to_le_bytes());
            at.insert(engine, (o, o + 64));
        }
        let o = Objects { d, at, references, places, recordings: Vec::new() };
        let put = |car: u32, exhaust| Placed { car: format!("{car:08x}"), exhaust };
        let mut words = BTreeMap::new();
        assert!(place(&o, &[put(1, [0.5, 1.75, -0.25])], &mut words).unwrap().is_empty());
        let at = o.at[&21].0;
        let new = |k: usize| f32::from_bits(words[&(at + k)].1);
        assert_eq!([0, 4, 8].map(|k| new(EXHAUST_AT + k)), [0.5, 1.75, -0.25]);
        assert_eq!([0, 4, 8].map(|k| new(ENGINE_AT + k)), [0.0; 3]);
        assert_eq!(words.len(), 6);
        // one that another car has too would move for both
        let mut words = BTreeMap::new();
        assert_eq!(place(&o, &[put(2, [0.0; 3])], &mut words).unwrap(), ["00000002"]);
        assert!(words.is_empty());
        assert!(place(&o, &[put(1, [f32::NAN; 3])], &mut words).is_err());
    }

    #[test]
    fn a_whistle_goes_round_without_a_seam() {
        let file = std::env::temp_dir().join(format!("vcs-whistle-{}.wav", std::process::id()));
        let x: Vec<f32> = (0..70_000).map(|i| 0.3 * (i as f32 * 0.21).sin()).collect();
        std::fs::write(&file, audio_file::wav(&x, 1, 48_000)).unwrap();
        let y = whistle_sound(&file, 288_000);
        std::fs::remove_file(&file).unwrap();
        let y = y.unwrap();
        assert_eq!(y.len(), 288_000);
        // no step over the end that isn't in the middle too
        let most = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
        assert!((y[0] - y[y.len() - 1]).abs() <= most);
        let strong = (y.iter().map(|v| v * v).sum::<f32>() / y.len() as f32).sqrt();
        assert!((strong - WHISTLE_LEVEL).abs() < 0.01 && peak(&y) <= 0.8);
    }

    #[test]
    fn a_turbo_is_never_much_louder_than_the_games() {
        // the game's own two volumes add up to 12 to 22 dB; whatever a mod asks for, 39 is the most
        for (was, under) in [(2900, -1000), (2200, 0), (1200, 0), (2000, 0)] {
            for more in [3.0, 12.0, 24.0, 1e9, f32::INFINITY, f32::NAN, 0.0, -24.0] {
                assert!([0, FORWARD, FORWARD_FORZA].iter().all(|f| i32::from(turbo_volume(was, under, more, *f)) + under <= LOUDEST), "{was} {under} {more}");
            }
        }
        assert_eq!((turbo_volume(2900, -1000, 0.0, 0), turbo_volume(2000, 0, 2.0, 0), turbo_volume(2000, 0, 3.0, FORWARD_FORZA)), (2900, 2200, 3600));
    }

    #[test]
    fn a_bank_has_the_room_of_the_largest_of_its_kind() {
        let rows: [[u32; 6]; 4] = [[1, 700, 700, 0x800, 7, 1], [2, 1200, 1200, 0x800, 7, 1], [3, 900, 900, 0x800, 9, 1], [4, 2500, 2500, 0x800, 9, 1]];
        let table: Vec<u8> = [5u32, 6, 7].iter().chain(rows.iter().flatten()).flat_map(|w| w.to_le_bytes()).collect();
        assert_eq!((largest(&table, 700), largest(&table, 900), largest(&table, 2500), largest(&table, 1)), (Some(1200), Some(2500), Some(2500), None));
    }
}

#[cfg(test)]
mod research {
    use super::*;

    fn snr(a: &[f32], b: &[f32]) -> f64 {
        let (mut s, mut n) = (0f64, 0f64);
        for (x, y) in a.iter().zip(b) {
            s += f64::from(*x).powi(2);
            n += f64::from(x - y).powi(2);
        }
        10.0 * (s / n.max(1e-12)).log10()
    }

    /// The game's own recordings, coded again as they are and with the fewest bits a bank is given, pass for the same ones. Prints those that don't.
    #[test]
    #[ignore = "needs the game"]
    fn the_games_recordings_pass_the_check() {
        let (Ok(game), Ok(work)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK")) else { return };
        let index: Value = serde_json::from_slice(&std::fs::read(Path::new(&work).join("index/sounds.json")).unwrap()).unwrap();
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let mut of: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for r in index["recordings"].as_array().unwrap() {
            of.entry(r["bank"].as_str().unwrap().to_owned()).or_default().push(unhex(r["id"].as_str().unwrap()).unwrap());
        }
        let step = (of.len() / 60).max(1);
        let of: Vec<_> = of.into_iter().collect();
        let done: Vec<(u8, bool)> = of
            .par_iter()
            .enumerate()
            .filter(|(i, _)| i % step == 0)
            .flat_map_iter(|(_, (path, ids))| {
                let first = audio.bank(path).unwrap();
                let bytes = first.write().unwrap();
                let mut out = Vec::new();
                for &id in ids.iter().step_by((ids.len() / 6).max(1)) {
                    let Some(h) = first.head(id) else { continue };
                    let Ok((_, x)) = first.decode(id) else { continue };
                    let g = first.grains(id).unwrap();
                    for size in [None, Some(if h.codec == XMA2 { 1000 } else { 80 })] {
                        let mut bank = Bank::new(bytes.clone()).unwrap();
                        let Ok(new) = bank.encoded(id, &x, g.as_ref(), size) else { continue };
                        bank.take(new);
                        let good = bank.check(&Bank::new(bank.write().unwrap()).unwrap(), id).is_ok();
                        if !good {
                            println!("{path} {id:08x} codec {} {:.2} s peak {:.3} size {size:?}", h.codec, h.seconds(), peak(&x));
                        }
                        out.push((h.codec, good));
                    }
                }
                out
            })
            .collect();
        let mut sum: BTreeMap<u8, (usize, usize)> = BTreeMap::new();
        for (c, good) in done {
            let e = sum.entry(c).or_default();
            e.0 += 1;
            e.1 += good as usize;
        }
        println!("by codec, coded and passed: {sum:?}");
    }

    /// Research, read only: the form of the game's engine recordings (codec, rate, bit rate) and how near ours come to
    /// them. `VCS_GAME=<game> VCS_WORK=<work with index/sounds.json> cargo test --release research -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn engine_recordings_form() {
        let (Ok(game), Ok(work)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK")) else { return };
        let index: Value = serde_json::from_slice(&std::fs::read(Path::new(&work).join("index/sounds.json")).unwrap()).unwrap();
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let mut banks: HashMap<String, Bank> = HashMap::new();
        let mut forms: BTreeMap<(u8, u32, u8), (usize, f64, f64)> = BTreeMap::new();
        let mut tried = 0;
        let mut kinds: BTreeMap<(u8, bool, String), usize> = BTreeMap::new();
        for r in index["recordings"].as_array().unwrap() {
            let (path, id) = (r["bank"].as_str().unwrap(), r["id"].as_str().unwrap());
            if !banks.contains_key(path) {
                let Ok(b) = audio.bank(path) else { continue };
                banks.insert(path.to_owned(), b);
            }
            let bank = &banks[path];
            let id = unhex(id).unwrap();
            let Some(h) = bank.head(id) else { continue };
            let bytes = bank.sound_bytes(id).unwrap_or(0) as f64;
            let grains = bank.grains(id).ok().flatten().is_some_and(|g| !g.grains.is_empty());
            *kinds.entry((h.codec, grains, r["name"].as_str().unwrap_or("?").to_owned())).or_default() += 1;
            let e = forms.entry((h.codec, h.rate, h.channels)).or_default();
            e.0 += 1;
            e.1 += bytes * 8.0;
            e.2 += h.seconds();
            // our encoder against the game's, on the game's own sound (itself already coded once)
            if h.codec == crate::bank::XMA2 && h.rate == crate::xma::RATE && tried < 6 && r["role"].as_u64() == Some(1) {
                tried += 1;
                let (_, x) = bank.decode(id).unwrap();
                let (_, packets) = crate::xma::decode(bank.sound(id).unwrap(), h.rate).unwrap();
                let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
                let frames: Vec<_> = packets.iter().flatten().collect();
                for f in &frames {
                    *sizes.entry(format!("{:?}", f.blocks)).or_default() += 1;
                }
                let per = frames.iter().map(|f| f.bits as f64).sum::<f64>() / frames.len() as f64;
                println!("game blocks {sizes:?}; {per:.0} bits a frame, {} frames in {} packets", frames.len(), packets.len());
                let game_kbps = bytes * 8.0 / h.seconds() / 1000.0;
                for bits in [1000, 1600, 2400] {
                    let enc = crate::xma::encode(&x, bits).unwrap();
                    let (y, packets) = crate::xma::decode(&enc.data, crate::xma::RATE).unwrap();
                    let y = &y[packets[0][0].trim_start as usize..];
                    let kbps = enc.data.len() as f64 * 8.0 / (x.len() as f64 / f64::from(h.rate)) / 1000.0;
                    println!("{path} {id:08x} game {game_kbps:.0} kbit/s; ours at {bits} bits a frame: {kbps:.0} kbit/s, {:.1} dB", snr(&x, y));
                }
            }
        }
        for want in ["core.vehicles.engines/5a7e01c9e656ac6c", "core.vehicles.engines/ce32eff76817acb3"] {
            if let Ok(b) = audio.bank(want) {
                println!("game bank {want}: {} bytes", b.size());
            }
        }
        let mut sizes: Vec<usize> = banks.values().map(|b| b.size()).collect();
        sizes.sort();
        println!("engine banks: {} of them, {} to {} bytes, middle {}", sizes.len(), sizes[0], sizes[sizes.len() - 1], sizes[sizes.len() / 2]);
        for ((codec, grains, name), n) in kinds {
            println!("kind codec {codec} grains {grains} {name}: {n}");
        }
        for ((codec, rate, ch), (n, bits, secs)) in forms {
            println!("codec {codec} rate {rate} channels {ch}: {n} recordings, {:.0} kbit/s on average, {:.0} s", bits / secs / 1000.0, secs);
        }
    }
}

#[cfg(test)]
mod research_path {
    use super::*;

    /// Energy in each band, in dB against the whole.
    fn bands(x: &[f32], rate: f32) -> Vec<(u32, f64)> {
        let n = 4096;
        let edges = [0.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 6000.0, 8000.0, 12000.0, 16000.0, 24000.0];
        let mut e = vec![0f64; edges.len() - 1];
        for chunk in x.chunks_exact(n).step_by(4) {
            for k in 1..n / 2 {
                let f = k as f32 * rate / n as f32;
                let (mut re, mut im) = (0f64, 0f64);
                // a plain DFT bin: slow, but only research
                if k % 3 != 0 { continue; }
                for (i, v) in chunk.iter().enumerate() {
                    let w = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n as f64).cos();
                    let a = 2.0 * std::f64::consts::PI * (k * i) as f64 / n as f64;
                    re += f64::from(*v) * w * a.cos();
                    im -= f64::from(*v) * w * a.sin();
                }
                if let Some(b) = edges.windows(2).position(|w| f >= w[0] && f < w[1]) {
                    e[b] += re * re + im * im;
                }
            }
        }
        let all: f64 = e.iter().sum();
        edges.windows(2).zip(e).map(|(w, v)| (w[1] as u32, 10.0 * (v / all).max(1e-12).log10())).collect()
    }

    /// Research, read only: a Forza recording from its file to what the mod's bank plays, band by band.
    /// `VCS_SOURCE=<wav> VCS_BANK=<mod bank file> VCS_ID=<hex>`
    #[test]
    #[ignore]
    fn forza_to_bank() {
        let (Ok(src), Ok(bank), Ok(id)) = (std::env::var("VCS_SOURCE"), std::env::var("VCS_BANK"), std::env::var("VCS_ID")) else { return };
        let s = audio_file::Sound::read(Path::new(&src)).unwrap();
        let at48 = s.to(1, 48_000, 0.0, Some(8.0)).unwrap();
        let at32 = s.to(1, 32_000, 0.0, Some(8.0)).unwrap();
        println!("source at 48k  {:?}", bands(&at48, 48_000.0));
        println!("source at 32k  {:?}", bands(&at32, 32_000.0));
        let b = Bank::new(std::fs::read(&bank).unwrap()).unwrap();
        let (h, y) = b.decode(unhex(&id).unwrap()).unwrap();
        println!("bank ({} Hz)   {:?}", h.rate, bands(&y[..y.len().min(8 * 32_000)], h.rate as f32));
        for bits in [900, 1600, 2400, 3200] {
            let e = crate::xma::encode(&at32, bits).unwrap();
            let (z, p) = crate::xma::decode(&e.data, 32_000).unwrap();
            let z = &z[p[0][0].trim_start as usize..];
            let (mut sig, mut noise) = (0f64, 0f64);
            for (a, c) in at32.iter().zip(z) {
                sig += f64::from(*a).powi(2);
                noise += f64::from(a - c).powi(2);
            }
            let total_noise = 10.0 * (noise / sig).log10();
            let sb = bands(&at32, 32_000.0);
            let nb = bands(&at32.iter().zip(z).map(|(a, c)| a - c).collect::<Vec<_>>(), 32_000.0);
            // each band's signal over its noise, in dB
            let per: Vec<i32> = sb.iter().zip(&nb).take(9).map(|(s, n)| (s.1 - (n.1 + total_noise)).round() as i32).collect();
            println!("ours at {bits}: {:.0} kbit/s, {:.1} dB; by band {per:?}", e.data.len() as f64 * 8.0 / (at32.len() as f64 / 32000.0) / 1000.0, -total_noise);
        }
    }
}

#[cfg(test)]
mod research_loud {
    use super::*;

    #[test]
    fn the_limiter_keeps_under_the_top_and_brings_the_rest_up() {
        // sharp pulses four times a second, at three times the top, over a lower body
        let x: Vec<f32> = (0..32_000).map(|i| {
            let t = (i % 8000) as f32;
            3.0 * (-t / 20.0).exp() * if (i / 7) % 2 == 0 { 1.0 } else { -1.0 } + 0.4 * (i as f32 * 0.05).sin()
        }).collect();
        let mut y = x.clone();
        limit(&mut y, 1, 32_000.0);
        assert!(peak(&y) <= TOP + 1e-6, "{}", peak(&y));
        // the body is left as it was: 150 ms after a pulse, the gain has come back
        let calm: Vec<usize> = (0..32_000).filter(|i| (4800..7900).contains(&(i % 8000))).collect();
        let off = calm.iter().map(|&i| (x[i] - y[i]).abs()).fold(0f32, f32::max);
        assert!(off < 0.05, "{off}");
    }

    /// Research, read only: how far each change of a plan falls short of the game's loudness. `VCS_GAME`, `VCS_PLAN`
    #[test]
    #[ignore]
    fn plan_loudness() {
        let (Ok(game), Ok(plan)) = (std::env::var("VCS_GAME"), std::env::var("VCS_PLAN")) else { return };
        let plan: Plan = serde_json::from_slice(&std::fs::read(plan).unwrap()).unwrap();
        let audio = Audio::open(Path::new(&game), None).unwrap();
        for c in &plan.sounds {
            let bank = audio.bank(&c.bank).unwrap();
            let (_, old) = bank.decode(unhex(&c.id).unwrap()).unwrap();
            let made = c.make(&bank).unwrap();
            let db = |v: f32| 20.0 * v.max(1e-9).log10();
            println!("{} {}: game {:.1} dB (peak {:.1}), ours {:.1} dB (peak {:.1}){}", c.bank, c.id, db(loudness(&old)), db(peak(&old)), db(loudness(&made.samples)), db(peak(&made.samples)), if made.limited { " LIMITED" } else { "" });
        }
    }
}

#[cfg(test)]
mod research_tables {
    use super::*;

    /// Research, read only: the layout of the two files of sound objects. `VCS_GAME`
    #[test]
    #[ignore]
    fn table_layout() {
        let Ok(game) = std::env::var("VCS_GAME") else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let metadata = audio.inner(METADATA).unwrap();
        for (label, name) in [("objects", GAME_OBJECTS), ("sounds", SOUNDS)] {
            let e = metadata.entries.iter().find(|e| e.name == name).unwrap();
            let d = audio.reader.read(&metadata, e).unwrap();
            if let Ok(dir) = std::env::var("VCS_DUMP") {
                std::fs::write(Path::new(&dir).join(label), &d).unwrap();
            }
            let u = |o: usize| u32_at(&d, o).unwrap();
            println!("== {label}: {} bytes; first word {:08x}; data {} bytes", d.len(), u(0), u(4));
            let mut p = 8 + u(4) as usize;
            for k in 0..2 {
                println!("  block {k} at {p}: {} bytes", u(p));
                p += 4 + u(p) as usize;
            }
            for (what, size) in [("index", 8usize), ("rows12", 12)] {
                let n = u(p) as usize;
                let rows: Vec<u32> = (0..n).map(|i| u(p + 4 + i * size)).collect();
                let sorted = rows.windows(2).all(|w| w[0] <= w[1]);
                println!("  {what} at {p}: {n} rows of {size}, first hashes sorted: {sorted}; first {:x?}", &rows[..n.min(4)]);
                if size == 12 {
                    for i in 0..n.min(4) {
                        println!("    {:08x} {:08x} {:08x}", u(p + 4 + i * 12), u(p + 8 + i * 12), u(p + 12 + i * 12));
                    }
                }
                p += 4 + n * size;
            }
            for k in 0..if name == SOUNDS { 2 } else { 3 } {
                let n = u(p) as usize;
                let first: Vec<u32> = (0..n.min(5)).map(|i| u(p + 4 + i * 4)).collect();
                let sorted = (0..n.saturating_sub(1)).all(|i| u(p + 4 + i * 4) <= u(p + 8 + i * 4));
                println!("  list {k} at {p}: {n}, sorted {sorted}, first {first:?}");
                p += 4 + n * 4;
            }
            let n = u(p) as usize;
            println!("  references at {p}: {n} rows of 8; first {:x?}", (0..n.min(4)).map(|i| (u(p + 4 + i * 8), u(p + 8 + i * 8))).collect::<Vec<_>>());
            p += 4 + n * 8;
            let n = u(p) as usize;
            println!("  places at {p}: {n}; end at {}", p + 4 + n * 4);
            let o = Objects::new(d.clone(), name == SOUNDS).unwrap();
            // how an object starts: its type byte and the words after
            let mut kinds: BTreeMap<u8, usize> = BTreeMap::new();
            for (_, (from, _)) in o.at.iter() {
                *kinds.entry(d[*from]).or_default() += 1;
            }
            println!("  objects {} by type byte: {:?}", o.at.len(), kinds.iter().take(40).collect::<Vec<_>>());
        }
    }
}

#[cfg(test)]
mod research_spare {
    use super::*;

    /// Research, read only: engine objects (of the type cars' engines are) that no car names, whether their recordings
    /// are theirs alone and whether they have every role. Spare ones could take a converted car without a host. `VCS_GAME`
    #[test]
    #[ignore]
    fn spare_engines() {
        let Ok(game) = std::env::var("VCS_GAME") else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let t = audio.tables().unwrap();
        let mut used: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for car in t.objects.cars().unwrap() {
            if let Some((_, o)) = t.objects.car(car).ok().and_then(|c| c.slots.get(&joaat("engine")).copied()) {
                used.entry(o).or_default().push(car);
            }
        }
        let kinds: BTreeSet<u8> = used.keys().filter_map(|o| t.objects.at.get(o)).map(|r| t.objects.d[r.0]).collect();
        println!("engines named by cars: {}, their type bytes {kinds:?}", used.len());
        // every recording heard by a car's object, of any slot
        let mut heard_by_cars: HashMap<(u32, u32), usize> = HashMap::new();
        let mut car_objects: BTreeSet<u32> = BTreeSet::new();
        for car in t.objects.cars().unwrap() {
            if let Ok(c) = t.objects.car(car) {
                car_objects.extend(c.slots.values().map(|s| s.1));
            }
        }
        for o in &car_objects {
            for r in t.heard(*o).keys() {
                *heard_by_cars.entry(*r).or_default() += 1;
            }
        }
        // spares whose every recording with a role (the engine's, exhaust's) no car hears; and which of them share one
        let spares: Vec<(u32, BTreeSet<(u32, u32)>, usize)> = t
            .objects
            .at
            .iter()
            .filter(|(h, r)| kinds.contains(&t.objects.d[r.0]) && !used.contains_key(h) && r.1 - r.0 == 540)
            .filter_map(|(h, _)| {
                let heard = t.heard(*h);
                let roles: BTreeSet<u8> = heard.values().flatten().copied().collect();
                let mine: BTreeSet<(u32, u32)> = heard.iter().filter(|(_, r)| r.is_some()).map(|(k, _)| *k).collect();
                (roles.len() == ROLES.len() && mine.iter().all(|k| !heard_by_cars.contains_key(k))).then(|| (*h, mine, t.levels(*h).len()))
            })
            .collect();
        let mut seen: HashMap<(u32, u32), u32> = HashMap::new();
        let mut alone = 0;
        for (h, mine, levels) in &spares {
            let with: BTreeSet<u32> = mine.iter().filter_map(|k| seen.get(k).copied()).collect();
            if with.is_empty() {
                alone += 1;
            }
            let refs: Vec<u32> = t.objects.references.iter().filter(|r| r.0 == *h).map(|r| r.1).collect();
            let car_banks: BTreeSet<u32> = heard_by_cars.keys().map(|k| k.0).collect();
            let banks: BTreeSet<u32> = mine.iter().map(|k| k.0).collect();
            println!("  spare {h:08x}: {} role recordings, none a car's; levels {levels}; shares with earlier {with:x?}; reference rows (kinds) {refs:?}; banks {banks:x?} also cars' {}",
                mine.len(), banks.iter().all(|b| car_banks.contains(b)));
            for k in mine {
                seen.entry(*k).or_insert(*h);
            }
        }
        println!("spares with all roles none a car hears: {}; that share with no earlier one: {alone}", spares.len());
        // are their banks in the game's archives? by name, else one holding the recordings
        let mut named: HashMap<u32, String> = HashMap::new();
        let mut unnamed: Vec<(String, HashSet<u32>, bool)> = Vec::new();
        for archive in BANKS {
            let inner = audio.inner(&format!("sfx/{archive}")).unwrap();
            for e in &inner.entries {
                let n = audio.reader.name(e).map(str::to_owned);
                let Ok(bank) = audio.reader.read(&inner, e).and_then(Bank::new) else { continue };
                let shown = format!("{archive}/{}", audio.reader.shown(e));
                if let Some(n) = &n {
                    named.insert(joaat(&format!("{archive}/{}", n.trim_end_matches(".awc"))), shown.clone());
                }
                let mono = bank.names().all(|id| bank.head(id).is_some_and(|h| h.channels == 1));
                unnamed.push((shown, bank.names().collect(), mono));
            }
        }
        for (h, mine, _) in &spares {
            for b in mine.iter().map(|k| k.0).collect::<BTreeSet<_>>() {
                let ids: HashSet<u32> = mine.iter().filter(|k| k.0 == b).map(|k| k.1).collect();
                let all: Vec<&String> = unnamed.iter().filter(|u| ids.iter().all(|i| u.1.contains(i))).map(|u| &u.0).collect();
                let at = named.get(&b).cloned().or_else(|| unnamed.iter().find(|u| ids.iter().all(|i| u.1.contains(i))).map(|u| format!("{} (by its recordings, mono {}; {} banks hold them all)", u.0, u.2, all.len())));
                println!("    {h:08x} bank {b:08x} ({} recordings): {at:?}", ids.len());
            }
        }
    }
}

#[cfg(test)]
mod research_spare_words {
    use super::*;

    /// Research: the "words" change that points CAR's engine slot at the spare engine SPARE (hashes in hex), as a mod's
    /// GAME_OBJECTS .vcsadd has it. `VCS_GAME`, `VCS_CAR` (name), `VCS_SPARE`, `VCS_OUT` (file to write)
    #[test]
    #[ignore]
    fn spare_words() {
        let (Ok(game), Ok(car), Ok(spare)) = (std::env::var("VCS_GAME"), std::env::var("VCS_CAR"), std::env::var("VCS_SPARE")) else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let t = audio.tables().unwrap();
        let spare = u32::from_str_radix(&spare, 16).unwrap();
        let c = t.objects.car(joaat(&car)).unwrap();
        let (at, engine) = c.slots[&joaat("engine")];
        let was = u32_at(&t.objects.d, at).unwrap();
        println!("{car}: engine {engine:08x} at {at}, word {was} -> reference {:?}", t.objects.references.get(was as usize));
        let rows: Vec<usize> = t.objects.references.iter().enumerate().filter(|(_, r)| r.0 == spare).map(|(i, _)| i).collect();
        println!("spare {spare:08x}: reference rows {rows:?} {:?}", rows.iter().map(|i| t.objects.references[*i]).collect::<Vec<_>>());
        // who else names the spare
        for (o, (from, to)) in t.objects.at.iter() {
            if t.objects.named(*o).any(|n| n.1 == spare) {
                println!("  named by {o:08x} (type {}, size {})", t.objects.d[*from], to - from);
            }
        }
        for ((bank, id), role) in t.heard(spare) {
            if let Some(r) = role {
                println!("  plays bank {bank:08x} id {id:08x} role {r} ({})", ROLES.get(r as usize).unwrap_or(&"?"));
            }
        }
        if let (Ok(out), Some(now)) = (std::env::var("VCS_OUT"), rows.first()) {
            std::fs::write(out, serde_json::to_vec(&json!({ "words": [[at, was, now]] })).unwrap()).unwrap();
        }
    }
}

#[cfg(test)]
mod research_named_by {
    use super::*;

    /// Research: which objects name VCS_OBJECT (hex), with their type and who names them in turn (two steps up).
    /// Research: how loud each recording of a bank file is (VCS_BANK), and how loud its table of turns says it is.
    #[test]
    #[ignore = "needs a file"]
    fn bank_levels() {
        let Ok(file) = std::env::var("VCS_BANK") else { return };
        let b = Bank::new(std::fs::read(file).unwrap()).unwrap();
        for n in b.names().collect::<Vec<_>>() {
            let (h, x) = b.decode(n).unwrap();
            let g = b.grains(n).unwrap().unwrap_or_default().grains;
            let part = |v: &[f32]| 20.0 * loudness(v).max(1e-9).log10();
            let q = x.len() / 4;
            println!("== {n:08x} {:.1}s peak {:.2} rms {:.1} quarters {:.0} {:.0} {:.0} {:.0} turns {} {:?}", h.seconds(), peak(&x), part(&x), part(&x[..q]), part(&x[q..2 * q]), part(&x[2 * q..3 * q]), part(&x[3 * q..]), g.len(), g.iter().step_by((g.len() / 5).max(1)).map(|g| (g.pitch * 120.0) as i32).collect::<Vec<_>>());
        }
    }

    /// Research: the sounds under the turbos of a car (VCS_CAR, its hash) and of the spares, down to their recordings.
    #[test]
    #[ignore = "needs the game"]
    fn turbo_trees() {
        let (Ok(game), Ok(car)) = (std::env::var("VCS_GAME"), std::env::var("VCS_CAR")) else { return };
        let t = Audio::open(Path::new(&game), None).unwrap().tables().unwrap();
        let (o, s) = (&t.objects, &t.sounds);
        fn show(s: &Objects, h: u32, at: usize, deep: usize) {
            let Some(&(a, b)) = s.at.get(&h) else { return println!("{}+{at} {h:08x} (not here)", "  ".repeat(deep)) };
            let plays: Vec<String> = s.within(&s.recordings, h).iter().map(|p| format!("+{} {:08x}/{:08x}", p - a, u32_at(&s.d, *p).unwrap(), u32_at(&s.d, *p + 4).unwrap())).collect();
            println!("{}+{at} {h:08x} type {} {} bytes: {} {}", "  ".repeat(deep), s.d[a], b - a, s.d[a..b.min(a + 80)].iter().map(|v| format!("{v:02x}")).collect::<String>(), plays.join(" "));
            if deep < 9 {
                s.named(h).for_each(|n| show(s, n.1, n.0 - a, deep + 1));
            }
        }
        let of = |h: u32| o.named(h).find(|n| n.0 == o.at[&h].0 + 16).map(|n| n.1).unwrap();
        let turbo = o.car(u32::from_str_radix(&car, 16).unwrap()).unwrap().slots[&joaat("turbo")].1;
        for n in o.named(turbo) {
            println!("== car's level {:08x} at +{}", n.1, n.0 - o.at[&turbo].0);
            show(s, of(n.1), 0, 0);
        }
        for r in [0xf687dc5bu32, 0x3d8f6a69, 0x23d036eb, 0xe4c938de] {
            let by: Vec<String> = s.at.keys().filter(|h| s.within(&s.recordings, **h).iter().any(|p| u32_at(&s.d, *p + 4).unwrap() == r)).map(|h| format!("{h:08x}")).collect();
            println!("== loop {r:08x} is named by {}", by.join(" "));
        }
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let live: HashSet<u32> = o.cars().unwrap().into_iter().filter_map(|c| o.car(c).ok()?.slots.get(&joaat("turbo")).map(|s| s.1)).collect();
        for loops in [0xf687dc5bu32, 0x3d8f6a69, 0x23d036eb, 0xe4c938de] {
            fn has(s: &Objects, h: u32, r: u32, deep: usize) -> bool {
                s.within(&s.recordings, h).iter().any(|p| u32_at(&s.d, *p + 4).unwrap() == r) || (deep < 10 && s.named(h).any(|n| has(s, n.1, r, deep + 1)))
            }
            let cars: Vec<String> = o.cars().unwrap().into_iter().filter(|c| {
                o.car(*c).ok().and_then(|c| c.slots.get(&joaat("turbo")).map(|s| s.1)).is_some_and(|l| o.named(l).any(|n| o.at.get(&n.1).is_some_and(|r| o.d[r.0] == WHISTLE) && has(s, of(n.1), loops, 0)))
            }).map(|c| format!("{c:08x}")).collect();
            println!("== extra loop {loops:08x}: {} cars {}", cars.len(), cars.iter().take(12).cloned().collect::<Vec<_>>().join(" "));
        }
        println!("== extra {} turbos live", live.len());
        for (name, archive) in std::env::var("VCS_BANKS").unwrap_or_default().split(',').filter_map(|b| b.split_once('/')).map(|(a, n)| (n.to_owned(), a.to_owned())) {
            let Ok(b) = audio.bank(&format!("{archive}/{name}")) else { println!("== extra no {name}"); continue };
            let used: HashSet<u32> = s.recordings.iter().filter_map(|p| u32_at(&s.d, *p + 4).ok()).map(|r| r & ID).collect();
            let free: Vec<String> = b.names().filter(|n| !used.contains(&(n & ID)) && b.head(*n).is_some_and(|h| h.looped)).map(|n| format!("{n:08x} {:.2}", b.head(n).unwrap().seconds())).collect();
            println!("== extra bank {name}: {} recordings, free looped {}", b.names().count(), free.join(", "));
        }
        let bank = audio.bank("core.resident/vehicles.extras.awc").unwrap();
        let used: HashSet<u32> = s.recordings.iter().filter_map(|p| u32_at(&s.d, *p + 4).ok()).map(|r| r & ID).collect();
        let mut names: Vec<u32> = bank.names().collect();
        names.sort_unstable();
        for n in names {
            let h = bank.head(n).unwrap();
            if h.looped && let Ok(out) = std::env::var("VCS_OUT") {
                std::fs::write(Path::new(&out).join(format!("game_{n:08x}.wav")), crate::audio_file::wav(&bank.decode(n).unwrap().1, 1, h.rate)).unwrap();
            }
            if !used.contains(&(n & ID)) || [0xf687dc5bu32, 0x3d8f6a69, 0x23d036eb, 0xe4c938de].iter().any(|r| r & ID == n & ID) {
                println!("== extra {n:08x} {} looped {} {:.3} s {} Hz ch {} codec {:?}", if used.contains(&(n & ID)) { "used" } else { "free" }, h.looped, h.seconds(), h.rate, h.channels, h.codec);
            }
        }
        for x in spare_turbos(&t).unwrap() {
            println!("== blower {:08x} {:?}", x.0, blower(&t, x.1).map(|b| (b.own, b.bank)));
            println!("== spare {:08x}", x.0);
            show(s, x.1, 0, 0);
        }
    }

    /// Research: all that a turbo's levels name, not only the whistle, and which cars share it (VCS_CARS: names).
    #[test]
    fn a_whistle_is_taken_from_where_the_turbo_is_at_full_speed() {
        // a second of silence, five seconds of sound, and silence again
        let x: Vec<f32> = (0..384_000).map(|i| if (48_000..288_000).contains(&i) { 0.5 } else { 0.0 }).collect();
        assert_eq!(heard_part(x.clone(), 1_000_000).len(), 240_000);
        let mut y = x;
        y[287_999] = 0.4;
        let y = heard_part(y, 96_000);
        assert!(y.len() == 96_000 && y[95_999] == 0.4);
        assert!(heard_part(vec![0.0; 100], 50).is_empty());
    }

    #[test]
    fn a_turbo_spinning_up_is_heard_at_its_full_speed() {
        // half a second of silence, six seconds from 800 to 2,600 Hz, three at 2,600, two in which it falls, and silence again; packed as the game has it
        let mut phase = 0.0f32;
        let mut x = vec![0.0; 24_000];
        x.extend((0..528_000).map(|i| {
            let fall = (i as f32 - 432_000.0).max(0.0) / 96_000.0;
            phase = (phase + (800.0 + 1_800.0 * ((i as f32 / 288_000.0).min(1.0) - fall)) / 48_000.0).fract();
            0.4 * (phase * std::f32::consts::TAU).sin()
        }));
        x.extend(vec![0.0; 12_000]);
        let file = std::env::temp_dir().join(format!("vcs-spool-{}.wav", std::process::id()));
        std::fs::write(&file, audio_file::wav(&x, 1, 48_000)).unwrap();
        let y = whistle_sound(&file, 288_000);
        std::fs::remove_file(&file).unwrap();
        let y = crate::opus::decode(&crate::opus::encode(&y.unwrap(), 1, 160).unwrap(), 1).unwrap();
        // every half second of it goes up through nothing 2,600 times a second, and is as strong as the rest
        for part in y[4_800..283_200].chunks_exact(24_000) {
            let ups = part.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!((1_285..=1_315).contains(&ups), "{ups}");
            let strong = (part.iter().map(|v| v * v).sum::<f32>() / part.len() as f32).sqrt();
            assert!((strong - WHISTLE_LEVEL).abs() < 0.02, "{strong}");
        }
    }

    #[test]
    fn a_flutter_is_heard_as_the_engine_slows_down() {
        // 60 turns from 60 a second down to 1, as quiet as an engine off the throttle
        let grains = Grains { grains: (0..60).map(|i| Grain { at: i * 800, pitch: 60.0 - i as f32, peak: 0.1, around: 0.1 }).collect(), loops: Vec::new() };
        let was: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.1).collect();
        // half a second of silence before it, which is left out
        let sound: Vec<f32> = (0..96_000).map(|i| if i < 24_000 { 0.0 } else { (i as f32 * 0.9).sin() * 0.5 }).collect();
        let with = |more: f32| {
            let mut made = Made { samples: was.clone(), grains: Some(grains.clone()), limited: false };
            flutter(&mut made, 48_000, &sound, more).unwrap();
            made
        };
        let on = |m: &Made, i: usize| loudness(&(i * 800..(i + 1) * 800).map(|n| m.samples[n] - was[n]).collect::<Vec<_>>());
        let (plain, loud) = (with(0.0), with(6.0));
        assert!(on(&plain, 0) > 0.008 && on(&plain, 10) > 0.005 && on(&plain, 40) < 1e-6, "{} {} {}", on(&plain, 0), on(&plain, 10), on(&plain, 40));
        assert!((on(&loud, 5) / on(&plain, 5) - 2.0).abs() < 0.05);
        assert!(loud.grains.unwrap().grains[5].peak > plain.grains.unwrap().grains[5].peak);
        let mut none = Made { samples: was.clone(), grains: None, limited: false };
        assert!(flutter(&mut none, 48_000, &sound, 0.0).is_err());
    }

    /// A car with a flutter of the user's has a turbo of its own whose blow-off valve plays it; what is borrowed for that no car needs.
    #[test]
    #[ignore = "needs the game"]
    fn a_flutter_is_the_turbos_valve() {
        let Ok(game) = std::env::var("VCS_GAME") else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let mut t = audio.tables().unwrap();
        let bank = audio.bank(HISSES).unwrap();
        let valves = |o: &Objects, car: &str| -> Vec<u32> {
            let turbo = o.car(joaat(car)).unwrap().slots[&joaat("turbo")].1;
            o.named(turbo).map(|n| o.named(n.1).find(|x| x.0 - o.at[&n.1].0 == DUMP).unwrap().1).collect()
        };
        // nothing a car is heard with leads to what is borrowed, and no sound names the recordings
        let mut live: HashSet<u32> = HashSet::new();
        let mut todo: Vec<u32> = t.objects.cars().unwrap().iter().filter_map(|c| t.objects.car(*c).ok()).map(|c| c.collection).collect();
        while let Some(h) = todo.pop() {
            if live.insert(h) {
                todo.extend(t.objects.named(h).chain(t.sounds.named(h)).map(|n| n.1));
            }
        }
        let used: HashSet<u32> = t.sounds.recordings.iter().filter_map(|p| u32_at(&t.sounds.d, *p + 4).ok()).map(|r| r & ID).collect();
        for (wrapper, end, recording) in VALVES {
            assert!(!live.contains(&wrapper) && !live.contains(&end) && !used.contains(&recording), "{wrapper:08x}");
            assert!(bank.head(recording).unwrap().seconds() > 3.0);
            // only engines and turbos name them
            let by: Vec<u8> = t.objects.at.iter().filter(|(h, _)| t.objects.named(**h).any(|n| n.1 == wrapper)).map(|(_, r)| t.objects.d[r.0]).collect();
            assert!(!by.is_empty() && by.iter().all(|k| [ENGINE_OBJECT, WHISTLE].contains(k)), "{wrapper:08x} {by:?}");
        }
        let spares = spare_turbos(&t).unwrap();
        assert!(spares.len() <= VALVES.len());
        for gate in GATES {
            assert!(!live.contains(&gate), "{gate:08x}");
            // nor is it in a whistle that a car may get
            let (mut todo, mut seen) = (spares.iter().map(|s| s.1).collect::<Vec<_>>(), HashSet::new());
            while let Some(h) = todo.pop() {
                if seen.insert(h) {
                    todo.extend(t.sounds.named(h).map(|n| n.1));
                }
            }
            assert!(!seen.contains(&gate), "{gate:08x}");
        }
        assert!(["elegy", "sultan"].iter().all(|c| valves(&t.objects, c).iter().all(|v| *v == 0xe38f_cf16)));
        let words_in = |d: &[u8], words: &BTreeMap<usize, (u32, u32)>| {
            let mut d = d.to_vec();
            words.iter().for_each(|(at, w)| {
                assert_eq!(u32_at(&d, *at).unwrap(), w.0);
                d[*at..at + 4].copy_from_slice(&w.1.to_le_bytes());
            });
            d
        };
        for car in ["elegy", "sultan"] {
            for (nth, (spare, ..)) in spares.iter().enumerate() {
                for (flutter, clear) in [(true, false), (true, true), (false, true)] {
                    let tune = Tune { car: hex(joaat(car)), turbo: None, clear, spare: Some(hex(*spare)), whistle: None, flutter: flutter.then(|| "x.wav".into()), flutter_gain: 4.0, quieter: 300 };
                    let (mut words, mut sounds) = (BTreeMap::new(), BTreeMap::new());
                    let (said, blown) = super::tune(&t, &[tune], &[], Some(&bank), &mut words, &mut sounds).unwrap();
                    assert_eq!(said[0]["valve"] == json!(true), flutter);
                    let (d, s) = (words_in(&t.objects.d, &words), words_in(&t.sounds.d, &sounds));
                    let was = (std::mem::replace(&mut t.objects, Objects::new(d, false).unwrap()), std::mem::replace(&mut t.sounds, Objects::new(s, true).unwrap()));
                    let (wrapper, end, recording) = VALVES[nth];
                    let got = valves(&t.objects, car);
                    assert!(got.len() == 4 && got.iter().all(|v| *v == if flutter { wrapper } else { 0xe38f_cf16 }), "{car} {got:08x?}");
                    assert!(valves(&t.objects, "banshee").iter().all(|v| *v == 0xe38f_cf16));
                    if flutter {
                        // through the gate, which is as the game's own after its name of what is under it
                        let gate = GATES[nth];
                        assert_eq!(t.sounds.named(wrapper).map(|n| n.1).collect::<Vec<_>>(), [gate]);
                        assert_eq!(t.sounds.named(gate).map(|n| n.1).collect::<Vec<_>>(), [end]);
                        let (g, like) = (t.sounds.at[&gate].0, &t.sounds.d[t.sounds.at[&PEDAL_UP].0 + SHUT..t.sounds.at[&PEDAL_UP].1]);
                        let like = [&like[..LEAST], &HUSHED.to_le_bytes(), &like[LEAST + 4..]].concat();
                        assert!(like.len() == 55 && like[1..5] == PEDAL.to_le_bytes() && t.sounds.d[g + 6..].starts_with(&like) && t.sounds.d[g + 6 + like.len()] == was.1.d[g + 6 + like.len()]);
                        let hiss = blower(&t, spares[nth].1).unwrap().bank;
                        assert_eq!(t.sounds.plays(end).collect::<Vec<_>>(), [(hiss, recording)]);
                        assert!(blown.len() == 1 && blown[0].once && blown[0].recording == recording);
                        // both volumes together
                        let at = t.sounds.at[&wrapper].0 + VOLUME;
                        let turbo = t.objects.car(joaat(car)).unwrap().slots[&joaat("turbo")].1;
                        let part = t.objects.named(turbo).last().unwrap().1;
                        let under = u32_at(&t.objects.d, t.objects.at[&part].0 + 12).unwrap() as i32;
                        assert_eq!(i32::from(i16::from_le_bytes([t.sounds.d[at], t.sounds.d[at + 1]])) + under, FLUTTER + 700);
                        // the spare's own sounds follow the boost, which goes on as the valve opens, and no longer how far the valve is armed
                        assert!(armed(&t, spares[nth].1).is_empty());
                        let spare = t.objects.named(turbo).map(|n| n.1).find(|p| t.objects.named(*p).any(|n| n.1 == wrapper)).unwrap();
                        let (place, had) = (t.objects.at[&spare].0, was.0.at[&was.0.named(was.0.car(joaat(car)).unwrap().slots[&joaat("turbo")].1).last().unwrap().1].0);
                        assert!(t.objects.named(spare).any(|n| n.0 == place + 60 && n.1 == ARMS));
                        let fall = |o: &Objects, at: usize| f32::from_bits(u32_at(&o.d, at + 32).unwrap());
                        assert_eq!(fall(&t.objects, place), fall(&was.0, had).max(FALL));
                    }
                    (t.objects, t.sounds) = was;
                }
            }
        }
        // without a spare left the flutter goes into the engine's recordings
        let all: Vec<String> = spares.iter().map(|s| hex(s.0)).collect();
        let tune = Tune { car: hex(joaat("elegy")), turbo: None, clear: false, spare: None, whistle: None, flutter: Some("x.wav".into()), flutter_gain: 0.0, quieter: 0 };
        let (mut words, mut sounds) = (BTreeMap::new(), BTreeMap::new());
        let said = super::tune(&t, &[tune], &all, Some(&bank), &mut words, &mut sounds).unwrap().0;
        assert!(said[0]["spare"].is_null() && said[0]["valve"].is_null() && words.is_empty() && sounds.is_empty());
    }

    #[test]
    fn a_deep_flutter_is_as_loud_to_the_ear_as_a_bright_one() {
        let tone = |hz: f32, by: f32| -> Vec<f32> { (0..48_000).map(|i| by * (i as f32 / 48_000.0 * hz * std::f32::consts::TAU).sin()).collect() };
        // the A curve: nothing at 1 kHz, 19.1 dB less at 100 Hz, 10.9 at 200
        for (hz, db) in [(1_000.0, 0.0), (100.0, -19.1), (200.0, -10.9)] {
            let x = tone(hz, 0.5);
            let got = 20.0 * (loudest(&to_the_ear(&x)) / loudest(&x)).log10();
            assert!((got - db).abs() < 0.4, "{hz} Hz: {got}");
        }
        let strong = |hz: f32| tone(hz, FLUTTER_STRONG * std::f32::consts::SQRT_2);
        assert!(quieter(&strong(1_000.0)).abs() < 30 && (1_050..1_130).contains(&quieter(&strong(200.0))) && quieter(&strong(60.0)) == QUIETEST);
    }

    #[test]
    fn a_flutter_is_cut_to_its_recording() {
        let file = std::env::temp_dir().join(format!("vcs-flutter-{}.wav", std::process::id()));
        // a quarter of a second of nothing, then four seconds of a tone that dies away
        let x: Vec<f32> = (0..204_000).map(|i| if i < 12_000 { 0.0 } else { 0.05 * (-((i - 12_000) as f32) / 48_000.0).exp() * (i as f32 * 0.2).sin() }).collect();
        std::fs::write(&file, audio_file::wav(&x, 1, 48_000)).unwrap();
        let y = flutter_sound(&file, 150_000).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert!(y.len() == 150_000 && y[..480].iter().any(|v| v.abs() > 0.1) && y[149_999].abs() < 1e-3);
        assert!(peak(&y) <= TOP + 1e-4 && loudness(&y[..24_000]) > 0.15);
    }

    #[test]
    #[ignore = "needs the game"]
    fn turbo_valves() {
        let (Ok(game), Ok(cars)) = (std::env::var("VCS_GAME"), std::env::var("VCS_CARS")) else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let t = audio.tables().unwrap();
        let (o, s) = (&t.objects, &t.sounds);
        fn show(s: &Objects, h: u32, at: usize, deep: usize) {
            let Some(&(a, b)) = s.at.get(&h) else { return println!("{}+{at} {h:08x} (not here)", "  ".repeat(deep)) };
            let plays: Vec<String> = s.within(&s.recordings, h).iter().map(|p| format!("+{} {:08x}/{:08x}", p - a, u32_at(&s.d, *p).unwrap(), u32_at(&s.d, *p + 4).unwrap())).collect();
            println!("{}+{at} {h:08x} type {} {} bytes: {} {}", "  ".repeat(deep), s.d[a], b - a, s.d[a..b.min(a + 60)].iter().map(|v| format!("{v:02x}")).collect::<String>(), plays.join(" "));
            if deep < 9 {
                s.named(h).for_each(|n| show(s, n.1, n.0 - a, deep + 1));
            }
        }
        for h in [0xdc37ad47u32, 0xe38fcf16] {
            println!("== rows {h:08x} {:x?}", [&o.references, &s.references].map(|l| l.iter().enumerate().filter(|r| r.1.0 == h).collect::<Vec<_>>()));
        }
        let mut seen = HashSet::new();
        for car in cars.split(',') {
            let Some(turbo) = o.car(joaat(car)).ok().and_then(|c| c.slots.get(&joaat("turbo")).map(|s| s.1)) else { println!("== {car}: none"); continue };
            for n in o.named(turbo) {
                let (a, b) = o.at[&n.1];
                println!("== {car} turbo {turbo:08x} level +{}: {:08x} type {} {}", n.0 - o.at[&turbo].0, n.1, o.d[a], o.d[a..b].chunks(4).map(|c| c.iter().map(|v| format!("{v:02x}")).collect::<String>()).collect::<Vec<_>>().join(" "));
                for x in o.named(n.1).filter(|x| x.0 - a != 16) {
                    println!("   names {:08x} at +{}", x.1, x.0 - a);
                    if seen.insert(x.1) {
                        show(s, x.1, x.0 - a, 2);
                    }
                }
            }
        }
        for row in [0x7560u32, 0x7561, 0x7579, 0x7580, 0x7581, 0x7582, 0x7583, 0x7584, 0x7585, 0x7586, 0x7587, 0x7588] {
            let Some(r) = s.references.get(row as usize) else { continue };
            println!("== row {row:x} {:08x} {:x}", r.0, r.1);
            show(s, r.0, 0, 2);
        }
        for h in [0xda4f446bu32, 0xd6ee3baa, 0xdc37ad47, 0x0bb4d205, 0x170c6557] {
            println!("== plays {h:08x} {:x?}", s.plays(h).collect::<Vec<_>>());
        }
        // how many of the turbos name each of them
        let mut by: BTreeMap<(usize, u32), usize> = BTreeMap::new();
        for (h, (a, _)) in o.at.iter().filter(|x| o.d[x.1.0] == WHISTLE) {
            o.named(*h).for_each(|x| *by.entry((x.0 - a, x.1)).or_default() += 1);
        }
        by.iter().for_each(|x| println!("== all {x:?}"));
    }

    #[test]
    #[ignore]
    fn named_by() {
        let (Ok(game), Ok(object)) = (std::env::var("VCS_GAME"), std::env::var("VCS_OBJECT")) else { return };
        let audio = Audio::open(Path::new(&game), None).unwrap();
        let t = audio.tables().unwrap();
        let o = &t.objects;
        let by = |h: u32| -> Vec<(u32, u8, usize, usize)> {
            o.at.iter().filter_map(|(x, (from, to))| o.named(*x).find(|n| n.1 == h).map(|n| (*x, o.d[*from], to - from, n.0 - from))).collect()
        };
        let h = u32::from_str_radix(&object, 16).unwrap();
        let cars: HashMap<u32, u32> = o.cars().unwrap().into_iter().filter_map(|c| o.car(c).ok().map(|k| (k.collection, c))).collect();
        for (x, ty, size, at) in by(h) {
            println!("{h:08x} named by {x:08x} type {ty} size {size} at +{at}{}", cars.get(&x).map(|c| format!(" (collection of car {c:08x})")).unwrap_or_default());
            for (y, ty2, size2, at2) in by(x) {
                println!("    which is named by {y:08x} type {ty2} size {size2} at +{at2}{}", cars.get(&y).map(|c| format!(" (collection of car {c:08x})")).unwrap_or_default());
            }
        }
    }
}
