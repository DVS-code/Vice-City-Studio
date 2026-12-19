//! The outfit editor: what a person can wear, and the result assembled, exported, or kept as a preset.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use openvi_formats::characters::{CHARACTER_PARTS, prepare_outfits};
use openvi_formats::hair::{self, COLOUR_ARCHIVE, HairColour, Style, Worn};
use openvi_formats::outfits::{
    Candidate, Choice, OutfitModel, PALETTE_ARCHIVE, Palette, Wardrobe, body_controls, candidates, copy_glb,
    outfit_model, palettes, wardrobe,
};
use serde::Serialize;
use tauri::AppHandle;

use crate::index;
use crate::job;

/// Biggest preset read: one is a few kilobytes.
const PRESET_LIMIT: u64 = 1 << 20;

/// What the game dresses `name` in (the very first call reads the whole wardrobe: minutes).
#[tauri::command]
pub async fn outfit_wardrobe(app: AppHandle, root: PathBuf, name: String) -> Result<Wardrobe, String> {
    job::run(app, root, move |job| {
        job.scan(&[CHARACTER_PARTS])?;
        let counting = job.reporter.clone();
        prepare_outfits(&job.root, &job.work, move |done, total| {
            counting.count("Indexing the textures of the character parts (once)", done, total);
        })?;
        job.reporter
            .step("Reading the outfits and finding whose hair is whose (minutes, the very first time)…");
        wardrobe(&job.root, &job.work, &name)
    })
    .await
}

/// Every drawable that hangs on the body `fit`.
#[tauri::command]
pub async fn outfit_candidates(app: AppHandle, root: PathBuf, fit: String) -> Result<Vec<Candidate>, String> {
    job::run(app, root, move |job| candidates(&job.root, &job.work, &fit)).await
}

/// Every hair style, beard, brow and lash placed for the body `fit`.
#[tauri::command]
pub async fn outfit_hair(app: AppHandle, root: PathBuf, fit: String) -> Result<Vec<Style>, String> {
    job::run(app, root, move |job| hair::styles(&job.root, &job.work, &fit)).await
}

/// What the editor is made of, whoever is dressed.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitTools {
    palettes: Vec<Palette>,
    hair_colours: Vec<HairColour>,
    /// Sliders of the body, and whether each goes below zero.
    body: Vec<(String, bool)>,
    /// Why there are no palettes, when there are none.
    note: Option<String>,
}

/// The palettes and the sliders of the body.
#[tauri::command]
pub async fn outfit_tools(app: AppHandle, root: PathBuf) -> Result<OutfitTools, String> {
    job::run(app, root, |job| {
        job.scan(&[PALETTE_ARCHIVE, COLOUR_ARCHIVE])?;
        // Without palettes one still changes pieces.
        let (palettes, note) = match palettes(&job.root, &job.work) {
            Ok(list) => (list, None),
            Err(error) => (Vec::new(), Some(format!("{error:#}"))),
        };
        Ok(OutfitTools {
            palettes,
            hair_colours: hair::colours(&job.root, &job.work).unwrap_or_default(),
            body: body_controls(),
            note,
        })
    })
    .await
}

/// `name` wearing `pieces` and `hair` on the body `body` (of tag `fit`), as a model.
#[tauri::command]
pub async fn outfit_preview(
    app: AppHandle,
    root: PathBuf,
    name: String,
    pieces: Vec<Choice>,
    body: Vec<(String, f32)>,
    fit: Option<String>,
    hair: Vec<Worn>,
) -> Result<OutfitModel, String> {
    job::run(app, root, move |job| {
        outfit_model(&job.root, &job.work, &name, &pieces, &body, fit.as_deref(), &hair)
    })
    .await
}

/// The export of a look and its hair: its GLBs must be ours.
fn export(work: &Path, glb: &Path, hair: &[PathBuf], dest: &Path, name: &str) -> Result<PathBuf> {
    let work = dunce::canonicalize(work)?;
    let ours = |file: &Path| -> Result<PathBuf> {
        let file = dunce::canonicalize(file)?;
        ensure!(
            file.starts_with(work.join("characters")),
            "{} is not an outfit",
            file.display()
        );
        Ok(file)
    };
    let glb = ours(glb)?;
    let hair: Vec<PathBuf> = hair.iter().map(|file| ours(file)).collect::<Result<_>>()?;
    let folder = dest.join(openvi_formats::export::file_name(name));
    for (index, file) in hair.iter().enumerate() {
        copy_glb(file, &folder, &format!("{name}_hair_{}", index + 1))?;
    }
    copy_glb(&glb, &folder, name)
}

/// Copies the look `glb`, its hair and its textures into `dest`, in a folder named `name`; returns the GLB.
#[tauri::command]
pub async fn save_outfit(
    app: AppHandle,
    glb: PathBuf,
    hair: Vec<PathBuf>,
    dest: PathBuf,
    name: String,
) -> Result<PathBuf, String> {
    let work = index::work_dir(&app)?;
    tauri::async_runtime::spawn_blocking(move || export(&work, &glb, &hair, &dest, &name))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

fn preset(path: &Path) -> Result<String> {
    ensure!(
        path.extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("json")),
        "presets are .json files"
    );
    let size = std::fs::metadata(path)?.len();
    ensure!(size <= PRESET_LIMIT, "this file is too big to be a preset");
    std::fs::read_to_string(path).context("this preset cannot be read")
}

/// The text of a preset the user picked in the open dialog.
#[tauri::command]
pub async fn read_preset(path: PathBuf) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || preset(&path))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| format!("{error:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_small_json_presets_and_exports_only_outfits() {
        let dir = std::env::temp_dir().join(format!("openvi-presets-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("work").join("models")).unwrap();
        std::fs::write(dir.join("a.json"), "{}").unwrap();
        std::fs::write(dir.join("a.txt"), "{}").unwrap();
        std::fs::write(dir.join("work").join("models").join("x.glb"), b"glTF").unwrap();
        let read = preset(&dir.join("a.json"));
        let text = preset(&dir.join("a.txt"));
        let outside = export(
            &dir.join("work"),
            &dir.join("work").join("models").join("x.glb"),
            &[],
            &dir,
            "look",
        );
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(read.unwrap(), "{}");
        assert!(text.is_err() && outside.is_err());
    }
}
