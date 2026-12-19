//! The map: every entity the map files of `levels.rpf` place in the world (buildings, props, trees…), with its
//! position and model, for a top-down view in the spirit of CodeWalker.
//!
//! Map files are self-describing meta resources (`0x7a`) that `sixng_core::meta7a::map_file` decodes into entities
//! (archetype hash, position in RAGE world space, Z-up, metres). Interior contents sit in other files, in interior
//! space: they are only noted as placed somewhere. The index is compact (16 bytes an entity: x, y, z, model) and kept in
//! `<work>/index/map4.<levels.rpf state>.bin`, with the rest (names, interiors, roads, lights) beside it, then in memory.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sixng_core::classify::Kind;
use sixng_core::export::Workspace;
use sixng_core::meta7a::{self, Meta};
use sixng_core::resource::Resource;
use sixng_core::{batches, lights, paths};

use crate::model::VEHICLE_MODELS;
use crate::{ScanPhase, scan_archive};

/// The archive holding the map files.
pub const MAP_ARCHIVE: &str = VEHICLE_MODELS;

/// Every placed entity: `x, y, z` (RAGE world space, metres) and `model` (an index into `models`).
pub struct MapIndex {
    pub models: Vec<String>,
    pub entities: Vec<([f32; 3], u32)>,
    /// Map files read.
    pub files: usize,
    /// The interiors the map files place.
    pub interiors: Vec<Interior>,
    /// Each map file with entities: its offset in `levels.rpf` and the extent of its entities, to read again the files
    /// of one area.
    pub regions: Vec<Region>,
    /// Roads and paths: 28 bytes a segment (see [`Segment`]).
    pub roads: Vec<Segment>,
    /// Lights placed outdoors: 16 bytes each (see [`LightPoint`]).
    pub lights: Vec<LightPoint>,
    /// Models placed otherwise: inside interiors, or in batches of copies. By hash of their name.
    pub placed_otherwise: HashSet<u32>,
}

/// A stretch between two path nodes: its ends, then the road class (low byte), lanes each way (two bytes) and flags
/// (bit 0: a boat path).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub kind: u32,
}

/// A light: where it is, and its colour (`0xRRGGBB`, bit 24: only lit at night).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LightPoint {
    pub position: [f32; 3],
    pub colour: u32,
}

/// A map file and the extent of its entities: `[min x, min y, max x, max y]`, metres.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Region {
    pub offset: u64,
    pub bounds: [f32; 4],
}

/// An interior (an MLO: a building's inside) placed in the world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Interior {
    /// Its archetype's name, or its hash (8 hex digits) when unknown.
    pub name: String,
    /// RAGE world space, metres.
    pub position: [f32; 3],
    /// Its turn as a glTF (Y-up) quaternion x, y, z, w.
    pub rotation: [f32; 4],
    /// Hash of its archetype.
    pub archetype: u32,
    /// The map file its definition is in (an offset in `levels.rpf`).
    pub definition: Option<u64>,
    /// From its definition, when found: rooms, entities and entity sets (optional states: a shop open or closed…).
    pub rooms: usize,
    pub entities: usize,
    pub sets: usize,
    /// Whether its definition (in another map file, in interior space) was found.
    pub defined: bool,
}

/// What the index holds, for the view's header.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapSummary {
    pub entities: usize,
    pub models: usize,
    pub files: usize,
    /// `[min x, min y, max x, max y]` of the entities, metres.
    pub bounds: [f32; 4],
}

impl MapIndex {
    pub fn summary(&self) -> MapSummary {
        let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (position, _) in &self.entities {
            bounds[0] = bounds[0].min(position[0]);
            bounds[1] = bounds[1].min(position[1]);
            bounds[2] = bounds[2].max(position[0]);
            bounds[3] = bounds[3].max(position[1]);
        }
        if self.entities.is_empty() {
            bounds = [0.0; 4];
        }
        MapSummary {
            entities: self.entities.len(),
            models: self.models.len(),
            files: self.files,
            bounds,
        }
    }

    /// The entities as little-endian bytes, 16 each: `x, y, z` as f32, then the model index as u32.
    pub fn points(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.entities.len() * 16);
        for (position, model) in &self.entities {
            for value in position {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&model.to_le_bytes());
        }
        bytes
    }

    /// The roads as little-endian bytes, 28 each: both ends as f32, then the kind as u32.
    pub fn road_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.roads.len() * 28);
        for road in &self.roads {
            for value in road.from.iter().chain(&road.to) {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&road.kind.to_le_bytes());
        }
        bytes
    }

    /// The lights as little-endian bytes, 16 each: x, y, z as f32, then the colour as u32.
    pub fn light_bytes(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.lights.len() * 16);
        for light in &self.lights {
            for value in light.position {
                bytes.extend_from_slice(&value.to_le_bytes());
            }
            bytes.extend_from_slice(&light.colour.to_le_bytes());
        }
        bytes
    }

    fn from_points(rest: Rest, bytes: &[u8]) -> Self {
        let entities = bytes
            .as_chunks::<16>()
            .0
            .iter()
            .map(|chunk| {
                let float = |at: usize| f32::from_le_bytes([chunk[at], chunk[at + 1], chunk[at + 2], chunk[at + 3]]);
                let model = u32::from_le_bytes([chunk[12], chunk[13], chunk[14], chunk[15]]);
                ([float(0), float(4), float(8)], model)
            })
            .collect();
        Self {
            entities,
            files: rest.regions.len(),
            models: rest.models,
            interiors: rest.interiors,
            regions: rest.regions,
            roads: rest.roads,
            lights: rest.lights,
            placed_otherwise: rest.placed_otherwise,
        }
    }
}

/// Everything of a [`MapIndex`] but its entities, as it is cached.
#[derive(Serialize, Deserialize)]
struct Rest {
    models: Vec<String>,
    interiors: Vec<Interior>,
    regions: Vec<Region>,
    roads: Vec<Segment>,
    lights: Vec<LightPoint>,
    placed_otherwise: HashSet<u32>,
}

/// One entity as a map file places it.
struct Placed {
    position: [f32; 3],
    /// Its turn in RAGE world space, and its scale (across, up).
    rotation: [f32; 4],
    scale: [f32; 2],
    archetype: u32,
    name: Option<String>,
}

/// An interior's definition: its name's hash, how many rooms, entities and sets it has.
struct Definition {
    name: u32,
    rooms: usize,
    entities: usize,
    sets: usize,
}

/// A light of a model: where in the model, and its colour.
type LocalLight = ([f32; 3], u32);

/// What one meta resource holds for the map.
#[derive(Default)]
struct Read {
    offset: u64,
    /// Entities in world space.
    placed: Vec<Placed>,
    /// Models placed in interiors or in batches.
    otherwise: HashSet<u32>,
    /// Interiors placed: position, glTF turn, archetype.
    instances: Vec<([f32; 3], [f32; 4], u32)>,
    definitions: Vec<Definition>,
    nodes: Vec<paths::Node>,
    links: Vec<Vec<u8>>,
    /// Lights of a model (by its name's hash), and of one entity of this file (an index into `placed`).
    model_lights: Vec<(u32, Vec<LocalLight>)>,
    entity_lights: Vec<(usize, Vec<LocalLight>)>,
}

impl Read {
    fn is_empty(&self) -> bool {
        self.placed.is_empty()
            && self.otherwise.is_empty()
            && self.instances.is_empty()
            && self.definitions.is_empty()
            && self.nodes.is_empty()
            && self.links.is_empty()
            && self.model_lights.is_empty()
    }
}

fn local_lights(set: &lights::LightSet) -> Vec<LocalLight> {
    set.lights
        .iter()
        .map(|light| {
            let colour = u32::from_str_radix(&light.colour, 16).unwrap_or(0x00FF_FFFF);
            (light.position, colour | (u32::from(light.night_only) << 24))
        })
        .collect()
}

/// Reads one meta resource; `names` gives archetypes their model names.
fn read(path: &Path, entry: &sixng_core::scan::Entry, names: &HashMap<u32, (String, String)>) -> Option<Read> {
    let resource = Resource::load_sys(path, entry).ok()?;
    let meta = Meta::parse(&resource)?;
    let mut out = Read {
        offset: entry.off,
        ..Read::default()
    };
    let definitions = meta7a::mlos(&meta);
    // An interior's own entities stand in its space, around the origin: not in the world.
    let indoor: HashSet<usize> = definitions
        .iter()
        .flat_map(|mlo| mlo.entities.iter().chain(&mlo.set_entities).copied())
        .collect();
    // What an entity of the file became: its place among `placed`, when it has one.
    let mut slots: HashMap<usize, usize> = HashMap::new();
    if let Some(file) = meta7a::map_file(&resource, names) {
        for (index, entity) in file.entities.into_iter().enumerate() {
            if indoor.contains(&index) {
                out.otherwise.insert(entity.archetype);
                continue;
            }
            slots.insert(index, out.placed.len());
            out.placed.push(Placed {
                position: entity.position,
                rotation: entity.rotation_world,
                scale: [entity.scale_xy, entity.scale_z],
                archetype: entity.archetype,
                name: entity.name,
            });
        }
    }
    out.instances = meta7a::mlo_instances(&meta)
        .into_iter()
        .map(|instance| (instance.position, instance.gltf.rotation, instance.archetype))
        .collect();
    out.definitions = definitions
        .iter()
        .map(|mlo| Definition {
            name: mlo.name,
            rooms: mlo.rooms.len(),
            entities: mlo.entities.len(),
            sets: mlo.sets.len(),
        })
        .collect();
    out.otherwise.extend(
        batches::prop_batches(&resource, &meta)
            .iter()
            .map(|batch| batch.archetype),
    );
    if meta.structs.contains_key(&paths::NODE) {
        out.nodes = paths::nodes(&resource);
    }
    if meta.structs.contains_key(&paths::LINK) {
        out.links = paths::link_records(&resource);
    }
    for set in lights::light_sets(&resource) {
        let local = local_lights(&set);
        match set.entity_index.and_then(|index| slots.get(&index)) {
            Some(&slot) => out.entity_lights.push((slot, local)),
            None if set.entity_index.is_none() => out.model_lights.push((set.archetype, local)),
            // Lights of an interior's entity.
            None => {}
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The road graph: the biggest node list and the biggest link list are the world's.
fn roads(reads: &[Read]) -> Vec<Segment> {
    let nodes = reads.iter().map(|read| &read.nodes).max_by_key(|nodes| nodes.len());
    let links = reads.iter().map(|read| &read.links).max_by_key(|links| links.len());
    let (Some(nodes), Some(links)) = (nodes, links) else {
        return Vec::new();
    };
    let (links, _) = paths::links(nodes, links);
    let mut seen = HashSet::new();
    links
        .iter()
        // Almost every link has its reverse: one segment for both.
        .filter(|link| seen.insert((link.from.min(link.to), link.from.max(link.to))))
        .filter_map(|link| {
            let (from, to) = (nodes.get(link.from)?, nodes.get(link.to)?);
            if !is_finite(from.p) || !is_finite(to.p) {
                return None;
            }
            // Boat paths lie on the sea, at 0.3 m.
            let boat = (from.p[2] - 0.3).abs() < 0.05 && (to.p[2] - 0.3).abs() < 0.05;
            Some(Segment {
                from: from.p,
                to: to.p,
                kind: u32::from(from.road_class)
                    | u32::from(link.lanes_to) << 8
                    | u32::from(link.lanes_from) << 16
                    | u32::from(boat) << 24,
            })
        })
        .collect()
}

/// Every light outdoors: of each placed model, and of single entities.
fn light_points(reads: &[Read]) -> Vec<LightPoint> {
    let by_model: HashMap<u32, &Vec<LocalLight>> = reads
        .iter()
        .flat_map(|read| &read.model_lights)
        .map(|(model, lights)| (*model, lights))
        .collect();
    let place = |entity: &Placed, (at, colour): &LocalLight| {
        let [across, up] = entity.scale;
        let turned = lights::rotate(entity.rotation, [at[0] * across, at[1] * across, at[2] * up]);
        LightPoint {
            position: [0, 1, 2].map(|axis| entity.position[axis] + turned[axis]),
            colour: *colour,
        }
    };
    let mut points = Vec::new();
    for read in reads {
        for entity in &read.placed {
            if let Some(lights) = by_model.get(&entity.archetype) {
                points.extend(lights.iter().map(|light| place(entity, light)));
            }
        }
        for (slot, lights) in &read.entity_lights {
            if let Some(entity) = read.placed.get(*slot) {
                points.extend(lights.iter().map(|light| place(entity, light)));
            }
        }
    }
    // Some records hold no number: they cannot be drawn, and JSON (the cache) cannot hold them.
    points.retain(|light| is_finite(light.position));
    points
}

fn is_finite(point: [f32; 3]) -> bool {
    point.iter().all(|value| value.is_finite())
}

/// Reads every map file of `levels.rpf` (in parallel; `progress` counts files).
fn build(game_root: &Path, work_dir: &Path, progress: &(impl Fn(u64, u64) + Sync)) -> Result<MapIndex> {
    let workspace = Workspace::new(game_root, work_dir);
    let archive = workspace.resolve(MAP_ARCHIVE)?;
    let index = crate::index_cache::load(&workspace.index_dir(), MAP_ARCHIVE)?;
    let names = sixng_core::export::model_names(&workspace);
    let metas: Vec<&sixng_core::scan::Entry> = index
        .entries
        .iter()
        .filter(|entry| entry.kind == Kind::Resource && entry.sub == "7a")
        .collect();
    let total = metas.len() as u64;
    let done = AtomicU64::new(0);
    let reads: Vec<Read> = metas
        .par_iter()
        .filter_map(|entry| {
            let count = done.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(256) || count == total {
                progress(count, total);
            }
            read(&archive.path, entry, &names)
        })
        .collect();
    Ok(assemble(&reads, &names))
}

/// The index of what the map files hold.
fn assemble(reads: &[Read], names: &HashMap<u32, (String, String)>) -> MapIndex {
    let definitions: HashMap<u32, (u64, &Definition)> = reads
        .iter()
        .flat_map(|read| read.definitions.iter().map(|found| (found.name, (read.offset, found))))
        .collect();
    let interiors = reads
        .iter()
        .flat_map(|read| &read.instances)
        .filter(|(position, rotation, _)| is_finite(*position) && rotation.iter().all(|value| value.is_finite()))
        .map(|(position, rotation, archetype)| {
            let found = definitions.get(archetype);
            Interior {
                name: names
                    .get(archetype)
                    .map_or_else(|| format!("{archetype:08x}"), |(name, _)| name.clone()),
                position: *position,
                rotation: *rotation,
                archetype: *archetype,
                definition: found.map(|(offset, _)| *offset),
                rooms: found.map_or(0, |(_, definition)| definition.rooms),
                entities: found.map_or(0, |(_, definition)| definition.entities),
                sets: found.map_or(0, |(_, definition)| definition.sets),
                defined: found.is_some(),
            }
        })
        .collect();
    let files: Vec<&Read> = reads.iter().filter(|read| !read.placed.is_empty()).collect();
    let regions: Vec<Region> = files
        .iter()
        .map(|file| {
            let mut bounds = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
            for Placed { position, .. } in &file.placed {
                // `min` and `max` pass over what is not a number.
                bounds = [
                    bounds[0].min(position[0]),
                    bounds[1].min(position[1]),
                    bounds[2].max(position[0]),
                    bounds[3].max(position[1]),
                ];
            }
            Region {
                offset: file.offset,
                bounds,
            }
        })
        .collect();
    let mut models: Vec<String> = Vec::new();
    let mut by_hash: HashMap<u32, u32> = HashMap::new();
    let mut entities = Vec::new();
    for placed in files.iter().flat_map(|file| &file.placed) {
        let archetype = placed.archetype;
        let model = *by_hash.entry(archetype).or_insert_with(|| {
            models.push(placed.name.clone().unwrap_or_else(|| format!("{archetype:08x}")));
            (models.len() - 1) as u32
        });
        entities.push((placed.position, model));
    }
    MapIndex {
        models,
        entities,
        files: regions.len(),
        interiors,
        regions,
        roads: roads(reads),
        lights: light_points(reads),
        placed_otherwise: reads.iter().flat_map(|read| read.otherwise.iter().copied()).collect(),
    }
}

type Loaded = (String, Arc<MapIndex>);

/// The map index for the current state of `levels.rpf` (scanned first if needed): from memory, from its cache, or
/// built (a few minutes; `progress` counts map files).
pub fn map_index(
    game_root: &Path,
    work_dir: &Path,
    scanning: impl Fn(ScanPhase, u64, u64) + Send + Sync + 'static,
    progress: impl Fn(u64, u64) + Sync,
) -> Result<Arc<MapIndex>> {
    static MEMORY: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    let path = game_root.join(MAP_ARCHIVE);
    ensure!(path.is_file(), "{} has no {MAP_ARCHIVE}", game_root.display());
    let workspace = Workspace::new(game_root, work_dir);
    scan_archive(&path, MAP_ARCHIVE, &workspace.index_dir(), scanning)?;
    // The scan in use (it may be an earlier one while the archive is still being written).
    let scan = crate::index_cache::load(&workspace.index_dir(), MAP_ARCHIVE)?;
    let state = format!("{}_{}", scan.size, scan.mtime);
    let memory = MEMORY.get_or_init(Default::default);
    if let Some((known, index)) = memory.lock().unwrap_or_else(|poison| poison.into_inner()).as_ref()
        && *known == state
    {
        return Ok(Arc::clone(index));
    }
    // `map4`: the index with interiors, regions, roads and lights.
    let points = workspace.index_dir().join(format!("map4.{state}.bin"));
    let names = workspace.index_dir().join(format!("map4.{state}.json"));
    let cached = std::fs::read(&points).ok().zip(
        std::fs::read(&names)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Rest>(&bytes).ok()),
    );
    let index = match cached {
        Some((bytes, rest)) => MapIndex::from_points(rest, &bytes),
        None => {
            let index = build(game_root, work_dir, &progress)?;
            // Only the current state's index is kept.
            for entry in std::fs::read_dir(workspace.index_dir())?.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("map") && (name.ends_with(".bin") || name.ends_with(".json")) {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
            std::fs::write(&points, index.points()).context("writing the map index")?;
            std::fs::write(
                &names,
                serde_json::to_vec(&Rest {
                    models: index.models.clone(),
                    interiors: index.interiors.clone(),
                    regions: index.regions.clone(),
                    roads: index.roads.clone(),
                    lights: index.lights.clone(),
                    placed_otherwise: index.placed_otherwise.clone(),
                })?,
            )?;
            index
        }
    };
    let index = Arc::new(index);
    *memory.lock().unwrap_or_else(|poison| poison.into_inner()) = Some((state, Arc::clone(&index)));
    Ok(index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_points_and_reads_them_back() {
        let index = MapIndex {
            models: vec!["prop_bench_01".into()],
            entities: vec![([1.5, -2.0, 30.25], 0), ([-100.0, 250.0, 0.0], 0)],
            files: 0,
            interiors: Vec::new(),
            regions: Vec::new(),
            roads: vec![Segment {
                from: [0.0; 3],
                to: [1.0, 2.0, 3.0],
                kind: 7,
            }],
            lights: vec![LightPoint {
                position: [1.0; 3],
                colour: 0x00FF_8026,
            }],
            placed_otherwise: HashSet::new(),
        };
        let bytes = index.points();
        assert_eq!(bytes.len(), 32);
        assert_eq!((index.road_bytes().len(), index.light_bytes().len()), (28, 16));
        let rest = Rest {
            models: index.models.clone(),
            interiors: Vec::new(),
            regions: Vec::new(),
            roads: Vec::new(),
            lights: Vec::new(),
            placed_otherwise: HashSet::new(),
        };
        let back = MapIndex::from_points(rest, &bytes);
        assert_eq!(back.entities, index.entities);
        assert_eq!(index.summary().bounds, [-100.0, -2.0, 1.5, 250.0]);
    }

    fn entity(position: [f32; 3], archetype: u32) -> Placed {
        Placed {
            position,
            // A quarter turn about the vertical: +X goes to +Y.
            rotation: [
                0.0,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
            scale: [2.0, 1.0],
            archetype,
            name: None,
        }
    }

    #[test]
    fn lights_turn_and_scale_with_what_carries_them() {
        let reads = [Read {
            offset: 1,
            placed: vec![entity([10.0, 20.0, 0.0], 5), entity([0.0; 3], 6)],
            model_lights: vec![(5, vec![([1.0, 0.0, 3.0], 0xAABBCC), ([f32::NAN, 0.0, 0.0], 1)])],
            entity_lights: vec![(1, vec![([0.0, 0.0, 1.0], 0x010203)])],
            ..Read::default()
        }];
        let points = light_points(&reads);
        assert_eq!(points.len(), 2);
        let [x, y, z] = points[0].position;
        assert!((x - 10.0).abs() < 1e-4 && (y - 22.0).abs() < 1e-4 && (z - 3.0).abs() < 1e-4);
        assert_eq!(points[1].colour, 0x010203);
    }

    #[test]
    fn interiors_point_at_their_definition() {
        let reads = [
            Read {
                offset: 1,
                instances: vec![([1.0; 3], [0.0, 0.0, 0.0, 1.0], 7), ([2.0; 3], [0.0; 4], 8)],
                ..Read::default()
            },
            Read {
                offset: 2,
                definitions: vec![Definition {
                    name: 7,
                    rooms: 3,
                    entities: 40,
                    sets: 1,
                }],
                otherwise: HashSet::from([99]),
                ..Read::default()
            },
        ];
        let index = assemble(&reads, &HashMap::new());
        assert_eq!(index.interiors[0].definition, Some(2));
        assert_eq!(index.interiors[0].rooms, 3);
        assert!(!index.interiors[1].defined);
        assert!(index.placed_otherwise.contains(&99));
    }

    #[test]
    fn needs_the_map_archive() {
        let root = std::env::temp_dir().join(format!("openvi-map-none-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let index = map_index(&root, &root.join("work"), |_, _, _| {}, |_, _| {});
        std::fs::remove_dir_all(&root).unwrap();
        assert!(index.is_err());
    }
}
