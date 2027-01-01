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

use crate::geometry_edit::Prim;
use crate::layers::{Edits, Layers};
use crate::toc;

pub mod asset;
mod far;
mod interior;
pub mod look;
mod solid;
pub mod scene;
mod tile;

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

/// What opening the Map Editor builds the first time (`index.rs`): the world's index and tree, the models' names,
/// and the ground, its heights and its picture.
pub fn warm(game: &Path, work: &Path, names: Option<PathBuf>, say: impl Fn(String) + Send + Sync + Clone + 'static) -> Result<()> {
    let world = World { game: game.to_path_buf(), work: work.to_path_buf(), names };
    world.open(&say)?;
    world.ground(&say)?;
    say("Drawing the ground".into());
    ovf::ground::ground_png(&world.game, &world.work)?;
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
    /// How it is turned (x, y, z, w) and sized there: several of one model may stand at one place, turned otherwise.
    turn: [f32; 4],
    size: [f32; 3],
    /// Not stored: how far it is from what was asked for, metres.
    away: f32,
    /// Of an entity: its level (0 with stand-in, 1 to 4 and 6 stand-ins, 5 alone).
    #[serde(skip_serializing_if = "Option::is_none")]
    level: Option<String>,
    /// Its file isn't always loaded: the game's scripts put it in and take it out (a part of the story, an event).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    switched: bool,
    /// What the game shows from far away in its place (see `far.rs`); filled in for the model asked about.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    far: Vec<far::Far>,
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
                area::live_models(&self.game, &self.work, &keys, &far)
            }
            "textures" => Ok(area::live_textures(&self.game, &self.work, &field::<Vec<String>>(with, "keys")?, &field::<Vec<u32>>(with, "sides")?)),
            // models with all of their materials, for the ray-traced view
            "studio" => {
                let keys: Vec<u64> = field(with, "keys")?;
                area::studio_models(&self.game, &self.work, &keys, field(with, "most")?)
            }
            "studio-own" => {
                let shown = own_view(&self.work, Path::new(&field::<String>(with, "glb")?))?;
                Ok(shown.map(|glb| ovf::studio::model(&self.game, &self.work, &glb, field(with, "most")?)).transpose()?.flatten().unwrap_or_default())
            }
            // the map asset editor: a model of the map as a .glb of its own, and one of those with its materials changed
            "studio-file" => Ok(ovf::studio::model(&self.game, &self.work, Path::new(&field::<String>(with, "glb")?), field(with, "most")?)?.unwrap_or_default()),
            "asset" => {
                let key: u64 = field(with, "key")?;
                let glbs = area::studio_glbs(&self.game, &self.work, &[key])?;
                Ok(serde_json::to_vec(&asset::standard(&self.game, glbs.get(&key).context("the model could not be read")?, Path::new(&field::<String>(with, "out")?))?)?)
            }
            "asset-materials" => Ok(serde_json::to_vec(&asset::materials(Path::new(&field::<String>(with, "glb")?))?)?),
            "asset-change" => Ok(serde_json::to_vec(&asset::change(Path::new(&field::<String>(with, "glb")?), &with["changes"], Path::new(&field::<String>(with, "out")?))?)?),
            "asset-picture" => Ok(serde_json::to_vec(&asset::picture(Path::new(&field::<String>(with, "glb")?), field(with, "material")?, &field::<String>(with, "what")?, Path::new(&field::<String>(with, "out")?))?)?),
            "studio-textures" => Ok(area::studio_textures(&self.work, &field::<Vec<String>>(with, "keys")?)),
            "interior" => self.interior(field(with, "place")?, &say),
            "leftover" => self.leftover(with, &say),
            "shapes" => self.shapes(field(with, "kind")?, &say),
            "shape" => self.shape(field(with, "kind")?, field(with, "offset")?, with.get("edits").map(|_| field(with, "edits")).transpose()?),
            // what a ray meets of the pieces shown, as the mod changes them
            "layer-hit" => {
                let kind: ShapeKind = field(with, "kind")?;
                let walking = matches!(kind, ShapeKind::Navigation);
                Ok(serde_json::to_vec(&self.layers().hit(walking, &field::<Vec<u64>>(with, "offsets")?, field(with, "from")?, field(with, "along")?, &field(with, "edits")?)?)?)
            }
            "layer-save" => {
                let edits: Edits = field(with, "edits")?;
                if edits.walks() {
                    self.scan(ShapeKind::Navigation.archive(), &say)?;
                }
                Ok(serde_json::to_vec(&self.layers().save(&edits, Path::new(&field::<String>(with, "out")?), &field::<Vec<String>>(with, "known")?)?)?)
            }
            "who" => self.who(field(with, "position")?, with.get("archetype").and_then(Value::as_u64).map(|a| a as u32), with.get("far").and_then(Value::as_u64).map(|a| a as u32), &say),
            "copies" => self.copies(&field::<String>(with, "name")?, &say),
            "model-key" => self.model_key(&field::<String>(with, "name")?),
            "places" => self.places(&field::<String>(with, "words")?, with["exact"] == true, field(with, "from")?),
            "home" => self.home(&field::<String>(with, "name")?, &say),
            // a .glb of the user's own, baked as the world's models are (empty: nothing to draw)
            "own-model" => {
                let shown = own_view(&self.work, Path::new(&field::<String>(with, "glb")?))?;
                Ok(shown.map(|glb| ovf::live::model(&self.game, &self.work, &glb, false)).transpose()?.flatten().unwrap_or_default())
            }
            other => bail!("there is no {other} here"),
        }
    }

    /// Makes everything ready (minutes, the first time after an update of the game), and tells what there is.
    fn open(&self, say: &(impl Fn(String) + Send + Sync + Clone + 'static)) -> Result<Vec<u8>> {
        // what an earlier version kept for the view, on the side: it can be gigabytes
        let work = self.work.clone();
        std::thread::spawn(move || ovf::live::prune(&work));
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

    fn layers(&self) -> Layers<'_> {
        Layers { game: &self.game, work: &self.work, names: self.names.clone() }
    }

    /// One piece as triangles: corners (3 f32 and a colour, u32 RGBA), three to a triangle. As the mod changes it, when
    /// `edits` says how.
    fn shape(&self, kind: ShapeKind, offset: u64, edits: Option<Edits>) -> Result<Vec<u8>> {
        // a colour of its own for each material or kind of ground
        let of = |h: u32| {
            let h = h.wrapping_mul(2_654_435_761);
            let part = |s: u32| ((h >> s) & 255) * 150 / 255 + 90;
            part(0) | part(8) << 8 | part(16) << 16 | 0xFF00_0000
        };
        if let Some(edits) = edits {
            if let Some(changed) = self.layers().shape(matches!(kind, ShapeKind::Navigation), offset, &edits, of)? {
                return Ok(changed);
            }
        }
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

    /// The map and type files of levels.rpf: the path of each, by where its first stream starts. Read from the archive's own
    /// table of contents, once for each state of it.
    fn files(&self, say: &impl Fn(String)) -> Result<Arc<HashMap<u64, String>>> {
        static MEMORY: Mutex<Option<Arc<HashMap<u64, String>>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = held.as_ref() {
            return Ok(Arc::clone(known));
        }
        let keep = self.work.join("index").join(format!("mapfiles3.{}.txt", self.state()?));
        let text = match std::fs::read_to_string(&keep) {
            Ok(text) => text,
            Err(_) => {
                say("Reading the names of the map files".to_string());
                let reader = toc::Reader::new(&self.game, self.names.clone())?;
                let text: String = toc::list(&reader, &self.game.join(LEVELS), LEVELS)?
                    .into_iter()
                    .filter(|(entry, _)| matches!(entry.ext.as_deref(), Some("zmap" | "ztyp")))
                    .filter_map(|(entry, stream)| Some(format!("{:x}\t{}\n", stream?, entry.path)))
                    .collect();
                crate::write_whole(&keep, text.as_bytes())?;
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

    /// The objects that stand at a place (within 5 cm), the nearest first: which file holds each. Those of the model `far` tell
    /// what stands for them far away.
    fn who(&self, at: [f32; 3], archetype: Option<u32>, far: Option<u32>, say: &impl Fn(String)) -> Result<Vec<u8>> {
        let mut found = self.found_at(at, archetype, say)?;
        if let Some(model) = far {
            self.with_far(&mut found, at, model, say)?;
        }
        Ok(serde_json::to_vec(&found)?)
    }

    /// Fills in what stands far away for those of `model` among what was found at `at`.
    fn with_far(&self, found: &mut [Found], at: [f32; 3], model: u32, say: &impl Fn(String)) -> Result<()> {
        let reach = 1.0 + self.bounds_of(model).map_or(0.0, |b| b.iter().flatten().fold(0.0f32, |most, v| most.max(v.abs())) * 2.0);
        let among = self.placed_about(at, reach, reach, say)?;
        self.add_far(found, model, &among);
        Ok(())
    }

    /// What the map files place within 5 cm of `at` (of one archetype, or any), nearest first, at most 64 (15
    /// of one model is the most that stands at one spot in the game).
    fn found_at(&self, at: [f32; 3], archetype: Option<u32>, say: &impl Fn(String)) -> Result<Vec<Found>> {
        const NEAR: f32 = 0.05;
        let mut found = self.placed_about(at, 1.0, NEAR, say)?;
        found.retain(|one| archetype.is_none_or(|a| one.archetype == format!("{a:08x}")));
        found.sort_by(|a, b| a.away.total_cmp(&b.away));
        found.truncate(64);
        Ok(found)
    }

    /// What the map files place within `reach` of `at`; the files are those whose bounds, `more` metres wider, hold it.
    fn placed_about(&self, at: [f32; 3], more: f32, reach: f32, say: &impl Fn(String)) -> Result<Vec<Found>> {
        let index = self.index()?;
        let files = self.files(say)?;
        let names = self.model_names()?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let holds = |b: &[f32; 4]| b[0] - more <= at[0] && at[0] <= b[2] + more && b[1] - more <= at[1] && at[1] <= b[3] + more;
        let mut offsets: BTreeMap<u64, bool> = index.regions.iter().filter(|r| holds(&r.bounds)).map(|r| (r.offset, false)).collect();
        for file in self.batch_files()?.iter().filter(|f| holds(&f.bounds)) {
            offsets.insert(file.offset, true);
        }
        let entries: Vec<(&Entry, bool)> = scan.entries.iter().filter_map(|e| offsets.get(&e.off).map(|batch| (e, *batch))).collect();
        let archive = self.game.join(LEVELS);
        Ok(entries
            .par_iter()
            .flat_map_iter(|(entry, batched)| objects(&archive, entry, *batched, files.get(&entry.off), &names).unwrap_or_default())
            .filter_map(|mut one| {
                one.away = (0..3).map(|k| (one.position[k] - at[k]).powi(2)).sum::<f32>().sqrt();
                (one.away <= reach).then_some(one)
            })
            .collect())
    }

    /// Every object of a model whose place the index knows, as `who` tells them one by one, with what stands for each far away; each map
    /// file is read once.
    fn copies(&self, name: &str, say: &impl Fn(String)) -> Result<Vec<u8>> {
        let index = self.index()?;
        let files = self.files(say)?;
        let names = self.model_names()?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let (_, _, places) = places(&index.models, &index.entities, name, true, [0.0; 3]);
        let holds = |b: &[f32; 4]| places.iter().any(|(at, _)| b[0] - 1.0 <= at[0] && at[0] <= b[2] + 1.0 && b[1] - 1.0 <= at[1] && at[1] <= b[3] + 1.0);
        let mut offsets: BTreeMap<u64, bool> = index.regions.iter().filter(|r| holds(&r.bounds)).map(|r| (r.offset, false)).collect();
        offsets.extend(self.batch_files()?.iter().filter(|f| holds(&f.bounds)).map(|f| (f.offset, true)));
        let entries: Vec<(&Entry, bool)> = scan.entries.iter().filter_map(|e| offsets.get(&e.off).map(|batch| (e, *batch))).collect();
        let archive = self.game.join(LEVELS);
        let model = meta7a::joaat(name);
        let wanted = format!("{model:08x}");
        let (mut found, among): (Vec<Found>, Vec<Found>) = entries
            .par_iter()
            .flat_map_iter(|(entry, batched)| objects(&archive, entry, *batched, files.get(&entry.off), &names).unwrap_or_default())
            .filter(|one| one.archetype == wanted || far::may_stand(one, name))
            .partition(|one| one.archetype == wanted);
        self.add_far(&mut found, model, &among);
        Ok(serde_json::to_vec(&found)?)
    }

    /// Where the map has objects whose model's name holds all of `words` (`exact`: is that), the nearest to `from` first:
    /// how many there are, the models with how often each is placed, and the nearest places. The index has no places of
    /// what the map files keep in batches (most trees): `grouped` says how many more models there are only so.
    fn places(&self, words: &str, exact: bool, from: [f32; 3]) -> Result<Vec<u8>> {
        const MODELS: usize = 40;
        const PLACES: usize = 200;
        let index = self.index()?;
        let (models, count, places) = places(&index.models, &index.entities, words, exact, from);
        let models: Vec<Value> = models.iter().take(MODELS).map(|(name, n)| json!({ "name": name, "count": n })).collect();
        let places: Vec<Value> = places.iter().take(PLACES).map(|(at, model)| json!({ "name": index.models[*model as usize], "position": at })).collect();
        let names = self.model_names()?;
        let single: std::collections::HashSet<&str> = index.models.iter().map(String::as_str).collect();
        let grouped = index.placed_otherwise.iter().filter_map(|hash| names.get(hash)).filter(|(name, _)| !single.contains(name.as_str()) && named(name, words, exact)).count();
        Ok(serde_json::to_vec(&json!({ "count": count, "models": models, "places": places, "grouped": grouped }))?)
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
                let found = self.who(*position, Some(hash), None, say)?;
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

/// How the names of a model's stand-ins for the distance end.
const STAND_INS: [&str; 11] = ["_lod", "_slod", "_slod1", "_slod2", "_slod3", "_slod4", "_batchlod", "_imposter", "_l1", "_l2", "_l3"];

/// Whether a model's name holds all of `words` and isn't that of a stand-in (`exact`: is that).
fn named(name: &str, words: &str, exact: bool) -> bool {
    let (name, words) = (name.to_ascii_lowercase(), words.to_ascii_lowercase());
    if exact { name == words } else { words.split_whitespace().all(|w| name.contains(w)) && !STAND_INS.iter().any(|end| name.ends_with(end)) }
}

/// What `World::places` tells, of an index's models and entities: the models found, those that start with the first word
/// before the others and short names before long ones, how many objects there are, and all of them, the nearest first.
/// Several of one model at one spot count as one: they look like one.
#[allow(clippy::type_complexity)]
fn places<'a>(models: &'a [String], entities: &[([f32; 3], u32)], words: &str, exact: bool, from: [f32; 3]) -> (Vec<(&'a str, usize)>, usize, Vec<([f32; 3], u32)>) {
    let Some(first) = words.split_whitespace().next().map(str::to_ascii_lowercase) else { return Default::default() };
    let wanted: Vec<bool> = models.par_iter().map(|name| named(name, words, exact)).collect();
    let mut times = vec![0usize; models.len()];
    // parts of vehicles and of prefabs stand in a space of their own, about 0 (39,033 within 10 m, 509 in the next 10):
    // they are nowhere in the world
    let inside = |p: &[f32; 3]| p[0].hypot(p[1]) < 12.0;
    let mut found: Vec<([f32; 3], u32)> = entities.iter().filter(|(p, m)| wanted[*m as usize] && !inside(p)).copied().collect();
    let mut seen = std::collections::HashSet::new();
    found.retain(|(p, m)| seen.insert((*m, p.map(|v| (v * 50.0).round() as i32))));
    found.iter().for_each(|(_, m)| times[*m as usize] += 1);
    let away = |p: &[f32; 3]| (0..3).map(|k| (p[k] - from[k]).powi(2)).sum::<f32>();
    found.sort_by(|a, b| away(&a.0).total_cmp(&away(&b.0)));
    let mut named: Vec<(&str, usize)> = models.iter().zip(&times).filter(|(_, n)| **n > 0).map(|(name, n)| (name.as_str(), *n)).collect();
    named.sort_by_key(|(name, _)| (!name.to_ascii_lowercase().starts_with(&first), name.len(), *name));
    (named, found.len(), found)
}

/// Everything a map file places.
fn objects(archive: &Path, entry: &Entry, batched: bool, file: Option<&String>, names: &HashMap<u32, (String, String)>) -> Option<Vec<Found>> {
    let file = file?;
    let resource = if batched { Resource::load_meta(archive, entry) } else { Resource::load_sys(archive, entry) }.ok()?;
    let called = |hash: u32| names.get(&hash).map_or_else(|| format!("{hash:08x}"), |(name, _)| name.clone());
    let mut found = Vec::new();
    // the file's own flags, 0x80 into its root: the first is on in all 422 files of two areas whose names tell of an event (a heist's
    // states, before and after a raid), and in none of the 5,512 others looked at
    let switched = meta7a::Meta::parse(&resource).and_then(|m| m.objects(meta7a::MAPDATA).first().map(|&o| resource.u32(o + 0x80) & 1 == 1)).unwrap_or(false);
    if let Some(map) = meta7a::map_file(&resource, names) {
        found.extend(map.entities.into_iter().map(|e| Found {
            file: file.clone(),
            kind: "entity",
            archetype: format!("{:08x}", e.archetype),
            name: called(e.archetype),
            position: e.position,
            turn: e.rotation_world,
            size: [e.scale_xy, e.scale_xy, e.scale_z],
            away: 0.0,
            level: e.lod["level"].as_str().map(str::to_string),
            switched,
            far: Vec::new(),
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
                turn: one.q,
                size: one.s,
                away: 0.0,
                level: None,
                switched,
                far: Vec::new(),
            }));
        }
    }
    Some(found)
}

/// The model a map takes in a `.glb` of its own (made in Blender, say), as a drawable of the game: a copy of `carrier`
/// (an entry of levels.rpf, a prop's `.zdr`) with the glb's mesh in place of its own at every level of detail, so it
/// draws with the carrier's material. It is written to `out` beside the carrier, as `<name>.zdr`; the game finds it by
/// that name (vicerpf adds the entry). What is returned: where it went, and the box about it in the game's space.
///
/// With `instead` (a prop of the carrier's archive that no map places, see [`donors`]) the model is written in that
/// prop's place, as `<instead>.zdr`, and the game finds it as it finds the prop: an added entry was never seen loaded
/// in game (runs r20 to r23, g1 and g2), a replaced one always was.
pub fn own_model(game: &Path, names: Option<PathBuf>, glb_path: &Path, name: &str, carrier: &str, out: &Path, instead: Option<&str>, texture: Option<&Picture>, piece: Option<&Piece>, look: Option<&look::Look>) -> Result<Value> {
    anyhow::ensure!(!name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'), "a model's name is small letters, digits and _");
    if let Some(donor) = instead {
        anyhow::ensure!(!donor.is_empty() && !donor.contains(['/', '\\', '.']), "--as names a prop, without folder or extension");
    }
    let inner = carrier.strip_prefix("levels.rpf/").context("the carrier is an entry of levels.rpf")?;
    anyhow::ensure!(inner.ends_with(".zdr"), "the carrier is a drawable (.zdr)");
    let glb = std::fs::read(glb_path).with_context(|| format!("reading {}", glb_path.display()))?;
    let reader = toc::Reader::new(game, names)?;
    // the whole model's box: its collision, unless the piece that carries it says what of it is
    let (min, max) = match piece.and_then(|p| p.solid) {
        Some(b) => b,
        None => crate::geometry_edit::glb_box(&glb)?,
    };
    let mut prims = crate::geometry_edit::read_glb(&glb)?;
    let solid = piece.is_none_or(|p| p.collision);
    match piece {
        // the collision piece draws nothing: one triangle without area, from corner to corner of the model's box, so that
        // the drawable's bounds (which only grow) hold the model as its collision does. With one a millimetre wide in
        // the middle, the car let fall onto the model went through (run st12).
        Some(p) if p.collision => {
            let c: [f32; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
            prims = vec![Prim::plain(vec![min, c, max], vec![0, 1, 2])];
        }
        Some(p) => {
            let of = if p.joined { alike(&gltf::Gltf::from_slice(&glb)?.document, p.material) } else { vec![p.material] };
            prims.retain(|q| of.contains(&q.material_index) && !q.indices.is_empty());
            // in the order `built` has them: where a mesh is cut goes by it
            prims.sort_by_key(|q| of.iter().position(|m| *m == q.material_index));
            if p.joined {
                on_palette(&mut prims, &of, &gltf::Gltf::from_slice(&glb)?.document);
            }
            prims = tile::ready(prims).parts.into_iter().nth(p.part).with_context(|| format!("the model has no part {} of material {:?}", p.part, p.material))?;
        }
        None => {
            tile::fit_uvs(&mut prims);
        }
    }
    let cutout = piece.is_some_and(|p| p.cutout);
    // the pieces that show are drawn with the sign's shader (bcf03fc1, in its cut-out bucket, which an opaque picture
    // fills): the concrete's (512937b5) drew a piece's picture greyed and beige in the game, the sign's in its own
    // colours (runs st9, st11, 2026-12-21); and the concrete's is never drawn as a cut-out (22,424 props of levels.rpf)
    let shows = piece.is_some_and(|p| !p.collision);
    // bumps, glass and light take a shader of that kind
    let look = look.filter(|_| shows);
    let kind = look.map_or(look::Kind::Plain, |l| l.kind);
    let from = if shows { kind.lender().strip_prefix("levels.rpf/").unwrap() } else { inner };
    let (stock, virt) = toc::read_resource(&reader, &game.join(LEVELS), from)?;
    let before = stock.len();
    let mut d = stock;
    let collision = if solid {
        fit_collision(&mut d, virt, min, max)
    } else {
        // no collision: as 16,378 of the 22,424 props of levels.rpf have none (bound pointer 0)
        d[0xC8..0xD0].fill(0);
        Err(anyhow::anyhow!("none"))
    };
    if shows && kind == look::Kind::Plain {
        // the sign shader's other textures: the carrier's own of the same kind, which its entry streams (VCSLIKE)
        let (c, cvirt) = toc::read_resource(&reader, &game.join(LEVELS), inner)?;
        let r = Resource { sys: c[..cvirt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let theirs: HashMap<String, String> = sixng_core::drawable::find_shaders(&r).into_iter().flat_map(|s| s.textures).map(|t| (t.param_hash, t.hash64)).collect();
        let r = Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        for t in sixng_core::drawable::find_shaders(&r).into_iter().flat_map(|s| s.textures).filter(|t| t.param_hash != DIFFUSE) {
            let to = theirs.get(&t.param_hash).map_or(NO_TEXTURE, String::as_str);
            set_texture(&mut d, virt, &t.param_hash, u64::from_str_radix(to, 16)?)?;
        }
    }
    // its own look: the glb's picture (or colour) in the place of a texture no one sees, which the model then shows
    let textured = match texture.filter(|_| !piece.is_some_and(|p| p.collision)) {
        // these write their own
        Some(_) if matches!(kind, look::Kind::Glass | look::Kind::Glow) => texture.map(|t| format!("{:016x}", t.hash)),
        Some(t) if write_picture(glb_path, t, piece.map(|p| (p.material, p.joined)), cutout)? || look.is_some() && white(t)? => {
            set_texture(&mut d, virt, DIFFUSE, t.hash)?;
            Some(format!("{:016x}", t.hash))
        }
        _ => None,
    };
    let lists = match (look, piece) {
        (Some(l), Some(p)) => look::put_on(game, glb_path, p.material, l, texture, &mut d, virt)?,
        _ => Vec::new(),
    };
    let mut levels = Vec::new();
    for lod in 0..4 {
        match crate::geometry_edit::replace_prims(&mut d, virt, &prims, lod, true) {
            Ok(r) => {
                anyhow::ensure!(r.refused.is_empty(), "the model doesn't go in: {}", r.refused.join("; "));
                levels.push(serde_json::to_value(r)?);
            }
            // a carrier has fewer levels than four
            Err(e) if lod > 0 && format!("{e:#}").contains("no geometry") => break,
            Err(e) => return Err(e.context("putting the model in")),
        }
    }
    if shows || piece.is_none() {
        set_density(&mut d, virt, &prims);
    }
    let d = crate::mesh_store::finish(d, virt, before);
    // a new entry has to say where its virtual block ends, grown or not; before that, the carrier's name: the new
    // entry takes the carrier's columns the game finds a model by, its list of what it depends on among them
    // (vicerpf `like_tag`). Without them the game never read the new entry.
    let (mut d, grown) = crate::mesh_store::open(d);
    let (dir, file) = carrier.rsplit_once('/').context("the carrier has no folder")?;
    // its own texture is streamed only for an entry that lists it (chunk 4 of the archive, vicerpf `dep_tags`;
    // run g23: without it the model drew black)
    if let Some(t) = texture.filter(|_| textured.is_some()) {
        d.extend_from_slice(b"VCSDEP\0\0");
        d.extend_from_slice(&t.hash.to_le_bytes());
    }
    for hash in lists {
        d.extend_from_slice(b"VCSDEP\0\0");
        d.extend_from_slice(&hash.to_le_bytes());
    }
    if instead.is_none() {
        d.extend_from_slice(b"VCSLIKE\0");
        d.extend_from_slice(&vicerpf_core::hash::name64(file.trim_end_matches(".zdr")).to_le_bytes());
    }
    d.extend_from_slice(b"VCSVIRT\0");
    d.extend_from_slice(&(grown.unwrap_or(virt) as u64).to_le_bytes());
    let entry = format!("{dir}/{}.zdr", instead.unwrap_or(name));
    let at = out.join(entry.split('/').collect::<PathBuf>());
    std::fs::create_dir_all(at.parent().unwrap())?;
    std::fs::write(&at, &d).with_context(|| format!("writing {}", at.display()))?;
    // as the map and type files have them: the 64-bit id's bytes in hex, the 32-bit one as a number
    let called = instead.unwrap_or(name);
    let id = meta7a::asset_id(called).to_le_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>();
    let collision = match collision {
        Ok(()) => json!("a box about the model"),
        Err(_) if !solid => json!("none"),
        Err(e) => json!(format!("the carrier's own: {e:#}")),
    };
    // the box of what this drawable holds (a piece: its own; the collision piece: the whole model's, as its collision)
    let (lo, hi) = if piece.is_some_and(|p| p.collision) {
        (min, max)
    } else {
        prims.iter().flat_map(|p| &p.positions).fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), v| (std::array::from_fn(|a| lo[a].min(v[a])), std::array::from_fn(|a| hi[a].max(v[a]))))
    };
    Ok(json!({ "entry": entry, "file": at, "min": lo, "max": hi, "whole": { "min": min, "max": max }, "modelId": id, "archetype": meta7a::joaat(called), "levels": levels, "collision": collision, "texture": textured, "cutout": cutout, "shows": shows || piece.is_none() }))
}

/// How many square metres one square of the picture covers on a model: the game picks by it how sharp a copy of the picture it reads.
fn density(prims: &[Prim]) -> Option<f32> {
    let (mut metres, mut squares) = (0.0_f64, 0.0_f64);
    for p in prims {
        for t in p.indices.chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| i as usize);
            let Some(uvs) = &p.uvs else { continue };
            let (Some(u), Some(v), Some(w)) = (uvs.get(a), uvs.get(b), uvs.get(c)) else { continue };
            let side = |to: usize| -> [f64; 3] { std::array::from_fn(|k| f64::from(p.positions[to][k]) - f64::from(p.positions[a][k])) };
            let (e, f) = (side(b), side(c));
            let area: [f64; 3] = std::array::from_fn(|k| e[(k + 1) % 3] * f[(k + 2) % 3] - e[(k + 2) % 3] * f[(k + 1) % 3]);
            metres += area.iter().map(|v| v * v).sum::<f64>().sqrt();
            squares += (f64::from(v[0] - u[0]) * f64::from(w[1] - u[1]) - f64::from(v[1] - u[1]) * f64::from(w[0] - u[0])).abs();
        }
    }
    (squares > 1e-6).then(|| (metres / squares).clamp(0.001, 4000.0) as f32)
}

/// Writes it where a drawable has it: a list at +0xB0, four numbers (one for each set of UVs) for each of its meshes. With the carrier's
/// own the pictures of a model were blurred in the game (seen by the owner's Iron Man mod).
fn set_density(d: &mut [u8], virt: usize, prims: &[Prim]) {
    let Some(to) = density(prims) else { return };
    let at = |d: &[u8], o: usize| {
        let v = u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?);
        (v >> 28 == 5).then_some((v & 0xFFF_FFFF) as usize).filter(|o| *o < virt)
    };
    let Some((list, n)) = at(d, 0xB0).and_then(|table| Some((at(d, table)?, usize::from(u16::from_le_bytes(d.get(table + 8..table + 10)?.try_into().ok()?))))) else { return };
    for k in 0..n {
        let Some(place) = d.get_mut(list + 4 * k..list + 4 * k + 4).filter(|_| list + 4 * k + 4 <= virt) else { return };
        // a mesh without that set of UVs has 0 there
        if f32::from_le_bytes((&*place).try_into().unwrap()) > 0.0 {
            place.copy_from_slice(&to.to_le_bytes());
        }
    }
}

/// The prop whose drawable a cut-out piece of an own model is made from: one geometry, one shader, bcf03fc1 in the
/// cut-out bucket (record +0x3C = 8, +0x39 = 3, as all 896 such records of the props), drawn to 9998 m at one level.
pub const CUTOUT_CARRIER: &str = "levels.rpf/levels/americas/props/signs/am_signs_general.rpf/prop_am_sign_no_smoking_01a.zdr";

/// One piece of an own model, the meshes of one material (`material` None: those without one), built as a drawable
/// of its own so that each material shows its own picture (a carrier has one shader).
pub struct Piece {
    pub material: Option<usize>,
    /// which of the meshes that material's are split into, when one can't hold them (see [`tile`])
    pub part: usize,
    /// with the meshes of every material [`alike`]
    pub joined: bool,
    /// its picture's alpha is kept: what it leaves out is not drawn
    pub cutout: bool,
    /// the piece that only carries the whole model's collision, a box about it, from the carrier, and draws nothing; the
    /// pieces that show have none
    pub collision: bool,
    /// what of the model that piece makes solid, in the game's axes; None: all of its box
    pub solid: Option<solid::Box3>,
}

/// What of an own model is solid: nothing, the box about it, or as many boxes as its shape takes.
#[derive(Clone, Copy, PartialEq)]
pub enum Solid {
    None,
    Box,
    Boxes,
}

impl Solid {
    pub fn named(name: Option<&str>) -> Result<Solid> {
        Ok(match name {
            None | Some("box") => Solid::Box,
            Some("none") => Solid::None,
            Some("boxes") => Solid::Boxes,
            Some(other) => anyhow::bail!("a model's collision is none, box or boxes, not {other}"),
        })
    }
}

/// The most boxes an own model is solid in.
const MOST_BOXES: usize = 16;

/// A glTF picture as 8-bit RGBA, its alpha kept (255 where it has none).
fn rgba(i: &gltf::image::Data) -> Option<Vec<u8>> {
    use gltf::image::Format::*;
    let px = crate::garment_source::rgba(i)?;
    let alpha: Box<dyn Fn(&[u8]) -> u8> = match i.format {
        R8G8B8A8 => Box::new(|p| p[3]),
        R16G16B16A16 => Box::new(|p| p[7]),
        _ => return Some(px),
    };
    let n = if i.format == R8G8B8A8 { 4 } else { 8 };
    Some(px.chunks_exact(4).zip(i.pixels.chunks_exact(n)).flat_map(|(c, p)| [c[0], c[1], c[2], alpha(p)]).collect())
}

/// The most drawables an own model is built in, the one that carries its collision among them: the app numbers them up
/// to this.
const MOST_PIECES: usize = 64;

/// A piece of an own model that shows: a material's meshes, or a part of them when they are too many for one drawable.
struct Shown {
    material: Option<usize>,
    part: usize,
    joined: bool,
    name: Option<String>,
    picture: bool,
    cutout: bool,
    meshes: Vec<Prim>,
}

/// What an own model is built in, and what of it doesn't come along as it is.
struct Built {
    shown: Vec<Shown>,
    materials: usize,
    /// how many of the materials there is no room for, or not for all of
    left: usize,
    /// the materials whose picture repeats too often (see [`tile::Ready`])
    stretched: Vec<String>,
}

/// The materials that can be drawn as one with `material`: those with the same picture in the same colour, or, when it has none, all
/// without one.
fn alike(doc: &gltf::Document, material: Option<usize>) -> Vec<Option<usize>> {
    let look = |m: &gltf::Material| {
        let p = m.pbr_metallic_roughness();
        p.base_color_texture().map(|t| (t.texture().source().index(), p.base_color_factor().map(f32::to_bits), m.alpha_mode()))
    };
    let own = material.and_then(|i| doc.materials().nth(i)).and_then(|m| look(&m));
    let all = doc.materials().enumerate().filter(|(_, m)| look(m) == own).map(|(i, _)| Some(i));
    if own.is_none() { std::iter::once(None).chain(all).collect() } else { all.collect() }
}

/// How many colours a palette has across and down.
const PALETTE: usize = 32;

/// Which colour of the palette each of `of` (materials without a picture) is, and the colours: the same one once, and past the last the
/// nearest there is.
fn palette(of: &[Option<usize>], doc: &gltf::Document) -> (Vec<usize>, Vec<[u8; 3]>) {
    let mut colours: Vec<[u8; 3]> = Vec::new();
    let at = of
        .iter()
        .map(|m| {
            let c = m.and_then(|i| doc.materials().nth(i)).map_or([1.0; 4], |m| m.pbr_metallic_roughness().base_color_factor());
            let c = [srgb(c[0]), srgb(c[1]), srgb(c[2])];
            colours.iter().position(|x| *x == c).unwrap_or_else(|| {
                if colours.len() < PALETTE * PALETTE {
                    colours.push(c);
                    return colours.len() - 1;
                }
                let off = |x: &[u8; 3]| (0..3).map(|k| (x[k] as i32 - c[k] as i32).pow(2)).sum::<i32>();
                (0..colours.len()).min_by_key(|&i| off(&colours[i])).unwrap()
            })
        })
        .collect();
    (at, colours)
}

/// Points the meshes of materials without a picture at their colours on the palette; those of the same picture stay as they are.
fn on_palette(prims: &mut [Prim], of: &[Option<usize>], doc: &gltf::Document) {
    if of.first().is_none_or(|m| m.is_some()) {
        return;
    }
    let (at, _) = palette(of, doc);
    for p in prims {
        let Some(c) = of.iter().position(|m| *m == p.material_index).map(|i| at[i]) else { continue };
        let uv = [c % PALETTE, c / PALETTE].map(|v| (v as f32 + 0.5) / PALETTE as f32);
        p.uvs = Some(vec![uv; p.positions.len()]);
    }
}

/// The pieces that show of the model in `glb_path`: each material its meshes use, whether it keeps its picture's alpha
/// as a cut-out (that cuts away at least 0.5% of it, and the material isn't opaque), and its meshes. `solid`: how many pieces
/// its collision takes.
fn built(glb_path: &Path, solid: usize) -> Result<Built> {
    let (doc, _, images) = crate::gltf_files::import(glb_path).map_err(|e| anyhow::anyhow!("reading {}: {e}", glb_path.display()))?;
    let theirs = look::json(&std::fs::read(glb_path)?)?;
    let mut by: BTreeMap<Option<usize>, Vec<Prim>> = BTreeMap::new();
    for p in crate::geometry_edit::read_glb(&std::fs::read(glb_path)?)? {
        if !p.indices.is_empty() {
            by.entry(p.material_index).or_default().push(p);
        }
    }
    let mut out = Built { shown: Vec::new(), materials: by.len(), left: 0, stretched: Vec::new() };
    // more materials than there is room for: those that look the same way go in together, the plain colours on one picture of them all
    let joined = by.len() + solid > MOST_PIECES;
    if joined {
        let mut together: BTreeMap<Option<usize>, Vec<Prim>> = BTreeMap::new();
        while let Some(&first) = by.keys().next() {
            let of = alike(&doc, first);
            let mut prims: Vec<Prim> = of.iter().filter_map(|m| by.remove(m)).flatten().collect();
            on_palette(&mut prims, &of, &doc);
            together.insert(first, prims);
        }
        by = together;
    }
    let ready: Vec<(Option<usize>, tile::Ready)> = by.into_par_iter().map(|(material, prims)| (material, tile::ready(prims))).collect();
    for (material, ready) in ready {
        let m = material.and_then(|i| doc.materials().nth(i));
        let name = m.as_ref().and_then(|m| m.name()).map(str::to_string);
        let picture = m.as_ref().and_then(|m| images.get(m.pbr_metallic_roughness().base_color_texture()?.texture().source().index())).and_then(rgba);
        let open = picture.as_ref().map_or(0.0, |px| px.chunks_exact(4).filter(|c| c[3] < 128).count() as f32 / (px.len() / 4).max(1) as f32);
        // glass has a shader of its own, whatever its picture leaves out
        let glass = !joined && material.is_some_and(|i| look::told(&theirs["materials"][i]).kind == look::Kind::Glass);
        let opaque = glass || m.as_ref().is_none_or(|m| m.alpha_mode() == gltf::material::AlphaMode::Opaque);
        if ready.stretched {
            out.stretched.push(name.clone().unwrap_or_else(|| "the model".into()));
        }
        let room = MOST_PIECES - solid - out.shown.len();
        out.left += usize::from(ready.parts.len() > room);
        out.shown.extend(ready.parts.into_iter().take(room).enumerate().map(|(part, meshes)| Shown { material, part, joined, name: name.clone(), picture: picture.is_some(), cutout: !opaque && open >= 0.005, meshes }));
    }
    Ok(out)
}

/// The pieces of an own model: first the one that carries its collision and draws nothing, then those that show (see
/// [`built`]), each with how many triangles it has. Also what doesn't come along: `left` of its `materials`, for want of
/// room, and the names of those whose picture is `stretched`.
/// The boxes an own model is solid in, as the view has them (Y up); None: all of its box is.
pub fn solid_boxes(glb: &Path, solid: Solid) -> Result<Option<Vec<solid::Box3>>> {
    Ok(match solid {
        Solid::None => Some(Vec::new()),
        Solid::Box => None,
        Solid::Boxes => Some(solid::boxes(&crate::geometry_edit::read_glb(&std::fs::read(glb)?)?, MOST_BOXES).iter().map(turned).collect()),
    })
}

/// A box of the game's axes in the view's.
fn turned((lo, hi): &solid::Box3) -> solid::Box3 {
    let (a, b) = (crate::car_convert::to_gltf(*lo), crate::car_convert::to_gltf(*hi));
    (std::array::from_fn(|k| a[k].min(b[k])), std::array::from_fn(|k| a[k].max(b[k])))
}

pub fn own_pieces(glb_path: &Path, solid: Solid) -> Result<Value> {
    let boxes = match solid {
        Solid::Boxes => solid::boxes(&crate::geometry_edit::read_glb(&std::fs::read(glb_path)?)?, MOST_BOXES),
        _ => Vec::new(),
    };
    let built = built(glb_path, boxes.len().max(1))?;
    let theirs = look::json(&std::fs::read(glb_path)?)?;
    let mut pieces: Vec<Value> = built
        .shown
        .iter()
        .map(|s| {
            let triangles = s.meshes.iter().map(|p| p.indices.len() / 3).sum::<usize>();
            // several materials in one have colours only; what cuts holes keeps the shader that does
            let told = s.material.filter(|_| !s.joined).map(|m| look::told(&theirs["materials"][m]));
            let kind = told.as_ref().map_or(look::Kind::Plain, |t| if s.cutout { look::Kind::Plain } else { t.kind });
            let (bumps, shine) = told.map_or((false, false), |t| (t.bumps && !s.cutout, t.shine));
            json!({ "material": s.material, "part": s.part, "joined": s.joined, "name": s.name, "triangles": triangles, "picture": s.picture, "cutout": s.cutout, "kind": kind.name(), "bumps": bumps, "shine": shine })
        })
        .collect();
    // first the pieces that carry the collision and draw nothing (`own_model`)
    if !pieces.is_empty() && solid != Solid::None {
        let one = |b: Option<&solid::Box3>| json!({ "material": null, "part": 0, "collision": true, "box": b.map(|(lo, hi)| [*lo, *hi].concat()), "triangles": 0, "picture": false, "cutout": false });
        let all: Vec<Value> = if boxes.is_empty() { vec![one(None)] } else { boxes.iter().map(|b| one(Some(b))).collect() };
        pieces.splice(0..0, all);
    }
    Ok(json!({ "pieces": pieces, "materials": built.materials, "left": built.left, "stretched": built.stretched }))
}

/// A UV as the game reads it back.
fn kept_uv(uv: [f32; 2]) -> [f32; 2] {
    uv.map(|v| (v * 8192.0).round().clamp(-32768.0, 32767.0) / 8192.0)
}

/// The model in `glb_path` as the game gets it, as a .glb for the view: the meshes of the pieces that show, with the UVs
/// the game keeps, and their pictures. None when nothing shows. Made once for each state of the file.
fn own_view(work: &Path, glb_path: &Path) -> Result<Option<PathBuf>> {
    let when = std::fs::metadata(glb_path)?.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_millis());
    let dir = work.join("own-models").join("view");
    // the number at the end goes up when the view is made another way
    let of = format!("{:08x}-", meta7a::joaat(&glb_path.to_string_lossy()));
    let out = dir.join(format!("{of}{when}-3.glb"));
    if out.is_file() {
        return Ok(Some(out));
    }
    let built = built(glb_path, 1)?;
    if built.shown.is_empty() {
        return Ok(None);
    }
    let bytes = view_glb(&std::fs::read(glb_path)?, glb_path.parent().unwrap_or(Path::new("")), &built.shown)?;
    std::fs::create_dir_all(&dir)?;
    for old in std::fs::read_dir(&dir)?.flatten().filter(|f| f.file_name().to_string_lossy().starts_with(&of)) {
        let _ = std::fs::remove_file(old.path());
    }
    crate::write_whole(&out, &bytes)?;
    Ok(Some(out))
}

/// The .glb of [`own_view`]; `glb` is the user's, in the folder `beside`.
fn view_glb(glb: &[u8], beside: &Path, shown: &[Shown]) -> Result<Vec<u8>> {
    let u32_at = |o: usize| glb.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).context("a .glb cut short");
    let n = u32_at(12)?;
    let theirs: Value = serde_json::from_slice(glb.get(20..20 + n).context("a .glb cut short")?)?;
    let blob = glb.get(28 + n..).unwrap_or(&[]);
    let (mut bin, mut views, mut accessors) = (Vec::<u8>::new(), Vec::<Value>::new(), Vec::<Value>::new());
    let mut put = |bytes: &[u8]| {
        bin.resize(bin.len().next_multiple_of(4), 0);
        views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() }));
        bin.extend_from_slice(bytes);
        views.len() - 1
    };
    let mut primitives = Vec::new();
    for s in shown {
        for p in &s.meshes {
            let floats = |v: &mut dyn Iterator<Item = f32>| v.flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
            // the game's z up to glTF's y up
            let turned = |v: &[[f32; 3]]| floats(&mut v.iter().flat_map(|v| [v[0], v[2], -v[1]]));
            let mut list = |bytes: Vec<u8>, count: usize, kind: &str, number: u32| {
                accessors.push(json!({ "bufferView": put(&bytes), "componentType": number, "count": count, "type": kind }));
                accessors.len() - 1
            };
            let n = p.positions.len();
            let mut attributes = json!({ "POSITION": list(turned(&p.positions), n, "VEC3", 5126) });
            if let Some(normals) = &p.normals {
                attributes["NORMAL"] = json!(list(turned(normals), n, "VEC3", 5126));
            }
            if let Some(uvs) = &p.uvs {
                attributes["TEXCOORD_0"] = json!(list(floats(&mut uvs.iter().flat_map(|uv| kept_uv(*uv))), n, "VEC2", 5126));
            }
            let indices = list(p.indices.iter().flat_map(|i| i.to_le_bytes()).collect(), p.indices.len(), "SCALAR", 5125);
            let mut one = json!({ "attributes": attributes, "indices": indices });
            // one of several keeps its own colour here
            if let Some(m) = if s.joined { p.material_index } else { s.material } {
                one["material"] = json!(m);
            }
            primitives.push(one);
        }
    }
    let every = |key: &str| theirs[key].as_array().into_iter().flatten();
    let materials: Vec<Value> = every("materials")
        .enumerate()
        .map(|(i, m)| {
            let cutout = shown.iter().any(|s| s.cutout && if s.joined { s.meshes.iter().any(|p| p.material_index == Some(i)) } else { s.material == Some(i) });
            let look = &m["pbrMetallicRoughness"];
            // as own_pieces has it
            let joined = shown.iter().any(|s| s.joined && s.meshes.iter().any(|p| p.material_index == Some(i)));
            let told = Some(look::told(m)).filter(|_| !joined && !cutout);
            let glass = told.as_ref().is_some_and(|t| t.kind == look::Kind::Glass);
            let colour: [f64; 4] = std::array::from_fn(|k| if k == 3 && !glass { 1.0 } else { look["baseColorFactor"][k].as_f64().unwrap_or(1.0) });
            let mut pbr = json!({ "baseColorFactor": colour });
            if let Some(t) = look["baseColorTexture"]["index"].as_u64() {
                pbr["baseColorTexture"] = json!({ "index": t });
            }
            let mut made = json!({ "name": m["name"], "alphaMode": if cutout { "MASK" } else if glass { "BLEND" } else { "OPAQUE" }, "doubleSided": m["doubleSided"] == true });
            if let Some(told) = told {
                for key in ["metallicFactor", "roughnessFactor", "metallicRoughnessTexture"] {
                    pbr[key] = look[key].clone();
                }
                if told.bumps {
                    made["normalTexture"] = m["normalTexture"].clone();
                }
                if told.kind == look::Kind::Glow {
                    for key in ["emissiveFactor", "emissiveTexture"] {
                        made[key] = m[key].clone();
                    }
                }
                made["extensions"] = json!({ "KHR_materials_emissive_strength": m["extensions"]["KHR_materials_emissive_strength"], "KHR_materials_transmission": if glass { json!({ "transmissionFactor": 1.0 }) } else { Value::Null } });
            }
            made["pbrMetallicRoughness"] = pbr;
            asset::tidy(&mut made);
            made
        })
        .collect();
    let used: std::collections::HashSet<u64> = materials
        .iter()
        .enumerate()
        .filter(|(i, _)| shown.iter().any(|s| s.material == Some(*i)))
        .flat_map(|(_, m)| [&m["pbrMetallicRoughness"]["baseColorTexture"], &m["pbrMetallicRoughness"]["metallicRoughnessTexture"], &m["normalTexture"], &m["emissiveTexture"]])
        .filter_map(|slot| slot["index"].as_u64())
        .filter_map(|t| theirs["textures"][t as usize]["source"].as_u64())
        .collect();
    let images: Vec<Value> = every("images")
        .enumerate()
        .map(|(i, image)| {
            let inside = image["bufferView"].as_u64().map(|v| &theirs["bufferViews"][v as usize]).and_then(|v| {
                let from = v["byteOffset"].as_u64().unwrap_or(0) as usize;
                blob.get(from..from + v["byteLength"].as_u64()? as usize).map(<[u8]>::to_vec)
            });
            // one that isn't there is drawn in its plain colour
            let bytes = if used.contains(&(i as u64)) { inside.or_else(|| std::fs::read(crate::gltf_files::beside(beside, image["uri"].as_str()?)?).ok()) } else { None };
            bytes.map_or(json!({}), |b| json!({ "bufferView": put(&b) }))
        })
        .collect();
    let json = json!({
        "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }], "meshes": [{ "primitives": primitives }],
        "materials": materials, "textures": every("textures").map(|t| json!({ "source": t["source"] })).collect::<Vec<_>>(), "images": images,
        "accessors": accessors, "bufferViews": views, "buffers": [{ "byteLength": bin.len() }],
    });
    Ok(pack_glb(&json, &bin)?)
}

/// A .glb of these chunks.
fn pack_glb(json: &Value, bin: &[u8]) -> Result<Vec<u8>> {
    let mut chunk = serde_json::to_vec(json)?;
    chunk.resize(chunk.len().next_multiple_of(4), b' ');
    let filled = bin.len().next_multiple_of(4);
    let mut out = b"glTF".to_vec();
    for n in [2, 28 + chunk.len() + filled, chunk.len()] {
        out.extend_from_slice(&(n as u32).to_le_bytes());
    }
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&(filled as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(bin);
    out.resize(28 + chunk.len() + filled, 0);
    Ok(out)
}

/// joaat("DiffuseTex"): the shader parameter of the base colour map.
const DIFFUSE: &str = "c8e8c282";
/// A shader's "no texture".
const NO_TEXTURE: &str = "5d7a3a87cc19967d";

/// A texture of the game's stores that an own model's picture goes into: its hash, its size, and the file the
/// picture is written to (in the mod: `<store>.ttpf/<hash>.png`).
pub struct Picture {
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    pub out: PathBuf,
}

/// Writes a plain white picture of `t`'s size.
fn white(t: &Picture) -> Result<bool> {
    std::fs::create_dir_all(t.out.parent().context("no folder for the picture")?)?;
    image::RgbaImage::from_pixel(t.width, t.height, image::Rgba([255; 4])).save(&t.out).with_context(|| format!("writing {}", t.out.display()))?;
    Ok(true)
}

fn linear(v: f32) -> f32 {
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

fn srgb(v: f32) -> u8 {
    (if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } * 255.0).round().clamp(0.0, 255.0) as u8
}

/// Writes the glb's look as a picture of `t`'s size: the base colour map of its first material that has one, else
/// that material's base colour, plain; of a piece, its own material's. False when it has neither (no material, or
/// plain white): the model then keeps the carrier's look. Its alpha is kept for a cut-out, else made solid.
/// With `joined` (see [`alike`]) of a material without a picture: the palette of all those.
fn write_picture(glb: &Path, t: &Picture, piece: Option<(Option<usize>, bool)>, alpha: bool) -> Result<bool> {
    let (doc, _, images) = crate::gltf_files::import(glb).map_err(|e| anyhow::anyhow!("reading {}: {e}", glb.display()))?;
    let material = piece.map(|p| p.0);
    if let Some((m, true)) = piece {
        let of = alike(&doc, m);
        if of[0].is_none() {
            let (_, colours) = palette(&of, &doc);
            let img = image::RgbaImage::from_fn(t.width, t.height, |x, y| {
                let c = (y as usize * PALETTE / t.height as usize) * PALETTE + x as usize * PALETTE / t.width as usize;
                let c = colours.get(c).copied().unwrap_or([0; 3]);
                image::Rgba([c[0], c[1], c[2], 255])
            });
            std::fs::create_dir_all(t.out.parent().context("no folder for the picture")?)?;
            img.save(&t.out).with_context(|| format!("writing {}", t.out.display()))?;
            return Ok(true);
        }
    }
    let pbr = doc.materials().enumerate().filter(|(i, _)| material.is_none_or(|m| m == Some(*i))).map(|(_, m)| m.pbr_metallic_roughness()).collect::<Vec<_>>();
    let mapped = pbr.iter().find_map(|p| {
        let i = images.get(p.base_color_texture()?.texture().source().index())?;
        let px = rgba(i)?;
        let tint = p.base_color_factor();
        // the factor is linear, the picture sRGB: one table for each colour
        let table = [0, 1, 2].map(|k| std::array::from_fn::<u8, 256, _>(|v| srgb(linear(v as f32 / 255.0) * tint[k])));
        let px: Vec<u8> = px.chunks_exact(4).flat_map(|c| [0, 1, 2].map(|k| table[k][c[k] as usize]).into_iter().chain([if alpha { c[3] } else { 255 }])).collect();
        image::RgbaImage::from_raw(i.width, i.height, px)
    });
    let img = match mapped {
        Some(img) => image::imageops::resize(&img, t.width, t.height, image::imageops::FilterType::Lanczos3),
        None => {
            let Some(c) = pbr.iter().map(|p| p.base_color_factor()).find(|c| c[..3].iter().any(|v| *v < 0.99)) else { return Ok(false) };
            image::RgbaImage::from_pixel(t.width, t.height, image::Rgba([srgb(c[0]), srgb(c[1]), srgb(c[2]), 255]))
        }
    };
    if let Some(p) = t.out.parent() {
        std::fs::create_dir_all(p)?;
    }
    img.save(&t.out).with_context(|| format!("writing {}", t.out.display()))?;
    Ok(true)
}

/// Points every texture of parameter `param` (DiffuseTex: [`DIFFUSE`]) of the drawable's shaders at the texture `hash`.
/// A shader's texture entry: its parameter slots at +0x10, each to its texture at +0x30, which holds the hash at +8
/// (as garment.rs `flatten`).
fn set_texture(d: &mut [u8], virt: usize, param: &str, hash: u64) -> Result<()> {
    let r = Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let ptr = |o: usize| -> Option<usize> {
        let p = u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?);
        (0x5000_0000..0x5000_0000 + virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    };
    let mut at = Vec::new();
    for s in sixng_core::drawable::find_shaders(&r) {
        for t in s.textures.iter().filter(|t| t.param_hash == param && (param != DIFFUSE || t.hash64 != NO_TEXTURE)) {
            let x = ptr(s.record_off as usize + 0x10).and_then(|a| ptr(a + 8 * t.param)).and_then(|t| ptr(t + 0x30));
            if let Some(x) = x.filter(|&x| format!("{:016x}", u64::from_le_bytes(d[x + 8..x + 16].try_into().unwrap())) == t.hash64) {
                at.push(x);
            }
        }
    }
    anyhow::ensure!(!at.is_empty(), "the carrier has no texture {param} to point elsewhere");
    for x in at {
        d[x + 8..x + 16].copy_from_slice(&hash.to_le_bytes());
    }
    Ok(())
}

/// Makes the carrier's collision a box about the model (`min`, `max`, in the drawable's space, metres). A prop's
/// drawable holds its collision (a bound, like GTA V's): its pointer at +0xC8 leads to a composite bound with one
/// child, a box (type 3), in `prefab_am_concrete_base_01` (the block itself). The box's size is in several places,
/// all written here: the box's own header (half sizes about its middle, the radius about it, then at +0x60 its
/// inertia per mass, (y²+z²)/3, (x²+z²)/3, (x²+y²)/3 of the half sizes, and its volume), the composite's header (the
/// box in the model, its middle twice, the same inertia and volume), the child's place (the translation of its
/// transform; its turn, 180° about x, keeps a box about its middle), the box's bounds (+0xB0) and the composite's
/// tree of bounds (+0x90, +0x28, +0x18; min and max each with x again in the fourth place).
fn fit_collision(d: &mut [u8], virt: usize, min: [f32; 3], max: [f32; 3]) -> Result<()> {
    let ptr = |d: &[u8], o: usize| -> Result<usize> {
        let p = u64::from_le_bytes(d.get(o..o + 8).context("past the end")?.try_into()?);
        let at = (p & 0x0FFF_FFFF) as usize;
        anyhow::ensure!(p >> 28 == 5 && at + 0x20 <= virt, "no pointer at {o:#x}");
        Ok(at)
    };
    let put = |d: &mut [u8], o: usize, v: &[f32]| {
        for (k, x) in v.iter().enumerate() {
            d[o + 4 * k..o + 4 * k + 4].copy_from_slice(&x.to_le_bytes());
        }
    };
    let b = ptr(d, 0xC8).context("the carrier has no collision")?;
    anyhow::ensure!(d[b + 0x10] == 6 && d[b + 0x98..b + 0x9C] == [1, 0, 1, 0], "its collision isn't one piece");
    let k = ptr(d, ptr(d, b + 0x70)?)?;
    anyhow::ensure!(b + 0x70 <= virt && k + 0x70 <= virt, "its collision runs past the page");
    anyhow::ensure!(d[k + 0x10] == 3, "its collision isn't a box");
    let tree = ptr(d, ptr(d, ptr(d, b + 0x90)? + 0x28)? + 0x18)?;
    let edges = ptr(d, k + 0xB0)?;
    let transforms = [ptr(d, b + 0x78)?, ptr(d, b + 0x80)?];

    let c: [f32; 3] = std::array::from_fn(|i| (min[i] + max[i]) / 2.0);
    // not thinner than 10 cm
    let h: [f32; 3] = std::array::from_fn(|i| ((max[i] - min[i]) / 2.0).max(0.05));
    let radius = (h[0] * h[0] + h[1] * h[1] + h[2] * h[2]).sqrt();
    let sq = h.map(|v| v * v);
    let mass = [(sq[1] + sq[2]) / 3.0, (sq[0] + sq[2]) / 3.0, (sq[0] + sq[1]) / 3.0, 8.0 * h[0] * h[1] * h[2]];
    let lo: [f32; 3] = std::array::from_fn(|i| c[i] - h[i]);
    let hi: [f32; 3] = std::array::from_fn(|i| c[i] + h[i]);

    put(d, k + 0x14, &[radius]);
    put(d, k + 0x20, &h);
    put(d, k + 0x30, &h.map(|v| -v));
    put(d, k + 0x60, &mass);
    put(d, b + 0x14, &[radius]);
    put(d, b + 0x20, &hi);
    put(d, b + 0x30, &lo);
    put(d, b + 0x40, &c);
    put(d, b + 0x50, &c);
    put(d, b + 0x60, &mass);
    for t in transforms {
        put(d, t + 48, &c);
    }
    put(d, edges, &lo.map(|v| v - 5e-4));
    put(d, edges + 0x10, &hi.map(|v| v + 5e-4));
    // the tree's are a little wider, on a grid of 1/512 m
    let (down, up) = (lo.map(|v| (v * 512.0).floor() / 512.0), hi.map(|v| (v * 512.0).ceil() / 512.0));
    put(d, tree, &[down[0], down[1], down[2], down[0]]);
    put(d, tree + 0x10, &[up[0], up[1], up[2], up[0]]);
    Ok(())
}

/// Props of `archive` (an archive in levels.rpf, `levels.rpf/...`) that an own model can take the place of: named
/// `.zdr` entries whose model the map files place as entities, at most [`MOST_PLACED`] times and never otherwise (in
/// an interior or a batch of copies), fewest first, each with its placements and the map-file entries that make them
/// (what the Map Editor's "who" finds there, with what stands for it far away). The game only knows
/// models that some map places (runs g14 to g16: an unplaced prop's model was unknown to it, and an entity of it was
/// dropped), so an own model takes over a placed one and the mod removes that one's placements.
pub fn donors(game: &Path, work: &Path, names: Option<PathBuf>, archive: &str) -> Result<Value> {
    const MOST_PLACED: usize = 16;
    const LISTED: usize = 30;
    let inner = archive.strip_prefix("levels.rpf/").context("the archive is in levels.rpf")?;
    let reader = toc::Reader::new(game, names.clone())?;
    let shown = toc::entries_in(&reader, &game.join(LEVELS), inner)?;
    let index = ovf::map::map_index(game, work, |_, _, _| {}, |_, _| {})?;
    let hash_of = |model: &str| match u32::from_str_radix(model, 16) {
        // an unnamed one is its hash in 8 hex digits
        Ok(hash) if model.len() == 8 => hash,
        _ => meta7a::joaat(model),
    };
    let mut placed: HashMap<u32, Vec<[f32; 3]>> = HashMap::new();
    for (position, model) in &index.entities {
        if let Some(model) = index.models.get(*model as usize) {
            placed.entry(hash_of(model)).or_default().push(*position);
        }
    }
    let mut candidates: Vec<(usize, String, u32)> = shown
        .iter()
        .filter_map(|s| s.strip_suffix(".zdr"))
        .filter(|stem| !(stem.len() == 16 && stem.chars().all(|c| c.is_ascii_hexdigit())))
        .map(|stem| (stem.to_string(), meta7a::joaat(stem)))
        .filter(|(_, hash)| !index.placed_otherwise.contains(hash))
        .filter_map(|(stem, hash)| placed.get(&hash).map(|p| (p.len(), stem, hash)))
        .filter(|(n, _, _)| *n <= MOST_PLACED)
        .collect();
    candidates.sort();
    let world = World { game: game.to_path_buf(), work: work.to_path_buf(), names };
    let quiet = |_: String| {};
    let mut list = Vec::new();
    for (_, stem, hash) in candidates {
        if list.len() == LISTED {
            break;
        }
        let mut placements = Vec::new();
        for position in &placed[&hash] {
            let mut found = world.found_at(*position, Some(hash), &quiet)?;
            world.with_far(&mut found, *position, hash, &quiet)?;
            let targets: Vec<Value> = found.iter().flat_map(|f| far::Far::of(f).into_iter().chain(f.far.iter().cloned())).map(|f| json!(f)).collect();
            if !targets.iter().any(|t| t["archetype"] == json!(hash)) {
                break;
            }
            placements.push(json!({ "position": position, "targets": targets }));
        }
        // only a prop whose every placement can be removed
        if placements.len() == placed[&hash].len() {
            list.push(json!({ "name": stem, "archetype": format!("0x{hash:08X}"), "entry": format!("{archive}/{stem}.zdr"), "placements": placements }));
        }
    }
    Ok(json!({ "archive": archive, "placedModels": index.models.len(), "donors": list }))
}

/// A member of a drawable dictionary of `archive` as a .glb with its textures beside it, exported by SixNG into the
/// work folder: `key` is a map model's key (the dictionary's offset, and above 40 bits the member's place from 1).
/// Returns the .glb and the member's name.
pub fn member_glb(game: &Path, work: &Path, archive: &str, key: u64) -> Result<(PathBuf, String)> {
    let space = Workspace::new(game, work);
    let a = space.resolve(archive)?;
    let index = space.load_index(&a)?;
    let off = key & ((1 << 40) - 1);
    let e = index.entries.iter().find(|e| e.off == off).with_context(|| format!("{archive} has no entry at {off:#x}: open the map again"))?;
    let place = (key >> 40) as usize;
    let member = e.members.get(place.wrapping_sub(1)).with_context(|| format!("{} has no member {place}", e.id))?.clone();
    let selected = sixng_core::export::member_entry(e, &member)?;
    let dir = work.join("exports").join("members");
    let options = sixng_core::export::ExportOptions {
        out: dir.clone(), png: true, dds: false, raw: false, force: true, skip_embedded_textures: false, body_shape: Vec::new(), head_skin: 0, paint: None,
        tex_remap: Default::default(), ped_tints: Default::default(), part_skins: Default::default(), part_remap: Default::default(), part_colours: Default::default(),
        link_store: false, lean: true,
    };
    let item = sixng_core::export::export_entry(&a, &selected, &options)?;
    anyhow::ensure!(item.error.is_none(), "{member}: {}", item.error.unwrap_or_default());
    let glb = item.files.iter().find(|f| f.to_ascii_lowercase().ends_with(".glb")).with_context(|| format!("{member}: no model was written"))?;
    let glb = if Path::new(glb).is_absolute() { PathBuf::from(glb) } else { dir.join(glb) };
    anyhow::ensure!(glb.is_file(), "{member}: {} is missing", glb.display());
    Ok((glb, member))
}

/// `glb` written into `out` as `<name>.glb`, the pictures it links to copied into `out/textures` and its links
/// pointed there, so the folder holds all of it. Returns the .glb written and how many pictures went with it.
pub fn place_glb(glb: &Path, out: &Path, name: &str) -> Result<(PathBuf, usize)> {
    let bytes = std::fs::read(glb)?;
    anyhow::ensure!(bytes.len() >= 20 && &bytes[..4] == b"glTF", "{} is not a .glb", glb.display());
    let n = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
    let mut j: serde_json::Value = serde_json::from_slice(&bytes[20..20 + n])?;
    let rest = &bytes[20 + n..];
    let from = glb.parent().context("a .glb without a folder")?;
    let mut copied = std::collections::HashSet::new();
    std::fs::create_dir_all(out)?;
    for image in j["images"].as_array_mut().into_iter().flatten() {
        let Some(uri) = image["uri"].as_str().map(str::to_string) else { continue };
        let source = from.join(uri.replace('/', std::path::MAIN_SEPARATOR_STR));
        let file = Path::new(&uri).file_name().context("a picture without a name")?.to_string_lossy().into_owned();
        if source.is_file() && copied.insert(file.clone()) {
            std::fs::create_dir_all(out.join("textures"))?;
            std::fs::copy(&source, out.join("textures").join(&file))?;
        }
        image["uri"] = json!(format!("textures/{file}"));
    }
    let mut chunk = serde_json::to_vec(&j)?;
    while chunk.len() % 4 != 0 {
        chunk.push(b' ');
    }
    let mut b = Vec::with_capacity(20 + chunk.len() + rest.len());
    b.extend_from_slice(b"glTF");
    b.extend_from_slice(&2u32.to_le_bytes());
    b.extend_from_slice(&((20 + chunk.len() + rest.len()) as u32).to_le_bytes());
    b.extend_from_slice(&(chunk.len() as u32).to_le_bytes());
    b.extend_from_slice(b"JSON");
    b.extend_from_slice(&chunk);
    b.extend_from_slice(rest);
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect();
    let target = out.join(format!("{safe}.glb"));
    std::fs::write(&target, b)?;
    Ok((target, copied.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_colours_go_in_together() {
        let json = br#"{"asset":{"version":"2.0"},"images":[{"uri":"a.png"}],"textures":[{"source":0}],"materials":[
            {"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1]}},{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}},
            {"pbrMetallicRoughness":{"baseColorFactor":[0,1,0,1]}},{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}},
            {"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1]}},{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"baseColorFactor":[0,0,1,1]}}]}"#;
        let doc = gltf::Gltf::from_slice_without_validation(json).unwrap().document;
        let plain = alike(&doc, Some(2));
        assert_eq!(plain, [None, Some(0), Some(2), Some(4)]);
        assert_eq!(alike(&doc, Some(3)), [Some(1), Some(3)]);
        assert_eq!(alike(&doc, Some(5)), [Some(5)]);
        let (at, colours) = palette(&plain, &doc);
        assert_eq!((at, colours), (vec![0, 1, 2, 1], vec![[255; 3], [255, 0, 0], [0, 255, 0]]));
        let mut prims = vec![Prim::plain(vec![[0.0; 3]; 3], vec![0, 1, 2])];
        prims[0].material_index = Some(2);
        on_palette(&mut prims, &plain, &doc);
        assert_eq!(prims[0].uvs, Some(vec![[2.5 / 32.0, 0.5 / 32.0]; 3]));
    }

    #[test]
    fn places_are_found_by_the_words_in_a_name() {
        let models: Vec<String> = ["prop_bin_05a", "sm_prop_bin_05a", "prop_bin_05a_lod", "prop_bench"].map(String::from).to_vec();
        let at = |x: f32| [x, 100.0, 0.0];
        // two at one spot, and the last is in the space about 0 that parts of vehicles stand in
        let entities = [(at(500.0), 0), (at(90.0), 0), (at(90.0), 0), (at(80.0), 1), (at(70.0), 2), (at(60.0), 3), ([0.0; 3], 0)];
        let (named, count, found) = places(&models, &entities, "Bin prop", false, at(100.0));
        assert_eq!((named, count), (vec![("prop_bin_05a", 2), ("sm_prop_bin_05a", 1)], 3));
        assert_eq!(found.iter().map(|f| f.0[0]).collect::<Vec<_>>(), [90.0, 80.0, 500.0]);
        assert_eq!(places(&models, &entities, "prop_bin_05a", true, at(0.0)).1, 2);
        assert_eq!(places(&models, &entities, " ", false, at(0.0)).1, 0);
    }

    /// A plane built into a drawable (VCS_GAME; the .glb VCS_GLB: 100 m about 0, its picture 50 times each way), read
    /// back: at every corner the picture is as the .glb has it.
    #[test]
    #[ignore = "needs the game"]
    fn a_tiled_plane_reads_back() {
        let var = |name: &str| PathBuf::from(std::env::var(name).unwrap());
        let out = std::env::temp_dir().join(format!("vcs-plane-{}", std::process::id()));
        let carrier = "levels.rpf/levels/americas/props/roadside/am_utilities.rpf/prefab_am_concrete_base_01.zdr";
        let piece = Piece { material: Some(0), part: 0, joined: false, cutout: false, collision: false, solid: None };
        let built = own_model(&var("VCS_GAME"), None, &var("VCS_GLB"), "vcs_plane", carrier, &out, None, None, Some(&piece), None).unwrap();
        let (d, virt) = crate::mesh_store::open(std::fs::read(built["file"].as_str().unwrap()).unwrap());
        std::fs::remove_dir_all(&out).unwrap();
        let virt = virt.unwrap();
        let mut levels = 0;
        for b in &crate::geometry_edit::layout(&d, virt).unwrap().buffers {
            let m = crate::mesh_store::read(&d, virt, b.g).unwrap();
            let uvs = m.uvs().unwrap();
            let should = |v: usize| [(m.pos[v][0] / 100.0 + 0.5) * 50.0, (0.5 - m.pos[v][1] / 100.0) * 50.0];
            let (mut area, mut worst) = (0.0f64, 0.0f32);
            for t in m.idx.chunks_exact(3) {
                let v = [0, 1, 2].map(|k| t[k] as usize);
                let off = v.map(|v| [0, 1].map(|k| uvs[v][k] - should(v)[k]));
                for k in 0..2 {
                    // the same whole number of repeats at all three corners
                    worst = off.iter().fold(worst, |w, o| w.max((o[k] - off[0][k].round()).abs()));
                }
                let [a, b, c] = v.map(|v| m.pos[v].map(f64::from));
                area += ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0;
            }
            println!("{} points, {} triangles, {area:.3} square metres, off by {worst} of a repeat at most", m.pos.len(), m.idx.len() / 3);
            if m.idx.len() > 3 {
                levels += 1;
                assert!(worst < 0.01 && (area - 10_000.0).abs() < 1.0);
            }
        }
        assert!(levels > 0);
    }

    #[test]
    fn the_view_gets_what_the_game_keeps() {
        let mut mesh = Prim::plain(vec![[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 10.0]], vec![0, 1, 2]);
        mesh.uvs = Some(vec![[-9.0, 0.5], [9.0, 1.0 / 3.0], [0.0, 0.0]]);
        let theirs = pack_glb(&json!({ "materials": [{ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.5, 0.5, 0.5] } }] }), &[]).unwrap();
        let shown = Shown { material: Some(0), part: 0, joined: false, name: None, picture: false, cutout: true, meshes: vec![mesh] };
        let glb = view_glb(&theirs, Path::new(""), &[shown]).unwrap();
        let back = &crate::geometry_edit::read_glb(&glb).unwrap()[0];
        assert_eq!(back.positions, [[1.0, 2.0, 3.0], [4.0, 5.0, 6.0], [7.0, 8.0, 10.0]]);
        assert_eq!((back.indices.as_slice(), back.material_index), ([0, 1, 2].as_slice(), Some(0)));
        assert_eq!(back.uvs, Some(vec![[-4.0, 0.5], [32767.0 / 8192.0, 2731.0 / 8192.0], [0.0, 0.0]]));
    }
}
