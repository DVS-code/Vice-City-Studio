//! What the world is made of for the game rather than for the eye: collision (`levels.rpf`) and navigation meshes
//! (`navmeshes.rpf`). Each resource covers a piece of the world, in world coordinates; nothing lists where each one
//! lies, so their headers are read once and kept.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Result, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sixng_core::classify::Kind;
use sixng_core::resource::Resource;
use sixng_core::scan::Entry;
use sixng_core::{bounds, navmesh};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ShapeKind {
    Collision,
    Navigation,
}

impl ShapeKind {
    /// The archive its resources are in.
    pub fn archive(self) -> &'static str {
        match self {
            Self::Collision => "levels.rpf",
            Self::Navigation => "navmeshes.rpf",
        }
    }
}

/// A resource and the box it covers, RAGE world space, metres.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    /// Offset in its archive.
    pub offset: u64,
    /// `[min x, min y, min z, max x, max y, max z]`.
    pub bounds: [f32; 6],
}

/// Largest box kept: what is larger is not a piece of the world.
const LARGEST: f32 = 8192.0;

/// A box made of `min` and `max`, when it is one that can stand in the world.
fn boxed(min: [f32; 3], max: [f32; 3]) -> Option<[f32; 6]> {
    let sound = (0..3).all(|axis| {
        min[axis].is_finite() && max[axis].is_finite() && min[axis] <= max[axis] && max[axis] - min[axis] <= LARGEST
    });
    // A box around the origin is in some model's own space: the world there is sea.
    let placed = min[0].abs().max(max[0].abs()) > 64.0 || min[1].abs().max(max[1].abs()) > 64.0;
    (sound && placed).then(|| [min[0], min[1], min[2], max[0], max[1], max[2]])
}

/// The box `resource` covers, from its header.
fn covers(kind: ShapeKind, resource: &Resource) -> Option<[f32; 6]> {
    let vector = |at: usize| [resource.f32(at), resource.f32(at + 4), resource.f32(at + 8)];
    match kind {
        ShapeKind::Collision => bounds::is_bound(resource)
            .then(|| boxed(vector(0x30), vector(0x20)))
            .flatten(),
        ShapeKind::Navigation => {
            if !navmesh::is_navmesh(resource) {
                return None;
            }
            let sector = resource.sys_off(resource.u64(0xA0))?;
            boxed(vector(sector), vector(sector + 16))
        }
    }
}

fn wanted(kind: ShapeKind, entry: &Entry) -> bool {
    // Named objects of levels.rpf are models; bounds have no name.
    entry.kind == Kind::RageObj && (kind == ShapeKind::Navigation || entry.name.is_none())
}

/// Every piece of `kind` and where it lies (its archive must have been scanned). The first call reads the head of each
/// resource (`progress` counts them); then it is kept for the archive's state.
pub fn shapes(
    game_root: &Path,
    work_dir: &Path,
    kind: ShapeKind,
    progress: impl Fn(u64, u64) + Sync,
) -> Result<Vec<Shape>> {
    let archive = game_root.join(kind.archive());
    ensure!(archive.is_file(), "{} has no {}", game_root.display(), kind.archive());
    let index_dir = work_dir.join("index");
    let scan = crate::index_cache::load(&index_dir, kind.archive())?;
    let prefix = match kind {
        ShapeKind::Collision => "collision1.",
        ShapeKind::Navigation => "navigation1.",
    };
    let cache = index_dir.join(format!("{prefix}{}_{}.json", scan.size, scan.mtime));
    if let Some(known) = std::fs::read(&cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
    {
        return Ok(known);
    }
    let entries: Vec<&Entry> = scan.entries.iter().filter(|entry| wanted(kind, entry)).collect();
    let total = entries.len() as u64;
    let done = AtomicU64::new(0);
    let mut found: Vec<Shape> = entries
        .par_iter()
        .filter_map(|entry| {
            let count = done.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(500) || count == total {
                progress(count, total);
            }
            let resource = Resource::load_sys(&archive, entry).ok()?;
            Some(Shape {
                offset: entry.off,
                bounds: covers(kind, &resource)?,
            })
        })
        .collect();
    found.sort_by_key(|shape| shape.offset);
    for entry in std::fs::read_dir(&index_dir)?.flatten() {
        if entry.file_name().to_string_lossy().starts_with(prefix) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    std::fs::write(&cache, serde_json::to_vec(&found)?)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_must_stand_in_the_world() {
        assert_eq!(
            boxed([100.0, 200.0, 0.0], [228.0, 328.0, 40.0]),
            Some([100.0, 200.0, 0.0, 228.0, 328.0, 40.0])
        );
        // In a model's own space, upside down, endless.
        assert_eq!(boxed([-2.0, -2.0, 0.0], [2.0, 2.0, 1.0]), None);
        assert_eq!(boxed([300.0, 0.0, 0.0], [200.0, 10.0, 1.0]), None);
        assert_eq!(boxed([f32::NAN, 0.0, 0.0], [200.0, 10.0, 1.0]), None);
        assert_eq!(boxed([0.0, 0.0, 0.0], [90_000.0, 10.0, 1.0]), None);
    }

    #[test]
    fn needs_the_archive() {
        let root = std::env::temp_dir().join(format!("openvi-shapes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let found = shapes(&root, &root.join("work"), ShapeKind::Navigation, |_, _| {});
        std::fs::remove_dir_all(&root).unwrap();
        assert!(found.unwrap_err().to_string().contains("navmeshes.rpf"));
    }
}
