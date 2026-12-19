//! Prop batches: models the map files place by the thousand (vegetation, rocks, kerbs) rather than as entities, and the
//! stand-ins the distant city is made of (`…_batchlod`, `…_batch_slod`). Which files hold batches, and where those lie,
//! is found with the tree of the world ([`crate::world`]) and kept.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context, Result};
use openvi_engine::links::Placed as MapPlaced;
use openvi_engine::map::{self, Batch};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sixng_core::scan::Entry;

use crate::area::Detail;
use crate::map::MAP_ARCHIVE;
use crate::source;

/// The batches of one detail in one map file: where they lie.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BatchFile {
    /// Offset of the map file in `levels.rpf`.
    pub offset: u64,
    pub detail: Detail,
    /// `[min x, min y, max x, max y]`, metres.
    pub bounds: [f32; 4],
}

/// One model of a batch, placed.
pub(crate) struct Placed {
    pub(crate) archetype: u32,
    /// How far it is drawn from, metres.
    pub(crate) drawn_from: f32,
    /// Closer than this, what it stands for is drawn instead, metres.
    pub(crate) near: f32,
    /// glTF space (Y-up), column by column.
    pub(crate) matrix: [f32; 16],
}

/// The detail a model of a batch stands for, by its name: the game's own words for its stand-ins.
pub(crate) fn detail_of(name: &str) -> Detail {
    if name.ends_with("slod") {
        Detail::Far
    } else if name.contains("batchlod") || name.ends_with("_batch_lod") {
        Detail::Low
    } else {
        Detail::High
    }
}

/// Grows `bounds` to hold the box of a batch, when it is one.
fn grow(bounds: Option<[f32; 4]>, [min, max]: [[f32; 3]; 2]) -> Option<[f32; 4]> {
    let sound =
        [min[0], min[1], max[0], max[1]].iter().all(|value| value.is_finite()) && min[0] <= max[0] && min[1] <= max[1];
    if !sound {
        return bounds;
    }
    let [x0, y0, x1, y1] = bounds.unwrap_or([f32::MAX, f32::MAX, f32::MIN, f32::MIN]);
    Some([x0.min(min[0]), y0.min(min[1]), x1.max(max[0]), y1.max(max[1])])
}

/// Where the batches of a map file lie, by detail; `name` gives the name of an archetype.
fn files_of<'a>(offset: u64, found: &[Batch], name: impl Fn(u32) -> Option<&'a str>) -> Vec<BatchFile> {
    [Detail::High, Detail::Low, Detail::Far]
        .into_iter()
        .filter_map(|detail| {
            let bounds = found
                .iter()
                // A model no archive names cannot be shown.
                .filter(|batch| name(batch.archetype).is_some_and(|name| detail_of(name) == detail))
                .fold(None, |bounds, batch| grow(bounds, batch.corners))?;
            Some(BatchFile { offset, detail, bounds })
        })
        .collect()
}

type Loaded = (String, Arc<Vec<BatchFile>>);
static MEMORY: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();

/// The batches known for the current state of `levels.rpf`, when they were read already.
pub(crate) fn known(work_dir: &Path) -> Option<Arc<Vec<BatchFile>>> {
    let index_dir = work_dir.join("index");
    let scan = crate::index_cache::load(&index_dir, MAP_ARCHIVE).ok()?;
    let state = format!("{}_{}", scan.size, scan.mtime);
    let memory = MEMORY.get_or_init(Default::default);
    let mut held = memory.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((known, files)) = held.as_ref()
        && *known == state
    {
        return Some(Arc::clone(files));
    }
    let bytes = std::fs::read(index_dir.join(format!("batches2.{state}.json"))).ok()?;
    let files = Arc::new(serde_json::from_slice(&bytes).ok()?);
    *held = Some((state, Arc::clone(&files)));
    Some(files)
}

/// Where the batches of every map file lie; `name` gives the name of an archetype.
pub(crate) fn files<'a>(placed: &[MapPlaced], name: impl Fn(u32) -> Option<&'a str> + Sync) -> Vec<BatchFile> {
    let mut files: Vec<BatchFile> = placed
        .par_iter()
        .flat_map_iter(|one| files_of(one.offset, &one.file.batches, &name))
        .collect();
    files.sort_by_key(|file| (file.offset, file.detail as u8));
    files
}

/// Keeps where batches lie for the state of `levels.rpf`.
pub(crate) fn keep(index_dir: &Path, state: &str, files: Vec<BatchFile>) -> Result<()> {
    for entry in std::fs::read_dir(index_dir)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with("batches") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let path = index_dir.join(format!("batches2.{state}.json"));
    std::fs::write(&path, serde_json::to_vec(&files)?).context("writing the list of batches")?;
    *MEMORY
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some((state.to_owned(), Arc::new(files)));
    Ok(())
}

/// What [`inside`] looks for.
#[derive(Clone, Copy)]
pub(crate) struct Wanted {
    /// `[min x, min y, max x, max y]`, metres.
    pub(crate) bounds: [f32; 4],
    pub(crate) detail: Detail,
    pub(crate) most: usize,
}

/// The batched models of `detail` inside `[min x, min y, max x, max y]`, the ones drawn from the farthest first, at
/// most `most`.
pub(crate) fn inside(
    archive: &Path,
    entries: &HashMap<u64, &Entry>,
    files: &[BatchFile],
    Wanted { bounds, detail, most }: Wanted,
    name: impl Fn(u32) -> Option<String> + Sync,
    near: impl Fn(&str) -> f32 + Sync,
) -> Vec<Placed> {
    let meets = |file: &&BatchFile| {
        let [x0, y0, x1, y1] = file.bounds;
        file.detail == detail
            && x0 < bounds[2]
            && bounds[0] < x1.max(x0 + 0.01)
            && y0 < bounds[3]
            && bounds[1] < y1.max(y0 + 0.01)
    };
    let Ok(opened) = source::open(archive) else {
        return Vec::new();
    };
    let mut found: Vec<Placed> = files
        .par_iter()
        .filter(meets)
        .flat_map_iter(|file| {
            let placed = || {
                let entry = entries.get(&file.offset)?;
                let resource = source::meta(&opened, entry).ok()?;
                let list: Vec<Placed> = map::read(&resource)?
                    .batches
                    .into_iter()
                    .filter_map(|batch| {
                        let name = name(batch.archetype)?;
                        (detail_of(&name) == detail).then(|| place(batch, bounds, near(&name)))
                    })
                    .flatten()
                    .collect();
                Some(list)
            };
            placed().unwrap_or_default()
        })
        .collect();
    found.sort_by(|a, b| {
        b.drawn_from
            .total_cmp(&a.drawn_from)
            .then(a.archetype.cmp(&b.archetype))
    });
    found.truncate(most);
    found
}

/// The name of what a batched stand-in stands for (`…_batchlod` for the model itself, `…_batch_slod` for its
/// `_batchlod`); `None` for what is drawn up close.
pub(crate) fn stands_for(name: &str) -> Option<String> {
    for suffix in ["_batch_slod", "_batchslod"] {
        if let Some(base) = name.strip_suffix(suffix) {
            return Some(format!("{base}_batchlod"));
        }
    }
    ["_batchlod", "_batch_lod"]
        .iter()
        .find_map(|suffix| name.strip_suffix(suffix))
        .map(str::to_owned)
}

fn place(batch: Batch, [x0, y0, x1, y1]: [f32; 4], near: f32) -> Vec<Placed> {
    let drawn_from = if batch.distance.is_finite() {
        batch.distance
    } else {
        0.0
    };
    batch
        .instances
        .into_iter()
        .filter(|instance| {
            let [x, y, _] = instance.position();
            instance.is_sound() && x0 <= x && x < x1 && y0 <= y && y < y1
        })
        .map(|instance| Placed {
            archetype: batch.archetype,
            drawn_from,
            near,
            matrix: instance.matrix(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn batch(archetype: u32, corners: [[f32; 3]; 2]) -> Batch {
        let at = |x: f32, y: f32| map::Instance {
            rows: [[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, 5.0]],
        };
        Batch {
            archetype,
            corners,
            distance: 120.0,
            instances: vec![at(10.0, 20.0), at(500.0, 20.0), at(f32::NAN, 20.0)],
        }
    }

    #[test]
    fn names_tell_the_detail() {
        assert_eq!(detail_of("veg_tree_palm_01"), Detail::High);
        assert_eq!(detail_of("prop_am_roadcone_02b_batchlod"), Detail::Low);
        assert_eq!(detail_of("vi_tower_01a_batchlod_01a"), Detail::Low);
        assert_eq!(detail_of("vi_tower_batch_slod"), Detail::Far);
        assert_eq!(stands_for("cone_02b_batchlod").as_deref(), Some("cone_02b"));
        assert_eq!(stands_for("tower_batch_slod").as_deref(), Some("tower_batchlod"));
        assert_eq!(stands_for("veg_fern"), None);
    }

    #[test]
    fn files_tell_where_their_batches_lie() {
        let names = |hash: u32| match hash {
            1 => Some("veg_fern"),
            2 => Some("tower_batchlod"),
            _ => None,
        };
        let found = [
            batch(1, [[0.0, 0.0, 0.0], [10.0, 10.0, 1.0]]),
            batch(1, [[50.0, -5.0, 0.0], [60.0, 5.0, 1.0]]),
            batch(2, [[100.0, 100.0, 0.0], [110.0, 110.0, 1.0]]),
            // Upside down, and of a model without a name.
            batch(2, [[9.0, 9.0, 0.0], [1.0, 1.0, 1.0]]),
            batch(3, [[900.0, 900.0, 0.0], [901.0, 901.0, 1.0]]),
        ];
        let files = files_of(7, &found, names);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].bounds, [0.0, -5.0, 60.0, 10.0]);
        assert_eq!(
            (files[1].detail, files[1].bounds),
            (Detail::Low, [100.0, 100.0, 110.0, 110.0])
        );
    }

    #[test]
    fn instances_outside_are_left_out_and_turned() {
        let placed = place(batch(1, [[0.0; 3]; 2]), [0.0, 0.0, 128.0, 128.0], 40.0);
        assert_eq!(placed[0].near, 40.0);
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].matrix[12..15], [10.0, 5.0, -20.0]);
    }
}
