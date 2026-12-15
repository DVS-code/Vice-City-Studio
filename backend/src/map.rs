//! The world for the app's Map Editor. `map-serve` stays open: it reads requests from stdin, one JSON object a line, and
//! answers on stdout in frames: the request's id (u32), a status (u32: 0 done, 1 failed, 2 under way), the number of bytes
//! that follow (u32), and those bytes (an answer, or text). Several requests are worked on at once.
//!
//! What the world holds comes from OpenVI (openvi-formats): its index of entities, roads and lights, its tree of
//! stand-ins (levels of detail), cells, baked models and textures, collision and navigation meshes. What is added here is
//! which file of the game holds an object (`who`), which is what editing needs. Positions in answers are the game's (Z
//! up) unless something else is said.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, mpsc};

use anyhow::{Context, Result, bail};
use openvi_formats as ovf;
use ovf::area::{self, CellAt, Detail};
use ovf::shapes::{self, ShapeKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sixng_core::export::Workspace;
use sixng_core::resource::Resource;
use sixng_core::scan::Entry;
use sixng_core::{batches, bounds, heightmap, meta7a, navmesh};

use crate::toc;

const LEVELS: &str = "levels.rpf";
const HEIGHTS: &str = "common.rpf";
/// Requests worked on at a time.
const WORKERS: usize = 6;

#[derive(Deserialize)]
struct Request {
    id: u32,
    op: String,
    #[serde(flatten)]
    with: Value,
}

#[derive(Clone)]
struct World {
    game: PathBuf,
    work: PathBuf,
    names: Option<PathBuf>,
}

fn send(id: u32, status: u32, bytes: &[u8]) {
    let mut out = std::io::stdout().lock();
    let head = [id, status, bytes.len() as u32].map(u32::to_le_bytes).concat();
    // the app is gone when this fails, and the next read of stdin ends the program
    let _ = out.write_all(&head).and_then(|()| out.write_all(bytes)).and_then(|()| out.flush());
}

pub fn serve(game: PathBuf, work: PathBuf, names: Option<PathBuf>) -> Result<()> {
    let world = World { game, work, names };
    let (post, jobs) = mpsc::channel::<Request>();
    let jobs = Arc::new(Mutex::new(jobs));
    let workers: Vec<_> = (0..WORKERS)
        .map(|_| {
            let (jobs, world) = (Arc::clone(&jobs), world.clone());
            std::thread::spawn(move || {
                loop {
                    let next = jobs.lock().unwrap_or_else(|p| p.into_inner()).recv();
                    let Ok(request) = next else { break };
                    let id = request.id;
                    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| world.answer(&request)));
                    match done {
                        Ok(Ok(bytes)) => send(id, 0, &bytes),
                        Ok(Err(error)) => send(id, 1, format!("{error:#}").as_bytes()),
                        Err(_) => send(id, 1, b"this part of the world couldn't be read"),
                    }
                }
            })
        })
        .collect();
    for line in std::io::stdin().lock().lines() {
        let line = line?;
        match serde_json::from_str::<Request>(&line) {
            Ok(request) => post.send(request)?,
            Err(error) => eprintln!("not a request: {error}: {line}"),
        }
    }
    drop(post);
    for worker in workers {
        let _ = worker.join();
    }
    Ok(())
}

fn field<T: serde::de::DeserializeOwned>(with: &Value, name: &str) -> Result<T> {
    serde_json::from_value(with.get(name).cloned().unwrap_or(Value::Null)).with_context(|| format!("the request's {name}"))
}

/// Where the batches of props of a file lie (as openvi-formats keeps it).
#[derive(Deserialize)]
struct BatchFile {
    offset: u64,
    bounds: [f32; 4],
}

/// One object in a map file.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Found {
    /// The file's path in the game.
    file: String,
    /// `entity`, or `instance` (one of a batch).
    kind: &'static str,
    archetype: String,
    name: String,
    position: [f32; 3],
    /// Not stored: how far it is from what was asked for, metres.
    away: f32,
    /// Of an entity: its level (0 with stand-in, 1 to 4 and 6 stand-ins, 5 alone).
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<String>,
}

impl World {
    fn workspace(&self) -> Workspace {
        Workspace::new(&self.game, &self.work)
    }

    fn scan(&self, archive: &str, say: &(impl Fn(String) + Send + Sync + Clone + 'static)) -> Result<()> {
        let say = say.clone();
        let path = self.game.join(archive);
        if !path.is_file() {
            bail!("the game folder has no {archive}");
        }
        let name = archive.to_string();
        ovf::scan_archive(&path, archive, &self.work.join("index"), move |phase, done, total| {
            let share = if total == 0 { 0 } else { done * 100 / total };
            say(match phase {
                ovf::ScanPhase::Carving => format!("Reading {name}: {share}%"),
                ovf::ScanPhase::Naming => format!("Finding names in {name}: {share}%"),
            });
        })?;
        Ok(())
    }

    fn index(&self) -> Result<Arc<ovf::map::MapIndex>> {
        ovf::map::map_index(&self.game, &self.work, |_, _, _| {}, |_, _| {})
    }

    fn state(&self) -> Result<String> {
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        Ok(format!("{}_{}", scan.size, scan.mtime))
    }

    fn answer(&self, request: &Request) -> Result<Vec<u8>> {
        let with = &request.with;
        let id = request.id;
        let say = move |text: String| send(id, 2, text.as_bytes());
        match request.op.as_str() {
            "open" => self.open(&say),
            "tree" => Ok(ovf::world::tree(&self.game, &self.work, |_, _| {})?.bytes()),
            "roads" => Ok(self.index()?.road_bytes()),
            "lights" => Ok(self.index()?.light_bytes()),
            "ground" => self.ground(&say),
            "ground-picture" => {
                self.scan(HEIGHTS, &say)?;
                ovf::ground::ground_png(&self.game, &self.work)
            }
            "cell" => self.cell(with),
            "models" => {
                let keys: Vec<u64> = field(with, "keys")?;
                let far: Vec<bool> = field(with, "far")?;
                area::world_models(&self.game, &self.work, &keys, &far)
            }
            "textures" => Ok(area::world_textures(&self.work, &field::<Vec<String>>(with, "keys")?)),
            "shapes" => self.shapes(field(with, "kind")?, &say),
            "shape" => self.shape(field(with, "kind")?, field(with, "offset")?),
            "who" => self.who(field(with, "position")?, with.get("archetype").and_then(Value::as_u64).map(|a| a as u32), &say),
            "model-key" => self.model_key(&field::<String>(with, "name")?),
            "home" => self.home(&field::<String>(with, "name")?, &say),
            // a .glb of the user's own, baked as the world's models are (empty: nothing to draw)
            "own-model" => Ok(ovf::bake::model(&self.game, &self.work, Path::new(&field::<String>(with, "glb")?), false)?.unwrap_or_default()),
            other => bail!("there is no {other} here"),
        }
    }

    /// Makes everything ready (minutes, the first time after an update of the game), and tells what there is.
    fn open(&self, say: &(impl Fn(String) + Send + Sync + Clone + 'static)) -> Result<Vec<u8>> {
        self.scan(LEVELS, say)?;
        let told = say.clone();
        let index = ovf::map::map_index(
            &self.game,
            &self.work,
            |_, _, _| {},
            move |done, total| told(format!("Reading the map files: {}%", done * 100 / total.max(1))),
        )?;
        let told = say.clone();
        let tree = ovf::world::tree(&self.game, &self.work, move |done, total| {
            told(format!("Linking the levels of detail: {}%", done * 100 / total.max(1)));
        })?;
        let names = self.model_names()?;
        let mut models: Vec<&str> = names.values().map(|(name, _)| name.as_str()).collect();
        models.sort_unstable();
        models.dedup();
        let interiors: Vec<Value> = index.interiors.iter().map(|i| json!({ "name": i.name, "position": i.position })).collect();
        Ok(serde_json::to_vec(&json!({
            "entities": index.entities.len(),
            "nodes": tree.nodes.len(),
            "roads": index.roads.len(),
            "lights": index.lights.len(),
            "models": models,
            "interiors": interiors,
        }))?)
    }

    /// The models that can be placed: those of levels.rpf, by the hash of their names.
    fn model_names(&self) -> Result<Arc<HashMap<u32, (String, String)>>> {
        static MEMORY: OnceLock<Arc<HashMap<u32, (String, String)>>> = OnceLock::new();
        if let Some(known) = MEMORY.get() {
            return Ok(Arc::clone(known));
        }
        let mut names = sixng_core::export::model_names(&self.workspace());
        names.retain(|_, (_, id)| id.starts_with("levels.rpf@"));
        Ok(Arc::clone(MEMORY.get_or_init(|| Arc::new(names))))
    }

    /// The number a model goes by in cells and in the tree (openvi-formats' shelf.rs): the offset of its resource, and
    /// above its 40 bits the place in a dictionary, from 1.
    fn model_key(&self, name: &str) -> Result<Vec<u8>> {
        let names = self.model_names()?;
        let (name, id) = names.get(&meta7a::joaat(name)).with_context(|| format!("there is no model {name} in the world's archive"))?;
        let rest = id.strip_prefix("levels.rpf@").context("a model of another archive")?;
        let (hex, member) = rest.split_once('#').map_or((rest, None), |(hex, member)| (hex, Some(member)));
        let offset = u64::from_str_radix(hex, 16)?;
        let mut key = offset;
        if let Some(member) = member {
            let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
            let entry = scan.entries.iter().find(|e| e.off == offset).context("its dictionary is gone")?;
            let place = entry.members.iter().position(|m| m == member).context("it isn't in its dictionary")?;
            key |= (place as u64 + 1) << 40;
        }
        Ok(serde_json::to_vec(&json!({ "name": name, "key": key, "archetype": format!("{:08x}", meta7a::joaat(name)) }))?)
    }

    /// The height of the ground: the box it covers (6 f32), samples across and up (u32 each), then the samples (f32),
    /// south-west first.
    fn ground(&self, say: &(impl Fn(String) + Send + Sync + Clone + 'static)) -> Result<Vec<u8>> {
        self.scan(HEIGHTS, say)?;
        let mut maps = heightmap::load_all(&self.workspace(), HEIGHTS)?;
        let best = heightmap::best(&maps).context("no height map")?;
        let map = maps.swap_remove(best).1;
        let mut out = Vec::with_capacity(32 + map.samples.len() * 4);
        for v in map.min.iter().chain(&map.max) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(&(map.width as u32).to_le_bytes());
        out.extend_from_slice(&(map.height as u32).to_le_bytes());
        let [across, up] = map.cell();
        for row in 0..map.height {
            for column in 0..map.width {
                let (x, y) = (map.min[0] + (column as f32 + 0.5) * across, map.min[1] + (row as f32 + 0.5) * up);
                out.extend_from_slice(&map.at(x, y).unwrap_or(map.min[2]).to_le_bytes());
            }
        }
        Ok(out)
    }

    /// What stands in a square, each: its model (f64), matrix (16 f32, Y up, column by column), drawn from and to
    /// (metres), and the node of the tree that stands for it (i32).
    fn cell(&self, with: &Value) -> Result<Vec<u8>> {
        let detail: Detail = field(with, "detail")?;
        let at = CellAt { column: field(with, "column")?, row: field(with, "row")?, size: field(with, "size")?, detail };
        let cell = area::map_cell(&self.game, &self.work, at)?;
        let json: Value = serde_json::from_slice(&std::fs::read(&cell.manifest)?)?;
        let mut out = Vec::new();
        for part in json["models"].as_array().into_iter().flatten() {
            let number = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
            out.extend_from_slice(&part["model"].as_f64().unwrap_or(0.0).to_le_bytes());
            for k in 0..16 {
                out.extend_from_slice(&number(&part["matrix"][k]).to_le_bytes());
            }
            out.extend_from_slice(&number(&part["near"]).to_le_bytes());
            out.extend_from_slice(&number(&part["far"]).to_le_bytes());
            out.extend_from_slice(&(part["parent"].as_i64().unwrap_or(-1) as i32).to_le_bytes());
        }
        Ok(out)
    }

    /// The pieces of a kind: the offset (f64) and the box (6 f32) of each.
    fn shapes(&self, kind: ShapeKind, say: &(impl Fn(String) + Send + Sync + Clone + 'static)) -> Result<Vec<u8>> {
        self.scan(kind.archive(), say)?;
        let told = say.clone();
        let found = shapes::shapes(&self.game, &self.work, kind, move |done, total| {
            told(format!("Finding the pieces: {}%", done * 100 / total.max(1)));
        })?;
        let mut out = Vec::with_capacity(found.len() * 32);
        for shape in found {
            out.extend_from_slice(&(shape.offset as f64).to_le_bytes());
            for v in shape.bounds {
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        Ok(out)
    }

    /// One piece as triangles: corners (3 f32 and a colour, u32 RGBA), three to a triangle.
    fn shape(&self, kind: ShapeKind, offset: u64) -> Result<Vec<u8>> {
        let scan = ovf::index_cache::load(&self.work.join("index"), kind.archive())?;
        let entry = scan.entries.iter().find(|e| e.off == offset).context("no such piece")?;
        let resource = Resource::load_sys(&self.game.join(kind.archive()), entry)?;
        let mut out = Vec::new();
        let mut corner = |p: [f32; 3], colour: u32| {
            for v in p {
                out.extend_from_slice(&v.to_le_bytes());
            }
            out.extend_from_slice(&colour.to_le_bytes());
        };
        // a colour of its own for each material or kind of ground
        let of = |h: u32| {
            let h = h.wrapping_mul(2_654_435_761);
            let part = |s: u32| ((h >> s) & 255) * 150 / 255 + 90;
            part(0) | part(8) << 8 | part(16) << 16 | 0xFF00_0000
        };
        match kind {
            ShapeKind::Collision => {
                let mesh = bounds::decode(&resource).context("not a collision mesh")?;
                for (material, (points, indices)) in &mesh.by_mat {
                    for &i in indices {
                        corner(points[i as usize], of(u32::from(*material) + 1));
                    }
                }
            }
            ShapeKind::Navigation => {
                let mesh = navmesh::decode(&resource).context("not a navigation mesh")?;
                for (flags, ids) in &mesh.polys {
                    let colour = if flags & navmesh::ROAD != 0 { 0xFF60_5858 } else { of(*flags) };
                    for k in 1..ids.len() - 1 {
                        for i in [ids[0], ids[k], ids[k + 1]] {
                            corner(mesh.vertices[i as usize], colour);
                        }
                    }
                }
            }
        }
        Ok(out)
    }

    /// The map files of levels.rpf: the path of each, by where its first stream starts. Read from the archive's own
    /// table of contents, once for each state of it.
    fn files(&self, say: &impl Fn(String)) -> Result<Arc<HashMap<u64, String>>> {
        static MEMORY: Mutex<Option<Arc<HashMap<u64, String>>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = held.as_ref() {
            return Ok(Arc::clone(known));
        }
        let keep = self.work.join("index").join(format!("mapfiles1.{}.txt", self.state()?));
        let text = match std::fs::read_to_string(&keep) {
            Ok(text) => text,
            Err(_) => {
                say("Reading the names of the map files".to_string());
                let reader = toc::Reader::new(&self.game, self.names.clone())?;
                let text: String = toc::list(&reader, &self.game.join(LEVELS), LEVELS)?
                    .into_iter()
                    .filter(|(entry, _)| entry.ext.as_deref() == Some("zmap"))
                    .filter_map(|(entry, stream)| Some(format!("{:x}\t{}\n", stream?, entry.path)))
                    .collect();
                std::fs::write(&keep, &text)?;
                text
            }
        };
        let files = text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(at, path)| Some((u64::from_str_radix(at, 16).ok()?, path.to_string()))).collect();
        let files = Arc::new(files);
        *held = Some(Arc::clone(&files));
        Ok(files)
    }

    fn batch_files(&self) -> Result<Arc<Vec<BatchFile>>> {
        static MEMORY: Mutex<Option<Arc<Vec<BatchFile>>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = held.as_ref() {
            return Ok(Arc::clone(known));
        }
        let file = self.work.join("index").join(format!("batches2.{}.json", self.state()?));
        let files = Arc::new(serde_json::from_slice(&std::fs::read(file)?)?);
        *held = Some(Arc::clone(&files));
        Ok(files)
    }

    /// The objects that stand at a place (within 5 cm), the nearest first: which file holds each.
    fn who(&self, at: [f32; 3], archetype: Option<u32>, say: &impl Fn(String)) -> Result<Vec<u8>> {
        const NEAR: f32 = 0.05;
        let index = self.index()?;
        let files = self.files(say)?;
        let names = self.model_names()?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let holds = |b: &[f32; 4]| b[0] - 1.0 <= at[0] && at[0] <= b[2] + 1.0 && b[1] - 1.0 <= at[1] && at[1] <= b[3] + 1.0;
        let mut offsets: BTreeMap<u64, bool> = index.regions.iter().filter(|r| holds(&r.bounds)).map(|r| (r.offset, false)).collect();
        for file in self.batch_files()?.iter().filter(|f| holds(&f.bounds)) {
            offsets.insert(file.offset, true);
        }
        let entries: Vec<(&Entry, bool)> = scan.entries.iter().filter_map(|e| offsets.get(&e.off).map(|batch| (e, *batch))).collect();
        let archive = self.game.join(LEVELS);
        let mut found: Vec<Found> = entries
            .par_iter()
            .flat_map_iter(|(entry, batched)| objects(&archive, entry, *batched, files.get(&entry.off), &names).unwrap_or_default())
            .filter_map(|mut one| {
                one.away = (0..3).map(|k| (one.position[k] - at[k]).powi(2)).sum::<f32>().sqrt();
                let wanted = archetype.is_none_or(|a| one.archetype == format!("{a:08x}"));
                (wanted && one.away <= NEAR).then_some(one)
            })
            .collect();
        found.sort_by(|a, b| a.away.total_cmp(&b.away));
        found.truncate(16);
        Ok(serde_json::to_vec(&found)?)
    }

    /// A map file that places a model: what the model needs is loaded with it.
    fn home(&self, name: &str, say: &impl Fn(String)) -> Result<Vec<u8>> {
        let hash = meta7a::joaat(name);
        let index = self.index()?;
        let spelled = format!("{hash:08x}");
        let model = index.models.iter().position(|m| meta7a::joaat(m) == hash || *m == spelled);
        if let Some(model) = model {
            // a few of them, should the first not be there
            for (position, _) in index.entities.iter().filter(|(_, m)| *m as usize == model).take(4) {
                let found = self.who(*position, Some(hash), say)?;
                if found.len() > 2 {
                    return Ok(found);
                }
            }
        }
        // placed in batches alone
        let files = self.files(say)?;
        let names = self.model_names()?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let offsets: std::collections::HashSet<u64> = self.batch_files()?.iter().map(|f| f.offset).collect();
        let entries: Vec<&Entry> = scan.entries.iter().filter(|e| offsets.contains(&e.off)).collect();
        let archive = self.game.join(LEVELS);
        let wanted = format!("{hash:08x}");
        let found = entries.par_iter().find_map_any(|entry| {
            objects(&archive, entry, true, files.get(&entry.off), &names)?.into_iter().find(|one| one.archetype == wanted)
        });
        Ok(serde_json::to_vec(&found.into_iter().collect::<Vec<_>>())?)
    }
}

/// Everything a map file places.
fn objects(archive: &Path, entry: &Entry, batched: bool, file: Option<&String>, names: &HashMap<u32, (String, String)>) -> Option<Vec<Found>> {
    let file = file?;
    let resource = if batched { Resource::load_meta(archive, entry) } else { Resource::load_sys(archive, entry) }.ok()?;
    let called = |hash: u32| names.get(&hash).map_or_else(|| format!("{hash:08x}"), |(name, _)| name.clone());
    let mut found = Vec::new();
    if let Some(map) = meta7a::map_file(&resource, names) {
        found.extend(map.entities.into_iter().map(|e| Found {
            file: file.clone(),
            kind: "entity",
            archetype: format!("{:08x}", e.archetype),
            name: called(e.archetype),
            position: e.position,
            away: 0.0,
            level: e.lod["level"].as_str().map(str::to_string),
        }));
    }
    if batched {
        let meta = meta7a::Meta::parse(&resource)?;
        for batch in batches::prop_batches(&resource, &meta) {
            found.extend(batch.instances.iter().map(|one| Found {
                file: file.clone(),
                kind: "instance",
                archetype: format!("{:08x}", batch.archetype),
                name: called(batch.archetype),
                position: one.p,
                away: 0.0,
                level: None,
            }));
        }
    }
    Some(found)
}

/// The model a map takes in a `.glb` of its own (made in Blender, say), as a drawable of the game: a copy of `carrier`
/// (an entry of levels.rpf, a prop's `.zdr`) with the glb's mesh in place of its own at every level of detail, so it
/// draws with the carrier's material. It is written to `out` beside the carrier, as `<name>.zdr`; the game finds it by
/// that name (vicerpf adds the entry). What is returned: where it went, and the box about it in the game's space.
pub fn own_model(game: &Path, names: Option<PathBuf>, glb_path: &Path, name: &str, carrier: &str, out: &Path) -> Result<Value> {
    anyhow::ensure!(!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "a model's name is small letters, digits and _");
    let inner = carrier.strip_prefix("levels.rpf/").context("the carrier is an entry of levels.rpf")?;
    anyhow::ensure!(inner.ends_with(".zdr"), "the carrier is a drawable (.zdr)");
    let glb = std::fs::read(glb_path).with_context(|| format!("reading {}", glb_path.display()))?;
    let reader = toc::Reader::new(game, names)?;
    let (stock, virt) = toc::read_resource(&reader, &game.join(LEVELS), inner)?;
    let before = stock.len();
    let mut d = stock;
    let mut levels = Vec::new();
    for lod in 0..4 {
        match crate::geometry_edit::replace(&mut d, virt, &glb, lod, true) {
            Ok(r) => {
                anyhow::ensure!(r.refused.is_empty(), "the model doesn't go in: {}", r.refused.join("; "));
                levels.push(serde_json::to_value(r)?);
            }
            // a carrier has fewer levels than four
            Err(e) if lod > 0 && format!("{e:#}").contains("no geometry") => break,
            Err(e) => return Err(e.context("putting the model in")),
        }
    }
    let d = crate::mesh_store::finish(d, virt, before);
    // a new entry has to say where its virtual block ends, grown or not; before that, the carrier's name: the new
    // entry takes the carrier's columns the game finds a model by, its list of what it depends on among them
    // (vicerpf `like_tag`). Without them the game never read the new entry.
    let (mut d, grown) = crate::mesh_store::open(d);
    let (dir, file) = carrier.rsplit_once('/').context("the carrier has no folder")?;
    d.extend_from_slice(b"VCSLIKE\0");
    d.extend_from_slice(&vicerpf_core::hash::name64(file.trim_end_matches(".zdr")).to_le_bytes());
    d.extend_from_slice(b"VCSVIRT\0");
    d.extend_from_slice(&(grown.unwrap_or(virt) as u64).to_le_bytes());
    let entry = format!("{dir}/{name}.zdr");
    let at = out.join(entry.split('/').collect::<PathBuf>());
    std::fs::create_dir_all(at.parent().unwrap())?;
    std::fs::write(&at, &d).with_context(|| format!("writing {}", at.display()))?;
    let (min, max) = crate::geometry_edit::glb_box(&glb)?;
    // as the map and type files have them: the 64-bit id's bytes in hex, the 32-bit one as a number
    let id = meta7a::asset_id(name).to_le_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
    Ok(json!({ "entry": entry, "file": at, "min": min, "max": max, "modelId": id, "archetype": meta7a::joaat(name), "levels": levels }))
}
