//! Hair on people: strands, which the game grows from guides. Which strands are whose is stored nowhere: SixNG places
//! them by names, order and shape, with a confidence. A style is grown whole (as the game's own program grows it) into
//! ribbons, in the two colours of a hair preset or in one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use serde::{Deserialize, Serialize};
use sixng_core::export::Workspace;
use sixng_core::groom::{self, Groom};
use sixng_core::{hairlink, hairtone, pedlook};

use crate::characters::{CHARACTER_PARTS, parts_index};
use crate::model::{stores_version, version};

/// The archive holding the hair colours.
pub const COLOUR_ARCHIVE: &str = "data.rpf";

/// Under this, which strands a style is made of is a guess.
pub const SURE: f32 = 0.5;

/// Most strands grown for one style: more is not seen, and weighs on the view.
const STRANDS: f32 = 45_000.0;

/// Most points of one style's ribbons.
const POINTS: f32 = 350_000.0;

/// A hair style (or beard, brows, lashes) one can wear.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Its marker's drawable: the handle [`style_glbs`] takes.
    pub name: String,
    /// `hair`, `beard`, `brows`, `lashes` or `body`.
    pub part: String,
    pub label: String,
    /// How sure its strands are its own, from 0 to 1.
    pub confidence: f32,
}

/// A hair colour of the game, and its two colours as shown (`#rrggbb`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HairColour {
    /// Hash of its name, 8 hex digits.
    pub hash: String,
    pub name: String,
    pub colours: [String; 2],
}

/// A style as it is to be worn.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct Worn {
    pub name: String,
    /// A hair colour of the game (its hash).
    pub preset: Option<String>,
    /// A colour of one's own, which wins.
    pub colour: Option<[u8; 3]>,
}

/// The words of a marker's name around its fit, as a label: `cs_ali_hairlob_fr1_018_wavy_l08_…` is
/// `hairlob wavy 018, ali`.
fn label_of(name: &str) -> String {
    let words: Vec<&str> = name.trim_end_matches("_full").split('_').collect();
    let at = words.iter().position(|word| sixng_core::outfit::is_fit(word));
    let Some(at) = at else { return name.to_owned() };
    let style = pedlook::item_word(name);
    let rest: Vec<&str> = words[at + 1..].iter().copied().take(2).collect();
    let label = match rest.as_slice() {
        [number, look] => format!("{style} {look} {number}"),
        _ => [&[style], rest.as_slice()].concat().join(" "),
    };
    let owner: Vec<&str> = words[..at.saturating_sub(1)]
        .iter()
        .copied()
        .filter(|word| *word != "cs")
        .collect();
    if owner.is_empty() {
        label
    } else {
        format!("{label}, {}", owner.join(" "))
    }
}

/// Every style placed for the body `fit`, the sure ones first; under [`SURE`], the strands are a guess. The first call works for a minute or
/// more; then it is kept in the work folder.
pub fn styles(game_root: &Path, work_dir: &Path, fit: &str) -> Result<Vec<Style>> {
    let (workspace, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    let archive = workspace.resolve(CHARACTER_PARTS)?;
    let links = hairlink::get(&workspace.work, &archive, &index.entries).map_err(|error| anyhow!(error))?;
    let mut best: BTreeMap<(String, String), f32> = BTreeMap::new();
    for link in links.links.values().flatten() {
        if link.fit != fit || links.uncontested(link).is_empty() {
            continue;
        }
        let known = best.entry((link.part.clone(), link.placeholder.clone())).or_default();
        *known = known.max(link.confidence);
    }
    let mut styles: Vec<Style> = best
        .into_iter()
        .map(|((part, name), confidence)| Style {
            label: label_of(&name),
            part,
            name,
            confidence,
        })
        .collect();
    styles.sort_by(|a, b| {
        let key = |style: &Style| (style.confidence < SURE, style.label.clone(), style.name.clone());
        key(a).cmp(&key(b))
    });
    Ok(styles)
}

/// The marker a strand part of an outfit stands for: by its hair asset for the body `fit`, else by its own marker.
pub(crate) fn marker_of(
    links: &hairlink::HairLinks,
    part: &pedlook::LookPart,
    fit: Option<&str>,
) -> Option<(String, f32)> {
    let guid = part.guid.as_deref().and_then(|guid| u64::from_str_radix(guid, 16).ok());
    let link = match guid {
        Some(guid) => links.resolve(guid, fit)?,
        None => links.by_placeholder(&part.drawable)?,
    };
    Some((link.placeholder.clone(), link.confidence))
}

/// The links between styles and strands (a minute or more the first time).
pub(crate) fn links(game_root: &Path, work_dir: &Path) -> Result<&'static hairlink::HairLinks> {
    let (workspace, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    let archive = workspace.resolve(CHARACTER_PARTS)?;
    hairlink::get(&workspace.work, &archive, &index.entries).map_err(|error| anyhow!(error))
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// The hair colours of the game (`data.rpf` must have been scanned), by colour, dark to light.
pub fn colours(game_root: &Path, work_dir: &Path) -> Result<Vec<HairColour>> {
    let workspace = Workspace::new(game_root, work_dir);
    let table = hairtone::Table::load_or_build(&workspace).map_err(|error| anyhow!(error))?;
    let mut list: Vec<(u32, HairColour)> = table
        .presets
        .iter()
        // Presets marked so hold no hair colour.
        .filter(|(_, preset)| !preset.flag)
        .map(|(hash, preset)| {
            let shown = [hairtone::display(preset.a), hairtone::display(preset.b)];
            let name = u32::from_str_radix(hash, 16)
                .ok()
                .and_then(|value| crate::names::lookup(game_root, work_dir, value).into_iter().next())
                .map_or_else(|| hash.clone(), |found| found.name);
            let light = shown[0].iter().map(|value| u32::from(*value)).sum();
            (
                light,
                HairColour {
                    hash: hash.clone(),
                    name,
                    colours: shown.map(hex),
                },
            )
        })
        .collect();
    list.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.hash.cmp(&b.1.hash)));
    Ok(list.into_iter().map(|(_, colour)| colour).collect())
}

/// sRGB byte to linear byte: what a GLB's vertex colours hold.
fn linear(value: u8) -> u8 {
    ((f32::from(value) / 255.0).powf(2.2) * 255.0).round() as u8
}

/// The colour of each guide strand of `groom`, linear.
fn strand_colours(
    groom: &Groom,
    worn: &Worn,
    preset: Option<&hairtone::Preset>,
    noise: Option<&hairtone::Noise>,
) -> Vec<[u8; 3]> {
    let one = |colour: [u8; 3]| vec![colour.map(linear); groom.strands];
    if let Some(colour) = worn.colour {
        return one(colour);
    }
    let Some(preset) = preset else {
        // No colour is known: a dark brown.
        return one([58, 42, 34]);
    };
    let tiling = preset
        .values
        .get(hairtone::TILING)
        .copied()
        .filter(|tiling| *tiling > 0.0)
        .unwrap_or(1.0);
    (0..groom.strands)
        .map(|strand| {
            let mix = match (noise, groom.root_uv.get(strand)) {
                (Some(noise), Some([u, v])) => noise.at([u * tiling, v * tiling]),
                _ => hairtone::scatter(strand),
            };
            hairtone::strand(preset, mix).map(linear)
        })
        .collect()
}

/// How much of a groom's strands to grow, and how wide: fewer are drawn wider, for the same cover.
fn density(stored: usize, all_stored: usize, points: usize, width: f32) -> (f32, f32) {
    let share = (STRANDS / all_stored.max(1) as f32)
        .min(POINTS / (stored * points).max(1) as f32)
        .min(1.0);
    let base = if width > 0.0 { width } else { 0.0003 };
    (share, base * (1.0 / share.max(0.01)).sqrt().clamp(1.0, 4.0))
}

/// The style `worn` for the body `fit`, grown, as GLBs (one a piece) in the place the game keeps them on the head.
/// Kept in `<work>/characters`.
pub fn style_glbs(game_root: &Path, work_dir: &Path, fit: Option<&str>, worn: &Worn) -> Result<Vec<PathBuf>> {
    let (workspace, index) = parts_index(game_root, work_dir, |_, _, _| {})?;
    let archive = workspace.resolve(CHARACTER_PARTS)?;
    let links = links(game_root, work_dir)?;
    let link = links
        .links
        .values()
        .flatten()
        .filter(|link| link.placeholder == worn.name && !link.grooms.is_empty())
        .max_by(|a, b| {
            let fits = |link: &hairlink::Link| fit.is_some_and(|fit| link.fit == fit);
            fits(a).cmp(&fits(b)).then(a.confidence.total_cmp(&b.confidence))
        })
        .with_context(|| format!("no strands are known for {}", worn.name))?;
    let grooms = links.uncontested(link);
    ensure!(
        !grooms.is_empty(),
        "the strands of {} are claimed by other styles",
        worn.name
    );

    let colour = match (worn.colour, &worn.preset) {
        (Some(colour), _) => hex(colour)[1..].to_owned(),
        (None, Some(preset)) => crate::export::file_name(preset),
        (None, None) => "plain".into(),
    };
    let folder = work_dir
        .join("characters")
        .join(format!(
            "{}_{}_still",
            version(&game_root.join(CHARACTER_PARTS)),
            stores_version(game_root)
        ))
        .join("hair")
        .join(crate::export::file_name(&worn.name));
    let file = |offset: u64| folder.join(format!("{offset:x}_{colour}.glb"));
    if grooms.iter().all(|offset| file(*offset).is_file()) {
        return Ok(grooms.into_iter().map(file).collect());
    }
    let preset = match (&worn.preset, worn.colour) {
        (Some(hash), None) => hairtone::Table::load_or_build(&workspace)
            .ok()
            .and_then(|table| table.get(u32::from_str_radix(hash, 16).ok()?).cloned())
            .filter(|preset| !preset.flag),
        _ => None,
    };
    let noise = preset
        .as_ref()
        .filter(|preset| preset.texture != 0)
        .and_then(|preset| hairtone::Noise::load(game_root, preset.texture));
    let loaded: Vec<(u64, Groom)> = grooms
        .iter()
        .map(|offset| Ok((*offset, groom::load(&archive, &index.entries, *offset)?)))
        .collect::<Result<_>>()?;
    let all_stored: usize = loaded.iter().map(|(_, groom)| groom.stored_strands()).sum();
    std::fs::create_dir_all(&folder)?;
    let mut files = Vec::new();
    for (offset, groom) in loaded {
        let colours = strand_colours(&groom, worn, preset.as_ref(), noise.as_ref());
        let stored = groom.stored_strands();
        let extras = serde_json::json!({ "style": worn.name, "confidence": link.confidence });
        let bytes = if stored > 0 {
            let (share, width) = density(stored, all_stored, groom.points_per_strand, groom.width);
            groom.coat_glb(&worn.name, &groom.coat(share), width, &colours, extras)
        } else {
            groom.ribbon_glb_coloured(&worn.name, 0.0008, &colours, extras)
        };
        let path = file(offset);
        std::fs::write(&path, bytes)?;
        files.push(path);
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_are_called_by_their_words() {
        assert_eq!(label_of("hairlob_fr1_018_wavy_l08_non_sf_n_full"), "hairlob wavy 018");
        assert_eq!(
            label_of("cs_ali_hairdreadlocks_fr1_000_curly_l05_full"),
            "hairdreadlocks curly 000, ali"
        );
        assert_eq!(label_of("odd"), "odd");
    }

    #[test]
    fn thinner_coats_are_drawn_wider() {
        let (whole, width) = density(1000, 1000, 16, 0.0004);
        assert_eq!(whole, 1.0);
        assert!((width - 0.0004).abs() < 1e-7);
        let (some, wider) = density(400_000, 400_000, 16, 0.0004);
        assert!(some < 0.2 && wider > 0.0008);
        // Nothing stored: no division by zero, a width all the same.
        let (_, width) = density(0, 0, 0, 0.0);
        assert!(width > 0.0);
    }

    #[test]
    fn colours_are_linear_in_a_glb() {
        assert_eq!([0, 255].map(linear), [0, 255]);
        assert!(linear(128) < 60);
        assert_eq!(hex([1, 160, 255]), "#01a0ff");
    }
}
