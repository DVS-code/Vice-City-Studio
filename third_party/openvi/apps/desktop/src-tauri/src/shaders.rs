//! The Shaders section: effects of `shaders.rpf`, their techniques, programs, textures and constants.

use std::path::PathBuf;

use openvi_formats::names;
use openvi_formats::shaders::{EffectView, ShaderList, shader_effect, shader_list};
use tauri::AppHandle;

use crate::job;

/// Every effect. The name dictionary is built first (it names the constants and textures); without `common.rpf` they
/// go by their hashes.
#[tauri::command]
pub async fn shaders(app: AppHandle, root: PathBuf) -> Result<ShaderList, String> {
    job::run(app, root, |job| {
        job.scan(&["common.rpf"])?;
        job.reporter
            .step("Reading the names of this install (a few minutes the first time)…");
        if let Err(error) = names::ensure(&job.root, &job.work) {
            eprintln!("{error:#}");
        }
        job.reporter.step("Reading the effects of shaders.rpf…");
        shader_list(&job.root, &job.work)
    })
    .await
}

/// One effect in full.
#[tauri::command]
pub async fn shader(app: AppHandle, root: PathBuf, name: String) -> Result<EffectView, String> {
    job::run(app, root, move |job| shader_effect(&job.root, &job.work, &name)).await
}
