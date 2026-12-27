//! The backfire: the flame cars blow out of their exhaust when the driver lifts off at high revs (seen in the game
//! after a burnout, with performance parts fitted). It is a particle effect of the game's own effect list
//! `veh_core` (`veh_exhaust_backfire` and its `_side`, `_top`, `_linger_flame`, `_sparks_gpu` and `_tint` twins). A mod
//! changes it by carrying that list with other values: the colour and size curves of the backfire's rules, read with
//! SixNG's particle reader (`sixng_core::ptfx`).
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{Value, json};

use crate::toc::Reader;

/// The game's vehicle effect list.
pub const ENTRY: &str = "data.rpf/data/effects/ptfx/fxlists.rpf/veh_core.zpt";

/// The rules of the backfire (names starting with this).
pub const PREFIX: &str = "veh_exhaust_backfire";

fn open(reader: &Reader, game: &Path) -> Result<(Vec<u8>, usize)> {
    let (d, virt, _) = crate::parts::resource(reader, game, ENTRY, None).context("the game's vehicle effects")?;
    Ok((d, virt))
}

/// The backfire's effect, emitter and particle rules with their keyframe properties, as SixNG reads them.
pub fn info(reader: &Reader, game: &Path) -> Result<Value> {
    let (d, virt) = open(reader, game)?;
    let r = sixng_core::resource::Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let described = sixng_core::drawable::describe(&r);
    let rules = sixng_core::ptfx::rules(&r, &described).context("no particle rules in the vehicle effects")?;
    let mine = |n: &str| n.starts_with(PREFIX);
    Ok(json!({
        "bytes": d.len(),
        "virt": virt,
        "effects": rules.effects.iter().filter(|e| mine(&e.name)).collect::<Vec<_>>(),
        "emitters": rules.emitters.iter().filter(|e| mine(&e.name)).collect::<Vec<_>>(),
        "particles": rules.particles.iter().filter(|e| mine(&e.name)).collect::<Vec<_>>(),
    }))
}

/// How the backfire looks in a mod. Defaults: as the game has it.
#[derive(Debug, Clone, serde::Deserialize)]
#[serde(default)]
pub struct Look {
    /// The flame's colour (0..1 each), or none to keep the game's.
    pub colour: Option<[f32; 3]>,
    /// The flame's size against the game's (1: the same).
    pub size: f32,
    /// How long it burns against the game's tenth of a second (1: the same).
    pub life: f32,
}

impl Default for Look {
    fn default() -> Self {
        Look { colour: None, size: 1.0, life: 1.0 }
    }
}

/// A particle's textures: 64-bit texture-store hashes from +0x300 (SixNG `texture_refs`). Its flame picture is the one at
/// +0x328: the game's backfire draws an orange flame (`FLAME`), its `_tint` twins a white one (`WHITE_FLAME`) that the
/// colour curves colour. With a colour of its own, every flame draws the white one.
const FLAME_SLOT: u32 = 0x328;
const FLAME: &str = "c409498b4c09288b";
const WHITE_FLAME: u64 = 0x7f3f_e544_6125_fd58;

/// The two RGBA colour curves of `ptxu_Colour` (their names are not known; SixNG tells them by id).
const COLOUR_CURVES: [&str; 2] = ["e7851995", "c1444d14"];

fn f32_at(d: &[u8], at: usize) -> f32 {
    f32::from_le_bytes(d[at..at + 4].try_into().unwrap())
}

fn put(d: &mut [u8], at: usize, v: f32) {
    d[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// The game's vehicle effects with the backfire as `look` has it, written where the entry goes in the mod folder `out`.
pub fn build(reader: &Reader, game: &Path, look: &Look, out: &Path) -> Result<Value> {
    anyhow::ensure!(look.size.is_finite() && (0.1..=10.0).contains(&look.size), "the size is a factor from 0.1 to 10");
    anyhow::ensure!(look.life.is_finite() && (0.1..=20.0).contains(&look.life), "how long it lasts is a factor from 0.1 to 20");
    let (mut d, virt) = open(reader, game)?;
    let r = sixng_core::resource::Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let described = sixng_core::drawable::describe(&r);
    let rules = sixng_core::ptfx::rules(&r, &described).context("no particle rules in the vehicle effects")?;
    // a colour as bright as the game's flame at its brightest: its strongest channel 1
    let tint = look.colour.map(|c| {
        let top = c.iter().cloned().fold(0.0f32, f32::max).max(1e-3);
        [c[0] / top, c[1] / top, c[2] / top]
    });
    let (mut sized, mut coloured, mut lit, mut whitened, mut lasting) = (0, 0, 0, 0, 0);
    // the seconds its particles live, between two numbers; the sparks fly on as they do
    for e in rules.emitters.iter().filter(|e| look.life != 1.0 && e.name.starts_with(PREFIX) && !e.name.contains("sparks")) {
        for prop in e.props.iter().filter(|p| p.name == Some("ptxEmitterRule:m_particleLifeKFP")) {
            for &at in &prop.values_at {
                for k in 0..2 {
                    let v = f32_at(&d, at + 4 * k) * look.life;
                    put(&mut d, at + 4 * k, v);
                }
            }
            lasting += 1;
        }
    }
    for p in rules.particles.iter().filter(|p| p.name.starts_with(PREFIX)) {
        if tint.is_some() && p.texture_refs.iter().any(|(at, h)| *at == FLAME_SLOT && h == FLAME) {
            let at = p.offset as usize + FLAME_SLOT as usize;
            d[at..at + 8].copy_from_slice(&WHITE_FLAME.to_le_bytes());
            whitened += 1;
        }
        for prop in p.behaviours.iter().flat_map(|b| b.props.iter()) {
            let name = prop.name.unwrap_or("");
            if name.starts_with("ptxu_Size:m_whd") && look.size != 1.0 {
                for &at in &prop.values_at {
                    for k in 0..2 {
                        let v = f32_at(&d, at + 4 * k) * look.size;
                        put(&mut d, at + 4 * k, v);
                    }
                }
                sized += 1;
            }
            let Some(c) = tint else { continue };
            if COLOUR_CURVES.contains(&prop.id.as_str()) {
                // each key keeps how bright it is (its strongest channel) and its alpha: the fade over its life
                for &at in &prop.values_at {
                    let keep = (0..3).map(|k| f32_at(&d, at + 4 * k)).fold(0.0f32, f32::max);
                    for k in 0..3 {
                        put(&mut d, at + 4 * k, c[k] * keep);
                    }
                }
                coloured += 1;
            } else if name.starts_with("ptxu_Light:m_rgb") {
                for &at in &prop.values_at {
                    for k in 0..3 {
                        put(&mut d, at + 4 * k, c[k]);
                    }
                }
                lit += 1;
            }
        }
    }
    let at = ENTRY.split('/').fold(out.to_path_buf(), |p, s| p.join(s));
    std::fs::create_dir_all(at.parent().unwrap())?;
    std::fs::write(&at, &d).with_context(|| format!("writing {}", at.display()))?;
    Ok(json!({ "entry": ENTRY, "out": at, "sizeCurves": sized, "colourCurves": coloured, "lightColours": lit, "whiteFlames": whitened, "lifeCurves": lasting }))
}

/// The game's backfire pops: recordings of `core.resident/vehicles.extras.awc` that the engines are heard with. A car
/// has one of two kinds, or neither (of 260 cars: 88 bangs, 99 crackles, 73 neither, none both). Found by which engines
/// share them and by their shape (sharp single bangs; runs of fast crackles), not by name: none is known.
pub const POPS_BANK: &str = "core.resident/vehicles.extras.awc";
pub const BANGS: [&str; 13] =
    ["034a6d97", "050a3117", "0922b311", "096b79d8", "0a7f35c8", "0ede7e87", "1030412b", "119283fa", "13a70e52", "16d394aa", "17d55076", "1bcc1862", "1ee624d0"];
pub const CRACKLES: [&str; 11] = ["013133ff", "027a70b3", "04adbaec", "08adc2ed", "0e1ec7f7", "11970ee8", "13ec5969", "18331c25", "1a6f6670", "1bc9634c", "1f5eaa77"];

/// Forza Horizon 6's banks whose names start with `prefix`, by the rest of it (`V8` for `Backfire_V8`). `folder`: the one they are in,
/// else that of the PC's version, which sound mods change (`mediapc`; the game's own are in `media`).
pub fn forza_banks(forza: &Path, folder: Option<&Path>, prefix: &str) -> Result<Vec<(String, std::path::PathBuf)>> {
    let dir = folder.map_or_else(|| forza.join("mediapc").join("audio").join("FMODBanks"), Path::to_path_buf);
    let mut out: Vec<(String, std::path::PathBuf)> = std::fs::read_dir(&dir)
        .with_context(|| format!("no FMODBanks folder in {}", forza.display()))?
        .flatten()
        .filter_map(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            let name = n.strip_prefix(prefix)?.strip_suffix(".assets.bank")?.to_owned();
            Some((name, e.path()))
        })
        .collect();
    out.sort();
    anyhow::ensure!(!out.is_empty(), "no {prefix}*.assets.bank in {}", dir.display());
    Ok(out)
}

/// The backfires, and the blow-off valves.
pub const POPS: &str = "Backfire_";
pub const VALVES: &str = "BOV_";

/// The sounds of the Forza bank `name` (or of all of them), as WAV files in `out/<bank>/`.
pub fn forza_sounds(forza: &Path, folder: Option<&Path>, prefix: &str, name: Option<&str>, out: &Path) -> Result<Value> {
    let banks: Vec<_> = forza_banks(forza, folder, prefix)?.into_iter().filter(|b| name.is_none_or(|n| b.0.eq_ignore_ascii_case(n))).collect();
    anyhow::ensure!(!banks.is_empty(), "Forza has no bank {prefix}{}", name.unwrap_or(""));
    let mut read = Vec::new();
    for (bank, path) in &banks {
        read.push((bank.clone(), crate::fsb5::samples(&std::fs::read(path).with_context(|| format!("reading {}", path.display()))?)?));
    }
    let mut wanted: Vec<u32> = read.iter().flat_map(|b| b.1.iter().map(|s| s.setup)).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let headers = crate::fsb5::setup_headers(&forza.join("forzahorizon6.exe"), &wanted)?;
    let mut list = Vec::new();
    for (bank, sounds) in read {
        let dir = out.join(&bank);
        std::fs::create_dir_all(&dir)?;
        let mut done = Vec::new();
        for (i, s) in sounds.iter().enumerate() {
            let x = crate::fsb5::decode(s, &headers[&s.setup])?;
            let file = dir.join(format!("{:02} {}.wav", i + 1, s.name.replace(['/', '\\', ':'], "_")));
            std::fs::write(&file, crate::audio_file::wav(&x, s.channels as u16, s.rate)).with_context(|| format!("writing {}", file.display()))?;
            done.push(json!({ "name": s.name, "file": file, "seconds": s.length as f64 / f64::from(s.rate), "channels": s.channels, "rate": s.rate }));
        }
        list.push(json!({ "bank": bank, "sounds": done }));
    }
    Ok(json!({ "banks": list }))
}

/// Decibels a pop of Forza's is made louder than the game's own it replaces, by loudness (its peaks rounded off).
pub const POPS_GAIN: f32 = 6.0;

/// The pictures the game draws the backfire's flame with (in its loose texture stores): grey masks, which the game
/// colours through a ramp (`FLAME` black to red, orange, yellow and white; `WHITE_FLAME` black to white, for a flame of
/// another colour). `side`: four flame tongues side by side; `top`: four puffs, two by two; `linger`: 32 frames of
/// flicker, eight by four.
pub const FLAME_PICTURES: [(&str, u64); 5] = [
    ("side", 0x7bae_5919_0d73_3de4),
    ("top", 0x867a_407a_9bb1_d47b),
    ("linger", 0x6006_e579_d6aa_3347),
    ("ramp", 0xc409_498b_4c09_288b),
    ("white", WHITE_FLAME),
];

/// Writes the flame's pictures into `out` as `<name>.rgba`: width and height (u32 each), then the pixels (RGBA, 8 bits); and the effect's
/// recipe (`info`) as `recipe.json`: how the pictures grow, move, colour and fade.
pub fn flame_pictures(reader: &Reader, game: &Path, out: &Path) -> Result<Value> {
    let stores = sixng_core::ttpf::global(game);
    std::fs::create_dir_all(out)?;
    std::fs::write(out.join("recipe.json"), serde_json::to_vec(&info(reader, game)?)?)?;
    let mut made = Vec::new();
    for (name, hash) in FLAME_PICTURES {
        let (store, t) = stores.get(hash).with_context(|| format!("the flame's picture {hash:016x} isn't in the game's texture stores"))?;
        let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t)?, 0)?;
        let mut file = Vec::with_capacity(8 + rgba.len());
        file.extend_from_slice(&w.to_le_bytes());
        file.extend_from_slice(&h.to_le_bytes());
        file.extend_from_slice(&rgba);
        let to = out.join(format!("{name}.rgba"));
        std::fs::write(&to, file).with_context(|| format!("writing {}", to.display()))?;
        made.push(json!({ "name": name, "file": to, "width": w, "height": h }));
    }
    Ok(json!({ "pictures": made }))
}

/// Writes the patterns that lamps shine into `out` as `<name>.beam`: width and height (u32 each), then red, green and blue of each pixel (f32), in the
/// largest size of at most `most` pixels across. Their brightest places are far over 1 (BC6H). One that isn't there is left out.
pub fn beams(game: &Path, list: &[(String, u64)], most: u32, out: &Path) -> Result<Value> {
    let stores = sixng_core::ttpf::global(game);
    std::fs::create_dir_all(out)?;
    let mut made = Vec::new();
    for (name, hash) in list {
        let Some((store, t)) = stores.get(*hash) else { continue };
        let data = store.data(t)?;
        // the size asked for, or, of one kept in one size, that one
        let smaller = (0..8).find(|m| (t.width >> m).max(t.height >> m) <= most).unwrap_or(0);
        let read = |mip: u32| -> Result<(Vec<f32>, u32, u32)> {
            if let Ok((v, channels, w, h)) = sixng_core::ttpf::decode_float_slice(t, &data, mip, 0) {
                return Ok((v.chunks(channels as usize).flat_map(|p| [0, 1, 2].map(|k| p.get(k).copied().unwrap_or(p[0]))).collect(), w, h));
            }
            let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &data, mip)?;
            Ok((rgba.chunks(4).flat_map(|p| [0, 1, 2].map(|k| f32::from(p[k]) / 255.0)).collect(), w, h))
        };
        let (mut rgb, mut w, mut h) = read(smaller).or_else(|_| read(0))?;
        while w.max(h) > most && w > 1 && h > 1 {
            let (nw, nh) = (w / 2, h / 2);
            rgb = (0..nh).flat_map(|y| (0..nw).flat_map(move |x| (0..3u32).map(move |k| (x, y, k)))).map(|(x, y, k)| {
                [(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|(a, b)| rgb[(((2 * y + b) * w + 2 * x + a) * 3 + k) as usize]).sum::<f32>() / 4.0
            }).collect();
            (w, h) = (nw, nh);
        }
        let file: Vec<u8> = w.to_le_bytes().into_iter().chain(h.to_le_bytes()).chain(rgb.iter().take((w * h * 3) as usize).flat_map(|v| v.max(0.0).to_le_bytes())).collect();
        let to = out.join(format!("{name}.beam"));
        std::fs::write(&to, file).with_context(|| format!("writing {}", to.display()))?;
        made.push(json!({ "name": name, "width": w, "height": h, "most": rgb.iter().copied().fold(0.0, f32::max) }));
    }
    Ok(json!({ "pictures": made }))
}

/// The WAV files of a folder (as `forza_sounds` writes a bank's), in order.
pub fn wavs(from: &Path) -> Result<Vec<std::path::PathBuf>> {
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(from)
        .with_context(|| format!("reading {}", from.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav")))
        .collect();
    files.sort();
    Ok(files)
}

/// Which pops an engine object of the sound index leads to: `bangs`, `crackles` or `none` (no car has both).
pub fn kind_of(index: &Value, object: &str) -> &'static str {
    let ids: Vec<&str> = index["objects"][object]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r.as_u64())
        .map(|n| &index["recordings"][n as usize])
        .filter(|r| r["bank"] == POPS_BANK)
        .filter_map(|r| r["id"].as_str())
        .collect();
    if ids.iter().any(|id| BANGS.contains(id)) {
        "bangs"
    } else if ids.iter().any(|id| CRACKLES.contains(id)) {
        "crackles"
    } else {
        "none"
    }
}

/// The pops as the game will play them, as WAV files in `out`: Forza's sounds in `from` put in as a mod puts them
/// (`backfire-pops`), or the game's own; `kind` both, bangs or crackles. With `car`: which pops it has.
pub fn try_pops(ctx: (&Path, Option<std::path::PathBuf>, &Path), from: Option<&Path>, kind: &str, gain: f32, car: Option<(&str, Option<&Path>)>, out: &Path) -> Result<Value> {
    let (game, names, index_dir) = ctx;
    let (bangs, crackles) = (kind != "crackles", kind != "bangs");
    let changes: Vec<crate::sounds::Change> = match from {
        Some(dir) => serde_json::from_value(pops_plan(&wavs(dir)?, bangs, crackles, gain)?["sounds"].take())?,
        None => Vec::new(),
    };
    let own: Vec<&str> = if from.is_some() {
        Vec::new()
    } else {
        BANGS.iter().filter(|_| bangs).chain(CRACKLES.iter().filter(|_| crackles)).copied().collect()
    };
    let mut pops = crate::sounds::try_all(game, names.clone(), POPS_BANK, &changes, &own, out)?;
    for p in &mut pops {
        let bang = p["id"].as_str().is_some_and(|id| BANGS.contains(&id));
        p["kind"] = json!(if bang { "bang" } else { "crackle" });
    }
    let car = match car {
        Some((name, folder)) => {
            let index = crate::sounds::index(game, names, index_dir)?;
            crate::sounds::heard_engine(&index, name, folder)?.0.map(|o| kind_of(&index, &o))
        }
        None => None,
    };
    Ok(json!({ "pops": pops, "car": car }))
}

/// A Sound Editor plan that puts the WAV files `files` in the place of the game's pops (`bangs`, `crackles` or both),
/// each recording given the file nearest it in its place among them by length.
pub fn pops_plan(files: &[std::path::PathBuf], bangs: bool, crackles: bool, gain: f32) -> Result<Value> {
    anyhow::ensure!(!files.is_empty(), "no sounds for the pops");
    anyhow::ensure!(bangs || crackles, "neither the bangs nor the crackles");
    let mut by_length: Vec<(f64, &std::path::PathBuf)> =
        files.iter().map(|f| Ok((crate::audio_file::Sound::read(f).map(|s| s.samples.len() as f64 / s.channels as f64 / f64::from(s.rate))?, f))).collect::<Result<_>>()?;
    by_length.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sounds = Vec::new();
    for (on, ids) in [(bangs, &BANGS[..]), (crackles, &CRACKLES[..])] {
        if !on {
            continue;
        }
        let m = ids.len();
        for (i, id) in ids.iter().enumerate() {
            let k = if m < 2 { 0 } else { (i * (by_length.len() - 1) + (m - 1) / 2) / (m - 1) };
            sounds.push(json!({ "bank": POPS_BANK, "id": id, "file": by_length[k].1, "gain": gain }));
        }
    }
    Ok(json!({ "sounds": sounds }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pop_gets_a_sound_and_the_shortest_and_longest_are_used() {
        let dir = std::env::temp_dir().join(format!("vcs-backfire-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<std::path::PathBuf> = [0.1f32, 0.3, 0.6]
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let f = dir.join(format!("{i}.wav"));
                let x: Vec<f32> = (0..(s * 48000.0) as usize).map(|k| (k as f32 * 0.05).sin() * 0.5).collect();
                std::fs::write(&f, crate::audio_file::wav(&x, 1, 48000)).unwrap();
                f
            })
            .collect();
        let plan = pops_plan(&files, true, true, 0.0).unwrap();
        let sounds = plan["sounds"].as_array().unwrap();
        assert_eq!(sounds.len(), BANGS.len() + CRACKLES.len());
        let used: std::collections::HashSet<&str> = sounds.iter().map(|s| s["file"].as_str().unwrap()).collect();
        assert_eq!(used.len(), 3);
        assert_eq!(pops_plan(&files, false, true, 0.0).unwrap()["sounds"].as_array().unwrap().len(), CRACKLES.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With VCS_BACKFIRE_BANK (a built vehicles.extras.awc) and VCS_BACKFIRE_WAV (the file that went into 0a7f35c8):
    /// the recording in the bank is that sound.
    #[test]
    #[ignore]
    fn a_built_bank_has_the_forza_pop() {
        let bank = crate::bank::Bank::new(std::fs::read(std::env::var("VCS_BACKFIRE_BANK").unwrap()).unwrap()).unwrap();
        let (head, x) = bank.decode(0x0a7f_35c8).unwrap();
        let want = crate::audio_file::Sound::read(std::path::Path::new(&std::env::var("VCS_BACKFIRE_WAV").unwrap())).unwrap();
        let want = want.to(usize::from(head.channels), head.rate, 0.0, None).unwrap();
        let n = x.len().min(want.len());
        let dot: f32 = x[..n].iter().zip(&want[..n]).map(|(a, b)| a * b).sum();
        let norm = (x[..n].iter().map(|a| a * a).sum::<f32>() * want[..n].iter().map(|b| b * b).sum::<f32>()).sqrt();
        eprintln!("{} samples, {} wanted, likeness {:.3}", x.len(), want.len(), dot / norm);
        assert!(dot / norm > 0.9);
    }
}
