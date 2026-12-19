//! The outfit editor: what a person can wear, in which colours, on which body, and the result as one rigged GLB.
//!
//! An outfit of the game's list is a set of items; each finds a drawable and says how it is finished there: a row of a
//! tint palette, the colours of a garment preset, the face of a head, textures swapped for others. The same drawable
//! comes back with other finishes in other outfits: those are its variants. A person's drawables carry the tag of
//! their fit (`fr1`): whatever else carries it hangs on the same skeleton, and can replace a piece.
//!
//! Hair, brows and beards are strands ([`crate::hair`]). Not drawn: the second and third tints (how the game mixes
//! them is not known), and the hiding of skin under clothes.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use sixng_core::export::{ExportOptions, Workspace};
use sixng_core::scan::{ArchiveIndex, Entry};
use sixng_core::{bodyshape, hairlink, outfit, pedlook, pedtint};

use crate::characters::{CHARACTER_PARTS, label_of_word, parts_index, prepare_outfits};
use crate::hair;
use crate::model::{options, stores_version, version};

/// The archive holding the tint palettes.
pub const PALETTE_ARCHIVE: &str = "textures.rpf";

/// A row of a palette for each of the three tints (255: none). Only the first is drawn.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Tint {
    /// Hash of the palette's name, 8 hex digits.
    pub palette: String,
    pub rows: [u8; 3],
}

/// How a piece is finished, over its drawable's own materials.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Finish {
    pub tint: Option<Tint>,
    /// Colours of its garment preset, per sub-material; they win over the tint.
    pub colours: Vec<Option<[u8; 3]>>,
    /// Faces a head may take (colour and normal textures, hex), best first.
    pub skins: Vec<(String, String)>,
    /// Textures swapped for others (hex).
    pub remap: Vec<(String, String)>,
}

/// One piece of an outfit.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Piece {
    /// Where it is worn: `top`, `feet`, `hat`… One piece a slot (a second one gets a number).
    pub slot: String,
    /// Offset of its drawable in `packs.rpf`.
    pub offset: u64,
    pub name: String,
    pub label: String,
    pub finish: Finish,
    /// The word of its colour, when its item has one (`black`, `khaki`).
    pub colour: Option<String>,
}

/// One outfit of the game's list.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dressed {
    pub id: String,
    pub label: String,
    /// The body-shape preset the game gives it, by name.
    pub body_shape: Option<String>,
    pub pieces: Vec<Piece>,
    /// Its hair, brows, lashes and beard, those whose strands are known.
    pub hair: Vec<HairPiece>,
    /// Strand pieces whose strands are not known, and items no drawable was found for.
    pub strands: usize,
    pub unresolved: usize,
}

/// Hair an outfit comes with.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HairPiece {
    /// `hair`, `brows`, `lashes`, `beard`…
    pub slot: String,
    /// The style ([`crate::hair::Style`]).
    pub name: String,
    /// The game's colour for it, when it names one.
    pub preset: Option<String>,
    pub confidence: f32,
}

/// An outfit as a model.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutfitModel {
    /// What the 3D view loads: the GLB, or a manifest of it and its hair.
    pub model: PathBuf,
    /// The rigged GLB, and the hair's.
    pub glb: PathBuf,
    pub hair: Vec<PathBuf>,
    /// Styles that could not be grown, and why.
    pub missing: Vec<String>,
}

/// What a person is dressed in by the game.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Wardrobe {
    /// Tag of the body its drawables fit (`fr1`).
    pub fit: Option<String>,
    pub outfits: Vec<Dressed>,
    /// How the outfits were found when the list does not name this person.
    pub note: Option<String>,
}

/// A drawable that fits the same body.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub slot: String,
    pub offset: u64,
    pub name: String,
    pub label: String,
    /// The character it is named after; none for what anyone wears.
    pub owner: Option<String>,
}

/// A tint palette, and the colour each of its rows gives at mid shade (`#rrggbb`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Palette {
    pub hash: String,
    pub name: String,
    pub rows: Vec<String>,
}

/// A piece as it is to be worn.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Choice {
    pub offset: u64,
    #[serde(default)]
    pub finish: Finish,
}

/// The biggest copy of every named drawable, by lower-case name.
fn drawables(index: &ArchiveIndex) -> BTreeMap<String, &Entry> {
    outfit::dedupe(
        index
            .entries
            .iter()
            .filter(|entry| entry.rtype.as_deref() == Some("dr"))
            .filter_map(|entry| Some((entry.name.as_ref()?.to_ascii_lowercase(), entry))),
    )
}

fn finish_of(part: &pedlook::LookPart) -> Finish {
    Finish {
        tint: part.tint.as_ref().map(|tint| Tint {
            palette: tint.palette.clone(),
            rows: tint.rows,
        }),
        // A flat colour of the item's own state takes the preset's place.
        colours: if part.colour.is_none() {
            part.preset_colours.clone()
        } else {
            Vec::new()
        },
        skins: if part.slot == "head" {
            part.skins.clone()
        } else {
            Vec::new()
        },
        remap: part.tex_remap.clone(),
    }
}

/// A slot's name, numbered when the outfit already fills it.
fn numbered(seen: &mut HashMap<String, usize>, slot: &str) -> String {
    let count = seen.entry(slot.to_owned()).or_default();
    *count += 1;
    if *count == 1 {
        slot.to_owned()
    } else {
        format!("{slot} {count}")
    }
}

fn dressed(
    look: &pedlook::Look,
    by_name: &BTreeMap<String, &Entry>,
    links: Option<&hairlink::HairLinks>,
) -> Vec<Dressed> {
    look.outfits
        .iter()
        .map(|outfit| {
            let mut seen = HashMap::new();
            let pieces: Vec<Piece> = outfit
                .parts
                .iter()
                .filter(|part| !part.strands)
                .filter_map(|part| {
                    let entry = by_name.get(&part.drawable)?;
                    Some(Piece {
                        slot: numbered(&mut seen, &part.slot),
                        offset: entry.off,
                        name: part.drawable.clone(),
                        label: label_of_word(pedlook::item_word(&part.drawable)),
                        finish: finish_of(part),
                        colour: part.colour_tag.map(str::to_owned),
                    })
                })
                .collect();
            let strands = outfit.parts.iter().filter(|part| part.strands).count();
            let mut seen = HashMap::new();
            let hair: Vec<HairPiece> = outfit
                .parts
                .iter()
                // Body hair is fine fuzz in the game: at the width of hair it reads as fur.
                .filter(|part| part.strands && part.slot != "body hair")
                .filter_map(|part| {
                    let (name, confidence) = hair::marker_of(links?, part, look.fit.as_deref())?;
                    (confidence >= hair::SURE).then(|| HairPiece {
                        slot: numbered(&mut seen, &part.slot),
                        name,
                        preset: part.hair_preset.clone(),
                        confidence,
                    })
                })
                .collect();
            Dressed {
                id: outfit.id.clone(),
                label: if outfit.label.is_empty() {
                    format!("outfit {}", outfit.id)
                } else {
                    outfit.label.clone()
                },
                // Some presets only say that there is one.
                body_shape: outfit
                    .body_shape
                    .clone()
                    .filter(|name| !matches!(name.as_str(), "true" | "false")),
                strands: strands - hair.len(),
                hair,
                unresolved: outfit.unresolved.len(),
                pieces,
            }
        })
        .filter(|outfit| !outfit.pieces.is_empty())
        .collect()
}

/// What the game dresses `name` in. The very first call reads the whole wardrobe (minutes).
pub fn wardrobe(game_root: &Path, work_dir: &Path, name: &str) -> Result<Wardrobe> {
    let (workspace, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    let name = name.to_ascii_lowercase();
    ensure!(
        !outfit::is_animal(&name),
        "animals have no outfits: their parts make them"
    );
    prepare_outfits(game_root, work_dir, |_, _| {})?;
    let archive = workspace.resolve(CHARACTER_PARTS)?;
    let look = pedlook::look(game_root, &archive, &index, &name).map_err(|error| anyhow!(error))?;
    // Hair is a help: without it one still dresses.
    let links = hair::links(game_root, work_dir).ok();
    let outfits = dressed(&look, &drawables(&index), links);
    ensure!(
        !outfits.is_empty(),
        "none of the parts of {name}'s outfits were found in {CHARACTER_PARTS}"
    );
    // The list may not say the fit: the pieces do.
    let fit = look.fit.clone().or_else(|| {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for fit in outfits
            .iter()
            .flat_map(|outfit| &outfit.pieces)
            .filter_map(|piece| fit_of(&piece.name))
        {
            *counts.entry(fit.to_owned()).or_default() += 1;
        }
        counts.into_iter().max_by_key(|(_, count)| *count).map(|(fit, _)| fit)
    });
    Ok(Wardrobe {
        fit,
        outfits,
        note: look.note,
    })
}

/// The fit tag of a drawable's name.
fn fit_of(name: &str) -> Option<&str> {
    name.split('_').find(|token| outfit::is_fit(token))
}

/// Whether a drawable is a piece one wears whole: not the cut copy worn under another, not the first-person one, and
/// not the marker of strand hair.
fn is_whole(name: &str) -> bool {
    !name.contains("_cull")
        && !name.ends_with("_fp")
        && !name.contains("_fp_")
        && !pedlook::is_strand_word(pedlook::item_word(name))
}

/// Every drawable that hangs on the body `fit`, by slot and name.
pub fn candidates(game_root: &Path, work_dir: &Path, fit: &str) -> Result<Vec<Candidate>> {
    let (_, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    ensure!(outfit::is_fit(fit), "{fit} is not the tag of a body");
    let mut found: Vec<Candidate> = drawables(&index)
        .into_iter()
        .filter(|(name, _)| fit_of(name) == Some(fit) && is_whole(name))
        .map(|(name, entry)| Candidate {
            slot: pedlook::slot_of(&name),
            offset: entry.off,
            label: label_of_word(pedlook::item_word(&name)),
            owner: outfit::outfit_prefix(&name),
            name,
        })
        .collect();
    found.sort_by(|a, b| (&a.slot, &a.name).cmp(&(&b.slot, &b.name)));
    Ok(found)
}

/// The tint palettes of `textures.rpf` (which must have been scanned), by name.
pub fn palettes(game_root: &Path, work_dir: &Path) -> Result<Vec<Palette>> {
    let _ = Workspace::new(game_root, work_dir);
    let loaded = pedtint::palettes(game_root).map_err(|error| anyhow!(error))?;
    let mut list: Vec<Palette> = loaded
        .iter()
        .map(|(hash, palette)| Palette {
            hash: format!("{hash:08x}"),
            name: pedtint::palette_name(*hash).map_or_else(|| format!("{hash:08x}"), str::to_owned),
            // Row 255 is "no tint".
            rows: (0..=254u8)
                .take(palette.h)
                .map(|row| {
                    let [r, g, b] = palette.sample(row, 128);
                    format!("#{r:02x}{g:02x}{b:02x}")
                })
                .collect(),
        })
        .collect();
    list.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(list)
}

/// The sliders of the body: their names, and whether each goes below zero.
pub fn body_controls() -> Vec<(String, bool)> {
    // The spec's two words for all of them are how their names are known.
    let named = |spec: &str| bodyshape::parse_spec(spec).unwrap_or_default();
    let mut controls: Vec<(String, bool)> = named("allweight=1").into_iter().map(|(name, _)| (name, true)).collect();
    controls.extend(named("allmuscle=1").into_iter().map(|(name, _)| (name, false)));
    controls
}

fn parse_hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text, 16).ok()
}

/// Puts the finishes of `pieces` (by lower-case drawable name) and the body into what an export is told.
fn finish_options(base: &mut ExportOptions, pieces: &[(String, &Finish)], body: &[(String, f32)]) -> Result<()> {
    for (name, finish) in pieces {
        if let Some(tint) = &finish.tint
            && let Ok(palette) = u32::from_str_radix(&tint.palette, 16)
        {
            base.ped_tints.insert(name.clone(), (palette, tint.rows));
        }
        if finish.colours.iter().any(Option::is_some) {
            base.part_colours.insert(name.clone(), finish.colours.clone());
        }
        let skins: Vec<(u64, u64)> = finish
            .skins
            .iter()
            .filter_map(|(colour, normal)| Some((parse_hex(colour)?, parse_hex(normal).unwrap_or(0))))
            .collect();
        if !skins.is_empty() {
            base.part_skins.insert(name.clone(), skins);
        }
        for (from, to) in &finish.remap {
            if let (Some(from), Some(to)) = (parse_hex(from), parse_hex(to)) {
                base.part_remap.entry(name.clone()).or_default().insert(from, to);
            }
        }
    }
    let spec: Vec<String> = body
        .iter()
        .filter(|(_, value)| value.is_finite() && value.abs() > 0.001)
        .map(|(name, value)| format!("{name}={value:.3}"))
        .collect();
    base.body_shape = bodyshape::parse_spec(&spec.join(",")).map_err(|error| anyhow!(error))?;
    Ok(())
}

/// A number for a look: the same pieces, finishes and body give the same one.
fn look_key(pieces: &[Choice], body: &[(String, f32)]) -> Result<u64> {
    let mut pieces = pieces.to_vec();
    pieces.sort_by_key(|piece| piece.offset);
    let mut body: Vec<(String, f32)> = body.iter().filter(|(_, value)| value.abs() > 0.001).cloned().collect();
    body.sort_by(|a, b| a.0.cmp(&b.0));
    // The number goes up when the same look comes out different: 1 = textures are swapped part by part.
    let text = serde_json::to_string(&(1, pieces, body))?;
    Ok(text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    }))
}

/// Assemblies under way: one at a time, so a burst of edits does not export the same textures in parallel.
fn one_at_a_time() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(Mutex::default)
}

/// `name` wearing `pieces` on the body `body` (controls and values), as one rigged GLB. Kept in `<work>/characters`
/// with the textures its looks share, until the archives it comes from change.
pub fn outfit_glb(
    game_root: &Path,
    work_dir: &Path,
    name: &str,
    pieces: &[Choice],
    body: &[(String, f32)],
) -> Result<PathBuf> {
    ensure!(!pieces.is_empty(), "nothing is worn");
    crate::model::prune_stale_exports(game_root, work_dir);
    let name = crate::export::file_name(&name.to_ascii_lowercase());
    let (workspace, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    let out = work_dir
        .join("characters")
        .join(format!(
            "{}_{}_still",
            version(&game_root.join(CHARACTER_PARTS)),
            stores_version(game_root)
        ))
        .join(&name)
        .join(format!("outfit_{:016x}.glb", look_key(pieces, body)?));
    let _one = one_at_a_time().lock().unwrap_or_else(PoisonError::into_inner);
    if out.is_file() {
        return Ok(out);
    }
    let mut seen = std::collections::HashSet::new();
    let worn: Vec<(&Entry, &Finish)> = pieces
        .iter()
        .filter(|piece| seen.insert(piece.offset))
        .map(|piece| {
            index
                .entries
                .iter()
                .find(|entry| entry.off == piece.offset && entry.rtype.as_deref() == Some("dr"))
                .map(|entry| (entry, &piece.finish))
                .with_context(|| format!("no part at {:#x} in {CHARACTER_PARTS}", piece.offset))
        })
        .collect::<Result<_>>()?;
    let finishes: Vec<(String, &Finish)> = worn
        .iter()
        .map(|(entry, finish)| (entry.name.clone().unwrap_or_default().to_ascii_lowercase(), *finish))
        .collect();
    let selection: Vec<&Entry> = worn.iter().map(|(entry, _)| *entry).collect();
    let archive = workspace.resolve(CHARACTER_PARTS)?;
    let folder = out.parent().context("the outfit's path has no folder")?;
    for force in [false, true] {
        let mut told = options(folder, force)?;
        finish_options(&mut told, &finishes, body)?;
        outfit::export_outfit(&archive, &selection, &name, &out, &told, &[], false, true)?;
        if out.is_file() {
            return Ok(out);
        }
    }
    Err(anyhow!("SixNG exported no mesh for this outfit"))
}

/// `name` dressed ([`outfit_glb`]) with its hair: `fit` is the body's tag.
pub fn outfit_model(
    game_root: &Path,
    work_dir: &Path,
    name: &str,
    pieces: &[Choice],
    body: &[(String, f32)],
    fit: Option<&str>,
    worn: &[hair::Worn],
) -> Result<OutfitModel> {
    let glb = outfit_glb(game_root, work_dir, name, pieces, body)?;
    let mut grown = Vec::new();
    let mut missing = Vec::new();
    for style in worn {
        match hair::style_glbs(game_root, work_dir, fit, style) {
            Ok(files) => grown.extend(files),
            Err(error) => missing.push(format!("{}: {error:#}", style.name)),
        }
    }
    if grown.is_empty() {
        return Ok(OutfitModel {
            model: glb.clone(),
            glb,
            hair: grown,
            missing,
        });
    }
    // Both stand in the same space: a manifest places them as they are.
    let key = grown.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, file| {
        file.to_string_lossy().bytes().fold(hash, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        })
    });
    let stem = glb.file_stem().unwrap_or_default().to_string_lossy();
    let model = glb.with_file_name(format!("{stem}_{key:016x}.outfit.json"));
    let identity: [f32; 16] = std::array::from_fn(|index| if index % 5 == 0 { 1.0 } else { 0.0 });
    let models: Vec<serde_json::Value> = std::iter::once(&glb)
        .chain(&grown)
        .map(|file| serde_json::json!({ "name": file.file_stem().unwrap_or_default().to_string_lossy(), "glb": file, "matrix": identity }))
        .collect();
    std::fs::write(
        &model,
        serde_json::to_vec(&serde_json::json!({ "kind": "openvi.assembly", "name": name, "models": models }))?,
    )?;
    Ok(OutfitModel {
        model,
        glb,
        hair: grown,
        missing,
    })
}

/// Copies the GLB `glb` and the textures it names into `dest`, as `<dest>/<name>.glb` and `<dest>/textures`; returns
/// the GLB. Its folder holds every look of the character: only what this one uses goes.
pub fn copy_glb(glb: &Path, dest: &Path, name: &str) -> Result<PathBuf> {
    let bytes = std::fs::read(glb)?;
    let folder = glb.parent().context("the export has no folder")?;
    for uri in image_uris(&bytes)? {
        let relative: PathBuf = uri
            .split('/')
            .filter(|part| !part.is_empty() && *part != "..")
            .collect();
        let source = folder.join(&relative);
        if !source.is_file() {
            continue;
        }
        let target = dest.join(&relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source, target)?;
    }
    std::fs::create_dir_all(dest)?;
    let target = dest.join(format!("{}.glb", crate::export::file_name(name)));
    std::fs::write(&target, bytes)?;
    Ok(target)
}

/// The image files a GLB names.
fn image_uris(glb: &[u8]) -> Result<Vec<String>> {
    ensure!(glb.get(..4) == Some(b"glTF"), "this is not a GLB");
    let length = glb
        .get(12..16)
        .and_then(|bytes| bytes.try_into().ok())
        .map(u32::from_le_bytes)
        .context("this GLB is cut short")?;
    let json = glb.get(20..20 + length as usize).context("this GLB is cut short")?;
    let json: serde_json::Value = serde_json::from_slice(json)?;
    Ok(json["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|image| image["uri"].as_str())
        .filter(|uri| !uri.starts_with("data:"))
        .map(|uri| uri.replace('\\', "/").replace("%20", " "))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tint(row: u8) -> Finish {
        Finish {
            tint: Some(Tint {
                palette: "0000abcd".into(),
                rows: [row, 255, 255],
            }),
            ..Finish::default()
        }
    }

    #[test]
    fn a_look_is_told_apart_by_its_pieces_finishes_and_body() {
        let one = Choice {
            offset: 1,
            finish: tint(3),
        };
        let two = Choice {
            offset: 2,
            finish: Finish::default(),
        };
        let key = |pieces: &[Choice], body: &[(String, f32)]| look_key(pieces, body).unwrap();
        let base = key(&[one.clone(), two.clone()], &[]);
        assert_eq!(base, key(&[two.clone(), one.clone()], &[("gcbutt".into(), 0.0)]));
        let other = Choice {
            offset: 1,
            finish: tint(4),
        };
        assert_ne!(base, key(&[other, two.clone()], &[]));
        assert_ne!(base, key(&[one, two], &[("gcweightbelly".into(), 0.5)]));
    }

    #[test]
    fn finishes_reach_the_export_by_drawable() {
        let mut finish = tint(9);
        finish.colours = vec![None, Some([1, 2, 3])];
        finish.remap = vec![
            ("00000000000000aa".into(), "00000000000000bb".into()),
            ("zz".into(), "1".into()),
        ];
        finish.skins = vec![("10".into(), "none".into())];
        let mut told = options(Path::new("out"), false).unwrap();
        finish_options(
            &mut told,
            &[("top_fr1_001".into(), &finish)],
            &[("gcweightbelly".into(), 2.0)],
        )
        .unwrap();
        assert_eq!(told.ped_tints["top_fr1_001"], (0xabcd, [9, 255, 255]));
        assert_eq!(told.part_colours["top_fr1_001"], [None, Some([1, 2, 3])]);
        assert!(told.tex_remap.is_empty());
        assert_eq!(told.part_remap["top_fr1_001"], HashMap::from([(0xaa, 0xbb)]));
        assert_eq!(told.part_skins["top_fr1_001"], [(0x10, 0)]);
        // Out of range: held to the slider's end.
        assert_eq!(told.body_shape, [("gcweightbelly".to_owned(), 1.0)]);
        assert!(finish_options(&mut told, &[], &[("nothing".into(), 1.0)]).is_err());
    }

    #[test]
    fn pieces_are_whole_and_know_their_fit() {
        assert_eq!(fit_of("shoessneakers_fr1_054_low"), Some("fr1"));
        assert_eq!(fit_of("prop_bench"), None);
        assert!(is_whole("tshirtcrewneck_mr1_004_full"));
        assert!(!is_whole("hand_fr1_000_nude_cull") && !is_whole("hairbob_fr1_001_full"));
        let mut seen = HashMap::new();
        assert_eq!(numbered(&mut seen, "hat"), "hat");
        assert_eq!(numbered(&mut seen, "hat"), "hat 2");
        assert!(
            body_controls()
                .iter()
                .any(|(name, below)| name == "gcweightbelly" && *below)
        );
    }

    #[test]
    fn copies_a_look_with_only_its_textures() {
        let dir = std::env::temp_dir().join(format!("openvi-outfit-copy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("textures")).unwrap();
        let json = br#"{"images":[{"uri":"textures/a.png"},{"uri":"textures/gone.png"},{"uri":"data:x"}]}"#;
        let mut glb = b"glTF".to_vec();
        glb.extend([0u8; 8]);
        glb.extend(u32::try_from(json.len()).unwrap().to_le_bytes());
        glb.extend(b"JSON");
        glb.extend(json);
        std::fs::write(dir.join("outfit_1.glb"), &glb).unwrap();
        std::fs::write(dir.join("textures").join("a.png"), b"a").unwrap();
        std::fs::write(dir.join("textures").join("other.png"), b"b").unwrap();
        let out = dir.join("out");
        let copied = copy_glb(&dir.join("outfit_1.glb"), &out, "my look").unwrap();
        let (has, other) = (
            out.join("textures").join("a.png").is_file(),
            out.join("textures").join("other.png").is_file(),
        );
        let refused = copy_glb(&dir.join("textures").join("a.png"), &out, "x").is_err();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(copied.ends_with("my look.glb") && has && !other && refused);
    }

    #[test]
    fn needs_the_parts_archive() {
        let root = std::env::temp_dir().join(format!("openvi-outfits-none-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let result = candidates(&root, &root.join("work"), "fr1");
        std::fs::remove_dir_all(&root).unwrap();
        assert!(result.is_err());
    }
}
