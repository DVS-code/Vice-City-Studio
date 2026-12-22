//! People dressed as the game dresses them. Their models alone are grey: a garment's texture holds only its folds, and
//! the colour comes from the outfit that wears it (a garment preset, a flat colour or a row of a tint palette); the
//! skin of the body is made by the game as it runs; hair is strands. OpenVI's `outfits` puts a look together with its
//! colours, and here it gets the rest, after SixNG's viewer: the body takes the colour of the face at the neck,
//! what is worn on a limb is put there, skin right under clothes is left out, and the hair is grown and bound to the head.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use openvi_formats::characters::{self, CHARACTER_PARTS, CharacterPart, CharacterParts};
use openvi_formats::hair;
use openvi_formats::outfits::{self, Choice, Finish, Tint};
use serde_json::{Value, json};
use sixng_core::export::Workspace;
use sixng_core::game::ArchiveInfo;
use sixng_core::scan::ArchiveIndex;
use sixng_core::{groom, hairlink, hairtone, outfit, partskin, pedlook, pedtint};

use crate::decor::{self, Sheet};
use crate::strands;

/// Which strands a style is made of is worked out, not stored; under this it is a stab in the dark.
const LIKELY: f32 = 0.2;
/// Points of one style's strands: more is hardly seen, and weighs on the view.
const HAIR_POINTS: f32 = 110_000.0;
/// The shade of plain cloth in a dye map.
const MID_SHADE: f32 = 120.0;

/// Other archives an outfit's colours come from: the tint palettes, and the presets of garments and hair.
pub const COLOURS: [&str; 2] = [outfits::PALETTE_ARCHIVE, hair::COLOUR_ARCHIVE];

/// Points of drawn hair within about 7 mm of a spot of skin that count as fully grown over.
const SCALP_HAIRS: u32 = 60;
/// Under a share of that the cap fades out: a hairline isn't a cut edge.
const SCALP_FADE: f32 = 0.3;
/// How far out of the head a brow, lash or beard may reach (metres); one linked to the wrong strands lies elsewhere.
const ON_THE_FACE: f32 = 0.03;
/// The hair of the face: the game gives every character theirs, whatever the outfit.
pub const FACE_HAIR: [&str; 3] = ["brows", "lashes", "beard"];
/// A beard's strands against the face under them (linear colour), and how much of the face they cover.
const STUBBLE_SHADE: f32 = 0.6;
const STUBBLE_ALPHA: f32 = 0.45;
/// How far either side of where two parts of skin meet their tones are compared (metres), and how many points it takes.
const SEAM_BAND: f32 = 0.02;
const SEAM_POINTS: usize = 10;

/// How far (degrees) an upper lash that had to be seated on the face is tilted forward (`Glb::seat`).
const LASH_TILT: f32 = 20.0;
/// Where lashes made for wider eyes are drawn in to across (metres past the eyeball's inner and outer edge, `Glb::fit_eyes`).
const LASH_IN: f32 = 0.002;
const LASH_OUT: f32 = 0.004;

/// Changes whenever what is made here changes: an older copy isn't used then.
const VERSION: u32 = 4 + 22;

/// A palette whose rows are often only stand-ins that the game fills as it runs (`ped_tint_generic_clean`).
const STAND_IN: u32 = 0xa7c8_d8e0;

pub(crate) struct People {
    pub(crate) archive: ArchiveInfo,
    pub(crate) index: ArchiveIndex,
    work: PathBuf,
}

impl People {
    /// `packs.rpf` has been scanned by now.
    pub(crate) fn open(game: &Path, work: &Path) -> Result<Self> {
        let space = Workspace::new(game, work);
        let archive = space.resolve(CHARACTER_PARTS)?;
        let index = space.load_index(&archive)?;
        Ok(Self { archive, index, work: work.to_path_buf() })
    }

    fn look(&self, game: &Path, name: &str) -> Result<pedlook::Look> {
        characters::prepare_outfits(game, &self.work, |_, _| {})?;
        pedlook::look(game, &self.archive, &self.index, name).map_err(|e| anyhow!(e))
    }

    /// Which strands belong to which style (made once, in a minute or so).
    pub(crate) fn hair(&self) -> Result<&'static hairlink::HairLinks> {
        hairlink::get(&self.work, &self.archive, &self.index.entries).map_err(|e| anyhow!(e))
    }

    /// Where the finest copy of every model is. Most are stored three times under one name, the last of them for far away.
    pub(crate) fn best(&self) -> HashMap<String, u64> {
        best(self.index.entries.iter().filter(|e| e.rtype.as_deref() == Some("dr")).filter_map(|e| Some((e.name.as_ref()?.to_ascii_lowercase(), e.usize, e.off))))
    }

    fn name(&self, offset: u64) -> Option<String> {
        self.index.entries.iter().find(|e| e.off == offset).and_then(|e| Some(e.name.as_ref()?.to_ascii_lowercase()))
    }
}

/// Of the copies that share a name, the largest; of equals, the first.
fn best(copies: impl Iterator<Item = (String, u64, u64)>) -> HashMap<String, u64> {
    let mut out: HashMap<String, (u64, u64)> = HashMap::new();
    for (name, size, off) in copies {
        let kept = out.entry(name).or_insert((size, off));
        if (size, std::cmp::Reverse(off)) > (kept.0, std::cmp::Reverse(kept.1)) {
            *kept = (size, off);
        }
    }
    out.into_iter().map(|(name, (_, off))| (name, off)).collect()
}

/// The style a strand part of an outfit stands for, when it is known well enough.
pub(crate) fn style<'a>(links: &'a hairlink::HairLinks, part: &pedlook::LookPart, fit: Option<&str>) -> Option<&'a hairlink::Link> {
    // body hair is fine fuzz: as wide as hair it looks like fur
    if !part.strands || part.slot == "body hair" {
        return None;
    }
    let link = match part.guid.as_deref().and_then(|g| u64::from_str_radix(g, 16).ok()) {
        Some(guid) => links.resolve(guid, fit)?,
        None => links.by_placeholder(&part.drawable)?,
    };
    (link.confidence >= LIKELY && !links.uncontested(link).is_empty()).then_some(link)
}

/// The words of a hair style's name after its kind and body fit: how curly, how long, its fringe and parting (`wavy`, `l08`, `non`, `sm`).
struct Cut<'a> {
    word: &'a str,
    fit: &'a str,
    curl: &'a str,
    long: f32,
    fringe: &'a str,
    parting: &'a str,
}

impl<'a> Cut<'a> {
    fn of(name: &'a str) -> Option<Self> {
        let word = pedlook::item_word(name);
        let mut rest = name[name.find(&format!("{word}_"))? + word.len() + 1..].split('_');
        let (fit, _, curl) = (rest.next()?, rest.next()?, rest.next()?);
        let long = rest.next()?.strip_prefix('l')?.parse().ok()?;
        Some(Self { word, fit, curl, long, fringe: rest.next()?, parting: rest.next()? })
    }

    /// How unlike two styles are. A bob a little longer is nearer than another kind of style, however alike the rest.
    fn from(&self, o: &Self) -> f32 {
        let apart = |same: bool, by: f32| if same { 0.0 } else { by };
        apart(self.word == o.word, 3.0) + apart(self.fit == o.fit, 1.0) + apart(self.curl == o.curl, 1.5) + (self.long - o.long).abs() * 0.8
            + apart(self.fringe == o.fringe, 0.5) + apart(self.parting == o.parting, 0.3)
    }
}

/// The hair a part of an outfit stands for: its own style, or, where its strands aren't known (one in five of the people looked at were
/// bald for it), the likest one whose are, for the same kind of body.
pub(crate) fn hair_style<'a>(links: &'a hairlink::HairLinks, part: &pedlook::LookPart, fit: Option<&str>) -> Option<&'a hairlink::Link> {
    if let Some(own) = style(links, part, fit) {
        return Some(own);
    }
    if !part.strands || part.slot != "hair" {
        return None;
    }
    let wanted = Cut::of(&part.drawable)?;
    links
        .links
        .values()
        .flatten()
        // a style of one character's own is theirs (`cs_andrea_hairlob_...`)
        .filter(|l| l.confidence >= LIKELY && l.placeholder.starts_with("hair") && !links.uncontested(l).is_empty())
        .filter_map(|l| Cut::of(&l.placeholder).map(|c| (l, c)))
        // a man's head isn't a woman's, nor a child's
        .filter(|(_, c)| c.fit.get(..1) == wanted.fit.get(..1) && (c.fit.get(1..2) == Some("i")) == (wanted.fit.get(1..2) == Some("i")))
        .min_by(|(a, x), (b, y)| wanted.from(x).total_cmp(&wanted.from(y)).then(b.confidence.total_cmp(&a.confidence)).then_with(|| a.placeholder.cmp(&b.placeholder)))
        .map(|(l, _)| l)
}

/// What `name` can wear, with the hair and beards of its outfits.
pub fn parts(game: &Path, work: &Path, name: &str) -> Result<CharacterParts> {
    let mut all = characters::character_parts(game, work, name)?;
    if all.outfits.is_empty() {
        return Ok(all);
    }
    let people = People::open(game, work)?;
    let (Ok(look), Ok(links)) = (people.look(game, &name.to_ascii_lowercase()), people.hair()) else { return Ok(all) };
    let offsets = people.best();
    let own: HashMap<u64, usize> = all.parts.iter().enumerate().map(|(at, p)| (p.offset, at)).collect();
    // the outfits listed are those with a part that was found
    let dressed = look.outfits.iter().filter(|o| o.parts.iter().any(|p| !p.strands && offsets.contains_key(&p.drawable)));
    let mut added: Vec<CharacterPart> = Vec::new();
    for (worn, outfit) in all.outfits.iter_mut().zip(dressed) {
        let mut slots = HashSet::new();
        for part in &outfit.parts {
            let Some(link) = hair_style(links, part, look.fit.as_deref()) else { continue };
            let Some(&offset) = offsets.get(&link.placeholder.to_ascii_lowercase()) else { continue };
            if !slots.insert(part.slot.clone()) {
                continue;
            }
            worn.parts.push(offset);
            match own.get(&offset) {
                Some(&at) => all.parts[at].group = part.slot.clone(),
                None if added.iter().any(|p| p.offset == offset) => {}
                None => added.push(CharacterPart {
                    offset,
                    name: link.placeholder.clone(),
                    group: part.slot.clone(),
                    label: pedlook::item_word(&link.placeholder).to_owned(),
                    default: false,
                }),
            }
        }
    }
    all.parts.extend(added);
    for p in &mut all.parts {
        p.label = crate::wear::plain(&p.name);
    }
    all.parts.sort_by(|a, b| (&a.group, !a.default, &a.label, &a.name).cmp(&(&b.group, !b.default, &b.label, &b.name)));
    Ok(all)
}

/// What an outfit says about a garment's colour: for the export, and as one colour for what has no texture at all.
pub(crate) fn finish(game: &Path, part: &pedlook::LookPart) -> (Finish, Option<[u8; 3]>) {
    let mut f = Finish { remap: part.tex_remap.clone(), ..Finish::default() };
    if part.slot == "head" {
        f.skins = part.skins.clone();
    }
    let flat = part.colour.map(|[_, r, g, b]| [r, g, b]);
    if flat.is_none() && part.preset_colours.iter().any(Option::is_some) {
        let first = part.preset_colours.iter().flatten().next().copied();
        f.colours = part.preset_colours.clone();
        return (f, first);
    }
    if let Some(c) = flat {
        f.colours = vec![Some(c)];
        return (f, Some(c));
    }
    if let Some(tint) = part.tint.as_ref().filter(|t| t.rows[0] != 255)
        && let Ok(hash) = u32::from_str_radix(&tint.palette, 16)
        && let Some(palette) = pedtint::palettes(game).ok().and_then(|all| all.get(&hash))
    {
        let mid = palette.sample(tint.rows[0], 128);
        // a stand-in counts only when it is the colour the item is said to have
        if hash != STAND_IN || part.colour_tag.is_none_or(|t| pedtint::nearest_word(mid) == t) {
            f.tint = Some(Tint { palette: tint.palette.clone(), rows: tint.rows });
            return (f, Some(mid));
        }
    }
    let word = part.colour_tag.and_then(|t| pedtint::COLOUR_WORDS.iter().find(|w| w.0 == t)).map(|w| w.1);
    if word.is_some() {
        f.colours = vec![word];
    }
    (f, word)
}

/// `name` wearing `chosen` (offsets from [`parts`]; its first outfit when none are given) in the colours of outfit
/// `number`, as one rigged GLB. The textures stay files beside it.
pub fn glb(game: &Path, work: &Path, name: &str, chosen: Option<&[u64]>, number: usize, with_hair: bool) -> Result<PathBuf> {
    let name = name.to_ascii_lowercase();
    if outfit::is_animal(&name) {
        return coat(game, &characters::character_glb(game, work, &name, chosen, None, false)?);
    }
    let people = People::open(game, work)?;
    // no outfit: its own parts, in the colours they have
    let look = people.look(game, &name).ok();
    let chosen: Vec<u64> = match chosen {
        Some(list) => list.to_vec(),
        None => {
            let all = parts(game, work, &name)?;
            let mut worn = match all.outfits.first() {
                Some(first) => first.parts.clone(),
                None => all.parts.iter().filter(|p| p.default).map(|p| p.offset).collect(),
            };
            // no outfit names the brows, lashes or beard a character has of its own
            let slots: Vec<String> = all.parts.iter().filter(|p| worn.contains(&p.offset)).map(|p| p.group.clone()).collect();
            worn.extend(all.parts.iter().filter(|p| p.default && FACE_HAIR.contains(&p.group.as_str()) && !slots.contains(&p.group)).map(|p| p.offset));
            worn
        }
    };
    let fit = look.as_ref().and_then(|l| l.fit.clone());

    // the outfit chosen says how its parts look, then any other that wears them
    let worn: Vec<&pedlook::LookPart> =
        look.iter().flat_map(|look| look.outfits.get(number).into_iter().chain(&look.outfits)).flat_map(|o| &o.parts).collect();
    assemble(&people, game, work, &name, &chosen, &worn, fit.as_deref(), with_hair, &[], &[])
}

/// A garment from outside the game: the part it takes the place of, what it looks like (a GLB with a material a colour),
/// and other colours for it.
pub(crate) struct Garment {
    pub name: String,
    pub glb: PathBuf,
    pub colours: Vec<Option<[u8; 3]>>,
}

impl Garment {
    fn read(&self) -> Result<Glb> {
        let mut glb = Glb::read(&std::fs::read(&self.glb).with_context(|| format!("reading {}", self.glb.display()))?)?;
        for m in glb.list("materials") {
            let number = m["name"].as_str().and_then(|n| n.rsplit('_').next()?.parse::<usize>().ok());
            if let Some([r, g, b]) = number.and_then(|n| self.colours.get(n).copied().flatten()) {
                m["pbrMetallicRoughness"]["baseColorFactor"] = json!([linear(r), linear(g), linear(b), 1.0]);
            }
        }
        Ok(glb)
    }
}

/// The parts at `chosen`, looking as `worn` says: the first that names a part counts. `prints`: what is printed on parts.
#[allow(clippy::too_many_arguments)]
pub(crate) fn assemble(people: &People, game: &Path, work: &Path, name: &str, chosen: &[u64], worn: &[&pedlook::LookPart], fit: Option<&str>, with_hair: bool, new: &[Garment], prints: &[(String, Vec<Sheet>)]) -> Result<PathBuf> {
    let mut said: HashMap<&str, &pedlook::LookPart> = HashMap::new();
    for part in worn {
        said.entry(&part.drawable).or_insert(part);
    }
    let mut pieces = Vec::new();
    let mut flat: HashMap<String, [u8; 3]> = HashMap::new();
    let mut dyes: Dyes = HashMap::new();
    let mut strands = Vec::new();
    for &offset in chosen {
        let drawable = people.name(offset).with_context(|| format!("no part at {offset:#x} in {CHARACTER_PARTS}"))?;
        if pedlook::is_strand_word(pedlook::item_word(&drawable)) {
            strands.push(drawable);
            continue;
        }
        let (finish, colour) = said.get(drawable.as_str()).map(|p| finish(game, p)).unwrap_or_default();
        if let Some(c) = colour {
            flat.insert(drawable.clone(), c);
        }
        if let Some(t) = &finish.tint
            && let Some(palette) = u32::from_str_radix(&t.palette, 16).ok().and_then(|hash| pedtint::palettes(game).ok()?.get(&hash))
        {
            dyes.insert(drawable.clone(), (palette, t.rows));
        }
        pieces.push(Choice { offset, finish });
    }
    ensure!(!pieces.is_empty(), "nothing is worn");
    let plain = outfits::outfit_glb(game, work, name, &pieces, &[])?;

    // hair in the colour the outfits give that style
    let mut grown = Vec::new();
    if with_hair && !strands.is_empty() {
        let links = people.hair()?;
        // brows and lashes are often linked to a coat of body hair, which then stands on the legs: what of the face's hair
        // isn't on the face is left out below
        for marker in strands.iter().filter(|m| pedlook::slot_of(m) != "body hair") {
            // the links know it by the name as it is written there; the face's hair has stand-ins
            let own = links.by_placeholder(marker);
            let mut tries: Vec<hairlink::Link> = own.into_iter().cloned().collect();
            if FACE_HAIR.contains(&pedlook::slot_of(marker).as_str()) {
                tries.extend(stand_ins(links, marker).into_iter().filter(|l| own.is_none_or(|o| o.placeholder != l.placeholder)));
            }
            let Some(link) = tries.first() else { continue };
            let preset = worn
                .iter()
                .find(|p| p.hair_preset.is_some() && hair_style(links, p, fit).is_some_and(|l| l.placeholder == link.placeholder))
                .and_then(|p| p.hair_preset.clone());
            grown.push((tries, preset));
        }
    }

    let mut key = DefaultHasher::new();
    let mut sorted: Vec<_> = flat.iter().collect();
    sorted.sort();
    let styles: Vec<_> = grown.iter().map(|(tries, preset)| (tries.iter().map(|l| &l.placeholder).collect::<Vec<_>>(), preset)).collect();
    let mut dyed: Vec<_> = dyes.iter().map(|(part, rows)| (part, rows.1)).collect();
    dyed.sort();
    (VERSION, plain.file_name(), styles, sorted, dyed).hash(&mut key);
    for g in new {
        let time = std::fs::metadata(&g.glb).and_then(|m| m.modified()).ok();
        (&g.name, &g.glb, time, &g.colours).hash(&mut key);
    }
    let mut printed = Vec::new();
    for (part, sheet) in prints.iter().flat_map(|(part, sheets)| sheets.iter().map(move |s| (part, s))) {
        let picture = std::fs::read(&sheet.picture).with_context(|| format!("reading {}", sheet.picture.display()))?;
        let mark = decor::mark(&picture);
        (part, mark, sheet.matrix.map(f32::to_bits)).hash(&mut key);
        printed.push((part, sheet, format!("print_{mark:016x}.png"), picture));
    }
    let out = plain.with_file_name(format!("look_{:016x}.glb", key.finish()));
    if out.is_file() {
        return Ok(out);
    }
    let mut model = Glb::read(&std::fs::read(&plain)?)?;
    model.attach_worn();
    let folder = plain.parent().context("the look has no folder")?;
    model.dye(&dyes, &flat, folder);
    model.colour(&flat, folder);
    model.tone_skin(folder);
    for g in new {
        model.join(g.read()?, &g.name, "garment", "SKEL_Spine3")?;
    }
    for (part, sheet, file, picture) in printed {
        std::fs::write(folder.join(&file), picture)?;
        model.print(part, &sheet.matrix, &file)?;
    }
    // the skin of a body made for other clothes may stand out of these, where the game leaves it away
    model.hide_skin(if new.is_empty() { 0.015 } else { 0.04 });
    let face = model.bounds(|part| is_head(part) && !part.ends_with("_eyes"));
    'styles: for (tries, preset) in &grown {
        for link in tries {
            let of_face = FACE_HAIR.contains(&pedlook::slot_of(&link.placeholder).as_str());
            match grow(people, game, link, preset.as_deref(), of_face).and_then(|pieces| pieces.iter().map(|p| Glb::read(p)).collect::<Result<Vec<_>>>()) {
                Ok(pieces) => {
                    // a piece of no strands draws nothing
                    let pieces: Vec<Glb> = pieces.into_iter().filter(|p| p.bounds(|_| true).is_some()).collect();
                    let slot = pedlook::slot_of(&link.placeholder);
                    let off = pieces.iter().filter_map(|p| p.bounds(|_| true)).find(|at| !face.is_some_and(|f| on_face(&slot, *at, f)));
                    if of_face && (pieces.is_empty() || off.is_some()) {
                        eprintln!("{}: not on the face (it is at {off:?}, the face at {face:?}), left out", link.placeholder);
                        continue;
                    }
                    let skin = if of_face { model.surface(|part| is_head(part) && !part.ends_with("_eyes")) } else { Vec::new() };
                    let eyes: Vec<V3> = if slot == "lashes" { model.surface(|part| part.ends_with("_eyes")).into_iter().map(|(p, _)| p).collect() } else { Vec::new() };
                    for mut piece in pieces {
                        piece.fit_eyes(&eyes);
                        piece.seat(&skin, slot == "lashes");
                        model.join(piece, &link.placeholder, "strands", "SKEL_Head")?;
                    }
                    continue 'styles;
                }
                Err(e) => eprintln!("{}: {e:#}", link.placeholder),
            }
        }
    }
    model.stubble(folder);
    model.scalp()?;
    model.under_hat();
    model.shine(folder);
    let aside = out.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&aside, model.write()?)?;
    std::fs::rename(&aside, &out)?;
    Ok(out)
}

/// Whether a piece of the face's hair of `slot` lies where that grows on the face `face` (lowest and highest corner; y up).
/// Measured on the generic brows and lashes of women and men: they are at two thirds of the face's height.
fn on_face(slot: &str, at: (V3, V3), face: (V3, V3)) -> bool {
    let (bottom, height) = (face.0[1], face.1[1] - face.0[1]);
    let share = |y: f32| (y - bottom) / height.max(1e-6);
    let band = match slot {
        "brows" | "lashes" => (0.5..=0.85).contains(&share((at.0[1] + at.1[1]) / 2.0)) && share(at.1[1]) - share(at.0[1]) <= 0.25,
        // from the upper lip (a moustache: 0.28 to 0.48 of the generic stubble's) or lower, and no higher than the sideburns
        "beard" => share(at.0[1]) <= 0.45 && share(at.1[1]) <= 0.85,
        _ => true,
    };
    band && within(at, face, ON_THE_FACE)
}

/// Other brows or lashes for `marker`, likeliest first. A character's own often has its strands wrongly linked (the walk
/// of hairlink.rs is off by an asset there), so: the one any character can have of the same name, then others of its
/// kind and body fit. Not for a beard, which has a style of its own: of the main characters' own strands none lies where
/// a beard does once grown (their guides are drawn uncut, as long as the stubble's guides are).
fn stand_ins(links: &hairlink::HairLinks, marker: &str) -> Vec<hairlink::Link> {
    let word = pedlook::item_word(marker);
    let Some(at) = marker.find(&format!("{word}_")) else { return Vec::new() };
    let generic = &marker[at..];
    if pedlook::slot_of(marker) == "beard" {
        return links.by_placeholder(generic).into_iter().cloned().collect();
    }
    let fit = generic.split('_').nth(1).unwrap_or("");
    let mut out: Vec<&hairlink::Link> = links.by_placeholder(generic).into_iter().collect();
    let mut kin: Vec<&hairlink::Link> =
        links.links.values().flatten().filter(|l| !l.grooms.is_empty() && l.placeholder.starts_with(&format!("{word}_{fit}_"))).collect();
    kin.sort_by(|a, b| b.confidence.total_cmp(&a.confidence).then_with(|| a.placeholder.cmp(&b.placeholder)));
    for l in kin {
        if out.len() >= 4 {
            break;
        }
        if !out.iter().any(|o| o.placeholder == l.placeholder) {
            out.push(l);
        }
    }
    out.into_iter().cloned().collect()
}

/// The strands of a style, grown into ribbons: one GLB a piece. Far fewer than the game grows, and wider for it.
/// `face_hair`: with its pieces that another style claims more likely too (the face's hair, whose place on the face is checked).
fn grow(people: &People, game: &Path, link: &hairlink::Link, preset: Option<&str>, face_hair: bool) -> Result<Vec<Vec<u8>>> {
    let space = Workspace::new(game, &people.work);
    let preset = preset
        .and_then(|hash| u32::from_str_radix(hash, 16).ok())
        .and_then(|hash| hairtone::Table::load_or_build(&space).ok()?.get(hash).cloned())
        .filter(|p| !p.flag);
    let noise = preset.as_ref().filter(|p| p.texture != 0).and_then(|p| hairtone::Noise::load(game, p.texture));
    let tiling = preset.as_ref().and_then(|p| p.values.get(hairtone::TILING).copied()).filter(|t| *t > 0.0).unwrap_or(1.0);
    let pieces = if face_hair { link.grooms.clone() } else { people.hair()?.uncontested(link) };
    let pieces = pieces
        .into_iter()
        .map(|at| groom::load(&people.archive, &people.index.entries, at))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| anyhow!("{e}"))?;
    let all: usize = pieces.iter().map(|g| g.stored_strands() * g.points_per_strand).sum();
    let share = (HAIR_POINTS / all.max(1) as f32).min(1.0);
    let about = if face_hair { None } else { strands::middle(&pieces) };
    Ok(pieces
        .iter()
        .map(|g| {
            let shade = |strand: usize| {
                let Some(p) = &preset else { return [58, 42, 34] };
                let mix = match (&noise, g.root_uv.get(strand)) {
                    (Some(n), Some([u, v])) => n.at([u * tiling, v * tiling]),
                    _ => hairtone::scatter(strand),
                };
                hairtone::strand(p, mix)
            };
            let colours: Vec<[u8; 3]> = (0..g.strands).map(|i| shade(i).map(|c| (linear(c) * 255.0).round() as u8)).collect();
            // a coat grows from the guides where the groom says how densely; without that, the guides are drawn
            let coat = g.coat(share);
            // the face's hair is fine: as wide as the hair on the head it looks drawn on
            if g.stored_strands() == 0 || coat.guides.is_empty() {
                return g.ribbon_glb_coloured(&link.placeholder, if face_hair { 0.00012 } else { 0.0008 }, &colours, json!({ "vertices_per_strand": g.points_per_strand * 4 }));
            }
            let width = if g.width > 0.0 { g.width } else { 0.0003 };
            let width = if face_hair { width.min(0.0002) } else { width };
            strands::glb(g, &link.placeholder, &coat, width * (1.0 / share).powf(0.75).min(7.0), &colours, about)
        })
        .collect())
}

/// An animal in its coat. Most are painted; the coats of farm animals and some others are maps of where its colours go.
fn coat(game: &Path, plain: &Path) -> Result<PathBuf> {
    let mut model = Glb::read(&std::fs::read(plain)?)?;
    let materials = model.json["materials"].as_array().cloned().unwrap_or_default();
    let mut dyes: Dyes = HashMap::new();
    let mut rows = None;
    for material in &materials {
        let part = part_of(material);
        let map = model.picture(material).and_then(|uri| u64::from_str_radix(Path::new(&uri).file_stem()?.to_str()?, 16).ok());
        let (Some(root), Some(map)) = (partskin::animal_root(&part), map) else { continue };
        let Some(set) = partskin::get(game).ok().and_then(|all| all.sets.iter().find(|s| s.roots.iter().any(|r| r == root))) else { continue };
        let fit = |p: &&partskin::Preset| p.albedo == map && !p.untinted();
        // the head goes with the body
        let coat = set.presets.iter().filter(fit).find(|p| Some(p.tint) == rows).or_else(|| set.presets.iter().find(fit));
        if let Some(coat) = coat
            && let Some(palette) = pedtint::palettes(game).ok().and_then(|all| all.get(&coat.palette))
        {
            rows.get_or_insert(coat.tint);
            dyes.insert(part, (palette, coat.tint));
        }
    }
    let bare = materials.iter().any(|m| model.picture(m).is_none());
    if dyes.is_empty() && !bare {
        return Ok(plain.to_owned());
    }
    let out = plain.with_file_name(format!("{}_coat{VERSION}.glb", plain.file_stem().unwrap_or_default().to_string_lossy()));
    if !out.is_file() {
        let folder = plain.parent().context("the animal has no folder")?;
        let horn = materials.iter().map(part_of).filter(|p| p.contains("horn") || p.contains("antler")).map(|p| (p, [150, 125, 95])).collect();
        model.dye(&dyes, &horn, folder);
        model.colour(&horn, folder);
        let aside = out.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&aside, model.write()?)?;
        std::fs::rename(&aside, &out)?;
    }
    Ok(out)
}

type V3 = [f32; 3];

/// Whether box `a` lies in box `b`, give or take `by`.
fn within(a: (V3, V3), b: (V3, V3), by: f32) -> bool {
    (0..3).all(|k| a.0[k] >= b.0[k] - by && a.1[k] <= b.1[k] + by)
}

fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn times(a: V3, k: f32) -> V3 {
    a.map(|x| x * k)
}

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// A colour of a picture (sRGB) as glTF's factors hold it.
fn linear(v: u8) -> f32 {
    let v = v as f32 / 255.0;
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// A turn and a move, as a matrix of glTF (columns).
#[derive(Clone, Copy)]
struct Rigid([f32; 16]);

impl Rigid {
    const STILL: Self = Self([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

    fn turn(&self, v: V3) -> V3 {
        [0, 1, 2].map(|r| self.0[r] * v[0] + self.0[4 + r] * v[1] + self.0[8 + r] * v[2])
    }

    fn origin(&self) -> V3 {
        [self.0[12], self.0[13], self.0[14]]
    }

    fn place(&self, v: V3) -> V3 {
        add(self.turn(v), self.origin())
    }

    fn inverse(&self) -> Self {
        let mut o = Self::STILL;
        for c in 0..3 {
            for r in 0..3 {
                o.0[c * 4 + r] = self.0[r * 4 + c];
            }
        }
        let t = times(o.turn(self.origin()), -1.0);
        o.0[12..15].copy_from_slice(&t);
        o
    }

    /// This one done after `first`.
    fn after(&self, first: &Self) -> Self {
        let mut o = Self::STILL;
        for c in 0..4 {
            for r in 0..4 {
                o.0[c * 4 + r] = (0..4).map(|k| self.0[k * 4 + r] * first.0[c * 4 + k]).sum();
            }
        }
        o
    }
}

struct Joint {
    name: String,
    parent: Option<usize>,
    rest: Rigid,
}

impl Joint {
    /// The word its name starts with: `SKEL`, `BM`, or an accessory's own (`Watch`).
    fn family(&self) -> &str {
        self.name.split('_').next().unwrap_or("")
    }
}

/// Bones of the body itself, by how their names start.
const BODY: [&str; 13] = ["SKEL", "BM", "MH", "RB", "PH", "GM", "SEC", "FACIAL", "FB", "OH", "HH", "CH", "EO"];

/// One primitive, and the drawable it is of (a mesh is called `<drawable>/<geometry>`).
struct Prim {
    part: String,
    mesh: usize,
    at: usize,
    json: Value,
}

/// Where an accessor's numbers lie.
struct Span {
    start: usize,
    step: usize,
    count: usize,
    width: usize,
    kind: u64,
}

/// A GLB as SixNG writes them: one buffer, the textures beside it.
struct Glb {
    json: Value,
    bin: Vec<u8>,
}

/// The palette and its three rows, by part.
type Dyes = HashMap<String, (&'static pedtint::Palette, [u8; 3])>;

impl Glb {
    fn read(bytes: &[u8]) -> Result<Self> {
        ensure!(bytes.len() > 20 && bytes.starts_with(b"glTF"), "not a GLB");
        let size = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
        let json = serde_json::from_slice(bytes.get(20..20 + size).context("a GLB cut short")?)?;
        Ok(Self { json, bin: bytes.get(28 + size..).unwrap_or(&[]).to_vec() })
    }

    fn write(mut self) -> Result<Vec<u8>> {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        self.json["buffers"] = json!([{ "byteLength": self.bin.len() }]);
        let mut text = serde_json::to_vec(&self.json)?;
        text.resize(text.len().next_multiple_of(4), b' ');
        let whole = 28 + text.len() + self.bin.len();
        let mut out = Vec::with_capacity(whole);
        out.extend(b"glTF");
        for v in [2, whole as u32, text.len() as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(b"JSON");
        out.extend(&text);
        out.extend((self.bin.len() as u32).to_le_bytes());
        out.extend(b"BIN\0");
        out.extend(&self.bin);
        Ok(out)
    }

    /// None where it goes past the buffer.
    fn span(&self, at: &Value) -> Option<Span> {
        let a = &self.json["accessors"][at.as_u64()? as usize];
        let view = &self.json["bufferViews"][a["bufferView"].as_u64()? as usize];
        let width = match a["type"].as_str()? {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            _ => return None,
        };
        let kind = a["componentType"].as_u64()?;
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            _ => 4,
        };
        let start = (view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
        let step = view["byteStride"].as_u64().map_or(width * size, |s| s as usize);
        let count = a["count"].as_u64()? as usize;
        let end = start + count.saturating_sub(1) * step + width * size;
        (count > 0 && end <= self.bin.len()).then_some(Span { start, step, count, width, kind })
    }

    fn floats<const N: usize>(&self, at: &Value) -> Option<Vec<[f32; N]>> {
        let s = self.span(at).filter(|s| s.width >= N && s.kind == 5126)?;
        let one = |at: usize| f32::from_le_bytes([self.bin[at], self.bin[at + 1], self.bin[at + 2], self.bin[at + 3]]);
        Some((0..s.count).map(|i| std::array::from_fn(|k| one(s.start + i * s.step + k * 4))).collect())
    }

    /// Whole numbers as they are stored: indices, joints, weights.
    fn whole<const N: usize>(&self, at: &Value) -> Option<Vec<[u32; N]>> {
        let s = self.span(at).filter(|s| s.width >= N)?;
        let size = match s.kind {
            5121 => 1,
            5123 => 2,
            5125 => 4,
            _ => return None,
        };
        let one = |at: usize| self.bin[at..at + size].iter().rev().fold(0u32, |v, b| v << 8 | *b as u32);
        Some((0..s.count).map(|i| std::array::from_fn(|k| one(s.start + i * s.step + k * size))).collect())
    }

    /// Writes points or normals over the ones there.
    fn put(&mut self, at: &Value, values: &[V3]) {
        let Some(s) = self.span(at).filter(|s| s.count == values.len()) else { return };
        for (i, v) in values.iter().enumerate() {
            for k in 0..3 {
                self.bin[s.start + i * s.step + k * 4..][..4].copy_from_slice(&v[k].to_le_bytes());
            }
        }
    }

    fn list(&mut self, key: &str) -> &mut Vec<Value> {
        if !self.json[key].is_array() {
            self.json[key] = json!([]);
        }
        self.json[key].as_array_mut().expect("just made one")
    }

    /// New numbers; the accessor for them.
    fn push(&mut self, bytes: &[u8], mut accessor: Value) -> usize {
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let view = json!({ "buffer": 0, "byteOffset": self.bin.len(), "byteLength": bytes.len() });
        self.bin.extend(bytes);
        self.list("bufferViews").push(view);
        accessor["bufferView"] = json!(self.list("bufferViews").len() - 1);
        self.list("accessors").push(accessor);
        self.list("accessors").len() - 1
    }

    fn prims(&self) -> Vec<Prim> {
        let mut out = Vec::new();
        for (mesh, m) in self.json["meshes"].as_array().into_iter().flatten().enumerate() {
            let part = part_of(m);
            for (at, json) in m["primitives"].as_array().into_iter().flatten().enumerate() {
                out.push(Prim { part: part.clone(), mesh, at, json: json.clone() });
            }
        }
        out
    }

    /// The file of a material's colour texture.
    fn picture(&self, material: &Value) -> Option<String> {
        let texture = material["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()? as usize;
        let image = self.json["textures"][texture]["source"].as_u64()? as usize;
        Some(self.json["images"][image]["uri"].as_str()?.to_owned())
    }

    /// The colour of the face at the neck, linear: the mean of its texture over the head's lowest points.
    fn neck(&self, folder: &Path) -> Option<V3> {
        let mut points: Vec<(f32, V3)> = Vec::new();
        let mut animal = false;
        for prim in self.prims() {
            if !is_head(&prim.part) {
                continue;
            }
            animal = outfit::is_animal(&prim.part);
            let Some(uri) = prim.json["material"].as_u64().and_then(|m| self.picture(&self.json["materials"][m as usize])) else { continue };
            let Ok(picture) = image::open(folder.join(uri)) else { continue };
            let picture = picture.to_rgb8();
            let (w, h) = picture.dimensions();
            let a = &prim.json["attributes"];
            let (Some(at), Some(uv)) = (self.floats::<3>(&a["POSITION"]), self.floats::<2>(&a["TEXCOORD_0"])) else { continue };
            for (p, t) in at.iter().zip(&uv) {
                let of = |v: f32, size: u32| ((v.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
                points.push((p[1], picture.get_pixel(of(t[0], w), of(t[1], h)).0.map(linear)));
            }
        }
        if points.len() < 50 {
            return None;
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        // an animal's throat is often white
        let low = if animal { &points[..] } else { &points[..points.len() * 8 / 100 + 1] };
        Some(times(low.iter().fold([0.0; 3], |sum, p| add(sum, p.1)), 1.0 / low.len() as f32))
    }

    /// Some shoes and jewels have a map of their dyed parts where others have their colours: green is the shade, red and
    /// blue say where the second and third dye go. Paints those in the dyes the outfit gives.
    fn dye(&mut self, dyes: &Dyes, flat: &HashMap<String, [u8; 3]>, folder: &Path) {
        let mut done: HashMap<(String, String), usize> = HashMap::new();
        for at in 0..self.list("materials").len() {
            let material = self.json["materials"][at].clone();
            let Some(uri) = self.picture(&material) else { continue };
            let base = material["extras"]["textures"].as_array().into_iter().flatten().find(|t| t["png"] == json!(uri));
            // colours are stored as sRGB, maps are not
            if base.and_then(|t| t["format"].as_str()).is_none_or(|f| f.ends_with("_SRGB")) {
                continue;
            }
            let part = part_of(&material);
            let known = material["extras"]["classification"]["tint_mask"] == json!(true);
            let texture = match done.get(&(part.clone(), uri.clone())) {
                Some(&made) => made,
                None => {
                    let Some(mut picture) = image::open(folder.join(&uri)).ok().map(|p| p.to_rgba8()).filter(|p| known || is_dye_map(p)) else { continue };
                    let dye = dyes.get(&part);
                    let one = flat.get(&part).copied().unwrap_or([150; 3]);
                    let ramp = |which: usize, shade: u8| match dye {
                        Some((palette, rows)) => palette.sample(if rows[which] == 255 { rows[0] } else { rows[which] }, shade),
                        None => one.map(|c| (f32::from(c) * f32::from(shade) / MID_SHADE).min(255.0) as u8),
                    };
                    paint(&mut picture, ramp);
                    // by what it was dyed with: the folder keeps the textures of every look
                    let mut key = DefaultHasher::new();
                    [0, 1, 2].map(|which| ramp(which, 128)).hash(&mut key);
                    let name = format!("{}_dyed_{:016x}.png", uri.trim_end_matches(".png"), key.finish());
                    if picture.save(folder.join(&name)).is_err() {
                        continue;
                    }
                    self.list("images").push(json!({ "uri": name }));
                    let image = self.list("images").len() - 1;
                    self.list("textures").push(json!({ "source": image }));
                    let made = self.list("textures").len() - 1;
                    done.insert((part, uri), made);
                    made
                }
            };
            self.json["materials"][at]["pbrMetallicRoughness"]["baseColorTexture"]["index"] = json!(texture);
        }
    }

    /// The pictures of the body's skin in the tone of what they meet. The game makes the body's picture as it runs, to go
    /// with the face; where it isn't in the install the skin has the face's colour (`colour`), and a picture of the legs
    /// that is stood out against it. Each part is toned to one it meets that already is: the face and skin of no picture,
    /// then the parts they meet, and so on.
    fn tone_skin(&mut self, folder: &Path) {
        struct Piece {
            uri: String,
            points: Vec<V3>,
            colours: Vec<V3>,
            /// what the rest is toned to: the face, and skin with no picture (in the face's colour, `colour`)
            fixed: bool,
        }
        let mut pieces: Vec<Piece> = Vec::new();
        for prim in self.prims() {
            let head = is_head(&prim.part) && !prim.part.ends_with("_eyes");
            if !head && !is_skin(&prim.part) {
                continue;
            }
            let Some(material) = prim.json["material"].as_u64().map(|m| m as usize) else { continue };
            let a = &prim.json["attributes"];
            let Some(points) = self.floats::<3>(&a["POSITION"]) else { continue };
            let Some(uri) = self.picture(&self.json["materials"][material]) else {
                let f = &self.json["materials"][material]["pbrMetallicRoughness"]["baseColorFactor"];
                let Some(c) = [0, 1, 2].map(|k| f[k].as_f64()).into_iter().collect::<Option<Vec<f64>>>() else { continue };
                let colours = vec![[c[0] as f32, c[1] as f32, c[2] as f32]; points.len()];
                pieces.push(Piece { uri: format!("flat {material}"), points, colours, fixed: true });
                continue;
            };
            let Ok(picture) = image::open(folder.join(&uri)) else { continue };
            let picture = picture.to_rgb8();
            let (w, h) = picture.dimensions();
            let Some(uv) = self.floats::<2>(&a["TEXCOORD_0"]) else { continue };
            let of = |v: f32, size: u32| ((v.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
            let colours = uv.iter().map(|t| picture.get_pixel(of(t[0], w), of(t[1], h)).0.map(linear)).collect();
            pieces.push(Piece { uri, points, colours, fixed: head });
        }
        let cell = |p: V3| p.map(|v| (v / SEAM_BAND).floor() as i32);
        let grid = |points: &[V3]| {
            let mut g: HashMap<[i32; 3], Vec<V3>> = HashMap::new();
            for p in points {
                g.entry(cell(*p)).or_default().push(*p);
            }
            g
        };
        let within = |g: &HashMap<[i32; 3], Vec<V3>>, p: V3, r: f32| {
            let [x, y, z] = cell(p);
            (0..27).filter_map(|i| g.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])).flatten().any(|q| length(sub(*q, p)) < r)
        };
        let mean = |c: &mut dyn Iterator<Item = V3>| {
            let (sum, n) = c.fold(([0.0f32; 3], 0.0f32), |(s, n), c| (add(s, c), n + 1.0));
            (n >= SEAM_POINTS as f32).then(|| times(sum, 1.0 / n))
        };
        // the tone each picture is given: the face keeps its own
        let mut toned: HashMap<String, V3> = pieces.iter().filter(|p| p.fixed).map(|p| (p.uri.clone(), [1.0; 3])).collect();
        loop {
            let mut found = None;
            'parts: for p in pieces.iter().filter(|p| !toned.contains_key(&p.uri)) {
                for q in pieces.iter().filter(|q| toned.contains_key(&q.uri) && q.uri != p.uri) {
                    let theirs = grid(&q.points);
                    let seam: Vec<V3> = p.points.iter().copied().filter(|x| within(&theirs, *x, 0.0005)).collect();
                    if seam.len() < SEAM_POINTS {
                        continue;
                    }
                    let seam = grid(&seam);
                    let near = |points: &[V3], colours: &[V3], tone: V3| {
                        mean(&mut points.iter().zip(colours).filter(|(x, _)| within(&seam, **x, SEAM_BAND)).map(|(_, c)| [0, 1, 2].map(|k| c[k] * tone[k])))
                    };
                    let (Some(mine), Some(goal)) = (near(&p.points, &p.colours, [1.0; 3]), near(&q.points, &q.colours, toned[&q.uri])) else { continue };
                    found = Some((p.uri.clone(), [0, 1, 2].map(|k| (goal[k] / mine[k].max(1e-4)).clamp(0.5, 1.5))));
                    break 'parts;
                }
            }
            let Some((uri, tone)) = found else { break };
            toned.insert(uri, tone);
        }
        for (uri, tone) in toned {
            if uri.starts_with("flat ") || tone.iter().all(|k| (k - 1.0).abs() < 0.02) {
                continue;
            }
            let [r, g, b] = tone.map(|k| (k * 100.0).round() as u32);
            let name = format!("{}_toned_{r}_{g}_{b}.png", uri.trim_end_matches(".png"));
            if !folder.join(&name).is_file() {
                let Ok(picture) = image::open(folder.join(&uri)) else { continue };
                let mut picture = picture.to_rgba8();
                let encode = |v: f32| ((if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }) * 255.0).round().clamp(0.0, 255.0) as u8;
                for px in picture.pixels_mut() {
                    for k in 0..3 {
                        px.0[k] = encode(linear(px.0[k]) * tone[k]);
                    }
                }
                if picture.save(folder.join(&name)).is_err() {
                    continue;
                }
            }
            self.list("images").push(json!({ "uri": name }));
            let image = self.list("images").len() - 1;
            self.list("textures").push(json!({ "source": image }));
            let texture = self.list("textures").len() - 1;
            for at in 0..self.list("materials").len() {
                let material = &self.json["materials"][at];
                if is_skin(&part_of(material)) && self.picture(material).as_deref() == Some(uri.as_str()) {
                    self.json["materials"][at]["pbrMetallicRoughness"]["baseColorTexture"]["index"] = json!(texture);
                }
            }
        }
    }

    /// Gives the skin, and what else has no texture, its colour.
    fn colour(&mut self, flat: &HashMap<String, [u8; 3]>, folder: &Path) {
        let neck = self.neck(folder);
        let bare: Vec<bool> = self.json["materials"].as_array().into_iter().flatten().map(|m| self.picture(m).is_none()).collect();
        for (material, _) in self.list("materials").iter_mut().zip(bare).filter(|(_, bare)| *bare) {
            let part = part_of(material);
            let colour = if is_skin(&part) { neck } else { flat.get(&part).map(|c| c.map(linear)) };
            if let Some([r, g, b]) = colour {
                let clear = material["pbrMetallicRoughness"]["baseColorFactor"][3].as_f64().unwrap_or(1.0);
                material["pbrMetallicRoughness"]["baseColorFactor"] = json!([r, g, b, clear]);
            }
        }
    }

    /// Says how rough and how metallic each material is, which the exporter leaves the same for all: a head by the
    /// map the game has for it, the rest by what it is (`shine_of`).
    fn shine(&mut self, folder: &Path) {
        for at in 0..self.list("materials").len() {
            let material = self.json["materials"][at].clone();
            let part = part_of(&material);
            let hair = material["name"].as_str().is_some_and(|n| n.ends_with("/hair") || n.ends_with("/scalp"));
            let (rough, metal) = if hair { (0.7, 0.0) } else { shine_of(&part) };
            if part.ends_with("_eyes") {
                self.whole_eye(at, folder);
            }
            let map = if hair || !is_head(&part) && !is_skin(&part) { None } else { self.skin_map(&material, folder) };
            let pbr = &mut self.json["materials"][at]["pbrMetallicRoughness"];
            (pbr["roughnessFactor"], pbr["metallicFactor"]) = (json!(rough), json!(metal));
            if let Some(uri) = map {
                self.list("images").push(json!({ "uri": uri }));
                let image = self.list("images").len() - 1;
                self.list("textures").push(json!({ "source": image }));
                let texture = self.list("textures").len() - 1;
                let pbr = &mut self.json["materials"][at]["pbrMetallicRoughness"];
                pbr["metallicRoughnessTexture"] = json!({ "index": texture });
                // the map says it all: glTF multiplies the two
                (pbr["roughnessFactor"], pbr["metallicFactor"]) = (json!(1.0), json!(1.0));
            }
        }
    }

    /// The alpha of an eye's picture says where the iris is. As opacity it makes the white of the eye see-through.
    fn whole_eye(&mut self, material: usize, folder: &Path) {
        let Some(uri) = self.picture(&self.json["materials"][material]) else { return };
        let name = format!("{}_whole.png", uri.trim_end_matches(".png"));
        if !folder.join(&name).is_file() {
            let Ok(picture) = image::open(folder.join(&uri)) else { return };
            if picture.to_rgb8().save(folder.join(&name)).is_err() {
                return;
            }
        }
        self.list("images").push(json!({ "uri": name }));
        let image = self.list("images").len() - 1;
        self.list("textures").push(json!({ "source": image }));
        let texture = self.list("textures").len() - 1;
        self.json["materials"][material]["pbrMetallicRoughness"]["baseColorTexture"]["index"] = json!(texture);
    }

    /// Lays a picture over a part, as the game prints one on clothes (decor.rs): the part's triangles that `matrix` puts
    /// in the picture, cut at its edges, a little in front of the cloth.
    fn print(&mut self, part: &str, matrix: &[f32; 6], file: &str) -> Result<()> {
        let mut material = None;
        let part = part.to_ascii_lowercase();
        for prim in self.prims().iter().filter(|p| p.part == part) {
            let a = &prim.json["attributes"];
            // the second set; a garment from outside has only that one
            let uv = if a["TEXCOORD_1"].is_null() { &a["TEXCOORD_0"] } else { &a["TEXCOORD_1"] };
            let (Some(p), Some(n), Some(uv), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.floats::<2>(uv), self.whole::<1>(&prim.json["indices"])) else { continue };
            let (mut pos, mut nrm, mut at, mut from) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut idx: Vec<u32> = Vec::new();
            for t in t.chunks_exact(3) {
                let t = [t[0][0] as usize, t[1][0] as usize, t[2][0] as usize];
                if t.iter().any(|v| *v >= p.len().min(n.len()).min(uv.len())) {
                    continue;
                }
                let q = t.map(|v| decor::place(matrix, uv[v]));
                let cut = cut_to_picture(q);
                if cut.len() < 3 {
                    continue;
                }
                let first = pos.len() as u32;
                for w in &cut {
                    let mix = |v: &[V3]| std::array::from_fn::<f32, 3, _>(|k| (0..3).map(|i| w[i] * v[t[i]][k]).sum());
                    let normal = mix(&n);
                    let length = normal.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
                    let normal = times(normal, 1.0 / length);
                    pos.push(add(mix(&p), times(normal, 0.001)));
                    nrm.push(normal);
                    at.push(std::array::from_fn::<f32, 2, _>(|k| (0..3).map(|i| w[i] * q[i][k]).sum()));
                    // it moves as the corner it is nearest to
                    from.push(t[(0..3).max_by(|a, b| w[*a].total_cmp(&w[*b])).unwrap_or(0)]);
                }
                (1..cut.len() as u32 - 1).for_each(|k| idx.extend([first, first + k, first + k + 1]));
            }
            if idx.is_empty() {
                continue;
            }
            let held: Vec<(&str, Value, Vec<u8>)> = ["JOINTS_0", "WEIGHTS_0", "JOINTS_1", "WEIGHTS_1"]
                .into_iter()
                .filter_map(|key| {
                    let s = self.span(&a[key])?;
                    let size = match s.kind { 5126 | 5125 => 4, 5123 => 2, _ => 1 } * s.width;
                    let bytes = from.iter().flat_map(|v| self.bin[s.start + v * s.step..][..size].iter().copied()).collect();
                    let mut like = json!({ "componentType": s.kind, "count": from.len(), "type": "VEC4" });
                    if self.json["accessors"][a[key].as_u64()? as usize]["normalized"] == json!(true) {
                        like["normalized"] = json!(true);
                    }
                    Some((key, like, bytes))
                })
                .collect();
            let edge = |f: fn(f32, f32) -> f32, from: f32| pos.iter().fold([from; 3], |m: V3, p: &V3| [0, 1, 2].map(|k| f(m[k], p[k])));
            let (lo, hi) = (edge(f32::min, f32::MAX), edge(f32::max, f32::MIN));
            let raw = |v: &[V3]| v.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
            let place = self.push(&raw(&pos), json!({ "componentType": 5126, "count": pos.len(), "type": "VEC3", "min": lo, "max": hi }));
            let normal = self.push(&raw(&nrm), json!({ "componentType": 5126, "count": nrm.len(), "type": "VEC3" }));
            let at: Vec<u8> = at.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
            let at = self.push(&at, json!({ "componentType": 5126, "count": pos.len(), "type": "VEC2" }));
            let count = idx.len();
            let idx: Vec<u8> = idx.iter().flat_map(|v| v.to_le_bytes()).collect();
            let indices = self.push(&idx, json!({ "componentType": 5125, "count": count, "type": "SCALAR" }));
            let mut attributes = json!({ "POSITION": place, "NORMAL": normal, "TEXCOORD_0": at });
            for (key, like, bytes) in held {
                attributes[key] = json!(self.push(&bytes, like));
            }
            let material = *material.get_or_insert_with(|| {
                self.list("images").push(json!({ "uri": file }));
                let image = self.list("images").len() - 1;
                self.list("textures").push(json!({ "source": image }));
                let texture = self.list("textures").len() - 1;
                self.list("materials").push(json!({
                    "name": format!("{part}/print"), "alphaMode": "BLEND",
                    "pbrMetallicRoughness": { "baseColorTexture": { "index": texture }, "metallicFactor": 0.0, "roughnessFactor": 0.85 },
                }));
                self.list("materials").len() - 1
            });
            self.list("meshes").push(json!({ "name": format!("{part}/print"), "primitives": [{ "attributes": attributes, "indices": indices, "material": material }] }));
            let mesh = self.list("meshes").len() - 1;
            let skin = self.json["nodes"].as_array().into_iter().flatten().find(|n| n["mesh"] == json!(prim.mesh)).map(|n| n["skin"].clone()).filter(|s| !s.is_null());
            let mut node = json!({ "name": format!("{part}/print"), "mesh": mesh });
            if let Some(skin) = skin {
                node["skin"] = skin;
            }
            self.list("nodes").push(node);
            let node = self.list("nodes").len() - 1;
            let scene = self.json["scene"].as_u64().unwrap_or(0) as usize;
            self.json["scenes"][scene]["nodes"].as_array_mut().context("a GLB without a scene")?.push(json!(node));
        }
        Ok(())
    }

    /// The beard as fine fuzz over the face. The game paints a character's stubble into the face's texture and grows its
    /// strands thin and short over it; drawn whole and solid here they would read as a thick black moustache (Jason's,
    /// 2026-12-21). So each point of the beard takes the colour of the face under it, a shade darker, and lets the face
    /// show through.
    fn stubble(&mut self, folder: &Path) {
        let cell = |p: V3| p.map(|v| (v / 0.005).floor() as i32);
        let mut skin: HashMap<[i32; 3], Vec<(V3, V3)>> = HashMap::new();
        let prims = self.prims();
        for prim in prims.iter().filter(|p| is_head(&p.part) && !p.part.ends_with("_eyes")) {
            let Some(uri) = prim.json["material"].as_u64().and_then(|m| self.picture(&self.json["materials"][m as usize])) else { continue };
            let Ok(picture) = image::open(folder.join(uri)) else { continue };
            let picture = picture.to_rgb8();
            let (w, h) = picture.dimensions();
            let a = &prim.json["attributes"];
            let (Some(at), Some(uv)) = (self.floats::<3>(&a["POSITION"]), self.floats::<2>(&a["TEXCOORD_0"])) else { continue };
            for (p, t) in at.iter().zip(&uv) {
                let of = |v: f32, size: u32| ((v.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
                skin.entry(cell(*p)).or_default().push((*p, picture.get_pixel(of(t[0], w), of(t[1], h)).0.map(linear)));
            }
        }
        if skin.is_empty() {
            return;
        }
        let mut material = None;
        for prim in &prims {
            if self.json["meshes"][prim.mesh]["name"].as_str().is_none_or(|n| !n.ends_with("/strands")) || pedlook::slot_of(&prim.part) != "beard" {
                continue;
            }
            let Some(points) = self.floats::<3>(&prim.json["attributes"]["POSITION"]) else { continue };
            let shade: Vec<u8> = points
                .iter()
                .flat_map(|p| {
                    let [x, y, z] = cell(*p);
                    let near = (0..27)
                        .filter_map(|i| skin.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1]))
                        .flatten()
                        .min_by(|a, b| length(sub(a.0, *p)).total_cmp(&length(sub(b.0, *p))));
                    let [r, g, b] = near.map_or([0.03, 0.02, 0.015], |n| times(n.1, STUBBLE_SHADE));
                    [r, g, b, STUBBLE_ALPHA]
                })
                .flat_map(f32::to_le_bytes)
                .collect();
            let shade = self.push(&shade, json!({ "componentType": 5126, "count": points.len(), "type": "VEC4" }));
            let material = *material.get_or_insert_with(|| {
                self.list("materials").push(json!({
                    "name": format!("{}/stubble", prim.part), "alphaMode": "BLEND", "doubleSided": true,
                    "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.8 }
                }));
                self.list("materials").len() - 1
            });
            let own = &mut self.json["meshes"][prim.mesh]["primitives"][prim.at];
            own["attributes"]["COLOR_0"] = json!(shade);
            own["material"] = json!(material);
        }
    }

    /// Puts a cap in the hair's colour over the skin it grows on: far fewer hairs are drawn than the game has, and the
    /// skin would shine through.
    fn scalp(&mut self) -> Result<()> {
        let mut near: HashMap<[i32; 3], u32> = HashMap::new();
        let (mut tone, mut count, mut style) = ([0.0f32; 3], 0.0f32, None);
        let cell = |p: V3| p.map(|v| (v / 0.005).floor() as i32);
        let prims = self.prims();
        for prim in &prims {
            if self.json["meshes"][prim.mesh]["name"].as_str().is_none_or(|n| !n.ends_with("/strands")) || pedlook::slot_of(&prim.part) != "hair" {
                continue;
            }
            style.get_or_insert_with(|| prim.part.clone());
            let a = &prim.json["attributes"];
            for p in self.floats::<3>(&a["POSITION"]).unwrap_or_default() {
                *near.entry(cell(p)).or_default() += 1;
            }
            let shades = self.floats::<3>(&a["COLOR_0"]).or_else(|| Some(self.whole::<3>(&a["COLOR_0"])?.into_iter().map(|c| c.map(|v| v as f32 / 255.0)).collect()));
            for c in shades.unwrap_or_default() {
                (tone, count) = (add(tone, c), count + 1.0);
            }
        }
        let Some(style) = style.filter(|_| count > 0.0) else { return Ok(()) };
        let [r, g, b] = times(tone, 0.8 / count);
        let mut material = None;
        for prim in prims.iter().filter(|p| is_head(&p.part) && !p.part.ends_with("_eyes")) {
            let a = &prim.json["attributes"];
            let (Some(p), Some(n), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            // how fully each point is grown over: a cap under the hair, which fades out where the strands thin
            let grown: Vec<f32> = p
                .iter()
                .map(|p| {
                    let [x, y, z] = cell(*p);
                    let hairs = (0..27).filter_map(|i| near.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])).sum::<u32>() as f32 / SCALP_HAIRS as f32;
                    let k = ((hairs - SCALP_FADE) / (1.0 - SCALP_FADE)).clamp(0.0, 1.0);
                    k * k * (3.0 - 2.0 * k)
                })
                .collect();
            let t: Vec<u32> = t.into_iter().flatten().collect();
            let cap: Vec<u8> = t
                .chunks_exact(3)
                .filter(|t| t.iter().all(|v| (*v as usize) < grown.len()) && t.iter().any(|v| grown[*v as usize] > 0.0))
                .flatten()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            if cap.is_empty() {
                continue;
            }
            let count = cap.len() / 4;
            let out: Vec<u8> = p.iter().zip(&n).flat_map(|(p, n)| add(*p, times(*n, 0.0006))).flat_map(f32::to_le_bytes).collect();
            let edge = |f: fn(f32, f32) -> f32, from: f32| p.iter().fold([from; 3], |m, p| [0, 1, 2].map(|k| f(m[k], p[k])));
            let at = self.push(&out, json!({ "componentType": 5126, "count": p.len(), "type": "VEC3", "min": edge(f32::min, f32::MAX), "max": edge(f32::max, f32::MIN) }));
            let indices = self.push(&cap, json!({ "componentType": 5125, "count": count, "type": "SCALAR" }));
            let shade: Vec<u8> = grown.iter().flat_map(|g| [1.0, 1.0, 1.0, *g]).flat_map(f32::to_le_bytes).collect();
            let shade = self.push(&shade, json!({ "componentType": 5126, "count": grown.len(), "type": "VEC4" }));
            let material = *material.get_or_insert_with(|| {
                self.list("materials")
                    .push(json!({ "name": format!("{style}/scalp"), "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorFactor": [r, g, b, 1.0] } }));
                self.list("materials").len() - 1
            });
            let mut own = json!({ "attributes": { "POSITION": at, "NORMAL": a["NORMAL"], "COLOR_0": shade }, "indices": indices, "material": material });
            for held in ["JOINTS_0", "WEIGHTS_0", "JOINTS_1", "WEIGHTS_1"].iter().filter(|k| !a[**k].is_null()) {
                own["attributes"][*held] = a[*held].clone();
            }
            self.list("meshes").push(json!({ "name": format!("{style}/scalp"), "primitives": [own] }));
            let mesh = self.list("meshes").len() - 1;
            let skinned = self.json["nodes"].as_array().into_iter().flatten().find(|n| n["mesh"] == json!(prim.mesh)).map(|n| n["skin"].clone()).filter(|s| !s.is_null());
            let mut node = json!({ "name": format!("{style}/scalp"), "mesh": mesh });
            if let Some(skin) = skinned {
                node["skin"] = skin;
            }
            self.list("nodes").push(node);
            let node = self.list("nodes").len() - 1;
            let scene = self.json["scene"].as_u64().unwrap_or(0) as usize;
            self.json["scenes"][scene]["nodes"].as_array_mut().context("a GLB without a scene")?.push(json!(node));
        }
        Ok(())
    }

    /// glTF's map of a skin's roughness (green; no metal, so no blue), from the game's `SpecularTex` of it. That its
    /// green is the roughness is read off the pictures: lips and eyelids' rims are darker, the dry skin lighter.
    fn skin_map(&self, material: &Value, folder: &Path) -> Option<String> {
        let map = material["extras"]["textures"].as_array()?.iter().find(|t| t["param_hash"] == json!("c6f46e79") && t["status"] == json!("ok"))?;
        let uri = map["png"].as_str()?;
        let name = format!("{}_rough.png", uri.trim_end_matches(".png"));
        if !folder.join(&name).is_file() {
            let mut picture = image::open(folder.join(uri)).ok()?.to_rgba8();
            for p in picture.pixels_mut() {
                p.0 = [255, p.0[1], 0, 255];
            }
            picture.save(folder.join(&name)).ok()?;
        }
        Some(name)
    }

    /// The points of the parts `of` names, with their normals.
    fn surface(&self, of: impl Fn(&str) -> bool) -> Vec<(V3, V3)> {
        let mut out = Vec::new();
        for prim in self.prims().iter().filter(|p| of(&p.part)) {
            let a = &prim.json["attributes"];
            if let (Some(p), Some(n)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"])) {
                out.extend(p.into_iter().zip(n));
            }
        }
        out
    }

    /// Brows and lashes (stand-ins most of all) are made for a face of their own: the generic lashes stood up to 9 mm before Lucia's
    /// lids (her eyes lie deeper), a sheet over them. Each strand (`vertices_per_strand` in the scene's extras, as the ribbons are
    /// written) that stands off the face `skin` is moved along the face's normal until its root touches it; without strands each
    /// bit (a side; of lashes, the upper and the lower) is moved by what its nearest points stand off.
    /// Lashes made for wider eyes (the stand-ins) reach past the corners: each side's are drawn in across to `eyes`
    /// (the eyeballs' points), inner end `LASH_IN` past the eyeball, outer end `LASH_OUT`. Lashes that fit already are left.
    fn fit_eyes(&mut self, eyes: &[V3]) {
        for prim in self.prims() {
            let a = &prim.json["attributes"];
            let Some(mut p) = self.floats::<3>(&a["POSITION"]) else { continue };
            let mut moved = false;
            for sign in [1.0f32, -1.0] {
                let span = |xs: &mut Vec<f32>, lo: f32, hi: f32| -> Option<(f32, f32)> {
                    xs.sort_by(f32::total_cmp);
                    (xs.len() >= 8).then(|| (xs[(xs.len() as f32 * lo) as usize], xs[((xs.len() as f32 * hi) as usize).min(xs.len() - 1)]))
                };
                let Some((ein, eout)) = span(&mut eyes.iter().map(|q| q[0] * sign).filter(|x| *x > 0.0).collect(), 0.0, 1.0) else { continue };
                let Some((lin, lout)) = span(&mut p.iter().map(|q| q[0] * sign).filter(|x| *x > 0.0).collect(), 0.05, 0.95) else { continue };
                let (tin, tout) = (ein + LASH_IN, eout + LASH_OUT);
                if lout <= tout + 0.002 || lout - lin < 0.005 {
                    continue;
                }
                let scale = (tout - tin) / (lout - lin);
                for q in p.iter_mut().filter(|q| q[0] * sign > 0.0) {
                    q[0] = sign * (tin + (q[0] * sign - lin) * scale).max(0.001);
                }
                moved = true;
            }
            if moved {
                self.put(&a["POSITION"], &p);
                let edge = |pick: fn(f32, f32) -> f32| -> V3 { std::array::from_fn(|k| p.iter().map(|q| q[k]).reduce(pick).unwrap_or(0.0)) };
                let accessor = &mut self.json["accessors"][a["POSITION"].as_u64().unwrap_or(0) as usize];
                (accessor["min"], accessor["max"]) = (json!(edge(f32::min)), json!(edge(f32::max)));
            }
        }
    }

    fn seat(&mut self, skin: &[(V3, V3)], lashes: bool) {
        if skin.is_empty() {
            return;
        }
        let per = self.json["scenes"][0]["extras"]["vertices_per_strand"].as_u64().unwrap_or(0) as usize;
        for prim in self.prims() {
            let a = &prim.json["attributes"];
            let Some(mut p) = self.floats::<3>(&a["POSITION"]) else { continue };
            let Some((lo, hi)) = p.iter().fold(None, |b: Option<(V3, V3)>, q| Some(b.map_or((*q, *q), |(l, h)| ([0, 1, 2].map(|k| l[k].min(q[k])), [0, 1, 2].map(|k| h[k].max(q[k])))))) else { continue };
            // the face near the piece
            let near: Vec<&(V3, V3)> = skin.iter().filter(|(q, _)| (0..3).all(|k| q[k] >= lo[k] - 0.02 && q[k] <= hi[k] + 0.02)).collect();
            if near.is_empty() {
                continue;
            }
            // how far a point stands off the face, and which way that is
            let off = |q: &V3| -> Option<(f32, V3)> {
                let (at, n) = near.iter().min_by(|a, b| dist2(&a.0, q).total_cmp(&dist2(&b.0, q)))?;
                Some(((0..3).map(|k| (q[k] - at[k]) * n[k]).sum::<f32>(), *n))
            };
            let mut moved = false;
            if per > 0 && p.len() % per == 0 {
                for strand in p.chunks_mut(per) {
                    // the root: the strand's first point (its ribbon's first four corners)
                    let root: V3 = std::array::from_fn(|k| strand[..4.min(strand.len())].iter().map(|q| q[k]).sum::<f32>() / 4.0);
                    let Some((gap, n)) = off(&root) else { continue };
                    if gap > 0.0005 {
                        let step = gap - 0.0002;
                        for q in strand.iter_mut() {
                            for k in 0..3 {
                                q[k] -= n[k] * step;
                            }
                        }
                        // an upper lash made for eyes that stand further out rises too steeply for these: up the lid, not off it
                        let root: V3 = std::array::from_fn(|k| root[k] - n[k] * step);
                        if lashes && strand.last().is_some_and(|tip| tip[1] > root[1]) {
                            let (sin, cos) = LASH_TILT.to_radians().sin_cos();
                            for q in strand.iter_mut() {
                                let (y, z) = (q[1] - root[1], q[2] - root[2]);
                                (q[1], q[2]) = (root[1] + y * cos - z * sin, root[2] + y * sin + z * cos);
                            }
                        }
                        moved = true;
                    }
                }
            } else {
                let side = |q: &V3| q[0] >= 0.0;
                let groups: Vec<(bool, bool)> = [(false, false), (false, true), (true, false), (true, true)].into_iter().filter(|g| lashes || !g.1).collect();
                for (right, top) in groups {
                    let mid = {
                        let ys: Vec<f32> = p.iter().filter(|q| side(q) == right).map(|q| q[1]).collect();
                        ys.iter().sum::<f32>() / ys.len().max(1) as f32
                    };
                    let of = |q: &V3| side(q) == right && (!lashes || (q[1] >= mid) == top);
                    let mut gaps: Vec<(f32, V3)> = p.iter().filter(|q| of(q)).filter_map(off).collect();
                    if gaps.len() < 8 {
                        continue;
                    }
                    gaps.sort_by(|a, b| a.0.total_cmp(&b.0));
                    let (gap, _) = gaps[gaps.len() / 10];
                    if gap <= 0.001 {
                        continue;
                    }
                    let n = gaps.iter().fold([0.0f32; 3], |s, (_, n)| [s[0] + n[0], s[1] + n[1], s[2] + n[2]]);
                    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
                    let step = (gap - 0.0003) / len;
                    for q in p.iter_mut().filter(|q| of(q)) {
                        for k in 0..3 {
                            q[k] -= n[k] * step;
                        }
                    }
                    moved = true;
                }
            }
            if moved {
                self.put(&a["POSITION"], &p);
                let edge = |pick: fn(f32, f32) -> f32| -> V3 { std::array::from_fn(|k| p.iter().map(|q| q[k]).reduce(pick).unwrap_or(0.0)) };
                let accessor = &mut self.json["accessors"][a["POSITION"].as_u64().unwrap_or(0) as usize];
                (accessor["min"], accessor["max"]) = (json!(edge(f32::min)), json!(edge(f32::max)));
            }
        }
    }

    /// The box of the parts `of` names: lowest and highest corner.
    fn bounds(&self, of: impl Fn(&str) -> bool) -> Option<(V3, V3)> {
        let mut out: Option<(V3, V3)> = None;
        for prim in self.prims().iter().filter(|p| of(&p.part)) {
            for p in self.floats::<3>(&prim.json["attributes"]["POSITION"]).unwrap_or_default() {
                let (lo, hi) = out.get_or_insert((p, p));
                *lo = [0, 1, 2].map(|k| lo[k].min(p[k]));
                *hi = [0, 1, 2].map(|k| hi[k].max(p[k]));
            }
        }
        out
    }

    fn joints(&self) -> Vec<Joint> {
        let skin = &self.json["skins"][0];
        let nodes: Vec<usize> = skin["joints"].as_array().into_iter().flatten().filter_map(|j| Some(j.as_u64()? as usize)).collect();
        let place: HashMap<usize, usize> = nodes.iter().enumerate().map(|(i, n)| (*n, i)).collect();
        let bind = self.floats::<16>(&skin["inverseBindMatrices"]).unwrap_or_default();
        let mut out: Vec<Joint> = nodes
            .iter()
            .enumerate()
            .map(|(i, n)| Joint {
                name: self.json["nodes"][*n]["name"].as_str().unwrap_or("").to_owned(),
                parent: None,
                rest: bind.get(i).map_or(Rigid::STILL, |m| Rigid(*m)).inverse(),
            })
            .collect();
        for (i, n) in nodes.iter().enumerate() {
            for child in self.json["nodes"][*n]["children"].as_array().into_iter().flatten() {
                if let Some(&c) = child.as_u64().and_then(|c| place.get(&(c as usize))) {
                    out[c].parent = Some(i);
                }
            }
        }
        out
    }

    /// A watch or a ring is modelled at its own root bone, under the feet, and has bones on the body that nothing
    /// follows: the game moves it onto one of them. The left one, when there are two.
    fn attach_worn(&mut self) {
        let joints = self.joints();
        let mut worn: Vec<(String, Vec<Value>)> = Vec::new();
        for prim in self.prims() {
            match worn.iter_mut().find(|w| w.0 == prim.part) {
                Some(w) => w.1.push(prim.json),
                None => worn.push((prim.part, vec![prim.json])),
            }
        }
        for (_, prims) in worn {
            let Some((at, moved)) = self.worn_place(&joints, &prims) else { continue };
            for a in prims.iter().map(|p| &p["attributes"]) {
                if let Some(p) = self.floats::<3>(&a["POSITION"]) {
                    let p: Vec<V3> = p.iter().map(|v| moved.place(*v)).collect();
                    self.put(&a["POSITION"], &p);
                    let edge = |pick: fn(f32, f32) -> f32| -> V3 { std::array::from_fn(|k| p.iter().map(|p| p[k]).reduce(pick).unwrap_or(0.0)) };
                    let accessor = &mut self.json["accessors"][a["POSITION"].as_u64().unwrap_or(0) as usize];
                    (accessor["min"], accessor["max"]) = (json!(edge(f32::min)), json!(edge(f32::max)));
                }
                if let Some(n) = self.floats::<3>(&a["NORMAL"]) {
                    let n: Vec<V3> = n.iter().map(|v| moved.turn(*v)).collect();
                    self.put(&a["NORMAL"], &n);
                }
                self.hold(&a["JOINTS_0"], at);
            }
        }
    }

    /// The bone an accessory is moved onto, and the way there; none for what is modelled in its place.
    fn worn_place(&self, joints: &[Joint], prims: &[Value]) -> Option<(usize, Rigid)> {
        let mut used = HashSet::new();
        let (mut low, mut high) = ([f32::MAX; 3], [f32::MIN; 3]);
        for a in prims.iter().map(|p| &p["attributes"]) {
            for p in self.floats::<3>(&a["POSITION"])? {
                low = std::array::from_fn(|k| low[k].min(p[k]));
                high = std::array::from_fn(|k| high[k].max(p[k]));
            }
            let (j, w) = (self.whole::<4>(&a["JOINTS_0"])?, self.whole::<4>(&a["WEIGHTS_0"])?);
            used.extend(j.iter().zip(&w).flat_map(|(j, w)| (0..4).filter(|&k| w[k] > 0).map(|k| j[k] as usize)));
        }
        let first = *used.iter().min()?;
        let family = joints.get(first)?.family();
        if family.is_empty() || BODY.contains(&family) || used.iter().any(|j| joints.get(*j).is_none_or(|j| j.family() != family)) {
            return None;
        }
        let mut root = first;
        while let Some(p) = joints[root].parent.filter(|p| joints[*p].family() == family) {
            root = p;
        }
        let below = |j: usize| std::iter::successors(Some(j), |j| joints[*j].parent).take(joints.len()).any(|j| j == root);
        let at = (0..joints.len())
            .filter(|j| !used.contains(j) && joints[*j].family() == family && !below(*j))
            .min_by_key(|j| (!joints[*j].name.contains("_L_"), *j))?;
        let (from, to) = (joints[root].rest, joints[at].rest);
        let middle = times(add(low, high), 0.5);
        if length(sub(middle, from.origin())) > 0.25 || length(sub(to.origin(), from.origin())) < 0.3 {
            return None;
        }
        Some((at, to.after(&from.inverse())))
    }

    /// Every joint an accessor names becomes `joint`.
    fn hold(&mut self, at: &Value, joint: usize) {
        let Some(s) = self.span(at) else { return };
        for i in 0..s.count {
            for k in 0..s.width {
                let at = s.start + i * s.step;
                match s.kind {
                    5123 => self.bin[at + k * 2..][..2].copy_from_slice(&(joint as u16).to_le_bytes()),
                    5121 if joint < 256 => self.bin[at + k] = joint as u8,
                    _ => {}
                }
            }
        }
    }

    /// Leaves out the triangles of skin right under a garment. The game has skin cut to each garment, but which cut goes
    /// with which is not known, so the skin would show through.
    fn hide_skin(&mut self, out: f32) {
        self.hide_under(out, &["top", "outer", "bottom", "full", "feet", "gloves"], is_skin);
        // a belt's buckle stands out of a shirt that hangs over it
        self.hide_under(out, &["top", "outer"], |part| pedlook::slot_of(part) == "bottom");
    }

    /// Leaves away what of the parts `under` is no further than `out` below the garments in `slots`.
    fn hide_under(&mut self, out: f32, slots: &[&str], under_them: fn(&str) -> bool) {
        let prims = self.prims();
        let mut cloth = Cloth::default();
        for prim in &prims {
            if slots.contains(&pedlook::slot_of(&prim.part).as_str())
                && let (Some(p), Some(t)) = (self.floats::<3>(&prim.json["attributes"]["POSITION"]), self.whole::<1>(&prim.json["indices"]))
            {
                for t in t.chunks_exact(3) {
                    if let [Some(&a), Some(&b), Some(&c)] = [t[0], t[1], t[2]].map(|v| p.get(v[0] as usize)) {
                        cloth.add(a, b, c);
                    }
                }
            }
        }
        if cloth.0.is_empty() {
            return;
        }
        for prim in prims.iter().filter(|p| under_them(&p.part)) {
            let a = &prim.json["attributes"];
            let (Some(p), Some(n), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            let t: Vec<u32> = t.into_iter().flatten().filter(|v| (*v as usize) < p.len()).collect();
            let mut under: Vec<bool> = p.iter().zip(&n).map(|(p, n)| cloth.covers(*p, *n, out)).collect();
            // it runs on a little under the hem; points doubled at a seam are one place
            let place = |v: u32| p[v as usize].map(|v| (v * 2000.0).round() as i32);
            for _ in 0..2 {
                let open: HashSet<[i32; 3]> = (0..p.len() as u32).filter(|v| !under[*v as usize]).map(place).collect();
                for t in t.chunks_exact(3).filter(|t| t.iter().any(|v| open.contains(&place(*v)))) {
                    t.iter().for_each(|v| under[*v as usize] = false);
                }
            }
            let mut left: Vec<u32> = t.chunks_exact(3).filter(|t| !t.iter().all(|v| under[*v as usize])).flatten().copied().collect();
            if left.len() == t.len() {
                continue;
            }
            // glTF has no primitives without triangles: one that can't be seen
            if left.is_empty() {
                left = vec![t[0]; 3];
            }
            let bytes: Vec<u8> = left.iter().flat_map(|v| v.to_le_bytes()).collect();
            let indices = self.push(&bytes, json!({ "componentType": 5125, "count": left.len(), "type": "SCALAR" }));
            self.json["meshes"][prim.mesh]["primitives"][prim.at]["indices"] = json!(indices);
        }
    }

    /// Leaves away the hair that comes out through a hat: what lies behind the hat as seen from inside its crown. Hair under the
    /// brim stays.
    fn under_hat(&mut self) {
        let prims = self.prims();
        let mut hat: Vec<[V3; 3]> = Vec::new();
        for prim in prims.iter().filter(|p| pedlook::slot_of(&p.part) == "hat") {
            let (Some(p), Some(t)) = (self.floats::<3>(&prim.json["attributes"]["POSITION"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            hat.extend(t.chunks_exact(3).filter_map(|t| Some([*p.get(t[0][0] as usize)?, *p.get(t[1][0] as usize)?, *p.get(t[2][0] as usize)?])));
        }
        let Some(shell) = Shell::of(&hat) else { return };
        for prim in &prims {
            if self.json["meshes"][prim.mesh]["name"].as_str().is_none_or(|n| !n.ends_with("/strands")) || pedlook::slot_of(&prim.part) != "hair" {
                continue;
            }
            let (Some(p), Some(t)) = (self.floats::<3>(&prim.json["attributes"]["POSITION"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            let t: Vec<u32> = t.into_iter().flatten().filter(|v| (*v as usize) < p.len()).collect();
            let out: Vec<bool> = p.iter().map(|p| shell.hides(*p)).collect();
            let mut left: Vec<u32> = t.chunks_exact(3).filter(|t| !t.iter().any(|v| out[*v as usize])).flatten().copied().collect();
            if left.len() == t.len() {
                continue;
            }
            // glTF has no primitives without triangles: one that can't be seen
            if left.is_empty() {
                left = vec![t[0]; 3];
            }
            let bytes: Vec<u8> = left.iter().flat_map(|v| v.to_le_bytes()).collect();
            let indices = self.push(&bytes, json!({ "componentType": 5125, "count": left.len(), "type": "SCALAR" }));
            self.json["meshes"][prim.mesh]["primitives"][prim.at]["indices"] = json!(indices);
        }
    }

    /// Adds what `other` is, strands grown as ribbons or a garment, as a `kind` of the part `name`, held by `bone`.
    fn join(&mut self, other: Self, name: &str, kind: &str, bone: &str) -> Result<()> {
        let head = self.joints().iter().position(|j| j.name == bone);
        self.bin.resize(self.bin.len().next_multiple_of(4), 0);
        let start = self.bin.len();
        self.bin.extend(&other.bin);
        let [views, accessors, materials] = ["bufferViews", "accessors", "materials"].map(|k| self.list(k).len());
        let moved = |v: &Value, by: usize| json!(v.as_u64().unwrap_or(0) as usize + by);
        let all = |key: &str| other.json[key].as_array().cloned().unwrap_or_default();
        for mut v in all("bufferViews") {
            v["byteOffset"] = moved(&v["byteOffset"], start);
            self.list("bufferViews").push(v);
        }
        for mut a in all("accessors") {
            a["bufferView"] = moved(&a["bufferView"], views);
            self.list("accessors").push(a);
        }
        for mut m in all("materials") {
            m["name"] = json!(format!("{name}/{}", if kind == "strands" { "hair" } else { kind }));
            self.list("materials").push(m);
        }
        for mut mesh in all("meshes") {
            mesh["name"] = json!(format!("{name}/{kind}"));
            for prim in mesh["primitives"].as_array_mut().into_iter().flatten() {
                for (_, a) in prim["attributes"].as_object_mut().into_iter().flatten() {
                    *a = moved(a, accessors);
                }
                prim["indices"] = moved(&prim["indices"], accessors);
                prim["material"] = moved(&prim["material"], materials);
                let Some(head) = head else { continue };
                let count = self.span(&prim["attributes"]["POSITION"]).context("hair without points")?.count;
                let joints: Vec<u8> = [head as u16, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
                let joints = self.push(&joints.repeat(count), json!({ "componentType": 5123, "count": count, "type": "VEC4" }));
                let weights = self.push(&[255, 0, 0, 0].repeat(count), json!({ "componentType": 5121, "normalized": true, "count": count, "type": "VEC4" }));
                prim["attributes"]["JOINTS_0"] = json!(joints);
                prim["attributes"]["WEIGHTS_0"] = json!(weights);
            }
            self.list("meshes").push(mesh);
            let mut node = json!({ "name": format!("{name}/{kind}"), "mesh": self.list("meshes").len() - 1 });
            if head.is_some() {
                node["skin"] = json!(0);
            }
            self.list("nodes").push(node);
            let node = self.list("nodes").len() - 1;
            let scene = self.json["scene"].as_u64().unwrap_or(0) as usize;
            self.json["scenes"][scene]["nodes"].as_array_mut().context("a GLB without a scene")?.push(json!(node));
        }
        Ok(())
    }
}

/// How far out a hat is in each direction from the middle of its crown.
struct Shell {
    middle: V3,
    lowest: f32,
    near: Vec<f32>,
}

impl Shell {
    const ROUND: usize = 256;
    const DOWN: usize = 128;

    fn of(hat: &[[V3; 3]]) -> Option<Self> {
        let all = || hat.iter().flatten();
        let (lowest, top) = all().fold(None, |b: Option<(f32, f32)>, p| Some(b.map_or((p[1], p[1]), |(l, h)| (l.min(p[1]), h.max(p[1])))))?;
        // the crown is the upper half: a peak or a brim reaches out to one side of it
        let crown: Vec<&V3> = all().filter(|p| p[1] > (lowest + top) / 2.0).collect();
        let mean = |k: usize| crown.iter().map(|p| p[k]).sum::<f32>() / crown.len().max(1) as f32;
        let mut shell = Self { middle: [mean(0), lowest + (top - lowest) * 0.3, mean(2)], lowest, near: vec![f32::MAX; Self::ROUND * Self::DOWN] };
        for [a, b, c] in hat {
            // points all over it, closer together than a cell is wide
            let n = ([sub(*b, *a), sub(*c, *a), sub(*c, *b)].map(length).into_iter().fold(0.0, f32::max) / 0.0015).ceil().clamp(1.0, 200.0) as usize;
            for i in 0..=n {
                for j in 0..=n - i {
                    let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                    let (at, far) = shell.cell(add(*a, add(times(sub(*b, *a), u), times(sub(*c, *a), v))));
                    shell.near[at] = shell.near[at].min(far);
                }
            }
        }
        // straight up the cells are slivers that a point can miss: as near as the nearest around there
        for row in 0..6 {
            let around = &mut shell.near[row * Self::ROUND..(row + 1) * Self::ROUND];
            let least = around.iter().copied().fold(f32::MAX, f32::min);
            around.iter_mut().filter(|n| **n == f32::MAX).for_each(|n| *n = least);
        }
        Some(shell)
    }

    /// The cell of the direction to `p`, and how far `p` is.
    fn cell(&self, p: V3) -> (usize, f32) {
        let d = sub(p, self.middle);
        let far = length(d).max(1e-6);
        let round = (d[2].atan2(d[0]) / std::f32::consts::TAU + 0.5) * Self::ROUND as f32;
        let down = (d[1] / far).clamp(-1.0, 1.0).acos() / std::f32::consts::PI * Self::DOWN as f32;
        ((down as usize).min(Self::DOWN - 1) * Self::ROUND + (round as usize).min(Self::ROUND - 1), far)
    }

    fn hides(&self, p: V3) -> bool {
        let (at, far) = self.cell(p);
        p[1] > self.lowest && far > self.near[at] - 0.002
    }
}

/// Points all over some garments, 8 mm apart, by the cell of a grid they are in.
#[derive(Default)]
struct Cloth(HashMap<[i32; 3], Vec<V3>>);

impl Cloth {
    fn cell(p: V3) -> [i32; 3] {
        p.map(|v| (v / 0.02).floor() as i32)
    }

    fn add(&mut self, a: V3, b: V3, c: V3) {
        let (ab, ac) = (sub(b, a), sub(c, a));
        let longest = length(ab).max(length(ac)).max(length(sub(c, b)));
        let n = ((longest / 0.008).ceil() as usize).clamp(1, 40);
        for i in 0..=n {
            for j in 0..=(n - i) {
                let p = add(a, add(times(ab, i as f32 / n as f32), times(ac, j as f32 / n as f32)));
                self.0.entry(Self::cell(p)).or_default().push(p);
            }
        }
    }

    /// Whether there is cloth right over the skin at `p`, which faces `n`: up to 5 cm above it, or `out` below.
    fn covers(&self, p: V3, n: V3, out: f32) -> bool {
        let k = Self::cell(p);
        let near = (-3..=3).flat_map(|x| (-3..=3).flat_map(move |y| (-3..=3).map(move |z| [k[0] + x, k[1] + y, k[2] + z])));
        near.filter_map(|k| self.0.get(&k)).flatten().any(|g| {
            let d = sub(*g, p);
            let along = dot(d, n);
            let off = sub(d, times(n, along));
            (-out..=0.05).contains(&along) && dot(off, off) < 0.009 * 0.009
        })
    }
}

/// The drawable a mesh or a material is of.
/// Nothing but shade, and next to no or nearly full red and blue.
fn is_dye_map(picture: &image::RgbaImage) -> bool {
    let sharp = |v: u8| !(40..=215).contains(&v);
    let of_all = |test: &dyn Fn(&[u8; 4]) -> bool| picture.pixels().filter(|p| test(&p.0)).count() as f32 / picture.pixels().len().max(1) as f32;
    of_all(&|p| sharp(p[0]) && sharp(p[2])) > 0.85 && of_all(&|p| p[0] > 215 && p[2] > 215 || p.iter().take(3).all(|v| *v < 25)) < 0.3
}

/// Each point in the colour its part is dyed in at its shade.
fn paint(picture: &mut image::RgbaImage, dye: impl Fn(usize, u8) -> [u8; 3]) {
    let ramps: [Vec<V3>; 3] = std::array::from_fn(|which| (0..=255).map(|shade| dye(which, shade).map(f32::from)).collect());
    for p in picture.pixels_mut() {
        let [r, g, b, _] = p.0;
        let [first, second, third] = [0, 1, 2].map(|which| ramps[which][g as usize]);
        let (r, b) = (f32::from(r) / 255.0, f32::from(b) / 255.0);
        for k in 0..3 {
            let c = first[k] + (second[k] - first[k]) * r;
            p.0[k] = (c + (third[k] - c) * b).round() as u8;
        }
    }
}

fn part_of(named: &Value) -> String {
    named["name"].as_str().unwrap_or("").split('/').next().unwrap_or("").to_ascii_lowercase()
}

/// What of a triangle lies in a picture, from where its corners do: the corners of that, as shares of the three.
fn cut_to_picture(q: [[f32; 2]; 3]) -> Vec<[f32; 3]> {
    let mut out = vec![[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    for (axis, sign, edge) in [(0, 1.0, 0.0), (0, -1.0, 1.0), (1, 1.0, 0.0), (1, -1.0, 1.0f32)] {
        // how far inside this edge
        let inside = |w: &[f32; 3]| sign * ((0..3).map(|i| w[i] * q[i][axis]).sum::<f32>() - edge);
        let mut kept = Vec::new();
        for (i, a) in out.iter().enumerate() {
            let b = &out[(i + 1) % out.len()];
            let (da, db) = (inside(a), inside(b));
            if da >= 0.0 {
                kept.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let t = da / (da - db);
                kept.push(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t));
            }
        }
        out = kept;
        if out.is_empty() {
            break;
        }
    }
    out
}

/// A drawable of bare skin: the hands and upper body, the feet and lower body.
fn is_head(part: &str) -> bool {
    pedlook::slot_of(part) == "head" || outfit::is_animal(part) && part.contains("_head_")
}

/// How rough and how metallic a part is, by the word of what it is. An estimate: the game's own maps of cloth are not
/// understood well enough to be read.
fn shine_of(part: &str) -> (f64, f64) {
    let word = pedlook::item_word(part);
    let slot = pedlook::slot_of(part);
    let starts = |of: &[&str]| of.iter().any(|w| word.starts_with(w));
    let holds = |of: &[&str]| of.iter().any(|w| word.contains(w));
    match slot.as_str() {
        "eyes" => return (0.08, 0.0),
        "teeth" => return (0.25, 0.0),
        // skin: the game's has no map of it in the install (`SpecularTex` of the body is made as it runs, the face's
        // presets name none); at 0.5 a nose shone like wet, where the game's shows a soft sheen
        "head" | "body upper" | "body lower" => return (0.6, 0.0),
        _ => {}
    }
    if part.contains("_eyes") || starts(&["eyecaps"]) {
        (0.08, 0.0)
    } else if starts(&["necklace", "bracelet", "ring", "earring", "chain", "watch", "bodypiercing", "piercing", "teethaccs", "grill"]) {
        (0.28, 0.85)
    } else if starts(&["shades", "specs", "goggles"]) {
        (0.12, 0.0)
    } else if holds(&["helmet"]) {
        (0.25, 0.0)
    } else if holds(&["leather", "biker", "motorcycle", "latex", "chemical"]) {
        (0.42, 0.0)
    } else if starts(&["boots", "shoesdress", "shoesheel", "shoesoxford", "shoesloafer", "heels", "belt", "bag", "holster"]) {
        (0.5, 0.0)
    } else if starts(&["shoes", "gloves", "armor"]) {
        (0.7, 0.0)
    } else {
        (0.86, 0.0)
    }
}

fn is_skin(part: &str) -> bool {
    matches!(pedlook::slot_of(part).as_str(), "body upper" | "body lower") || outfit::is_animal(part) && part.contains("_body_")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A GLB of one triangle of the drawable `part`.
    fn triangle(part: &str, height: f32, material: Value) -> Glb {
        let points: [V3; 3] = [[0.0, height, 0.0], [0.0, height, 0.01], [0.01, height, 0.0]];
        let mut g = Glb { json: json!({ "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }], "materials": [material] }), bin: Vec::new() };
        let bytes = |v: &[V3]| v.iter().flatten().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        g.push(&bytes(&points), json!({ "componentType": 5126, "count": 3, "type": "VEC3" }));
        g.push(&bytes(&[[0.0, 1.0, 0.0]; 3]), json!({ "componentType": 5126, "count": 3, "type": "VEC3" }));
        let indices: Vec<u8> = [0u32, 1, 2].iter().flat_map(|v| v.to_le_bytes()).collect();
        g.push(&indices, json!({ "componentType": 5125, "count": 3, "type": "SCALAR" }));
        g.json["meshes"] = json!([{ "name": format!("{part}/geom00_0"), "primitives": [{ "attributes": { "POSITION": 0, "NORMAL": 1 }, "indices": 2, "material": 0 }] }]);
        g
    }

    #[test]
    fn what_has_no_texture_takes_the_outfits_colour() {
        let mut g = triangle("necklace_fr1_000_full", 0.0, json!({ "name": "necklace_fr1_000_full/shader00", "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.5, 0.5, 0.25] } }));
        g.colour(&HashMap::from([("necklace_fr1_000_full".to_owned(), [255, 0, 0])]), Path::new(""));
        assert_eq!(g.json["materials"][0]["pbrMetallicRoughness"]["baseColorFactor"], json!([1.0, 0.0, 0.0, 0.25]));
    }

    #[test]
    fn the_finest_copy_of_a_part_is_the_one_shown() {
        let copy = |name: &str, size, off| (name.to_owned(), size, off);
        let all = best([copy("hand", 744272, 10), copy("hand", 856144, 20), copy("hand", 200080, 30), copy("top", 412144, 40), copy("top", 394800, 50), copy("sole", 5, 60), copy("sole", 5, 70)].into_iter());
        assert_eq!((all["hand"], all["top"], all["sole"]), (20, 40, 60));
    }

    #[test]
    fn each_part_shines_as_what_it_is() {
        let made = |part: &str| {
            let mut g = triangle(part, 0.0, json!({ "name": format!("{part}/shader00"), "pbrMetallicRoughness": { "roughnessFactor": 0.8, "metallicFactor": 0.0 } }));
            g.shine(Path::new("."));
            let pbr = &g.json["materials"][0]["pbrMetallicRoughness"];
            (pbr["roughnessFactor"].as_f64().unwrap(), pbr["metallicFactor"].as_f64().unwrap())
        };
        let (cloth, skin, eyes, chain) = (made("tshirtcrewneck_mr1_012_regular_cc_un_short_full"), made("hand_mr1_000_nude_cull"), made("player_story000_01_head_mr1_cau_000_m_eyes"), made("necklacechain_mr1_000_regular_ws03_full"));
        assert!(cloth.0 > skin.0 && skin.0 > eyes.0, "{cloth:?} {skin:?} {eyes:?}");
        assert!(chain.1 > 0.5 && cloth.1 == 0.0);
    }

    #[test]
    fn hair_joins_a_look() {
        let mut g = triangle("head_fr1_000_full", 1.0, json!({ "name": "head" }));
        g.list("nodes").push(json!({ "name": "SKEL_Head" }));
        g.json["skins"] = json!([{ "joints": [1] }]);
        g.join(triangle("hair", 2.0, json!({ "name": "fur" })), "hairbob_fr1_001", "strands", "SKEL_Head").unwrap();
        let g = Glb::read(&g.write().unwrap()).unwrap();
        assert_eq!(g.json["scenes"][0]["nodes"], json!([0, 2]));
        let hair = g.prims().pop().unwrap();
        assert_eq!((hair.part.as_str(), &hair.json["material"]), ("hairbob_fr1_001", &json!(1)));
        assert_eq!(g.floats::<3>(&hair.json["attributes"]["POSITION"]).unwrap()[1], [0.0, 2.0, 0.01]);
        assert_eq!(g.whole::<1>(&hair.json["indices"]).unwrap(), [[0], [1], [2]]);
        assert_eq!(g.whole::<4>(&hair.json["attributes"]["WEIGHTS_0"]).unwrap()[2], [255, 0, 0, 0]);
    }

    #[test]
    fn hair_gets_a_cap_under_it_and_a_beard_does_not() {
        for (style, meshes) in [("hairbob_fr1_001", 3), ("beardstubble_fr1_001", 2)] {
            let mut g = triangle("head_fr1_000_full", 0.004, json!({ "name": "head" }));
            let mut hair = triangle("hair", 0.004, json!({ "name": "fur" }));
            // as many points of hair as it takes, all by the skin
            let many: Vec<u8> = [0.005f32, 0.004, 0.005].repeat(SCALP_HAIRS as usize).iter().flat_map(|v| v.to_le_bytes()).collect();
            let at = hair.push(&many, json!({ "componentType": 5126, "count": SCALP_HAIRS, "type": "VEC3" }));
            for key in ["POSITION", "COLOR_0"] {
                hair.json["meshes"][0]["primitives"][0]["attributes"][key] = json!(at);
            }
            g.join(hair, style, "strands", "SKEL_Head").unwrap();
            g.scalp().unwrap();
            assert_eq!(g.prims().len(), meshes, "{style}");
        }
    }

    #[test]
    fn the_face_hair_lies_where_it_grows() {
        // Jason's face, and where his generic brows lie and his own "brows" did (chest hair)
        let face = ([-0.097, 0.507, -0.096], [0.097, 0.816, 0.134]);
        assert!(on_face("brows", ([-0.074, 0.697, 0.066], [0.074, 0.739, 0.125]), face));
        assert!(!on_face("brows", ([-0.16, 0.401, -0.001], [0.151, 0.581, 0.149]), face));
        // brows are no beard, a chin is
        assert!(!on_face("beard", ([-0.074, 0.697, 0.066], [0.074, 0.739, 0.125]), face));
        assert!(on_face("beard", ([-0.09, 0.52, 0.0], [0.09, 0.66, 0.13]), face));
    }

    #[test]
    fn a_hat_hides_the_hair_that_comes_out_of_it() {
        // a crown of a box, open below, 20 cm wide and 10 high
        let (l, h, w) = (1.0f32, 1.1f32, 0.1f32);
        let c = [[-w, -w], [w, -w], [w, w], [-w, w]];
        let mut hat = vec![[[-w, h, -w], [w, h, -w], [w, h, w]], [[-w, h, -w], [w, h, w], [-w, h, w]]];
        for i in 0..4 {
            let (a, b) = (c[i], c[(i + 1) % 4]);
            hat.push([[a[0], l, a[1]], [b[0], l, b[1]], [b[0], h, b[1]]]);
            hat.push([[a[0], l, a[1]], [b[0], h, b[1]], [a[0], h, a[1]]]);
        }
        let shell = Shell::of(&hat).unwrap();
        assert!(shell.hides([0.0, 1.13, 0.0]) && shell.hides([0.12, 1.05, 0.0]));
        assert!(!shell.hides([0.0, 1.05, 0.05]) && !shell.hides([0.12, 0.9, 0.0]));
        assert!(Shell::of(&[]).is_none());
    }

    #[test]
    fn the_likest_hair_is_of_the_same_kind() {
        let of = |n| Cut::of(n).unwrap();
        let bun = of("hairbun_fr1_009_wavy_l08_non_sm_n_full");
        assert_eq!((bun.word, bun.fit, bun.curl, bun.long), ("hairbun", "fr1", "wavy", 8.0));
        assert!(bun.from(&of("hairbun_fr1_001_wavy_l07_non_sb_m_full")) < bun.from(&of("hairlob_fr1_003_wavy_l08_non_sm_n_full")));
        assert_eq!(of("cs_vicki_hairbun_fr1_000_straight_l06_non_sm_m_full").word, "hairbun");
        assert!(Cut::of("browsangle_fr1_000_medium_n_full").is_none());
    }

    #[test]
    fn cloth_covers_the_skin_under_it() {
        let mut cloth = Cloth::default();
        cloth.add([-0.1, 1.02, -0.1], [0.1, 1.02, -0.1], [0.0, 1.02, 0.1]);
        let up = [0.0, 1.0, 0.0];
        assert!(cloth.covers([0.0, 1.0, 0.0], up, 0.015));
        // too far under it, beside it, and on the other side
        assert!(!cloth.covers([0.0, 0.9, 0.0], up, 0.015));
        assert!(!cloth.covers([0.3, 1.0, 0.0], up, 0.015));
        assert!(!cloth.covers([0.0, 1.05, 0.0], up, 0.015));
    }

    #[test]
    fn a_rigid_place_and_its_inverse() {
        // a quarter turn about Y, then moved
        let m = Rigid([0.0, 0.0, -1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 3.0, 4.0, 5.0, 1.0]);
        assert_eq!(m.inverse().place(m.place([1.0, 2.0, 3.0])), [1.0, 2.0, 3.0]);
        assert_eq!(m.after(&m.inverse()).place([7.0, 8.0, 9.0]), [7.0, 8.0, 9.0]);
    }
}

fn dist2(a: &V3, b: &V3) -> f32 {
    (0..3).map(|k| (a[k] - b[k]) * (a[k] - b[k])).sum()
}

#[cfg(test)]
mod research_bald {
    use super::*;

    /// Research (2026-12-22): what the outfits of people say of their hair, and why the first one shows none. VCS_GAME, VCS_WORK,
    /// VCS_CHARS (names, a line each). Only looks.
    #[test]
    #[ignore]
    fn who_has_no_hair() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let people = People::open(&game, &work).unwrap();
        let links = people.hair().unwrap();
        let offsets = people.best();
        let mut count: std::collections::BTreeMap<String, Vec<String>> = Default::default();
        for name in std::fs::read_to_string(std::env::var("VCS_CHARS").unwrap()).unwrap().lines() {
            let Ok(look) = people.look(&game, name) else { count.entry("no look".into()).or_default().push(name.into()); continue };
            let fit = look.fit.as_deref();
            let dressed: Vec<_> = look.outfits.iter().filter(|o| o.parts.iter().any(|p| !p.strands && offsets.contains_key(&p.drawable))).collect();
            let hair = |o: &&pedlook::Outfit| o.parts.iter().find(|p| p.slot == "hair").map(|p| (p.strands, p.guid.is_some(), hair_style(links, p, fit).is_some(), p.drawable.clone(), p.guid.clone()));
            let Some(first) = dressed.first() else { count.entry("no outfits".into()).or_default().push(name.into()); continue };
            let any = dressed.iter().filter(|o| hair(o).is_some_and(|h| h.2)).count();
            let hat = first.parts.iter().filter(|p| ["hat", "head", "helmet", "cap", "hood"].iter().any(|w| p.slot.contains(w))).map(|p| p.slot.clone()).collect::<Vec<_>>().join(",");
            if std::env::var_os("VCS_SAY").is_some() && let Some(p) = first.parts.iter().find(|p| p.slot == "hair") && style(links, p, fit).is_none() {
                println!("  {name}: {} -> {:?}", p.drawable, hair_style(links, p, fit).map(|l| &l.placeholder));
            }
            let k = match hair(first) {
                None => format!("first names no hair ({hat}); {}", if any > 0 { "another shows some" } else { "none shows any" }),
                Some((_, _, true, ..)) => "first shows hair".into(),
                Some((_, _, false, d, g)) => {
                    let l = g.as_deref().and_then(|g| u64::from_str_radix(g, 16).ok()).map(|g| links.resolve(g, fit)).unwrap_or_else(|| links.by_placeholder(&d));
                    format!("first's hair not known: {}; {}", match l { None => "no link".into(), Some(l) if l.confidence < LIKELY => "unsure".to_string(), Some(_) => "all its strands another's".into() }, if any > 0 { "another shows some" } else { "none shows any" })
                }
            };
            count.entry(k).or_default().push(name.into());
        }
        for (k, v) in &count { println!("{:4} {k}: {}", v.len(), v.iter().take(6).cloned().collect::<Vec<_>>().join(" ")); }
    }
}
