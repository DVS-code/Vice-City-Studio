//! What the game shows from far away in the place of one object, in batches of its own: `<name>_batchlod`, and further out `<name>_batch_slod`
//! or a plain shape the size of the object (`prop_box_batch_slod`, `prop_cylinder_regiontint_batch_slod` and others). What is changed at
//! the object has to change there too: the game went on showing a machine of the old colour (seen in the game, 2026-12-29).

use std::collections::HashMap;
use std::sync::Mutex;

use serde::Serialize;
use sixng_core::resource::Resource;

use super::interior::offset_of;
use super::{Found, LEVELS, World};
use openvi_formats as ovf;

/// How the names of an object's own ones end.
const OWN: [&str; 3] = ["_batchlod", "_imposter", "_batch_slod"];
const SHAPE: &str = "_batch_slod";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub(super) struct Far {
    pub file: String,
    pub kind: &'static str,
    pub archetype: u32,
    pub position: [f32; 3],
}

impl Far {
    pub(super) fn of(one: &Found) -> Option<Far> {
        Some(Far { file: one.file.clone(), kind: one.kind, archetype: u32::from_str_radix(&one.archetype, 16).ok()?, position: one.position })
    }
}

/// A box in the game's space: its middle, and its sizes along its own axes.
pub(super) type Size = ([f32; 3], [f32; 3]);
type Bounds = [[f32; 3]; 2];

pub(super) fn away(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum::<f32>().sqrt()
}

/// Whether `one` may stand for an object: its own by the name, or a plain shape.
pub(super) fn may_stand(one: &Found, name: &str) -> bool {
    one.kind == "instance" && (owned(one, name) || one.name.to_ascii_lowercase().ends_with(SHAPE))
}

fn owned(one: &Found, name: &str) -> bool {
    let theirs = one.name.to_ascii_lowercase();
    theirs.strip_prefix(&name.to_ascii_lowercase()).is_some_and(|end| OWN.contains(&end))
}

/// Whether the box of a plain shape is that of an object, about: the same middle, as high, and about as wide.
pub(super) fn is_shape_of((there, theirs): Size, (middle, size): Size) -> bool {
    let largest = size.iter().copied().fold(0.0, f32::max);
    let flat = |s: [f32; 3]| (s[0].min(s[1]), s[0].max(s[1]));
    let (a, b) = (flat(theirs), flat(size));
    let alike = |x: f32, y: f32, times: f32| (x - y).abs() < 0.05 || (x < y * times && y < x * times);
    away(there, middle) < 0.05 + largest * 0.1 && alike(theirs[2], size[2], 1.4) && alike(a.0, b.0, 2.0) && alike(a.1, b.1, 2.0)
}

/// Those of `among` that stand for the object `name` at `at`; `size`: its box there, when known, and `shape` that of a plain one.
pub(super) fn far_of(among: &[&Found], name: &str, at: [f32; 3], size: Option<Size>, shape: impl Fn(&Found) -> Option<Size>) -> Vec<Far> {
    let own: Vec<&&Found> = among.iter().filter(|one| one.kind == "instance" && owned(one, name) && away(one.position, at) < 0.05).collect();
    let mut all: Vec<Far> = own.iter().filter_map(|one| Far::of(one)).collect();
    if let Some(size) = size
        && !own.iter().any(|one| one.name.to_ascii_lowercase().ends_with(SHAPE))
    {
        all.extend(among.iter().filter(|one| one.kind == "instance" && one.name.to_ascii_lowercase().ends_with(SHAPE) && shape(one).is_some_and(|s| is_shape_of(s, size))).filter_map(|one| Far::of(one)));
    }
    all
}

/// The box of a model that stands at `at`, turned (x, y, z, w) and sized there.
pub(super) fn sized([lo, hi]: [[f32; 3]; 2], at: [f32; 3], [x, y, z, w]: [f32; 4], size: [f32; 3]) -> Size {
    let v: [f32; 3] = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0 * size[k]);
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let q = [x, y, z];
    let t = cross(q, v).map(|c| c * 2.0);
    let u = cross(q, t);
    (std::array::from_fn(|k| at[k] + v[k] + w * t[k] + u[k]), std::array::from_fn(|k| (hi[k] - lo[k]) * size[k]))
}

impl World {
    /// The box of a model in its own space.
    pub(super) fn bounds_of(&self, archetype: u32) -> Option<[[f32; 3]; 2]> {
        static MEMORY: Mutex<Option<HashMap<u32, Option<Bounds>>>> = Mutex::new(None);
        let known = MEMORY.lock().unwrap_or_else(|p| p.into_inner()).as_ref().and_then(|all| all.get(&archetype).copied());
        known.unwrap_or_else(|| {
            let read = self.read_bounds(archetype);
            MEMORY.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_default().insert(archetype, read);
            read
        })
    }

    /// Where a plain shape stands, and how large it is there.
    pub(super) fn shape_size(&self, one: &Found) -> Option<Size> {
        Some(sized(self.bounds_of(u32::from_str_radix(&one.archetype, 16).ok()?)?, one.position, one.turn, one.size))
    }

    fn read_bounds(&self, archetype: u32) -> Option<Bounds> {
        let models = self.model_names().ok()?;
        let (at, member) = offset_of(&models.get(&archetype)?.1)?;
        let scan = ovf::index_cache::load(&self.work.join("index"), LEVELS).ok()?;
        let entry = scan.entries.iter().find(|e| e.off == at)?;
        let path = self.game.join(LEVELS);
        let resource = if member.is_some() { Resource::load(&path, entry) } else { Resource::load_sys(&path, entry) }.ok()?;
        sixng_core::drawable::model_bounds(&resource, member)
    }

    /// Fills in what stands far away for those of `found` that are `archetype`. `among`: what is about them.
    pub(super) fn add_far(&self, found: &mut [Found], archetype: u32, among: &[Found]) {
        let wanted = format!("{archetype:08x}");
        let bounds = self.bounds_of(archetype);
        // by cells of 8 m: a shape's place is the object's middle, not its foot
        let cell = |p: [f32; 3]| [(p[0] / 8.0).floor() as i32, (p[1] / 8.0).floor() as i32];
        let mut cells: HashMap<[i32; 2], Vec<&Found>> = HashMap::new();
        among.iter().for_each(|one| cells.entry(cell(one.position)).or_default().push(one));
        for one in found.iter_mut().filter(|one| one.archetype == wanted) {
            let size = bounds.map(|b| sized(b, one.position, one.turn, one.size));
            let [x, y] = cell(size.map_or(one.position, |s| s.0));
            let near: Vec<&Found> = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| [x, y])).filter_map(|c| cells.get(&c)).flatten().copied().collect();
            one.far = far_of(&near, &one.name, one.position, size, |shape| self.shape_size(shape));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(name: &str, position: [f32; 3], size: [f32; 3]) -> Found {
        Found { file: "a.zmap".into(), kind: "instance", archetype: "0000000a".into(), name: name.into(), position, turn: [0.0, 0.0, 0.0, 1.0], size, away: 0.0, level: None, switched: false, far: Vec::new() }
    }

    #[test]
    fn finds_what_stands_for_an_object_far_away() {
        // a machine a quarter turned, its origin at its foot
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let size = sized([[-0.5, -0.4, 0.0], [0.5, 0.6, 1.8]], [10.0, 20.0, 3.0], [0.0, 0.0, half, half], [1.0; 3]);
        assert!(away(size.0, [9.9, 20.0, 3.9]) < 1e-4, "{size:?}");
        // a plain shape is one metre each way and stands on its foot
        let shape_size = |one: &Found| Some(sized([[-0.5, -0.5, 0.0], [0.5, 0.5, 1.0]], one.position, one.turn, one.size));
        let far = |all: &[Found]| far_of(&all.iter().collect::<Vec<_>>(), "machine", [10.0, 20.0, 3.0], Some(size), shape_size).len();
        let lod = one("machine_batchlod", [10.0, 20.0, 3.0], [1.0; 3]);
        let shape = one("prop_box_batch_slod", [9.88, 20.03, 3.0], [0.7, 1.0, 1.79]);
        assert_eq!(far(&[lod.clone(), shape.clone()]), 2);
        // with one of its own the plain shape is someone else's
        assert_eq!(far(&[lod, one("machine_batch_slod", [10.0, 20.0, 3.0], [1.0; 3]), shape]), 2);
        // a crate behind it, a sign on it, another model's
        assert_eq!(far(&[one("prop_box_batch_slod", [10.5, 20.0, 3.0], [1.0, 1.0, 1.8]), one("prop_box_batch_slod", [9.9, 20.0, 3.0], [0.3, 0.3, 0.4]), one("machine2_batchlod", [10.0, 20.0, 3.0], [1.0; 3])]), 0);
    }
}
