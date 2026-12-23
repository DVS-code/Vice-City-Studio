//! `index`: builds ahead of time what the pages otherwise build the first time they open, so that they open in
//! seconds: the scans of the archives (OpenVI's carving, cached by archive size and time), and the lists and indexes
//! made from them. Two parts, each run alone so the app can run first the one a page waits for:
//!
//! - `people`: packs.rpf, textures.rpf and data.rpf, the characters, their parts, who has outfits and their clothes
//!   (Character Editor, Outfit Editor);
//! - `map`: levels.rpf and common.rpf, the world's index and tree, and the ground (Map Editor).
//!
//! What is there already is read, not built again, so a run on a ready work folder is short. Progress goes to stderr as
//! `{"index":{"part":..,"text":..,"share":0..100|null}}` lines. A line `stop` on stdin stops it: at once while an
//! archive is being scanned (a scan writes its files whole, aside first, and goes on from its last whole piece),
//! otherwise once the step under way is done.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, bail};
use openvi_formats as ovf;
use serde_json::{Value, json};

use crate::{map, people, wear};

static STOP: AtomicBool = AtomicBool::new(false);

/// Exit code of a run that was stopped.
pub const STOPPED: i32 = 3;

fn say(part: &str, text: &str, share: Option<u64>) {
    let mut err = std::io::stderr().lock();
    let _ = writeln!(err, "{}", json!({ "index": { "part": part, "text": text, "share": share } }));
    let _ = err.flush();
}

fn check() -> Result<()> {
    if STOP.load(Ordering::Relaxed) {
        bail!("stopped");
    }
    Ok(())
}

fn listen() {
    std::thread::spawn(|| {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { return };
            if line.trim() == "stop" {
                STOP.store(true, Ordering::Relaxed);
            }
        }
    });
}

/// Scans one archive (nothing to do when its scan is current).
fn scan(game: &Path, work: &Path, part: &'static str, archive: &'static str) -> Result<()> {
    check()?;
    let path = game.join(archive);
    if !path.is_file() {
        bail!("the game folder has no {archive}");
    }
    say(part, &format!("Reading {archive}"), Some(0));
    ovf::scan_archive(&path, archive, &work.join("index"), move |phase, done, total| {
        if STOP.load(Ordering::Relaxed) {
            // safe at any point of a scan: see the module's notes
            std::process::exit(STOPPED);
        }
        let share = if total == 0 { 0 } else { done * 100 / total };
        let text = match phase {
            ovf::ScanPhase::Carving => format!("Reading {archive}"),
            ovf::ScanPhase::Naming => format!("Finding names in {archive}"),
        };
        say(part, &text, Some(share));
    })?;
    Ok(())
}

fn step(part: &str, text: &str) -> Result<()> {
    check()?;
    say(part, text, None);
    Ok(())
}

fn people_part(game: &Path, work: &Path, names: Option<PathBuf>) -> Result<Value> {
    const P: &str = "people";
    for archive in [ovf::characters::CHARACTER_PARTS, ovf::outfits::PALETTE_ARCHIVE, ovf::hair::COLOUR_ARCHIVE] {
        scan(game, work, P, archive)?;
    }
    step(P, "Listing the characters")?;
    let characters = ovf::characters::character_list(game, work, |_, _, _| {})?;
    // The Character Editor's parts and outfits: what the first one dressed from its outfits builds (the outfits' looks,
    // the hair's links) serves them all. A character without looks stops before that, so on to the next.
    let built = || ["asset_drawables.json", "grooms_packs.json", sixng_core::hairlink::cache_name()].iter().all(|f| work.join("index").join(f).is_file());
    for one in characters.iter().filter(|c| c.kind == "model" && c.outfits > 0).take(20) {
        if built() {
            break;
        }
        step(P, "Reading the characters' parts")?;
        people::parts(game, work, &one.name).with_context(|| format!("the parts of {}", one.name))?;
    }
    step(P, "Reading the fabrics")?;
    if let Err(e) = crate::fabric::prepare(game, work) {
        eprintln!("the fabrics: {e:#}");
    }
    step(P, "Listing who has outfits")?;
    let outfits = wear::characters(game, work, names.clone())?;
    let people: Vec<String> = outfits["characters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["outfits"].as_u64().unwrap_or(0) > 0)
        .filter_map(|p| p["name"].as_str().map(str::to_string))
        .collect();
    let mut fits: Vec<String> = Vec::new();
    // the two the Outfit Editor shows first
    for name in people.iter().filter(|n| n.starts_with("player_story")) {
        step(P, "Reading the outfits")?;
        if let Some(fit) = wear::wardrobe(game, work, names.clone(), name)?["fit"].as_str()
            && !fits.iter().any(|f| f == fit)
        {
            fits.push(fit.to_string());
        }
    }
    for fit in &fits {
        step(P, "Reading the clothes")?;
        wear::closet(game, work, names.clone(), fit)?;
    }
    step(P, "Getting the outfits ready")?;
    ovf::characters::prepare_outfits(game, work, |_, _| {})?;
    Ok(json!({ "characters": characters.len(), "outfits": people.len(), "fits": fits }))
}

fn map_part(game: &Path, work: &Path, names: Option<PathBuf>) -> Result<Value> {
    const P: &str = "map";
    scan(game, work, P, "levels.rpf")?;
    scan(game, work, P, "common.rpf")?;
    step(P, "Reading the map")?;
    map::warm(game, work, names, |text| {
        let share = text.rsplit_once(": ").and_then(|(_, s)| s.trim_end_matches('%').parse().ok());
        let text = text.rsplit_once(": ").map_or(text.as_str(), |(t, _)| t);
        say(P, text, share);
    })?;
    Ok(json!({}))
}

/// Runs `parts` (`people`, `map`; all when empty), in that order.
pub fn run(game: &Path, work: &Path, names: Option<PathBuf>, parts: &[String]) -> Result<Value> {
    listen();
    for part in parts {
        if part != "people" && part != "map" {
            bail!("no part {part} (people or map)");
        }
    }
    let want = |p: &str| parts.is_empty() || parts.iter().any(|x| x == p);
    let mut done = serde_json::Map::new();
    if want("people") {
        let started = std::time::Instant::now();
        let mut out = people_part(game, work, names.clone())?;
        out["seconds"] = json!(started.elapsed().as_secs());
        done.insert("people".into(), out);
    }
    if want("map") {
        let started = std::time::Instant::now();
        let mut out = map_part(game, work, names)?;
        out["seconds"] = json!(started.elapsed().as_secs());
        done.insert("map".into(), out);
    }
    Ok(Value::Object(done))
}

/// True once a `stop` was read.
pub fn stopped() -> bool {
    STOP.load(Ordering::Relaxed)
}
