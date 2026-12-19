//! Exports of many resources at once, and of a whole texture dictionary.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Result, ensure};
use openvi_formats::TextPreview;
use openvi_formats::export::{self, Format, ObjectModel, Source};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::job;

/// Set to stop the batch under way after the resource it is on.
#[derive(Default)]
pub struct Batch(Arc<AtomicBool>);

/// One resource to export: its path (`<archive>#<offset>`) and the name to give it.
#[derive(Debug, Deserialize)]
pub struct Item {
    path: String,
    name: String,
}

/// What a batch did.
#[derive(Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BatchReport {
    written: usize,
    /// Resources that have nothing in the form asked.
    skipped: usize,
    /// "<name>: <error>" for each that failed.
    failed: Vec<String>,
    stopped: bool,
}

fn run(
    root: &Path,
    work: &Path,
    items: &[Item],
    format: Format,
    folder: &Path,
    stop: &AtomicBool,
    progress: impl Fn(usize, &str),
) -> Result<BatchReport> {
    ensure!(folder.is_dir(), "{} is not a folder", folder.display());
    let mut report = BatchReport::default();
    for (done, item) in items.iter().enumerate() {
        if stop.load(Ordering::SeqCst) {
            report.stopped = true;
            break;
        }
        progress(done, &item.name);
        let outcome = job::resource(root, &item.path).and_then(|target| {
            let source = Source {
                game_root: root,
                path: &target.archive,
                archive_id: &target.id,
                work_dir: work,
                offset: target.offset,
            };
            export::save_as(&source, format, folder, &item.name)
        });
        match outcome {
            Ok(Some(_)) => report.written += 1,
            Ok(None) => report.skipped += 1,
            Err(error) => report.failed.push(format!("{}: {error:#}", item.name)),
        }
    }
    Ok(report)
}

/// Writes every resource of `items` into `folder`, in `format`; each one is reported as `catalog-progress`.
#[tauri::command]
pub async fn export_batch(
    app: AppHandle,
    state: State<'_, Batch>,
    root: PathBuf,
    items: Vec<Item>,
    format: Format,
    folder: PathBuf,
) -> Result<BatchReport, String> {
    let stop = Arc::clone(&state.0);
    stop.store(false, Ordering::SeqCst);
    job::run(app, root, move |job| {
        let total = items.len() as u64;
        run(&job.root, &job.work, &items, format, &folder, &stop, |done, name| {
            job.reporter.count(format!("Exporting {name}"), done as u64, total);
        })
    })
    .await
}

/// Stops the batch under way after the resource it is on.
#[tauri::command]
pub fn stop_batch(state: State<'_, Batch>) {
    state.0.store(true, Ordering::SeqCst);
}

/// Writes every texture of the resource at `path` into `folder` (PNG or DDS); returns how many and what failed.
#[tauri::command]
pub async fn save_textures(
    app: AppHandle,
    root: PathBuf,
    path: String,
    format: Format,
    folder: PathBuf,
) -> Result<(usize, Vec<String>), String> {
    job::run(app, root, move |job| {
        let target = job::resource(&job.root, &path)?;
        export::save_textures(
            &target.archive,
            &target.id,
            &job.cache(),
            target.offset,
            &folder,
            format,
        )
    })
    .await
}

/// The metadata of the resource at `path` as JSON or XML, cut as text files are.
#[tauri::command]
pub async fn metadata_preview(app: AppHandle, root: PathBuf, path: String) -> Result<TextPreview, String> {
    job::run(app, root, move |job| {
        let target = job::resource(&job.root, &path)?;
        export::metadata_preview(
            &target.archive,
            &target.id,
            &job.cache(),
            target.offset,
            crate::file::TEXT_LIMIT,
        )
    })
    .await
}

/// The mesh of a RAGE object that is not drawn (collision, navigation mesh); null when it is something else.
#[tauri::command]
pub async fn object_preview(app: AppHandle, root: PathBuf, path: String) -> Result<Option<ObjectModel>, String> {
    job::run(app, root, move |job| {
        let target = job::resource(&job.root, &path)?;
        export::object_glb(&target.archive, &target.id, &job.work, target.offset)
    })
    .await
}

#[cfg(test)]
mod tests {
    use openvi_formats::{fixtures, scan_archive};

    use super::*;

    #[test]
    fn exports_what_it_can_and_says_the_rest() {
        let root = std::env::temp_dir().join(format!("openvi-batch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("out")).unwrap();
        let root = dunce::canonicalize(root).unwrap();
        let (bytes, offsets) = fixtures::archive();
        std::fs::write(root.join("common.rpf"), bytes).unwrap();
        let work = root.join("work");
        scan_archive(
            &root.join("common.rpf"),
            "common.rpf",
            &work.join("index"),
            |_, _, _| {},
        )
        .unwrap();
        let item = |offset: u64| Item {
            path: format!("{}#{offset:x}", root.join("common.rpf").display()),
            name: format!("item_{offset:x}"),
        };
        let items = [item(offsets[4]), item(offsets[2]), item(1)];
        let go = AtomicBool::new(false);
        let out = root.join("out");
        let report = run(&root, &work, &items, Format::Png, &out, &go, |_, _| {}).unwrap();
        let halted = run(
            &root,
            &work,
            &items,
            Format::Png,
            &out,
            &AtomicBool::new(true),
            |_, _| {},
        )
        .unwrap();
        let nowhere = run(&root, &work, &items, Format::Png, &root.join("none"), &go, |_, _| {});
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!((report.written, report.skipped, report.failed.len()), (1, 1, 1));
        assert!(halted.stopped && nowhere.is_err());
    }
}
