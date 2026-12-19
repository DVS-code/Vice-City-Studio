//! Data mining over the index: what archives hold, what changed between two versions, what the map never places.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context, Result, ensure};
use openvi_formats::map::{MAP_ARCHIVE, map_index};
use openvi_formats::names;
use openvi_index::{ArchiveStats, Comparison, Index};
use serde::Serialize;
use tauri::AppHandle;

use crate::fs::Entry;
use crate::index::entry_of;
use crate::job;

/// Types of resources the map places.
const MODELS: [&str; 2] = ["Drawable", "Fragment"];

/// The version the game folder says it is: `Version` of its `Identity`, in the package's own manifest (plain XML).
pub(crate) fn game_version(root: &Path) -> Option<String> {
    ["MicrosoftGame.Config", "appxmanifest.xml"]
        .iter()
        .find_map(|name| version_in(&std::fs::read_to_string(root.join(name)).ok()?))
}

fn version_in(manifest: &str) -> Option<String> {
    let identity = manifest.split_once("<Identity")?.1;
    let identity = &identity[..identity.find('>')?];
    let version = identity.split_once(" Version=\"")?.1;
    let version = &version[..version.find('"')?];
    // Goes into a file name: digits and dots only.
    (!version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')).then(|| version.to_owned())
}

/// Before an indexing pass: when the folder's version is not the one indexed, keeps a copy of the index as it was, so
/// the two can be compared; then notes the version.
pub(crate) fn keep_previous(root: &Path, database: &Path, index: &Index) -> Result<()> {
    let Some(version) = game_version(root) else {
        return Ok(());
    };
    let known = index.version()?;
    if let Some(known) = known.filter(|known| *known != version) {
        index.snapshot(&snapshot_path(database, &known))?;
    }
    index.set_version(&version)
}

fn snapshot_path(database: &Path, version: &str) -> PathBuf {
    let stem = database.file_stem().unwrap_or_default().to_string_lossy();
    database.with_file_name(format!("{stem}@{version}.sqlite"))
}

/// An index one can compare with.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OtherIndex {
    /// Its file name: the handle `compare_index` takes.
    id: String,
    /// The folder it was filled from, by name.
    folder: String,
    version: Option<String>,
    archives: u64,
    /// Seconds since 1970.
    modified: u64,
    /// A copy kept when this folder was updated (else another folder).
    previous: bool,
}

fn others(database: &Path) -> Result<Vec<OtherIndex>> {
    let folder = database.parent().context("the index has no folder")?;
    let own = database.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        if path == database || path.extension().is_none_or(|extension| extension != "sqlite") {
            continue;
        }
        // An index that does not open is not one to compare with.
        let Ok(index) = Index::open(&path) else { continue };
        let (Ok(status), Ok(version)) = (index.status(), index.version()) else {
            continue;
        };
        if status.archives == 0 {
            continue;
        }
        let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        let modified = entry
            .metadata()
            .ok()
            .and_then(|metadata| metadata.modified().ok())
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |time| time.as_secs());
        found.push(OtherIndex {
            id: entry.file_name().to_string_lossy().into_owned(),
            // `<folder>-<hash>` or `<folder>-<hash>@<version>`.
            folder: stem.rsplit_once('-').map_or(stem.clone(), |(name, _)| name.to_owned()),
            version,
            archives: status.archives,
            modified,
            previous: stem.starts_with(&format!("{own}@")),
        });
    }
    found.sort_by_key(|other| std::cmp::Reverse(other.modified));
    Ok(found)
}

/// Whether something places `name`, or the model it is a finer copy of (the game swaps `bench_hi` for `bench` up
/// close by itself).
fn is_placed(name: &str, placed: &HashSet<u32>) -> bool {
    let name = name.to_lowercase();
    let base = ["_hi", "_mid"].iter().find_map(|suffix| name.strip_suffix(suffix));
    placed.contains(&names::hash(&name)) || base.is_some_and(|base| placed.contains(&names::hash(base)))
}

/// Named models of `levels.rpf` that no map file, interior or batch places.
fn unplaced(root: &Path, index: &Index, placed: &HashSet<u32>) -> Result<Vec<Entry>> {
    Ok(index
        .named(&MODELS)?
        .into_iter()
        .filter(|hit| hit.archive == MAP_ARCHIVE)
        .filter(|hit| hit.name.as_deref().is_some_and(|name| !is_placed(name, placed)))
        .map(|hit| entry_of(root, hit))
        .collect())
}

/// What the Mining section opens on.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    version: Option<String>,
    archives: Vec<ArchiveStats>,
    others: Vec<OtherIndex>,
}

/// What the index holds, archive by archive, and what it can be compared with.
#[tauri::command]
pub async fn mining_overview(app: AppHandle, root: PathBuf) -> Result<Overview, String> {
    job::run(app, root, |job| {
        Ok(Overview {
            version: game_version(&job.root),
            archives: Index::open(&job.database)?.statistics()?,
            others: others(&job.database)?,
        })
    })
    .await
}

/// What changed from the index `id` (one of the overview's) to this folder's.
#[tauri::command]
pub async fn compare_index(app: AppHandle, root: PathBuf, id: String) -> Result<Comparison, String> {
    job::run(app, root, move |job| {
        ensure!(
            others(&job.database)?.iter().any(|other| other.id == id),
            "there is no such index"
        );
        job.reporter.step("Comparing the two indexes…");
        Index::open(&job.database)?.compare(&job.database.with_file_name(&id))
    })
    .await
}

/// Models of the map's archive that the map never places (the map is read first: minutes, once).
#[tauri::command]
pub async fn unplaced_models(app: AppHandle, root: PathBuf) -> Result<Vec<Entry>, String> {
    job::run(app, root, |job| {
        job.scan(&[MAP_ARCHIVE])?;
        let counting = job.reporter.clone();
        let map = map_index(
            &job.root,
            &job.work,
            |_, _, _| {},
            move |done, total| counting.count("Reading the map files", done, total),
        )?;
        job.reporter.step("Looking for models nothing places…");
        // A model without a known name goes by its hash in the map's list.
        let placed: HashSet<u32> = map
            .models
            .iter()
            .flat_map(|name| [Some(names::hash(name)), u32::from_str_radix(name, 16).ok()])
            .flatten()
            .chain(map.placed_otherwise.iter().copied())
            .collect();
        unplaced(&job.root, &Index::open(&job.database)?, &placed)
    })
    .await
}

#[cfg(test)]
mod tests {
    use openvi_formats::{fixtures, scan_archive};

    use super::*;

    #[test]
    fn reads_the_version_of_a_package() {
        let manifest = r#"<Game><Identity Name="A.B" Publisher="CN=1" Version="1.0.2.1" /></Game>"#;
        assert_eq!(version_in(manifest).as_deref(), Some("1.0.2.1"));
        assert_eq!(version_in(r#"<Identity Name="x" Version="../evil">"#), None);
        assert_eq!(version_in("<Game/>"), None);
    }

    #[test]
    fn a_finer_copy_is_placed_with_its_model() {
        let placed = HashSet::from([names::hash("bench")]);
        assert!(is_placed("Bench", &placed) && is_placed("bench_hi", &placed));
        assert!(!is_placed("bench_02", &placed) && !is_placed("bench_low", &placed));
    }

    #[test]
    fn keeps_the_index_of_the_version_before() {
        let root = std::env::temp_dir().join(format!("openvi-mining-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (bytes, _) = fixtures::archive();
        std::fs::write(root.join(MAP_ARCHIVE), bytes).unwrap();
        let scan = scan_archive(&root.join(MAP_ARCHIVE), MAP_ARCHIVE, &root.join("cache"), |_, _, _| {}).unwrap();
        let database = root.join("index").join("game-1.sqlite");
        let write = |version: &str| {
            let text = format!(r#"<Identity Name="x" Version="{version}" />"#);
            std::fs::write(root.join("MicrosoftGame.Config"), text).unwrap();
        };
        let mut index = Index::open(&database).unwrap();
        index.store(MAP_ARCHIVE, 1, 1, &scan).unwrap();
        write("1.0");
        keep_previous(&root, &database, &index).unwrap();
        let first = others(&database).unwrap();
        write("1.1");
        keep_previous(&root, &database, &index).unwrap();
        let second = others(&database).unwrap();
        let everything = unplaced(&root, &index, &HashSet::new()).unwrap();
        let placed = HashSet::from([names::hash(fixtures::OBJECT_NAME)]);
        let nothing = unplaced(&root, &index, &placed).unwrap();
        let version = index.version().unwrap();
        drop(index);
        std::fs::remove_dir_all(&root).unwrap();

        assert!(first.is_empty());
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].version.as_deref(), Some("1.0"));
        assert!(second[0].previous);
        assert_eq!(version.as_deref(), Some("1.1"));
        assert_eq!((everything.len(), nothing.len()), (1, 0));
    }
}
