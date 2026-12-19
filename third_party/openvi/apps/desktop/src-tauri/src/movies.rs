//! Bink videos: what their header says, and copies of them as stored.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use openvi_formats::movies::{self, Movie};
use tauri::AppHandle;

use crate::fs::locate;
use crate::job;

/// The video at `path`: a loose file, or `<archive>#<offset>`.
fn movie(root: &Path, cache: &Path, path: &str) -> Result<(PathBuf, Movie)> {
    if !path.contains('#') {
        let located = locate(root, Path::new(path))?;
        let movie = movies::movie_file(&located.path)?;
        return Ok((located.path, movie));
    }
    let target = job::resource(root, path)?;
    let movie = movies::movies(&target.archive, &target.id, cache, |_, _| {})?
        .into_iter()
        .find(|movie| movie.offset == target.offset)
        .with_context(|| format!("no video at {:#x} in {}", target.offset, target.id))?;
    Ok((target.archive, movie))
}

/// What the header of the video at `path` says.
#[tauri::command]
pub async fn movie_info(app: AppHandle, root: PathBuf, path: String) -> Result<Movie, String> {
    job::run(app, root, move |job| Ok(movie(&job.root, &job.cache(), &path)?.1)).await
}

/// Copies the video at `path` to `dest`, as it is stored.
#[tauri::command]
pub async fn save_movie(app: AppHandle, root: PathBuf, path: String, dest: PathBuf) -> Result<(), String> {
    job::run(app, root, move |job| {
        let (file, movie) = movie(&job.root, &job.cache(), &path)?;
        movies::extract(&file, movie.offset, movie.size, &dest)
    })
    .await
}
