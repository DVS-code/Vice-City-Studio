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
use sixng_core::{groom, hairlink, outfit, partskin, pedlook, pedtint};

use crate::decor::{self, Sheet};
use crate::{fabric, hairdye};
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
const VERSION: u32 = 4 + 49;
/// "Brown_Dark_000", for hair of no colour.
const USUAL_HAIR: u32 = 0xcbd4_7bdb;

/// The state of shoes worn without socks, and the material that is the sock in all of them: Jason's and Lucia's first outfits have this
/// state, and the game shows their ankles bare (2026-12-22).
const NO_SOCKS: &str = "1e2f0834";
const SOCK: u32 = 5;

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

    /// Makes what the first character with outfits would: which strands belong to which style, and the models of the pieces that name none.
    pub(crate) fn prepare(game: &Path, work: &Path) -> Result<()> {
        let people = Self::open(game, work)?;
        characters::prepare_outfits(game, work, |_, _| {})?;
        people.hair()?;
        pedlook::asset_drawables(&people.archive, &people.index).map_err(|e| anyhow!(e))?;
        Ok(())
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
    let tattoos = look.as_ref().and_then(|l| l.outfits.get(number)).map(|o| o.tattoos.clone()).unwrap_or_default();
    assemble(&people, game, work, &name, &chosen, &worn, fit.as_deref(), with_hair, &[], &[], &tattoos)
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
pub(crate) fn assemble(people: &People, game: &Path, work: &Path, name: &str, chosen: &[u64], worn: &[&pedlook::LookPart], fit: Option<&str>, with_hair: bool, new: &[Garment], prints: &[(String, Vec<Sheet>)], tattoos: &[u32]) -> Result<PathBuf> {
    let mut said: HashMap<&str, &pedlook::LookPart> = HashMap::new();
    for part in worn {
        said.entry(&part.drawable).or_insert(part);
    }
    let mut pieces = Vec::new();
    let mut flat: HashMap<String, [u8; 3]> = HashMap::new();
    let mut dyes: Dyes = HashMap::new();
    let mut strands = Vec::new();
    // the garment preset of each part, and the colours it has for its materials
    let mut cloth: Vec<(String, String, Vec<Option<[u8; 3]>>)> = Vec::new();
    let mut sockless: Vec<String> = Vec::new();
    for &offset in chosen {
        let drawable = people.name(offset).with_context(|| format!("no part at {offset:#x} in {CHARACTER_PARTS}"))?;
        if pedlook::is_strand_word(pedlook::item_word(&drawable)) {
            strands.push(drawable);
            continue;
        }
        let (finish, colour) = said.get(drawable.as_str()).map(|p| finish(game, p)).unwrap_or_default();
        if said.get(drawable.as_str()).is_some_and(|p| p.slot == "feet" && p.state == NO_SOCKS) {
            sockless.push(drawable.clone());
        }
        if let Some(p) = said.get(drawable.as_str())
            // a colour with an opacity is what a shop shows for it, one without is its own
            && let Some(preset) = p.preset.as_ref().filter(|_| p.colour.is_none_or(|c| c[0] != 0) && p.preset_colours.iter().any(Option::is_some))
        {
            cloth.push((drawable.clone(), preset.clone(), p.preset_colours.clone()));
        }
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
    ensure!(!pieces.is_empty() || !new.is_empty(), "the game's files have no body or clothes for {name}");
    let plain = if pieces.is_empty() {
        // someone else's body from head to foot, and nothing of the game's with it
        let at = work.join("characters").join("alone").join(name).join("nobody.glb");
        std::fs::create_dir_all(at.parent().unwrap())?;
        std::fs::write(&at, Glb { json: json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [] }] }), bin: Vec::new() }.write()?)?;
        at
    } else {
        outfits::outfit_glb(game, work, name, &pieces, &[])?
    };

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
    (VERSION, plain.file_name(), styles, sorted, dyed, &cloth, &sockless).hash(&mut key);
    for g in new {
        let time = std::fs::metadata(&g.glb).and_then(|m| m.modified()).ok();
        (&g.name, &g.glb, time, &g.colours).hash(&mut key);
    }
    // the game's own prints, where there are none of the user's, and what is on the skin
    let known = decor::known(game, work);
    let of = |id: &u32| known?.get(id);
    let own: Vec<(String, Vec<Sheet>)> = said
        .iter()
        .filter(|(part, p)| !p.decorations.is_empty() && !prints.iter().any(|u| u.0 == **part) && pieces.iter().any(|c| people.name(c.offset).as_deref() == Some(**part)))
        .map(|(part, p)| ((*part).to_owned(), p.decorations.iter().filter_map(of).flat_map(|d| d.sheets(game, work, &p.preset_colours)).collect()))
        .collect::<std::collections::BTreeMap<_, _>>()
        .into_iter()
        .collect();
    let drawn: Vec<(u32, Sheet)> = tattoos.iter().filter_map(of).flat_map(|d| d.sheets(game, work, &[]).into_iter().map(|s| (d.zone, s))).collect();
    for (zone, s) in &drawn {
        (zone, &s.picture, s.matrix.map(f32::to_bits)).hash(&mut key);
    }
    let mut printed = Vec::new();
    for (part, sheet) in prints.iter().chain(&own).flat_map(|(part, sheets)| sheets.iter().map(move |s| (part, s))) {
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
    sockless.iter().for_each(|part| model.bare_ankles(part));
    let folder = plain.parent().context("the look has no folder")?;
    // an item may bring a picture of its own, in full colour
    for (part, p) in &said {
        let fits = p.preset.is_none() && !["head", "eyes", "teeth", "body upper", "body lower"].contains(&p.slot.as_str());
        if let Some(uri) = p.skins.first().filter(|_| fits).and_then(|s| own_picture(game, &s.0, folder)) {
            model.picture_of(part, &uri);
        }
    }
    model.dye(&dyes, &flat, folder);
    model.gild(&dyes, folder);
    model.colour(&flat, folder);
    for (part, preset, colours) in &cloth {
        if let Some(fabric) = fabric::Fabric::open(game, work, preset, colours) {
            model.weave(part, &fabric, &(preset, colours), folder);
        }
    }
    for (part, ..) in &cloth {
        model.part_layers(part);
    }
    model.tone_skin(folder);
    let skin = model.neck(folder);
    for g in new {
        model.join(g.read()?, &g.name, "garment", "SKEL_Spine3")?;
    }
    for (part, sheet, file, picture) in printed {
        std::fs::write(folder.join(&file), picture)?;
        model.print(part, &sheet.matrix, &file, sheet.set, 0.001)?;
    }
    // the skin of a body made for other clothes may stand out of these, where the game leaves it away
    model.hide_skin(if new.is_empty() { 0.015 } else { 0.04 });
    let face = model.bounds(|part| is_head(part) && !part.ends_with("_eyes"));
    'styles: for (tries, preset) in &grown {
        for link in tries {
            let of_face = FACE_HAIR.contains(&pedlook::slot_of(&link.placeholder).as_str());
            match grow(people, game, link, preset.as_deref(), of_face, skin).and_then(|pieces| pieces.iter().map(|p| Glb::read(p)).collect::<Result<Vec<_>>>()) {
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
    // last, as what is above asks where the skin is
    for (at, (zone, sheet)) in drawn.iter().enumerate() {
        let of_zone = |part: &str| match *zone {
            decor::UPPER_BODY => pedlook::slot_of(part) == "body upper",
            decor::LOWER_BODY => pedlook::slot_of(part) == "body lower",
            decor::HEADS => is_head(part) && !part.ends_with("_eyes"),
            _ => false,
        };
        let on: HashSet<String> = model.prims().into_iter().map(|p| p.part).filter(|p| of_zone(p)).collect();
        for part in on {
            let file = format!("tattoo_{}", sheet.picture.file_name().unwrap_or_default().to_string_lossy());
            std::fs::copy(&sheet.picture, folder.join(&file))?;
            model.print(&part, &sheet.matrix, &file, sheet.set, 0.0002 + 0.0003 * at as f32 / drawn.len() as f32)?;
        }
    }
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

/// Points in cells of a centimetre, to find the nearest one of thousands (a beard asks for each of its strands: 7 s when every
/// point was looked at).
struct Nearest {
    points: Vec<V3>,
    cells: HashMap<[i32; 3], Vec<u32>>,
    /// The lowest and highest cell with a point.
    box_: ([i32; 3], [i32; 3]),
}

impl Nearest {
    const CELL: f32 = 0.01;

    fn cell(q: &V3) -> [i32; 3] {
        q.map(|x| (x / Self::CELL).floor() as i32)
    }

    fn new(points: Vec<V3>) -> Nearest {
        let mut cells: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        let mut box_ = ([i32::MAX; 3], [i32::MIN; 3]);
        for (i, q) in points.iter().enumerate() {
            let c = Self::cell(q);
            cells.entry(c).or_default().push(i as u32);
            box_ = ([0, 1, 2].map(|k| box_.0[k].min(c[k])), [0, 1, 2].map(|k| box_.1[k].max(c[k])));
        }
        Nearest { points, cells, box_ }
    }

    /// The number of the point nearest to `q`, the first of those as near.
    fn to(&self, q: &V3) -> Option<usize> {
        let c = Self::cell(q);
        // the first ring of cells around `q` that can have a point, and the last
        let first = (0..3).map(|k| (self.box_.0[k].saturating_sub(c[k])).max(c[k].saturating_sub(self.box_.1[k])).max(0)).max()?;
        let last = (0..3).map(|k| (c[k].saturating_sub(self.box_.0[k])).max(self.box_.1[k].saturating_sub(c[k])).max(0)).max()?;
        if self.points.is_empty() {
            return None;
        }
        // so far off that rings take longer than looking at all
        if last > 60 {
            return (0..self.points.len()).min_by(|a, b| dist2(&self.points[*a], q).total_cmp(&dist2(&self.points[*b], q)));
        }
        let mut best: Option<(f32, u32)> = None;
        for r in first..=last {
            // nothing in this ring is nearer than its inner side
            if best.is_some_and(|b| b.0 < ((r - 1).max(0) as f32 * Self::CELL).powi(2)) {
                break;
            }
            for x in -r..=r {
                for y in -r..=r {
                    // inside the ring only its two ends
                    let step = if x.abs() == r || y.abs() == r { 1 } else { (2 * r).max(1) };
                    for z in (-r..=r).step_by(step as usize) {
                        for &i in self.cells.get(&[c[0] + x, c[1] + y, c[2] + z]).into_iter().flatten() {
                            let at = (dist2(&self.points[i as usize], q), i);
                            if best.is_none_or(|b| at.0 < b.0 || at.0 == b.0 && at.1 < b.1) {
                                best = Some(at);
                            }
                        }
                    }
                }
            }
        }
        best.map(|b| b.1 as usize)
    }
}

/// How much of the skin's colour hair cut this short takes on (`l01`, `l02`, ... in its name). Jason's crop (`l02`) is three times as light
/// in the game as his preset's colour, and Lucia's long hair isn't (2026-12-22, noon): the light goes through to the skin.
fn cropped(style: &str) -> f32 {
    match style.split('_').find_map(|w| w.strip_prefix('l')?.parse::<u32>().ok().filter(|_| w.len() == 3)) {
        Some(1) => 0.35,
        Some(2) => 0.25,
        Some(3) => 0.08,
        _ => 0.0,
    }
}

/// A piece counts its loose strands and those in clumps by triangle, and `Groom::coat` grows the loose ones only: one that is all clumps (the
/// top of Jason's crop) was drawn as its few guides, on a bald crown. Here they all count.
fn fill(pieces: &mut [groom::Groom]) {
    for c in pieces.iter_mut().flat_map(|g| &mut g.tri_counts) {
        (c[0], c[1]) = (c[0].saturating_add(c[1]), 0);
    }
}

/// The strands of a style, grown into ribbons: one GLB a piece. Far fewer than the game grows, and wider for it.
/// `face_hair`: with its pieces that another style claims more likely too (the face's hair, whose place on the face is checked).
/// `skin`: the colour of what it grows on (linear), which cropped hair lets through.
fn grow(people: &People, game: &Path, link: &hairlink::Link, preset: Option<&str>, face_hair: bool, skin: Option<V3>) -> Result<Vec<Vec<u8>>> {
    let all = hairdye::get(game).context("the game's hair colours weren't found")?;
    let dye = preset.and_then(|hash| all.get(&u32::from_str_radix(hash, 16).ok()?)).or_else(|| all.get(&USUAL_HAIR)).context("no hair colours")?;
    let pieces = if face_hair { link.grooms.clone() } else { people.hair()?.uncontested(link) };
    let mut pieces = pieces
        .into_iter()
        .map(|at| groom::load(&people.archive, &people.index.entries, at))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| anyhow!("{e}"))?;
    fill(&mut pieces);
    let through = if face_hair { 0.0 } else { cropped(&link.placeholder) };
    let all: usize = pieces.iter().map(|g| g.stored_strands() * g.points_per_strand).sum();
    let share = (HAIR_POINTS / all.max(1) as f32).min(1.0);
    let about = if face_hair { None } else { strands::middle(&pieces) };
    // the guides of a piece without strands of its own are drawn only where a style has nothing else: the game has none of them
    let coats: Vec<groom::Coat> = pieces.iter().map(|g| g.coat(share)).collect();
    let some = coats.iter().any(|c| !c.guides.is_empty());
    Ok(pieces
        .iter()
        .zip(&coats)
        .filter(|(_, coat)| face_hair || !some || !coat.guides.is_empty())
        .map(|(g, coat)| {
            // a coat grows from the guides where the groom says how densely; without that, the guides are drawn
            // the face's hair is fine: as wide as the hair on the head it looks drawn on
            if g.stored_strands() == 0 || coat.guides.is_empty() {
                let colours: Vec<[u8; 3]> = (0..g.strands).map(|i| dye[i % 4].at(0.5).map(|c| (strands::linear(c) * 255.0).round() as u8)).collect();
                return g.ribbon_glb_coloured(&link.placeholder, if face_hair { 0.00012 } else { 0.0008 }, &colours, json!({ "vertices_per_strand": g.points_per_strand * 4 }));
            }
            let width = if g.width > 0.0 { g.width } else { 0.0003 };
            let width = if face_hair { width.min(0.0002) } else { width };
            strands::glb(g, &link.placeholder, coat, width * (1.0 / share).powf(0.75).min(7.0), dye, skin.map(|s| (s, through)), about)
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

    /// Shows `part` with the picture `uri`.
    fn picture_of(&mut self, part: &str, uri: &str) {
        let mut texture = None;
        for at in 0..self.list("materials").len() {
            let material = &self.json["materials"][at];
            if part_of(material) != *part || self.picture(material).as_deref() == Some(uri) {
                continue;
            }
            let texture = *texture.get_or_insert_with(|| {
                self.list("images").push(json!({ "uri": uri }));
                let image = self.list("images").len() - 1;
                self.list("textures").push(json!({ "source": image }));
                self.list("textures").len() - 1
            });
            self.json["materials"][at]["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": texture });
        }
    }

    /// Jewels that are tinted (gold) and whose picture is a plain grey take the tint's colour beside it.
    fn gild(&mut self, dyes: &Dyes, folder: &Path) {
        for at in 0..self.list("materials").len() {
            let material = self.json["materials"][at].clone();
            let part = part_of(&material);
            let Some((palette, rows)) = dyes.get(&part).filter(|_| shine_of(&part).1 > 0.0) else { continue };
            // what was dyed has its colour
            let Some(uri) = self.picture(&material).filter(|u| !u.contains("_tint_") && !u.contains("_dyed_")) else { continue };
            let Ok(picture) = image::open(folder.join(&uri)) else { continue };
            let picture = picture.thumbnail(32, 32).to_rgb8();
            let grey = picture.pixels().filter(|p| p.0.iter().max().unwrap() - p.0.iter().min().unwrap() < 12).count();
            if grey * 10 < picture.pixels().len() * 9 {
                continue;
            }
            let [r, g, b] = palette.sample(rows[0], 200).map(linear);
            self.json["materials"][at]["pbrMetallicRoughness"]["baseColorFactor"] = json!([r, g, b, 1.0]);
        }
    }

    /// Moves the inside of a garment and its outside apart where both lie at the same depth (a lined top): a view shows now one of
    /// them and now the other, in patches.
    fn part_layers(&mut self, part: &str) {
        const APART: f32 = 0.0008;
        let cell = |p: V3| p.map(|v| (v / 0.006).floor() as i32);
        let prims: Vec<Prim> = self.prims().into_iter().filter(|p| p.part == part).collect();
        let mut near: HashMap<[i32; 3], Vec<(V3, V3)>> = HashMap::new();
        let mut all = Vec::new();
        for p in &prims {
            let a = &p.json["attributes"];
            let (Some(at), Some(n)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"])) else { continue };
            at.iter().zip(&n).for_each(|(p, n)| near.entry(cell(*p)).or_default().push((*p, *n)));
            all.push((a["POSITION"].clone(), at, n));
        }
        for (accessor, at, n) in all {
            let moved: Vec<V3> = at
                .iter()
                .zip(&n)
                .map(|(p, n)| {
                    let [x, y, z] = cell(*p);
                    let beside = (0..27).filter_map(|i| near.get(&[x + i % 3 - 1, y + i / 3 % 3 - 1, z + i / 9 - 1])).flatten();
                    let lined = beside.into_iter().any(|(q, m)| dot(*n, *m) < -0.7 && length(sub(*q, *p)) < 0.006 && dot(sub(*q, *p), *n).abs() < APART);
                    if lined { add(*p, times(*n, APART)) } else { *p }
                })
                .collect();
            self.put(&accessor, &moved);
        }
    }

    /// Takes the socks out of shoes: the triangles of their material, which lies in a strip of its own at the picture's right edge.
    fn bare_ankles(&mut self, part: &str) {
        for p in self.prims().into_iter().filter(|p| p.part == part) {
            let a = &p.json["attributes"];
            let (Some(raw), Some(uv), Some(index)) = (self.whole::<4>(&a["_COLOR0"]), self.floats::<2>(&a["TEXCOORD_0"]), self.whole::<1>(&p.json["indices"])) else { continue };
            let sock = |v: u32| raw.get(v as usize).is_some_and(|c| c[1] >> 2 & 7 == SOCK) && uv.get(v as usize).is_some_and(|t| t[0].rem_euclid(1.0) > 0.88);
            let left: Vec<u32> = index.chunks_exact(3).filter(|t| !t.iter().all(|v| sock(v[0]))).flatten().map(|v| v[0]).collect();
            if left.is_empty() || left.len() == index.len() {
                continue;
            }
            let bytes: Vec<u8> = left.iter().flat_map(|v| v.to_le_bytes()).collect();
            let at = self.push(&bytes, json!({ "componentType": 5125, "count": left.len(), "type": "SCALAR" }));
            self.json["meshes"][p.mesh]["primitives"][p.at]["indices"] = json!(at);
        }
    }

    /// Draws the fabric of `part` into its pictures: a new one for each of its materials, in which its folds (the shade map's
    /// green, about 125 on plain cloth) stay. A garment whose halves lie side by side past the picture's edge gets a wider one.
    fn weave(&mut self, part: &str, fabric: &fabric::Fabric, told: &impl Hash, folder: &Path) {
        struct Corner {
            uv: [f32; 2],
            cloth: [f32; 2],
        }
        let mut by_material: std::collections::BTreeMap<usize, Vec<Prim>> = Default::default();
        for p in self.prims().into_iter().filter(|p| p.part == part) {
            if let Some(m) = p.json["material"].as_u64() {
                by_material.entry(m as usize).or_default().push(p);
            }
        }
        for (at, prims) in by_material {
            let material = self.json["materials"][at].clone();
            let extras = &material["extras"];
            let open = |uri: &Value| image::open(folder.join(uri.as_str()?)).ok();
            let shade = open(&extras["ped_tint"]["shade_texture"]).map(|p| p.to_rgba8());
            // the number of a texel's material: a picture's red x 63, or a point's (green of its raw colour: 4 x number + 2)
            let ids = extras["textures"].as_array().into_iter().flatten().find(|t| t["param_name"] == json!("materialid")).and_then(|t| open(&t["png"])).map(|p| p.to_rgba8());
            let clear = self.picture(&material).and_then(|uri| open(&json!(uri))).map(|p| p.to_rgba8()).filter(|p| p.pixels().any(|p| p.0[3] < 250));
            let mut triangles: Vec<([Corner; 3], u8)> = Vec::new();
            let (mut surface, mut covered) = (0.0f32, 0.0f32);
            for p in &prims {
                let a = &p.json["attributes"];
                let (Some(uv), Some(cloth), Some(place), Some(index)) = (self.floats::<2>(&a["TEXCOORD_0"]), self.floats::<2>(&a["TEXCOORD_1"]), self.floats::<3>(&a["POSITION"]), self.whole::<1>(&p.json["indices"])) else { continue };
                let raw = self.whole::<4>(&a["_COLOR0"]);
                for t in index.chunks_exact(3) {
                    let t = [t[0][0] as usize, t[1][0] as usize, t[2][0] as usize];
                    if t.iter().any(|v| *v >= uv.len().min(cloth.len()).min(place.len())) {
                        continue;
                    }
                    let (d, e) = (sub(place[t[1]], place[t[0]]), sub(place[t[2]], place[t[0]]));
                    surface += length([d[1] * e[2] - d[2] * e[1], d[2] * e[0] - d[0] * e[2], d[0] * e[1] - d[1] * e[0]]) / 2.0;
                    let (d, e) = ([0, 1].map(|k| uv[t[1]][k] - uv[t[0]][k]), [0, 1].map(|k| uv[t[2]][k] - uv[t[0]][k]));
                    covered += (d[0] * e[1] - d[1] * e[0]).abs() / 2.0;
                    let number = raw.as_ref().map_or(0, |c| (c[t[0]][1] >> 2 & 7) as u8);
                    triangles.push((t.map(|v| Corner { uv: uv[v], cloth: cloth[v] }), number));
                }
            }
            if triangles.is_empty() || covered <= 0.0 {
                continue;
            }
            // whole pictures the garment lies over, and texels of about a millimetre
            let edge = |k: usize, from: f32, f: fn(f32, f32) -> f32| triangles.iter().flat_map(|t| &t.0).fold(from, |m, c| f(m, c.uv[k]));
            let low = [0, 1].map(|k| (edge(k, f32::MAX, f32::min) + 0.001).floor());
            let wide = [0, 1].map(|k| ((edge(k, f32::MIN, f32::max) - 0.001).ceil() - low[k]).max(1.0));
            // one that goes on for longer repeats in one picture
            let repeats = wide[0] * wide[1] > 4.0;
            let (low, mut wide) = if repeats { ([0.0; 2], [1.0; 2]) } else { (low, wide) };
            // materials that lie over each other in the picture (a lining under its cloth) get one below the other: which of a hundred
            // times a hundred places each covers, then the first page where it meets no other
            let mut places: std::collections::BTreeMap<u8, HashSet<(i32, i32)>> = Default::default();
            for (t, number) in &triangles {
                let (a, b, c) = (t[0].uv, t[1].uv, t[2].uv);
                let to = places.entry(*number).or_default();
                for (u, v) in [(1.0 / 3.0, 1.0 / 3.0), (0.6, 0.2), (0.2, 0.6), (0.2, 0.2)] {
                    let q = [0, 1].map(|k| ((a[k] + (b[k] - a[k]) * u + (c[k] - a[k]) * v - low[k]).rem_euclid(wide[k]) * 100.0) as i32);
                    to.insert((q[0], q[1]));
                }
            }
            let mut order: Vec<(u8, HashSet<(i32, i32)>)> = places.into_iter().collect();
            order.sort_by_key(|(number, p)| (std::cmp::Reverse(p.len()), *number));
            let (mut pages, mut page_of): (Vec<HashSet<(i32, i32)>>, HashMap<u8, usize>) = Default::default();
            for (number, p) in order {
                let free = pages.iter().position(|q| repeats || q.intersection(&p).count() * 5 < p.len()).unwrap_or(pages.len());
                if free == pages.len() {
                    pages.push(HashSet::new());
                }
                pages[free].extend(p);
                page_of.insert(number, free);
            }
            let (single, down) = (wide[1], pages.len());
            wide[1] *= down as f32;
            for (t, number) in &mut triangles {
                let to = page_of[&*number] as f32 * single;
                t.iter_mut().for_each(|c| c.uv[1] += to);
            }
            let one = (((surface / covered).sqrt() / 0.001) as usize).next_power_of_two().clamp(256, if wide[0] * wide[1] > 1.0 { 1024 } else { 2048 });
            let (w, h) = (one * wide[0] as usize, one * wide[1] as usize);
            // the fabric's place, how much of it a texel covers, and the material, by texel
            const NONE: u8 = 255;
            let mut texels = vec![([0.0f32; 2], 0.0f32, NONE); w * h];
            for (t, number) in &triangles {
                let p = [0, 1, 2].map(|i| [0, 1].map(|k| (t[i].uv[k] - low[k]) * one as f32));
                let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
                let span = [0, 1].map(|k| (p.iter().map(|q| q[k]).fold(f32::MAX, f32::min).floor() as i64, p.iter().map(|q| q[k]).fold(f32::MIN, f32::max).ceil() as i64));
                if !area.is_finite() || area.abs() < 1e-6 || span.iter().any(|s| s.1 - s.0 > 4 * one as i64) {
                    continue;
                }
                let along = [0, 1].map(|k| {
                    let (a, b) = (t[1].cloth[k] - t[0].cloth[k], t[2].cloth[k] - t[0].cloth[k]);
                    [(a * (p[2][1] - p[0][1]) - b * (p[1][1] - p[0][1])) / area, (b * (p[1][0] - p[0][0]) - a * (p[2][0] - p[0][0])) / area]
                });
                let foot = along[0][0].hypot(along[1][0]).max(along[0][1].hypot(along[1][1]));
                // half a texel more, so that no holes are left between two
                let slack = 0.5 / area.abs().sqrt().max(1.0);
                for y in span[1].0..=span[1].1 {
                    for x in span[0].0..=span[0].1 {
                        let q = [x as f32 + 0.5, y as f32 + 0.5];
                        let b = ((q[0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (q[1] - p[0][1])) / area;
                        let c = ((p[1][0] - p[0][0]) * (q[1] - p[0][1]) - (q[0] - p[0][0]) * (p[1][1] - p[0][1])) / area;
                        if b < -slack || c < -slack || b + c > 1.0 + slack {
                            continue;
                        }
                        let cloth = [0, 1].map(|k| t[0].cloth[k] + (t[1].cloth[k] - t[0].cloth[k]) * b + (t[2].cloth[k] - t[0].cloth[k]) * c);
                        texels[y.rem_euclid(h as i64) as usize * w + x.rem_euclid(w as i64) as usize] = (cloth, foot, *number);
                    }
                }
            }
            // a few texels past the edges, where smaller copies of the picture reach
            for _ in 0..4 {
                let was = texels.clone();
                for (i, t) in texels.iter_mut().enumerate().filter(|(_, t)| t.2 == NONE) {
                    let (x, y) = (i % w, i / w);
                    let beside = [(x + 1) % w + y * w, (x + w - 1) % w + y * w, x + (y + 1) % h * w, x + (y + h - 1) % h * w];
                    if let Some(j) = beside.into_iter().find(|j| was[*j].2 != NONE) {
                        *t = was[j];
                    }
                }
            }
            let mut key = DefaultHasher::new();
            (VERSION, part, at, told, w, h).hash(&mut key);
            let name = format!("textures/fabric_{:016x}.png", key.finish());
            let encode = |v: f32| (if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.min(1.0).powf(1.0 / 2.4) - 0.055 }) * 255.0;
            let from = |p: &image::RgbaImage, i: usize| *p.get_pixel((i % w % one * p.width() as usize / one) as u32, (i / w % one * p.height() as usize / one) as u32);
            use rayon::prelude::*;
            let mut px = vec![0u8; w * h * 4];
            px.par_chunks_exact_mut(4).enumerate().for_each(|(i, out)| {
                let (cloth, foot, number) = texels[i];
                let number = ids.as_ref().map_or(number, |p| ((u32::from(from(p, i).0[0]) * 63 + 127) / 255).min(7) as u8);
                let fold = shade.as_ref().map_or(1.0, |p| f32::from(from(p, i).0[1]) / 125.0);
                let c = if texels[i].2 == NONE { [0.2; 3] } else { fabric.colour(number as usize, cloth, foot) };
                (0..3).for_each(|k| out[k] = (encode(c[k]) * fold).clamp(0.0, 255.0) as u8);
                out[3] = clear.as_ref().map_or(255, |p| from(p, i).0[3]);
            });
            let Some(picture) = image::RgbaImage::from_raw(w as u32, h as u32, px) else { continue };
            if std::fs::create_dir_all(folder.join("textures")).is_err() || picture.save(folder.join(&name)).is_err() {
                continue;
            }
            // its other pictures go on side by side in the wider one
            let grown = wide != [1.0; 2] || low != [0.0; 2];
            let normal = material["normalTexture"]["index"].as_u64().map(|t| self.json["images"][self.json["textures"][t as usize]["source"].as_u64().unwrap_or(0) as usize]["uri"].clone());
            let normal = match normal {
                Some(uri) if grown => {
                    let Some(one) = open(&uri).map(|p| p.to_rgb8()) else { continue };
                    let again = image::RgbImage::from_fn(one.width() * wide[0] as u32, one.height() * wide[1] as u32, |x, y| *one.get_pixel(x % one.width(), y % one.height()));
                    let name = format!("{}_{}x{}.png", uri.as_str().unwrap_or("").trim_end_matches(".png"), wide[0], wide[1]);
                    if again.save(folder.join(&name)).is_err() {
                        continue;
                    }
                    Some(name)
                }
                _ => None,
            };
            let mut texture = |uri: String| {
                self.list("images").push(json!({ "uri": uri }));
                let image = self.list("images").len() - 1;
                self.list("textures").push(json!({ "source": image }));
                self.list("textures").len() - 1
            };
            let (base, normal) = (texture(name), normal.map(&mut texture));
            let m = &mut self.json["materials"][at];
            m["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": base });
            m["pbrMetallicRoughness"]["baseColorFactor"] = json!([1.0, 1.0, 1.0, 1.0]);
            if let Some(n) = normal {
                m["normalTexture"]["index"] = json!(n);
            }
            for p in prims {
                let mut attributes = p.json["attributes"].clone();
                // the colours of its points are in the picture now
                attributes.as_object_mut().map(|a| a.remove("COLOR_0"));
                if grown && let Some(uv) = self.floats::<2>(&attributes["TEXCOORD_0"]) {
                    let raw = self.whole::<4>(&attributes["_COLOR0"]);
                    let page = |v: usize| raw.as_ref().and_then(|c| page_of.get(&((c[v][1] >> 2 & 7) as u8))).map_or(0.0, |p| *p as f32 * single);
                    let raw: Vec<u8> = uv.iter().enumerate().flat_map(|(v, t)| [(t[0] - low[0]) / wide[0], (t[1] - low[1] + page(v)) / wide[1]].map(f32::to_le_bytes)).flatten().collect();
                    attributes["TEXCOORD_0"] = json!(self.push(&raw, json!({ "componentType": 5126, "count": uv.len(), "type": "VEC2" })));
                }
                self.json["meshes"][p.mesh]["primitives"][p.at]["attributes"] = attributes;
            }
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
                self.cornea(&part);
            }
            let map = if hair || !is_head(&part) && !is_skin(&part) { None } else { self.skin_map(&material, folder) };
            if !hair && (is_head(&part) || is_skin(&part)) && !outfit::is_animal(&part) {
                self.json["materials"][at]["extras"]["skin"] = json!(true);
            }
            // the lenses of glasses have a shader of their own: those for the sun are dark, the others all but clear
            if material["name"].as_str().is_some_and(|n| n.ends_with(LENS)) {
                let (dim, there) = if pedlook::item_word(&part).starts_with("specs") { (1.0, 0.15) } else { (0.22, 0.88) };
                self.json["materials"][at]["pbrMetallicRoughness"]["baseColorFactor"] = json!([dim, dim, dim, there]);
            }
            if metal > 0.0 && self.only_shade(&material, folder) {
                self.json["materials"][at]["extras"]["silver"] = json!(true);
            }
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

    /// Whether a metal's picture is a dim grey, the shade of its links and no colour: the game shows Jason's chain as light silver.
    fn only_shade(&self, material: &Value, folder: &Path) -> bool {
        // a gold one has its colour beside the picture
        let tint: Vec<f64> = material["pbrMetallicRoughness"]["baseColorFactor"].as_array().into_iter().flatten().take(3).filter_map(Value::as_f64).collect();
        if tint.iter().any(|v| (v - tint[0]).abs() > 0.03) {
            return false;
        }
        let Some(picture) = self.picture(material).and_then(|uri| image::open(folder.join(uri)).ok()) else { return false };
        // what the part has of it: the rest of a hoop's is grey, and the hoop gold
        let picture = picture.to_rgb8();
        let (w, h) = picture.dimensions();
        let of = |v: f32, size: u32| ((v.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
        let part = part_of(material);
        let uv: Vec<[f32; 2]> = self
            .prims()
            .iter()
            .filter(|p| p.part == part && p.json["material"].as_u64().is_some_and(|m| self.json["materials"][m as usize]["name"] == material["name"]))
            .filter_map(|p| self.floats::<2>(&p.json["attributes"]["TEXCOORD_0"]))
            .flatten()
            .collect();
        let mean = [0, 1, 2].map(|k| uv.iter().map(|t| f32::from(picture.get_pixel(of(t[0], w), of(t[1], h)).0[k])).sum::<f32>() / uv.len().max(1) as f32);
        let (low, high) = (mean.iter().copied().fold(255.0, f32::min), mean.iter().copied().fold(0.0, f32::max));
        !uv.is_empty() && high < 160.0 && high - low < 8.0
    }

    /// The iris is seen through the cornea, which makes it larger: by about a sixth beside the game's own pictures. Here its part of the
    /// picture is spread over more of the eye.
    fn cornea(&mut self, part: &str) {
        const LARGER: f32 = 1.16;
        // from the middle of the picture: the iris ends at 0.2, the white is as it was from 0.4 on
        const IRIS: f32 = 0.22;
        const WHITE: f32 = 0.4;
        for p in self.prims().into_iter().filter(|p| p.part == part) {
            let Some(uv) = self.floats::<2>(&p.json["attributes"]["TEXCOORD_0"]) else { continue };
            let raw: Vec<u8> = uv
                .iter()
                .flat_map(|t| {
                    let d = t.map(|v| v - 0.5);
                    let far = ((d[0].hypot(d[1]) - IRIS) / (WHITE - IRIS)).clamp(0.0, 1.0);
                    let by = 1.0 / LARGER + (1.0 - 1.0 / LARGER) * far;
                    d.map(|v| 0.5 + v * by)
                })
                .flat_map(f32::to_le_bytes)
                .collect();
            let at = self.push(&raw, json!({ "componentType": 5126, "count": uv.len(), "type": "VEC2" }));
            self.json["meshes"][p.mesh]["primitives"][p.at]["attributes"]["TEXCOORD_0"] = json!(at);
        }
    }

    /// The alpha of an eye's picture says where the iris is. As opacity it makes the white of the eye see-through. The game
    /// shows a dark iris darker than its picture and a light one lighter; by how much is fitted to Lucia's brown and Jason's blue.
    fn whole_eye(&mut self, material: usize, folder: &Path) {
        let Some(uri) = self.picture(&self.json["materials"][material]) else { return };
        let name = format!("{}_iris4.png", uri.trim_end_matches(".png"));
        if !folder.join(&name).is_file() {
            let Ok(picture) = image::open(folder.join(&uri)) else { return };
            let mut picture = picture.to_rgba8();
            let (mut sum, mut of) = (0.0f32, 0.0f32);
            for px in picture.pixels() {
                let iris = f32::from(px.0[3]) / 255.0;
                sum += iris * (linear(px.0[0]) * 0.2126 + linear(px.0[1]) * 0.7152 + linear(px.0[2]) * 0.0722);
                of += iris;
            }
            let by = if of > 0.0 { (sum / of / 0.1).powf(2.8).clamp(0.35, 1.8) } else { 1.0 };
            for px in picture.pixels_mut() {
                let iris = f32::from(px.0[3]) / 255.0;
                // and with the blue of the sky on it
                for (c, sky) in px.0[..3].iter_mut().zip([1.08, 1.0, 1.35]) {
                    let l = linear(*c);
                    let l = l * (1.0 + (by * sky - 1.0) * iris.sqrt());
                    *c = ((if l <= 0.003_130_8 { l * 12.92 } else { 1.055 * l.min(1.0).powf(1.0 / 2.4) - 0.055 }) * 255.0).round() as u8;
                }
                px.0[3] = 255;
            }
            if picture.save(folder.join(&name)).is_err() {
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
    fn print(&mut self, part: &str, matrix: &[f32; 6], file: &str, set: usize, above: f32) -> Result<()> {
        let mut material = None;
        let part = part.to_ascii_lowercase();
        // on the part itself, not on what is printed on it already
        let printed = |mesh: &Value| mesh["name"].as_str().is_some_and(|n| n.ends_with("/print"));
        let bare: Vec<Prim> = self.prims().into_iter().filter(|p| p.part == part && !printed(&self.json["meshes"][p.mesh])).collect();
        for prim in &bare {
            let a = &prim.json["attributes"];
            // 0 stands for the fourth set, where that is laid out (it is on clothes, not on skin); a garment from outside has only one
            let laid = |uv: &Value| self.floats::<2>(uv).is_some_and(|uv| uv.iter().any(|t| (t[0] - uv[0][0]).abs() > 0.05));
            let set = if set == 0 && !is_head(&part) && laid(&a["TEXCOORD_3"]) { 3 } else { set };
            let uv = [set, 1, 0].iter().map(|s| &a[format!("TEXCOORD_{s}")]).find(|uv| !uv.is_null()).unwrap_or(&Value::Null);
            let (Some(p), Some(n), Some(uv), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.floats::<2>(uv), self.whole::<1>(&prim.json["indices"])) else { continue };
            let (mut pos, mut nrm, mut at, mut from) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
            let mut idx: Vec<u32> = Vec::new();
            for t in t.chunks_exact(3) {
                let t = [t[0][0] as usize, t[1][0] as usize, t[2][0] as usize];
                if t.iter().any(|v| *v >= p.len().min(n.len()).min(uv.len())) {
                    continue;
                }
                // the first set says the material by its whole numbers
                let least = |k: usize| t.iter().map(|v| uv[*v][k]).fold(f32::MAX, f32::min);
                let whole = [0, 1].map(|k| if set == 0 { (least(k) + 1e-4).floor() } else { 0.0 });
                let q = t.map(|v| decor::place(matrix, [uv[v][0] - whole[0], uv[v][1] - whole[1]]));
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
                    pos.push(add(mix(&p), times(normal, above)));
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
            if self.json["meshes"][prim.mesh]["name"].as_str().is_none_or(|n| !n.ends_with("/strands")) || pedlook::slot_of(&prim.part) != "beard" || cropped(&prim.part) < 0.2 {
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
            // the bytes are of the material's colour
            let of = prim.json["material"].as_u64().and_then(|m| self.json["materials"][m as usize]["pbrMetallicRoughness"]["baseColorFactor"][0].as_f64()).unwrap_or(1.0) as f32;
            let shades = self.floats::<3>(&a["COLOR_0"]).or_else(|| Some(self.whole::<3>(&a["COLOR_0"])?.into_iter().map(|c| c.map(|v| v as f32 / 255.0)).collect()));
            for c in shades.unwrap_or_default() {
                (tone, count) = (add(tone, times(c, of)), count + 1.0);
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
            let points = Nearest::new(near.iter().map(|s| s.0).collect());
            let off = |q: &V3| -> Option<(f32, V3)> {
                let (at, n) = near[points.to(q)?];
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
        self.hide_under(out, &["top", "outer", "full"], |part| pedlook::slot_of(part) == "bottom");
        // a shirt came through the sleeves of a jacket in patches
        self.hide_under(0.03, &["outer"], |part| pedlook::slot_of(part) == "top");
        self.hide_undershirt();
        self.hide_underwear();
    }

    /// Of two tops, the one that the other covers more of is under it; it came through in patches as well.
    fn hide_undershirt(&mut self) {
        let mut tops: std::collections::BTreeMap<String, (Cloth, Vec<(V3, V3)>)> = Default::default();
        for prim in self.prims().iter().filter(|p| pedlook::slot_of(&p.part) == "top") {
            let a = &prim.json["attributes"];
            let (Some(p), Some(n), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            let to = tops.entry(prim.part.clone()).or_default();
            for t in t.chunks_exact(3) {
                if let [Some(&a), Some(&b), Some(&c)] = [t[0], t[1], t[2]].map(|v| p.get(v[0] as usize)) {
                    to.0.add(a, b, c);
                }
            }
            to.1.extend(p.into_iter().zip(n).step_by(7));
        }
        let tops: Vec<(String, (Cloth, Vec<(V3, V3)>))> = tops.into_iter().collect();
        let [(a, (over_a, of_a)), (b, (over_b, of_b))] = &tops[..] else { return };
        let share = |of: &[(V3, V3)], by: &Cloth| of.iter().filter(|(p, n)| by.covers(*p, *n, 0.0)).count() as f32 / of.len().max(1) as f32;
        let (under, over) = if share(of_a, over_b) >= share(of_b, over_a) { (a.clone(), over_b) } else { (b.clone(), over_a) };
        self.hide_by(over, 0.012, |part| part == under);
    }

    /// Leaves away a bra or briefs that something is worn over. The game leaves out what a garment covers by regions, which aren't
    /// decoded; a bra came through Lucia's top in patches.
    fn hide_underwear(&mut self) {
        let under = |part: &str| ["bra", "undies", "lingerie"].iter().any(|w| pedlook::item_word(part).starts_with(w));
        let prims = self.prims();
        let mut over = Cloth::default();
        for prim in prims.iter().filter(|p| !under(&p.part) && ["top", "outer", "bottom", "full"].contains(&pedlook::slot_of(&p.part).as_str())) {
            let (Some(p), Some(t)) = (self.floats::<3>(&prim.json["attributes"]["POSITION"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            for t in t.chunks_exact(3) {
                if let [Some(&a), Some(&b), Some(&c)] = [t[0], t[1], t[2]].map(|v| p.get(v[0] as usize)) {
                    over.add(a, b, c);
                }
            }
        }
        if over.0.is_empty() {
            return;
        }
        for prim in prims.iter().filter(|p| under(&p.part)) {
            let a = &prim.json["attributes"];
            let (Some(p), Some(n), Some(t)) = (self.floats::<3>(&a["POSITION"]), self.floats::<3>(&a["NORMAL"]), self.whole::<1>(&prim.json["indices"])) else { continue };
            // it may stand out of what is over it by some millimetres: looked for from a little further in
            let covered = p.iter().zip(&n).filter(|(p, n)| over.covers(add(**p, times(**n, -0.008)), **n, 0.028)).count();
            if covered * 2 > p.len() && !t.is_empty() {
                // glTF has no primitives without triangles: one that can't be seen
                let bytes: Vec<u8> = [t[0][0]; 3].iter().flat_map(|v| v.to_le_bytes()).collect();
                let indices = self.push(&bytes, json!({ "componentType": 5125, "count": 3, "type": "SCALAR" }));
                self.json["meshes"][prim.mesh]["primitives"][prim.at]["indices"] = json!(indices);
            }
        }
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
        self.hide_by(&cloth, out, under_them);
    }

    fn hide_by(&mut self, cloth: &Cloth, out: f32, under_them: impl Fn(&str) -> bool) {
        if cloth.0.is_empty() {
            return;
        }
        for prim in self.prims().iter().filter(|p| under_them(&p.part)) {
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
pub(crate) struct Cloth(HashMap<[i32; 3], Vec<V3>>);

impl Cloth {
    fn cell(p: V3) -> [i32; 3] {
        p.map(|v| (v / 0.02).floor() as i32)
    }

    pub(crate) fn add(&mut self, a: V3, b: V3, c: V3) {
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
    pub(crate) fn covers(&self, p: V3, n: V3, out: f32) -> bool {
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

/// The shader of glasses' lenses, as a material's name ends with it.
const LENS: &str = "_1c43a65b";

/// The picture `hash` of the game's stores in `folder`, when it is there and in colours rather than a map.
fn own_picture(game: &Path, hash: &str, folder: &Path) -> Option<String> {
    let (store, t) = sixng_core::ttpf::global(game).get(u64::from_str_radix(hash, 16).ok()?)?;
    // the formats that say they are in sRGB
    if ![29, 72, 75, 78, 91, 99].contains(&t.dxgi_format) {
        return None;
    }
    let at = sixng_core::ttpf::write_png(store, t, &folder.join("textures").join("ttpf"), false).ok()?.0;
    Some(format!("textures/ttpf/{}", at.file_name()?.to_str()?))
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
        // wet, but no mirror: a sharper one washed the iris out
        "eyes" => return (0.2, 0.0),
        "teeth" => return (0.25, 0.0),
        // skin: the game's has no map of it in the install (`SpecularTex` of the body is made as it runs, the face's
        // presets name none); at 0.5 a nose shone like wet, where the game's shows a soft sheen
        "head" | "body upper" | "body lower" => return (0.6, 0.0),
        _ => {}
    }
    if part.contains("_eyes") || starts(&["eyecaps"]) {
        (0.2, 0.0)
    } else if starts(&["necklace", "bracelet", "ring", "earring", "chain", "watch", "bodypiercing", "piercing", "teethaccs", "grill"]) {
        // the view has little to mirror: as metal through and through, silver is black
        (0.4, 0.35)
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

    #[test]
    fn the_nearest_point_is_the_one_a_look_at_all_finds() {
        let mut seed = 7u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % 10_000) as f32 / 10_000.0
        };
        let points: Vec<V3> = (0..600).map(|_| [next() * 0.12, next() * 0.2, (next() * 20.0).floor() * 0.005]).collect();
        let near = Nearest::new(points.clone());
        for i in 0..400 {
            // some of them far outside
            let wide = if i % 4 == 0 { 1.5 } else { 0.2 };
            let q = [next() * wide - 0.03, next() * wide - 0.03, next() * wide - 0.03];
            let all = (0..points.len()).min_by(|a, b| dist2(&points[*a], &q).total_cmp(&dist2(&points[*b], &q)));
            assert_eq!(near.to(&q), all, "{q:?}");
        }
        assert_eq!(Nearest::new(Vec::new()).to(&[0.0; 3]), None);
    }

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
        assert!(chain.1 > 0.2 && cloth.1 == 0.0);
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
