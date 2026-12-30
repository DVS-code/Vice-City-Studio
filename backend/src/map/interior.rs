//! What stands inside a building: the objects, rooms and lamps of an interior, in the world, and the file that says so.
//! An interior is defined once (a type file, `.ztyp`) and placed by a map file, some of them several times: a change to
//! its definition shows in every copy.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sixng_core::classify::Kind;
use sixng_core::lights::{self, LightSet};
use sixng_core::meta7a::{self, Meta};
use sixng_core::resource::Resource;

use super::{LEVELS, World};
use crate::layers::Thing;
use openvi_formats as ovf;

const DEFINITION: u32 = 0x1050_6455;
const ROOMS: u32 = 0xcd20_d7a8;

/// A lamp of a model or of one object: where, which way, and how it shines, in the space of what carries it (Z up).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
struct Lamp {
    at: [f32; 3],
    along: [f32; 3],
    /// 0xRRGGBB.
    colour: u32,
    /// 1 all round, 2 a cone, 4 a tube.
    kind: u32,
    intensity: f32,
    range: f32,
    /// The cone's angles from its middle, degrees.
    inner: f32,
    outer: f32,
    night: bool,
}

fn lamps(set: &LightSet) -> Vec<Lamp> {
    set.lights
        .iter()
        .filter(|l| l.intensity > 0.0 && l.position.iter().chain(&l.direction).all(|v| v.is_finite()))
        .map(|l| Lamp {
            at: l.position,
            along: l.direction,
            colour: u32::from_str_radix(&l.colour, 16).unwrap_or(0xFF_FFFF),
            // SixNG looks for the type under its hash, but names the field when it can
            kind: l.fields.get("lightType").and_then(Value::as_u64).map_or(l.light_type, |kind| kind as u32),
            intensity: l.intensity,
            range: l.range,
            inner: l.cone_inner,
            outer: l.cone_outer,
            night: l.night_only,
        })
        .collect()
}

/// Column-major, Y up.
type Matrix = [f32; 16];

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|at| (0..4).map(|k| a[k * 4 + at % 4] * b[at / 4 * 4 + k]).sum())
}

fn matrix(position: [f32; 3], [x, y, z, w]: [f32; 4], size: [f32; 3]) -> Matrix {
    let (x2, y2, z2) = (x + x, y + y, z + z);
    let [sx, sy, sz] = size;
    [
        (1.0 - (y * y2 + z * z2)) * sx, (x * y2 + w * z2) * sx, (x * z2 - w * y2) * sx, 0.0,
        (x * y2 - w * z2) * sy, (1.0 - (x * x2 + z * z2)) * sy, (y * z2 + w * x2) * sy, 0.0,
        (x * z2 + w * y2) * sz, (y * z2 - w * x2) * sz, (1.0 - (x * x2 + y * y2)) * sz, 0.0,
        position[0], position[1], position[2], 1.0,
    ]
}

/// A place and a direction of the game's (Z up), carried by `m` (Y up): in the view's space.
fn carried(m: &Matrix, [x, y, z]: [f32; 3], w: f32) -> [f32; 3] {
    let p = [x, z, -y];
    std::array::from_fn(|row| m[row] * p[0] + m[4 + row] * p[1] + m[8 + row] * p[2] + m[12 + row] * w)
}

/// How the models end that the game shows from far away in the place of one.
const FAR: [&str; 5] = ["_batchlod", "_imposter", "_batch_slod", "_slod", "_lod"];

/// Whether a file is named after an interior (`..._bk04_sky_1_gfa_bespoke_milo_.zmap`): some of the words of its name are the interior's.
fn named_after(path: &str, interior: u32) -> bool {
    let stem = path.rsplit('/').next().unwrap_or(path).split('.').next().unwrap_or_default().to_ascii_lowercase();
    let starts: Vec<usize> = std::iter::once(0).chain(stem.match_indices('_').map(|(at, _)| at + 1)).collect();
    let ends: Vec<usize> = stem.match_indices('_').map(|(at, _)| at).chain(std::iter::once(stem.len())).collect();
    starts.iter().any(|from| ends.iter().any(|to| to > from && meta7a::joaat(&stem[*from..*to]) == interior))
}

/// Something of a map file that stands for a thing of an interior: the game shows it from outside and far away, and inside too once the thing is
/// gone. `placed`: which copy of the interior it belongs to.
#[derive(Serialize, Clone)]
struct Beside {
    #[serde(flatten)]
    far: super::far::Far,
    placed: Matrix,
}

impl World {
    /// What map files named after an interior place, by the name of the model it stands for; and all plain shapes there, which stand for one
    /// of their size.
    #[allow(clippy::type_complexity)]
    fn beside(&self, interior: u32, say: &impl Fn(String)) -> Result<(HashMap<String, Vec<super::Found>>, Vec<super::Found>)> {
        let files = self.files(say)?;
        let names = self.model_names()?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let archive = self.game.join(LEVELS);
        let found: Vec<super::Found> = scan
            .entries
            .par_iter()
            .filter(|e| files.get(&e.off).is_some_and(|path| path.ends_with(".zmap") && named_after(path, interior)))
            .flat_map_iter(|e| super::objects(&archive, e, true, files.get(&e.off), &names).unwrap_or_default())
            .collect();
        let shapes = found.iter().filter(|one| super::far::may_stand(one, "")).cloned().collect();
        let mut by_name: HashMap<String, Vec<super::Found>> = HashMap::new();
        for one in found {
            let name = one.name.to_ascii_lowercase();
            let of = FAR.iter().find_map(|end| name.strip_suffix(end)).unwrap_or(&name).to_string();
            by_name.entry(of).or_default().push(one);
        }
        Ok((by_name, shapes))
    }

    /// The lamps of every model that has some, by the hash of its name: read from all type files once for each state of the
    /// archive.
    fn model_lamps(&self, say: &impl Fn(String)) -> Result<Arc<HashMap<u32, Vec<Lamp>>>> {
        static MEMORY: Mutex<Option<Arc<HashMap<u32, Vec<Lamp>>>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = held.as_ref() {
            return Ok(Arc::clone(known));
        }
        let keep = self.work.join("index").join(format!("lamps2.{}.json", self.state()?));
        let known = std::fs::read(&keep).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let all: HashMap<u32, Vec<Lamp>> = match known {
            Some(known) => known,
            None => {
                // models are described in type files alone, a few thousand among the map files
                let files = self.files(say)?;
                say("Finding the lamps".to_string());
                let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
                let path = self.game.join(LEVELS);
                let found: Vec<(u32, Vec<Lamp>)> = scan
                    .entries
                    .par_iter()
                    .filter(|e| e.kind == Kind::Resource && e.sub == "7a" && files.get(&e.off).is_none_or(|path| path.ends_with(".ztyp")))
                    .filter_map(|e| Resource::load_sys(&path, e).ok())
                    .flat_map_iter(|r| lights::light_sets(&r).into_iter().filter(|s| s.entity_index.is_none()).map(|s| (s.archetype, lamps(&s))).collect::<Vec<_>>())
                    .filter(|(_, lamps)| !lamps.is_empty())
                    .collect();
                // several files may say the same of a model: the one with the most counts
                let mut all: HashMap<u32, Vec<Lamp>> = HashMap::new();
                for (of, lamps) in found {
                    let known = all.entry(of).or_default();
                    if lamps.len() > known.len() {
                        *known = lamps;
                    }
                }
                crate::write_whole(&keep, &serde_json::to_vec(&all)?)?;
                all
            }
        };
        let all = Arc::new(all);
        *held = Some(Arc::clone(&all));
        Ok(all)
    }

    /// The interior at `place` in the list `open` gave: `file` (the game's path of its definition), `archetype`, `placed`
    /// (its matrix, Y up), `copies` (how many the world has), `rooms`, `sets` (groups the game's scripts switch on),
    /// `things`, `lamps`, and `story` (what about it the game has there only for a part of the story).
    ///
    /// A thing says where it is in the definition (`at`, in the list of the interior or of its `set`; that's how an edit
    /// finds it again), its model (`key`, none when there is no such model), `room`, its matrix in the world, and what stands for it from
    /// far away (`also`): that has to change with it, or the game shows it in its place (seen in the game, 2026-12-29).
    pub(super) fn interior(&self, place: usize, say: &impl Fn(String)) -> Result<Vec<u8>> {
        let index = self.index()?;
        let one = index.interiors.get(place).context("no such interior")?;
        let offset = one.definition.context("the game's files don't say what is in this interior")?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS)?;
        let entry = scan.entries.iter().find(|e| e.off == offset).context("its definition is gone: open the map again")?;
        let resource = Resource::load_sys(&self.game.join(LEVELS), entry)?;
        let meta = Meta::parse(&resource).context("its definition can't be read")?;
        let mlo = meta7a::mlos(&meta).into_iter().find(|m| m.name == one.archetype).context("its definition isn't in its file")?;
        let models = sixng_core::export::model_names(&self.workspace());
        let file = meta7a::map_file(&resource, &models).context("its definition holds nothing")?;
        let by_model = self.model_lamps(say)?;
        let path = self.files(say)?.get(&offset).cloned();

        let [x, y, z] = one.position;
        let placed = matrix([x, z, -y], one.rotation, [1.0; 3]);
        let mut room_of: HashMap<usize, usize> = HashMap::new();
        for (at, (_, inside)) in mlo.rooms.iter().enumerate() {
            for thing in inside {
                room_of.entry(*thing).or_insert(at);
            }
        }
        let mut own_lamps: HashMap<usize, Vec<Lamp>> = HashMap::new();
        for set in lights::light_sets(&resource) {
            if let Some(at) = set.entity_index {
                own_lamps.entry(at).or_default().extend(lamps(&set));
            }
        }
        let keys = self.keys_of(&scan, &models);
        let (beside, shapes) = self.beside(one.archetype, say)?;
        let mut boxes: HashMap<u32, Option<[[f32; 3]; 2]>> = HashMap::new();
        let copies: Vec<Matrix> = index.interiors.iter().filter(|i| i.archetype == one.archetype).map(|i| matrix([i.position[0], i.position[2], -i.position[1]], i.rotation, [1.0; 3])).collect();
        let (mut things, mut shining) = (Vec::new(), Vec::new());
        let lists = std::iter::once((None, &mlo.entities)).chain(mlo.sets.iter().enumerate().map(|(at, (_, list))| (Some(at), list)));
        for (set, list) in lists {
            for (at, &entity) in list.iter().enumerate() {
                let Some(e) = file.entities.get(entity) else { continue };
                let m = times(&placed, &matrix(e.gltf.translation, e.gltf.rotation, e.gltf.scale));
                let lamps = own_lamps.get(&entity).or_else(|| by_model.get(&e.archetype));
                for l in lamps.into_iter().flatten() {
                    shining.push(json!({
                        "thing": things.len(), "at": carried(&m, l.at, 1.0), "along": carried(&m, l.along, 0.0), "colour": l.colour, "kind": l.kind,
                        "intensity": l.intensity, "range": l.range, "inner": l.inner, "outer": l.outer, "night": l.night,
                    }));
                }
                let name = e.name.clone().unwrap_or_else(|| format!("{:08x}", e.archetype));
                let theirs = beside.get(&name.to_ascii_lowercase());
                let also: Vec<Beside> = copies
                    .iter()
                    .flat_map(|copy| {
                        let m = times(copy, &matrix(e.gltf.translation, e.gltf.rotation, e.gltf.scale));
                        let there = [m[12], -m[14], m[13]];
                        let mut far: Vec<&super::Found> = theirs.into_iter().flatten().filter(|f| super::far::away(f.position, there) < 0.05).collect();
                        // a plain shape has about the box of the thing, which is only asked for where there is one near
                        if !far.iter().any(|f| f.name.to_ascii_lowercase().ends_with("_batch_slod")) {
                            let near: Vec<&super::Found> = shapes.iter().filter(|f| super::far::away(f.position, there) < 12.0).collect();
                            if !near.is_empty()
                                && let Some([lo, hi]) = *boxes.entry(e.archetype).or_insert_with(|| self.bounds_of(e.archetype))
                            {
                                let middle = carried(&m, std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0), 1.0);
                                // the columns of the matrix: the thing's own east, up and south
                                let scale = |at: usize| (m[at].powi(2) + m[at + 1].powi(2) + m[at + 2].powi(2)).sqrt();
                                let size = ([middle[0], -middle[2], middle[1]], [(hi[0] - lo[0]) * scale(0), (hi[1] - lo[1]) * scale(8), (hi[2] - lo[2]) * scale(4)]);
                                far.extend(near.into_iter().filter(|f| self.shape_size(f).is_some_and(|s| super::far::is_shape_of(s, size))));
                            }
                        }
                        far.into_iter().filter_map(|f| Some(Beside { far: super::far::Far::of(f)?, placed: *copy })).collect::<Vec<_>>()
                    })
                    .collect();
                things.push(json!({
                    "at": at, "set": set, "name": name, "archetype": e.archetype,
                    "key": keys.get(&e.archetype), "room": room_of.get(&entity), "matrix": m, "position": e.position, "hidden": e.render == Some(false), "also": also,
                }));
            }
        }
        let number = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        let field = |v: &Value, h: u32| v.get(meta7a::field_name(h)).or_else(|| v.get(format!("{h:08x}"))).cloned().unwrap_or(Value::Null);
        let boxes: Vec<Value> = meta
            .objects(DEFINITION)
            .into_iter()
            .find(|o| resource.u32(o + 0x74) == one.archetype)
            .and_then(|o| meta.object(DEFINITION, o, 4))
            .map(|v| field(&v, ROOMS))
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default();
        let rooms: Vec<Value> = mlo
            .rooms
            .iter()
            .enumerate()
            .map(|(at, (name, inside))| {
                let corner = |h: u32| -> [f32; 3] { std::array::from_fn(|k| boxes.get(at).map_or(0.0, |b| number(&field(b, h)[k]))) };
                json!({ "name": models.get(name).map_or_else(|| format!("{name:08x}"), |(n, _)| n.clone()), "min": corner(0xd9ef_8236), "max": corner(0xe78a_a618), "things": inside.len() })
            })
            .collect();
        let sets: Vec<Value> = mlo.sets.iter().map(|(name, list)| json!({ "name": format!("{name:08x}"), "things": list.len() })).collect();
        // what the game's scripts put there for a while (a wreck after a raid): not how the place is
        let story: Vec<Value> = self
            .placed_about(one.position, 60.0, 60.0, say)?
            .into_iter()
            .filter(|thing| thing.switched)
            .filter_map(|thing| Some(json!({ "key": keys.get(&u32::from_str_radix(&thing.archetype, 16).ok()?)?, "position": thing.position })))
            .collect();
        Ok(serde_json::to_vec(&json!({
            "story": story,
            "name": one.name, "file": path, "archetype": one.archetype, "placed": placed, "box": mlo.bbox,
            "copies": index.interiors.iter().filter(|i| i.archetype == one.archetype).count(),
            "rooms": rooms, "sets": sets, "things": things, "lamps": shining,
        }))?)
    }

    /// The collision that what was taken out of an interior leaves behind (see `Layers::leftover`). `gone`, `stays`: things as the layers take
    /// them, where the copy at `placed` (the view's rows) has them. An interior's collision is in its own space and named after it, so what is
    /// taken out of it is gone in every copy.
    pub(super) fn leftover(&self, with: &Value, say: &impl Fn(String)) -> Result<Vec<u8>> {
        let (gone, stays): (Vec<Thing>, Vec<Thing>) = (super::field(with, "gone")?, super::field(with, "stays")?);
        let (archetype, placed): (u32, [f64; 16]) = (super::field(with, "archetype")?, super::field(with, "placed")?);
        say("Finding the collision left behind".to_string());
        Ok(serde_json::to_vec(&self.layers().leftover(archetype, &gone, &stays, &placed, &undone(&placed))?)?)
    }

    /// The number each model goes by (see `model_key`), by the hash of its name.
    fn keys_of(&self, scan: &sixng_core::scan::ArchiveIndex, models: &HashMap<u32, (String, String)>) -> Arc<HashMap<u32, u64>> {
        static MEMORY: Mutex<Option<Arc<HashMap<u32, u64>>>> = Mutex::new(None);
        let mut held = MEMORY.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(known) = held.as_ref() {
            return Arc::clone(known);
        }
        let shared: HashSet<u64> = models.values().filter(|(_, id)| id.contains('#')).filter_map(|(_, id)| offset_of(id).map(|(at, _)| at)).collect();
        let places: HashMap<(u64, &str), u64> = scan
            .entries
            .iter()
            .filter(|e| shared.contains(&e.off))
            .flat_map(|e| e.members.iter().enumerate().map(|(place, member)| ((e.off, member.as_str()), place as u64 + 1)))
            .collect();
        let all = models
            .iter()
            .filter_map(|(hash, (_, id))| {
                let (at, member) = offset_of(id)?;
                Some((*hash, member.map_or(Some(at), |member| Some(at | places.get(&(at, member))? << 40))?))
            })
            .collect();
        let all = Arc::new(all);
        *held = Some(Arc::clone(&all));
        all
    }
}

/// What undoes a turn and a move (rows).
fn undone(m: &[f64; 16]) -> [f64; 16] {
    let mut out = [0.0; 16];
    for row in 0..3 {
        for k in 0..3 {
            out[row * 4 + k] = m[k * 4 + row];
        }
    }
    for k in 0..3 {
        out[12 + k] = -(0..3).map(|row| m[12 + row] * out[row * 4 + k]).sum::<f64>();
    }
    out[15] = 1.0;
    out
}

/// Where a model of the world's archive is, and its name in a dictionary there.
pub(super) fn offset_of(id: &str) -> Option<(u64, Option<&str>)> {
    let rest = id.strip_prefix("levels.rpf@")?;
    let (hex, member) = rest.split_once('#').map_or((rest, None), |(hex, member)| (hex, Some(member)));
    Some((u64::from_str_radix(hex, 16).ok()?, member))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_an_interiors_own_map_files() {
        let of = meta7a::joaat("bk04_sky_1_gfa_bespoke");
        assert!(named_after("a/bk_04_bk_04_int_sky_a_interior_bk04_sky_1_gfa_bespoke_milo_.zmap", of));
        assert!(named_after("a/bk_04_bk04_sky_1_gfa_bespoke_exterior_lod.zmap", of));
        assert!(!named_after("a/bk_04_bk_04_fin_int_skyg_shell.zmap", of));
        assert!(!named_after("a/bk04_sky_1_gfa_bespoken.zmap", of));
    }

    #[test]
    fn what_is_in_a_room_stands_where_the_room_is() {
        let half = std::f32::consts::FRAC_1_SQRT_2;
        // a room ten metres up, a quarter turned about the upright axis
        let room = matrix([5.0, 10.0, 0.0], [0.0, half, 0.0, half], [1.0; 3]);
        let thing = times(&room, &matrix([1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [2.0; 3]));
        assert!((0..3).all(|k| (thing[12 + k] - [5.0, 10.0, -1.0][k]).abs() < 1e-5), "{thing:?}");
        // a lamp a metre above it (the game's up), shining down
        let at = carried(&thing, [0.0, 0.0, 1.0], 1.0);
        assert!((at[1] - 12.0).abs() < 1e-5, "{at:?}");
        assert!(carried(&thing, [0.0, 0.0, -1.0], 0.0)[1] < -1.9);
    }

    #[test]
    fn a_place_goes_there_and_back() {
        let half = f64::from(std::f32::consts::FRAC_1_SQRT_2);
        let m = matrix([5.0, 10.0, -3.0], [0.0, half as f32, 0.0, half as f32], [1.0; 3]).map(f64::from);
        let back = undone(&m);
        let through = |m: &[f64; 16], c: [f64; 3]| -> [f64; 3] { std::array::from_fn(|k| c[0] * m[k] + c[1] * m[4 + k] + c[2] * m[8 + k] + m[12 + k]) };
        let there = through(&back, through(&m, [1.0, 2.0, 3.0]));
        assert!((0..3).all(|k| (there[k] - [1.0, 2.0, 3.0][k]).abs() < 1e-5), "{there:?}");
    }

    #[test]
    fn where_models_are() {
        assert_eq!(offset_of("levels.rpf@1a2b"), Some((0x1a2b, None)));
        assert_eq!(offset_of("levels.rpf@1a2b#chair"), Some((0x1a2b, Some("chair"))));
        assert_eq!(offset_of("packs.rpf@1a2b"), None);
    }

    /// What stands in every interior of the game, for a look at the names the Map Editor's Clear goes by: VCS_GAME, VCS_WORK (a work folder in
    /// which the map was opened before), VCS_OUT (a `.json`).
    #[test]
    #[ignore]
    fn what_stands_in_them_all() {
        let folder = |name: &str| std::path::PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("{name}")));
        let (game, work) = (folder("VCS_GAME"), folder("VCS_WORK"));
        let index = ovf::map::map_index(&game, &work, |_, _, _| {}, |_, _| {}).unwrap();
        let scan = ovf::index_cache::load(&work.join("index"), LEVELS).unwrap();
        let models = sixng_core::export::model_names(&sixng_core::export::Workspace::new(&game, &work));
        let wanted: std::collections::BTreeMap<u32, (String, u64)> = index.interiors.iter().filter_map(|i| Some((i.archetype, (i.name.clone(), i.definition?)))).collect();
        let entries: HashMap<u64, _> = scan.entries.iter().map(|e| (e.off, e)).collect();
        let read = |of: u32, at: u64| -> Option<Value> {
            let resource = Resource::load_sys(&game.join(LEVELS), entries.get(&at)?).ok()?;
            let meta = Meta::parse(&resource)?;
            let mlo = meta7a::mlos(&meta).into_iter().find(|m| m.name == of)?;
            let file = meta7a::map_file(&resource, &models)?;
            let of = |list: &[usize]| list.iter().filter_map(|e| file.entities.get(*e)).map(|e| json!([e.name.clone().unwrap_or_else(|| format!("{:08x}", e.archetype)), e.position])).collect::<Vec<_>>();
            Some(json!({ "rooms": mlo.rooms.len(), "things": of(&mlo.entities), "sets": mlo.sets.iter().map(|(_, list)| of(list)).collect::<Vec<_>>() }))
        };
        let all: std::collections::BTreeMap<String, Value> = wanted.into_par_iter().filter_map(|(of, (name, at))| Some((format!("{of:08x} {name}"), read(of, at)?))).collect();
        println!("{} interiors", all.len());
        std::fs::write(folder("VCS_OUT"), serde_json::to_vec(&all).unwrap()).unwrap();
    }
}
