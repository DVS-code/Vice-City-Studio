//! Names of hashes, from the dictionary built out of the install's own plain text.

use std::path::PathBuf;

use anyhow::ensure;
use openvi_formats::names::{self, HashName};
use tauri::AppHandle;

use crate::job;

/// Every name known for `hash`. The dictionary is built by an indexing pass (it takes minutes), never from here.
#[tauri::command]
pub async fn hash_names(app: AppHandle, root: PathBuf, hash: u32) -> Result<Vec<HashName>, String> {
    job::run(app, root, move |job| {
        ensure!(
            names::is_ready(&job.work),
            "The names of this install are not read yet: Index reads them."
        );
        Ok(names::lookup(&job.root, &job.work, hash))
    })
    .await
}
