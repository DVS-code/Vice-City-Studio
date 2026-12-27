//! Outfits for the Outfit Editor: who wears what, what else fits them, how it looks on them, and the file that makes it
//! so in the game (kit.rs).
//!
//! What can be worn is known from the outfit files of all characters (the closet): every garment, in every colour that
//! someone wears it in. A piece is always taken over from one of them, with its textures, its tags and its rules,
//! and only then coloured anew: nothing of it has to be made up.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, ensure};
use openvi_formats::characters::{self, CHARACTER_PARTS};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sixng_core::meta7a::{Meta, asset_id, joaat};
use sixng_core::pedlook::{self, LookPart};
use sixng_core::resource::Resource;
use sixng_core::wardrobe::{self, PartTint};
use sixng_core::{matlib, outfit, pedtint};

use crate::decor::{self, Decorations, Sheet};
use crate::kit::{self, Kit, Look, chain, look};
use crate::people::{self, People};
use crate::presets::{self, Presets};
use crate::toc;

/// Where the outfit files are in packs.rpf.
const FOLDER: &str = "character_kits_streamed.rpf";
/// The index the game dresses people from, in packs.rpf (kit.rs).
const INDEX: &str = "packs/base/data/character_kits_streamed.zmt";
/// Changes whenever what is kept in the work folder does.
const VERSION: u32 = 1;

fn state_of(game: &Path) -> Result<String> {
    let meta = std::fs::metadata(game.join(CHARACTER_PARTS)).context("packs.rpf is missing")?;
    let time = meta.modified()?.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Ok(format!("{}_{time}", meta.len()))
}

pub(crate) fn kept<T: Serialize + serde::de::DeserializeOwned>(game: &Path, work: &Path, name: &str, make: impl FnOnce() -> Result<T>) -> Result<T> {
    let at = work.join("index").join(format!("{name}{VERSION}.{}.json", state_of(game)?));
    if let Some(known) = std::fs::read(&at).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        return Ok(known);
    }
    let made = make()?;
    std::fs::create_dir_all(at.parent().unwrap())?;
    let aside = at.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&aside, serde_json::to_vec(&made)?)?;
    std::fs::rename(&aside, &at)?;
    Ok(made)
}

fn say(text: &str) {
    eprintln!("{}", json!({ "status": text }));
}

/// An outfit file: the character's name, its path in the game's archives, and where its first stream starts.
#[derive(Clone, Serialize, Deserialize)]
pub struct File {
    pub name: String,
    path: String,
    at: u64,
    /// outfits it lists
    outfits: usize,
}

/// The outfits a model lists, in order: id, type, body scale.
type Listed = Vec<(u32, u32, f32)>;

struct Wear<'a> {
    game: &'a Path,
    work: &'a Path,
    reader: toc::Reader,
    files: Vec<File>,
}

impl<'a> Wear<'a> {
    /// packs.rpf has been scanned by now.
    fn open(game: &'a Path, work: &'a Path, names: Option<PathBuf>) -> Result<Self> {
        let reader = toc::Reader::new(game, names)?;
        let files = kept(game, work, "kits", || {
            say("Reading who wears what");
            characters::prepare_outfits(game, work, |_, _| {})?;
            let people = People::open(game, work)?;
            let listed = people.listed(game)?;
            let mut files: Vec<File> = toc::list(&reader, &game.join(CHARACTER_PARTS), CHARACTER_PARTS)?
                .into_iter()
                .filter(|(e, _)| e.ext.as_deref() == Some("zkit") && e.path.contains(FOLDER))
                .filter_map(|(e, stream)| {
                    let at = stream?;
                    let models = listed.get(&at)?;
                    let file = e.path.rsplit('/').next()?.trim_end_matches(".zkit").to_owned();
                    // an unnamed one goes by the model that lists it
                    let name = if e.named { file } else { model_name(models[0].0) };
                    Some(File { outfits: pick(models, &name).len(), name, path: e.path, at })
                })
                .collect();
            files.sort_by(|a, b| a.name.cmp(&b.name));
            Ok(files)
        })?;
        Ok(Self { game, work, reader, files })
    }

    fn file(&self, name: &str) -> Result<&File> {
        self.files.iter().find(|f| f.name.eq_ignore_ascii_case(name)).with_context(|| format!("{name} has no outfits of its own"))
    }

    fn index(&self) -> Result<Kit> {
        let bytes = toc::read(&self.reader, &self.game.join(CHARACTER_PARTS), INDEX)?;
        Kit::read_psin(bytes).context("the game's index of outfits")
    }

    fn kit(&self, file: &File) -> Result<Kit> {
        let inner = file.path.strip_prefix("packs.rpf/").unwrap_or(&file.path);
        let (bytes, virt) = toc::read_resource(&self.reader, &self.game.join(CHARACTER_PARTS), inner)?;
        Kit::read(bytes, virt).with_context(|| format!("the outfits of {}", file.name))
    }
}

fn model_name(hash: u32) -> String {
    sixng_core::names::lookup(hash, sixng_core::names::Ctx::Field).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("0x{hash:08x}"))
}

/// Of the models that share a file, the one it is named after, else the first.
fn pick<'l>(models: &'l [(u32, Listed)], name: &str) -> &'l Listed {
    let hash = joaat(&name.to_ascii_lowercase());
    &models.iter().find(|m| m.0 == hash).unwrap_or(&models[0]).1
}

impl People {
    /// The outfits that models list, by where their file starts.
    fn listed(&self, game: &Path) -> Result<HashMap<u64, Vec<(u32, Listed)>>> {
        let mut out: HashMap<u64, Vec<(u32, Listed)>> = HashMap::new();
        for (model, row) in &pedlook::models(game).map_err(|e| anyhow!(e))?.by_model {
            out.entry(row.resource).or_default().push((*model, row.outfits.clone()));
        }
        Ok(out)
    }

    /// Every model a character can have on: name and place, by its id.
    fn models(&self) -> HashMap<u64, (String, u64)> {
        self.best().into_iter().map(|(name, off)| (asset_id(&name), (name, off))).collect()
    }
}

/// Outfits give a character the head all of its body have, with its own face as the picture; the head in its own shape is
/// stored beside it. `heads`: what is stored as this character's.
fn own_head<'l>(heads: &'l [(String, u64)], model: &str) -> Option<(&'l String, &'l u64)> {
    if !model.starts_with("head_") {
        return None;
    }
    let mut own = heads.iter().filter(|h| !h.0.ends_with("_eyes") && !h.0.ends_with("_fp") && fit_of(&h.0) == fit_of(model));
    own.next().filter(|_| own.next().is_none()).map(|h| (&h.0, &h.1))
}

fn fit_of(name: &str) -> Option<&str> {
    name.split('_').find(|t| outfit::is_fit(t))
}

/// Pieces that are there for the game only: covers over the eyes, cut-outs, and what a player sees of themselves in
/// first person.
fn helper(slot: &str, model: &str) -> bool {
    slot == "eyecaps" || slot.contains("hiddenpoly") || model.ends_with("_fp")
}

const PEOPLE: [(&str, &str); 2] = [("player_story000_00", "Lucia"), ("player_story000_01", "Jason")];

/// Everyone who has outfits.
pub fn characters(game: &Path, work: &Path, names: Option<PathBuf>) -> Result<Value> {
    let wear = Wear::open(game, work, names)?;
    let label = |name: &str| PEOPLE.iter().find(|p| p.0 == name).map(|p| p.1);
    let list: Vec<Value> = wear.files.iter().map(|f| json!({ "name": f.name, "label": label(&f.name), "outfits": f.outfits })).collect();
    Ok(json!({ "characters": list }))
}

fn hex(v: u32) -> String {
    format!("{v:08x}")
}

fn unhex(s: &str) -> Result<u32> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).with_context(|| format!("{s} isn't an id"))
}

/// The colour something has at first sight.
struct Colours {
    presets: Option<matlib::Index>,
    game: PathBuf,
}

impl Colours {
    fn open(game: &Path, work: &Path) -> Self {
        Self { presets: matlib::Index::load_or_build(&sixng_core::export::Workspace::new(game, work)).ok(), game: game.to_owned() }
    }

    fn preset(&self, preset: u32) -> Vec<Option<[u8; 3]>> {
        if preset == 0 {
            return Vec::new();
        }
        let colours = self.presets.as_ref().and_then(|p| p.colours(&hex(preset)));
        colours.map(|v| v.into_iter().map(|c| c.map(|c| [c[0], c[1], c[2]])).collect()).unwrap_or_default()
    }

    /// As a part of an outfit, for `people::finish`.
    fn part(&self, drawable: &str, look: &Look) -> LookPart {
        LookPart {
            slot: pedlook::slot_of(drawable),
            strands: pedlook::is_strand_word(pedlook::item_word(drawable)),
            drawable: drawable.to_owned(),
            item: String::new(),
            guid: (look.model != 0).then(|| format!("{:016x}", look.model)),
            tint: look.tint.map(|(palette, rows)| tint(palette, rows)),
            colour: (look.colour != 0).then(|| look.colour.to_be_bytes()),
            colour_tag: pedtint::colour_word(look.word).map(|w| w.0),
            hair_preset: (look.hair != 0).then(|| hex(look.hair)),
            preset_colours: self.preset(look.preset),
            preset: (look.preset != 0).then(|| hex(look.preset)),
            tex_remap: Vec::new(),
            skins: Vec::new(),
            decorations: Vec::new(),
            state: String::new(),
            found_by: "asset id",
        }
    }

    fn swatch(&self, part: &LookPart) -> Option<String> {
        if ["head", "eyes", "teeth", "body upper", "body lower"].contains(&part.slot.as_str()) {
            return None;
        }
        people::finish(&self.game, part).1.map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

/// The colour of each material, for a garment whose preset says so; none when one colour or a palette goes before it.
fn materials(part: &LookPart) -> Option<Vec<Option<String>>> {
    if part.preset.is_none() || part.colour.is_some() || !part.preset_colours.iter().any(Option::is_some) {
        return None;
    }
    Some(part.preset_colours.iter().map(|c| c.map(|[r, g, b]| format!("#{r:02x}{g:02x}{b:02x}"))).collect())
}

fn tint(palette: u32, rows: [u8; 3]) -> PartTint {
    let default_palette = palette == 0;
    let palette = if default_palette { joaat(pedtint::DEFAULT_PALETTE) } else { palette };
    PartTint {
        spec: format!("{palette:08x}:{}.{}.{}", rows[0], rows[1], rows[2]),
        palette: hex(palette),
        palette_name: pedtint::palette_name(palette),
        rows,
        from_item: String::new(),
        default_palette,
    }
}

fn tint_json(look: &Look) -> Option<Value> {
    look.tint.map(|(p, r)| json!({ "palette": hex(p), "rows": r }))
}

/// What `name` wears: every outfit with its pieces, the sets it includes taken apart.
pub fn wardrobe(game: &Path, work: &Path, names: Option<PathBuf>, name: &str) -> Result<Value> {
    let wear = Wear::open(game, work, names)?;
    let file = wear.file(name)?;
    let kit = wear.kit(file)?;
    let people = People::open(game, work)?;
    let models = people.models();
    let colours = Colours::open(game, work);
    let items: HashMap<u32, _> = kit.items()?.into_iter().map(|i| (i.id, i)).collect();
    let sets: HashMap<u32, _> = kit.outfits()?.into_iter().map(|o| (o.id, o)).collect();
    let listed = people.listed(game)?;
    let listed = pick(listed.get(&file.at).context("no one lists these outfits")?, &file.name);

    let mut fit: BTreeMap<String, usize> = BTreeMap::new();
    let mut outfits = Vec::new();
    for (id, kind, scale) in listed {
        if !sets.contains_key(id) {
            continue;
        }
        let mut links = Vec::new();
        flatten(&sets, *id, &mut Vec::new(), &mut links);
        let mut pieces = Vec::new();
        let mut main = Vec::new();
        for (item, state) in links {
            let look = look(&chain(&items, item), state);
            let Some((model, _)) = models.get(&look.model) else { continue };
            let part = colours.part(model, &look);
            if helper(&part.slot, model) {
                continue;
            }
            if let Some(f) = fit_of(model) {
                *fit.entry(f.to_owned()).or_default() += if part.slot == "head" { 100 } else { 1 };
            }
            let label = plain(model);
            if ["full", "outer", "top", "bottom"].contains(&part.slot.as_str()) {
                main.push(label.clone());
            }
            pieces.push(json!({
                "item": hex(item), "state": hex(state), "slot": part.slot, "model": model, "label": label,
                "colour": colours.swatch(&part), "colours": materials(&part), "tint": tint_json(&look), "strands": part.strands,
            }));
        }
        if pieces.is_empty() {
            continue;
        }
        let number = outfits.len() + 1;
        outfits.push(json!({ "id": hex(*id), "kind": hex(*kind), "scale": scale, "number": number, "label": main.join(", "), "pieces": pieces }));
    }
    let fit = fit.into_iter().max_by_key(|f| f.1).map(|f| f.0);
    Ok(json!({ "name": file.name, "path": file.path, "fit": fit, "outfits": outfits }))
}

/// The items an outfit comes down to.
fn flatten(sets: &HashMap<u32, kit::Outfit>, id: u32, seen: &mut Vec<u32>, out: &mut Vec<(u32, u32)>) {
    if seen.contains(&id) {
        return;
    }
    seen.push(id);
    let Some(set) = sets.get(&id) else { return };
    for link in &set.links {
        if sets.contains_key(&link.0) {
            flatten(sets, link.0, seen, out);
        } else if !out.contains(link) {
            out.push(*link);
        }
    }
}

/// A model's name for people: `jackettrack_mr1_004_slim_o_hl_long_full` is "Jacket track 4, slim, long".
pub(crate) fn plain(model: &str) -> String {
    const STEMS: [&str; 32] = [
        "tshirt", "tanktop", "sweatshirt", "sweater", "shirt", "hoodie", "jacket", "coat", "blazer", "pants", "shorts", "skirt", "dress", "shoes", "boots", "fullbody", "swimsuit",
        "undies", "basetops", "basebottoms", "vest", "gilet", "bodysuit", "blouse", "leggings", "hat", "necklace", "watch", "shades", "specs", "belt", "hair",
    ];
    let word = pedlook::item_word(model);
    let stem = STEMS.iter().filter(|s| word.starts_with(**s) && word.len() > s.len()).max_by_key(|s| s.len());
    let mut text = stem.map_or(word.to_owned(), |s| format!("{s} {}", &word[s.len()..]));
    if let Some(first) = text.get(..1) {
        text = first.to_ascii_uppercase() + &text[1..];
    }
    let rest: Vec<&str> = model.split('_').skip_while(|t| !outfit::is_fit(t)).skip(1).collect();
    if let Some(number) = rest.first().and_then(|n| n.parse::<u32>().ok()) {
        text += &format!(" {number}");
    }
    for w in rest.iter().filter(|w| ["slim", "loose", "tight", "baggy", "cropped", "oversized", "short", "long"].contains(w)) {
        text += &format!(", {w}");
    }
    text
}

/// One look of a garment, and an outfit file that has it.
#[derive(Clone, Serialize, Deserialize)]
struct Wearing {
    kit: u32,
    item: u32,
    state: u32,
    model: u64,
    look: Vec<u32>,
}

impl Wearing {
    fn flat(l: &Look) -> Vec<u32> {
        let (palette, rows) = l.tint.unwrap_or((0, [255; 3]));
        let rows = u32::from_le_bytes([rows[0], rows[1], rows[2], 0]);
        vec![l.picture as u32, (l.picture >> 32) as u32, l.colour, l.tint.is_some() as u32, palette, rows, l.preset, l.word, l.hair]
    }

    fn look(&self) -> Look {
        let l = &self.look;
        let rows = l[5].to_le_bytes();
        Look {
            model: self.model,
            picture: l[0] as u64 | (l[1] as u64) << 32,
            colour: l[2],
            tint: (l[3] != 0).then_some((l[4], [rows[0], rows[1], rows[2]])),
            preset: l[6],
            word: l[7],
            hair: l[8],
        }
    }
}

fn closet_all(wear: &Wear) -> Result<Vec<Wearing>> {
    kept(wear.game, wear.work, "closet", || {
        say("Looking through everyone's clothes (once)");
        let people = People::open(wear.game, wear.work)?;
        let models = people.models();
        let of = |number: usize, file: &File| -> Result<Vec<Wearing>> {
            let kit = wear.kit(file)?;
            let items: HashMap<u32, _> = kit.items()?.into_iter().map(|i| (i.id, i)).collect();
            let sets: HashMap<u32, _> = kit.outfits()?.into_iter().map(|o| (o.id, o)).collect();
            let inner: HashSet<u32> = sets.values().flat_map(|o| &o.links).map(|l| l.0).filter(|l| sets.contains_key(l)).collect();
            let mut out: Vec<Wearing> = Vec::new();
            let mut seen = HashSet::new();
            let mut ids: Vec<u32> = sets.keys().copied().filter(|id| !inner.contains(id)).collect();
            ids.sort_unstable();
            for id in ids {
                let mut links = Vec::new();
                flatten(&sets, id, &mut Vec::new(), &mut links);
                let looks: Vec<(u32, u32, Look)> = links.iter().filter(|l| items.contains_key(&l.0)).map(|l| (l.0, l.1, look(&chain(&items, l.0), l.1))).collect();
                for (item, state, look) in looks {
                    if models.contains_key(&look.model) && seen.insert(look.clone()) {
                        out.push(Wearing { kit: number as u32, item, state, model: look.model, look: Wearing::flat(&look) });
                    }
                }
            }
            Ok(out)
        };
        let each: Vec<Vec<Wearing>> = wear.files.par_iter().enumerate().map(|(i, f)| of(i, f).unwrap_or_default()).collect();
        let mut seen = HashSet::new();
        Ok(each.into_iter().flatten().filter(|w| seen.insert((w.model, w.look.clone()))).collect())
    })
}

/// Everything that fits the body `fit`, garment by garment, with the looks it is worn in.
pub fn closet(game: &Path, work: &Path, names: Option<PathBuf>, fit: &str) -> Result<Value> {
    ensure!(outfit::is_fit(fit), "{fit} isn't the tag of a body");
    let wear = Wear::open(game, work, names)?;
    let all = closet_all(&wear)?;
    let people = People::open(game, work)?;
    let models = people.models();
    let colours = Colours::open(game, work);
    let mut garments: BTreeMap<(String, String), Vec<Value>> = BTreeMap::new();
    for w in &all {
        let Some((model, _)) = models.get(&w.model) else { continue };
        if fit_of(model) != Some(fit) {
            continue;
        }
        let look = w.look();
        let part = colours.part(model, &look);
        if helper(&part.slot, model) {
            continue;
        }
        garments.entry((part.slot.clone(), model.clone())).or_default().push(json!({
            "kit": wear.files[w.kit as usize].name, "item": hex(w.item), "state": hex(w.state), "colour": colours.swatch(&part), "colours": materials(&part),
            "tint": tint_json(&look), "word": part.colour_tag,
        }));
    }
    let garments: Vec<Value> =
        garments.into_iter().map(|((slot, model), looks)| json!({ "slot": slot, "label": plain(&model), "model": model, "looks": looks })).collect();
    Ok(json!({ "fit": fit, "garments": garments }))
}

// ---- how it looks, and the file ----

#[derive(Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TintOf {
    pub palette: String,
    pub rows: [u8; 3],
}

/// A piece to wear: an item of someone's file, coloured anew or not.
#[derive(Deserialize, Clone, Debug)]
pub struct Piece {
    pub kit: String,
    pub item: String,
    pub state: String,
    /// the name of its model
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub tint: Option<TintOf>,
    /// `#rrggbb`
    #[serde(default)]
    pub colour: Option<String>,
    /// `#rrggbb` for each material of a garment that has a preset; null: as it is
    #[serde(default)]
    pub colours: Vec<Option<String>>,
    /// its model is a garment from outside the game (garment.rs), which the item's own textures don't fit
    #[serde(default)]
    pub own: bool,
    /// the garment of the user's it is (`OwnGarment.Id`), whose prints it has
    #[serde(default)]
    pub garment: Option<String>,
}

/// Which clothes an item is laid out like, for prints; `of`: its chain.
fn zone_of(of: &[&kit::Item]) -> Result<u32> {
    of.iter().map(|i| i.zone).find(|z| *z != 0).context("the game has no pictures on clothes like this")
}

/// What is printed on the user's garments, by their ids.
type Prints = BTreeMap<String, Vec<Sheet>>;

pub(crate) fn rgb(c: &str) -> Result<[u8; 3]> {
    let digits = c.trim_start_matches('#');
    ensure!(digits.len() == 6, "{c} isn't a colour");
    let v = u32::from_str_radix(digits, 16).with_context(|| format!("{c} isn't a colour"))?;
    Ok([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

impl Piece {
    fn argb(&self) -> Result<Option<u32>> {
        let c = self.colour.as_deref().map(rgb).transpose()?;
        Ok(c.map(|[r, g, b]| u32::from_be_bytes([0xFF, r, g, b])))
    }

    fn materials(&self) -> Result<Option<Vec<Option<[u8; 3]>>>> {
        if self.colours.iter().all(Option::is_none) {
            return Ok(None);
        }
        self.colours.iter().map(|c| c.as_deref().map(rgb).transpose()).collect::<Result<_>>().map(Some)
    }
}

#[derive(Deserialize)]
pub struct Dressed {
    pub name: String,
    pub pieces: Vec<Piece>,
    #[serde(default = "yes")]
    pub hair: bool,
    /// the outfit the pieces are of: it says the colours of the hair, and tattoos
    #[serde(default)]
    pub outfit: Option<String>,
    /// pictures of garments from outside the game (`garment::build`'s `preview`), by the model they replace
    #[serde(default)]
    pub garments: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub prints: Prints,
}

fn yes() -> bool {
    true
}

/// `plan.name` wearing `plan.pieces`, as one rigged GLB.
pub fn picture(game: &Path, work: &Path, names: Option<PathBuf>, plan: &Dressed) -> Result<PathBuf> {
    let wear = Wear::open(game, work, names)?;
    let people = People::open(game, work)?;
    characters::prepare_outfits(game, work, |_, _| {})?;
    let models = people.models();
    let colours = Colours::open(game, work);
    let users = sixng_core::texusers::TexUsers::load(&work.join("index").join("texture_users.jsonl.gz")).map_err(|e| anyhow!("the textures' index: {e}"))?;
    let known = wardrobe::prefixes(people.index.entries.iter().filter_map(|e| e.name.as_deref()));

    let own = format!("{}_head_", plan.name.to_ascii_lowercase());
    let heads: Vec<(String, u64)> = models.values().filter(|m| m.0.starts_with(&own)).cloned().collect();

    let mut files: HashMap<String, Vec<wardrobe::Variation>> = HashMap::new();
    let mut parts: Vec<(u64, LookPart)> = Vec::new();
    let mut new: Vec<people::Garment> = Vec::new();
    let mut prints: Vec<(String, Vec<Sheet>)> = Vec::new();
    for piece in &plan.pieces {
        let file = wear.file(&piece.kit)?;
        if !files.contains_key(&file.name) {
            let entry = people.index.entries.iter().find(|e| e.off == file.at).with_context(|| format!("{} isn't in the scan", file.name))?;
            let resource = Resource::load_meta(&people.archive.path, entry).map_err(|e| anyhow!("{e}"))?;
            let meta = Meta::parse(&resource).context("an outfit file that can't be read")?;
            files.insert(file.name.clone(), wardrobe::variations(&meta, &known, &users, &people.archive.id));
        }
        let (item, state) = (hex(unhex(&piece.item)?), hex(unhex(&piece.state)?));
        let all = || files[&file.name].iter().flat_map(|v| &v.parts).filter(|p| p.item == item);
        let part = all().find(|p| p.state == state).or_else(|| all().next()).with_context(|| format!("{} has no {}", piece.kit, piece.item))?;
        let Some((drawable, offset)) = part.guid.as_deref().and_then(|g| models.get(&u64::from_str_radix(g, 16).ok()?)) else { continue };
        let (drawable, offset) = own_head(&heads, drawable).unwrap_or((drawable, offset));
        let mut worn = LookPart {
            strands: pedlook::is_strand_word(pedlook::item_word(drawable)),
            slot: pedlook::slot_of(drawable),
            drawable: drawable.clone(),
            item: part.item.clone(),
            guid: part.guid.clone(),
            tint: part.tint.clone(),
            colour: part.colour,
            colour_tag: part.colour_tag,
            hair_preset: part.hair_preset.clone(),
            preset_colours: part.preset.as_deref().and_then(|p| unhex(p).ok()).map(|p| colours.preset(p)).unwrap_or_default(),
            preset: part.preset.clone(),
            decorations: part.decorations.clone(),
            tex_remap: if part.drawable.as_deref() == Some(drawable) { part.tex_remap.clone() } else { Vec::new() },
            skins: part.skins.clone(),
            state,
            found_by: "asset id",
        };
        if let Some(sheets) = piece.garment.as_ref().and_then(|g| plan.prints.get(g))
            && !prints.iter().any(|p| p.0 == *drawable)
        {
            if !sheets.is_empty() {
                let items: HashMap<u32, _> = wear.kit(file)?.items()?.into_iter().map(|i| (i.id, i)).collect();
                zone_of(&chain(&items, unhex(&piece.item)?))?;
            }
            prints.push((drawable.clone(), sheets.clone()));
        }
        if let Some(glb) = plan.garments.get(drawable) {
            if !new.iter().any(|g| g.name == *drawable) {
                let mut colours = piece.materials()?.unwrap_or_default();
                if let Some(c) = piece.colour.as_deref().map(rgb).transpose()? {
                    colours = vec![Some(c); 8];
                }
                new.push(people::Garment { name: drawable.clone(), glb: glb.clone(), colours });
            }
            continue;
        }
        if let Some(own) = piece.materials()? {
            worn.colour = None;
            worn.preset_colours.resize(worn.preset_colours.len().max(own.len()), None);
            for (c, own) in worn.preset_colours.iter_mut().zip(own) {
                *c = own.or(*c);
            }
        } else if let Some(argb) = piece.argb()? {
            worn.colour = Some(argb.to_be_bytes());
            worn.preset_colours.clear();
        } else if let Some(t) = &piece.tint {
            worn.colour = None;
            worn.preset_colours.clear();
            worn.tint = Some(tint(unhex(&t.palette)?, t.rows));
        }
        if !helper(&worn.slot, &worn.drawable) && !parts.iter().any(|p| p.0 == *offset) {
            parts.push((*offset, worn));
        }
    }
    ensure!(!parts.is_empty() || !new.is_empty(), "nothing is worn");
    let mut tattoos = Vec::new();
    if let Some(id) = plan.outfit.as_deref().map(unhex).transpose()? {
        let file = wear.file(&plan.name)?;
        let sets: HashMap<u32, _> = wear.kit(file)?.outfits()?.into_iter().map(|o| (o.id, o)).collect();
        let mut links = Vec::new();
        flatten(&sets, id, &mut Vec::new(), &mut links);
        let listed: Vec<String> = links.iter().map(|l| hex(l.0)).collect();
        if let Some(all) = files.get(&file.name) {
            let settings = |item: &String| all.iter().flat_map(|v| &v.parts).find(|p| p.guid.is_none() && p.item == *item);
            let settings: Vec<_> = listed.iter().filter_map(settings).collect();
            tattoos = settings.iter().flat_map(|p| p.decorations.iter().copied()).collect();
            let dyes: HashMap<u32, u32> = settings.iter().filter_map(|p| p.dye).collect();
            for (_, part) in parts.iter_mut().filter(|p| p.1.strands) {
                if let Some(preset) = dyes.get(&joaat(&part.slot.replace(' ', ""))) {
                    part.hair_preset = Some(hex(*preset));
                }
            }
        }
    }
    let fit = parts.iter().filter(|p| p.1.slot == "head").chain(&parts).map(|p| &p.1.drawable).chain(new.iter().map(|g| &g.name)).find_map(|d| fit_of(d)).map(str::to_owned);
    if plan.hair && parts.iter().any(|p| p.1.strands) {
        // strands that aren't known for sure would stand anywhere
        let links = people.hair()?;
        parts.retain(|p| !p.1.strands || !["brows", "lashes"].contains(&p.1.slot.as_str()) && people::style(links, &p.1, fit.as_deref()).is_some());
    }
    let (chosen, worn): (Vec<u64>, Vec<&LookPart>) = parts.iter().map(|p| (p.0, &p.1)).unzip();
    people::assemble(&people, game, work, &plan.name.to_ascii_lowercase(), &chosen, &worn, fit.as_deref(), plan.hair, &new, &prints, &tattoos)
}

/// A change to an outfit. `was`: the piece that goes; `wear`: the one that comes.
#[derive(Deserialize)]
pub struct Change {
    pub outfit: String,
    #[serde(default)]
    pub was: Option<String>,
    #[serde(default)]
    pub wear: Option<Piece>,
}

#[derive(Deserialize)]
pub struct Plan {
    pub name: String,
    pub changes: Vec<Change>,
}

/// Everyone a mod dresses.
#[derive(Deserialize)]
pub struct Plans {
    pub people: Vec<Plan>,
    #[serde(default)]
    pub prints: Prints,
    /// the regions of the bodies' layers that the user's garments hide whole, by their ids (`garment::hidden`); an item has a bit for
    /// each, the first for region 1
    #[serde(default)]
    pub hides: BTreeMap<String, Vec<(u32, Vec<u8>)>>,
}

/// Whether a model is worn on the face: one that isn't a hat, hair or a hood.
fn of_the_face(model: &str) -> bool {
    ["masks", "shades", "specs", "goggles", "wrap"].iter().any(|w| pedlook::item_word(model).starts_with(w))
}

/// Writes the outfit files of `plans` with their changes, and the presets when there are new colours in them, to their
/// places under `out`, for a mod.
pub fn build(game: &Path, work: &Path, names: Option<PathBuf>, plans: &Plans, out: &Path) -> Result<Value> {
    let wear = Wear::open(game, work, names.clone())?;
    let mut shades: Option<Presets> = None;
    let mut decorations: Option<Decorations> = None;
    let mut pictures: Vec<(String, Vec<u8>)> = Vec::new();
    let mut prints = 0;
    let mut expected_prints = Vec::new();
    let mut made = HashSet::new();
    let mut files = Vec::new();
    let mut write = |path: &str, raw: &[u8]| -> Result<()> {
        let at = out.join(path.split('/').collect::<PathBuf>());
        std::fs::create_dir_all(at.parent().unwrap())?;
        std::fs::write(&at, raw).with_context(|| format!("writing {}", at.display()))?;
        files.push(path.to_owned());
        Ok(())
    };
    let mut people = Vec::new();
    // the game's index gets every change too, and is written once
    let mut index = if plans.people.is_empty() { None } else { Some(wear.index()?) };
    let index_had = match &index {
        Some(ix) => (ix.items()?.len(), ix.outfits()?.iter().map(|o| o.id).collect::<HashSet<u32>>()),
        None => (0, HashSet::new()),
    };
    for plan in &plans.people {
        let file = wear.file(&plan.name)?;
        let stock = wear.kit(file)?;
        let mut kit = stock.clone();
        let mut tagged = Vec::new();
        let mut others: HashMap<String, Kit> = HashMap::new();
        for change in &plan.changes {
            let id = unhex(&change.outfit)?;
            let now = match &change.wear {
                None => None,
                Some(piece) => {
                    let from = wear.file(&piece.kit)?;
                    if !others.contains_key(&from.name) {
                        others.insert(from.name.clone(), if from.name == file.name { stock.clone() } else { wear.kit(from)? });
                    }
                    let src = &others[&from.name];
                    let (item, state) = (unhex(&piece.item)?, unhex(&piece.state)?);
                    let own = piece.materials()?;
                    let items: HashMap<u32, _> = src.items()?.into_iter().map(|i| (i.id, i)).collect();
                    let of = chain(&items, item);
                    // a decoration for each side with pictures
                    let mut decor = Vec::new();
                    for (garment, sheet) in piece.garment.iter().filter_map(|g| Some((g, plans.prints.get(g)?))).flat_map(|(g, s)| s.iter().map(move |s| (g, s))) {
                        let zone = zone_of(&of)?;
                        let bytes = std::fs::read(&sheet.picture).with_context(|| format!("reading {}", sheet.picture.display()))?;
                        let folds = sheet.relief.as_ref().map(std::fs::read).transpose().with_context(|| format!("reading the folds of {garment}"))?;
                        let more = folds.as_ref().map_or(String::new(), |f| format!(" {}", decor::mark(f)));
                        let name = joaat(&format!("vcs print {garment} {} {zone:08x} {:?} {}{more}", sheet.side, sheet.matrix, decor::mark(&bytes)));
                        if made.insert(name) {
                            if decorations.is_none() {
                                decorations = Some(Decorations::open(game, names.clone())?);
                            }
                            let (store, picture) = decor::own_texture(&bytes);
                            let pixels = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format()?.into_dimensions()?.0;
                            let mut keys = [0; 2];
                            if let Some(folds) = &folds {
                                for (key, made) in keys.iter_mut().zip(decor::relief_textures(folds)?) {
                                    let Some((store, texture, dds)) = made else { continue };
                                    *key = texture;
                                    let path = format!("{store}/{texture:016x}.new.dds");
                                    if !pictures.iter().any(|p| p.0 == path) {
                                        pictures.push((path, dds));
                                    }
                                }
                            }
                            decorations.as_mut().unwrap().add(name, zone, &sheet.matrix, picture, keys, pixels)?;
                            expected_prints.push((name, zone, sheet.matrix, [picture, keys[0], keys[1]], pixels));
                            let path = format!("{store}/{picture:016x}.new.png");
                            if !pictures.iter().any(|p| p.0 == path) {
                                pictures.push((path, bytes));
                            }
                            prints += 1;
                        }
                        decor.push(name);
                    }
                    let anew = piece.own || piece.tint.is_some() || piece.colour.is_some() || own.is_some() || !decor.is_empty();
                    let new_id = anew.then(|| joaat(&format!("vcs {} {item:08x} {:?} {:?} {:?} {} {decor:x?}", from.name, piece.tint, piece.colour, piece.colours, piece.own)));
                    // there is one shape of it: sleeves rolled up or tucked in, it is the same
                    let plain = piece.own.then(|| {
                        let shown: Vec<u32> = items.get(&item).map(|i| i.states.iter().map(|s| s.name).filter(|s| look(&of, *s).model != 0).collect()).unwrap_or_default();
                        (look(&of, state).model, shown)
                    });
                    let shade = match &own {
                        Some(own) => {
                            let preset = look(&of, state).preset;
                            ensure!(preset != 0, "{}'s {} has no materials to colour", piece.kit, piece.item);
                            let shade = joaat(&format!("vcs preset {preset:08x} {:?}", piece.colours));
                            if made.insert(shade) {
                                if shades.is_none() {
                                    shades = Some(Presets::open(game, names.clone())?);
                                }
                                shades.as_mut().unwrap().add(preset, shade, own)?;
                            }
                            Some(shade)
                        }
                        None => None,
                    };
                    // the game cuts away what its own mask covers of the face, and another shape doesn't cover that
                    let bare = piece.own && of_the_face(&piece.model);
                    // and of the body, of which another shape covers other parts
                    let regions = piece.garment.as_ref().filter(|_| piece.own && !bare).and_then(|g| plans.hides.get(g));
                    let hides: Vec<(u32, [u8; 32])> = regions.into_iter().flatten().map(|(layer, regions)| (*layer, regions.iter().filter(|r| **r > 0).fold([0; 32], |mut b, r| { b[(r - 1) as usize / 8] |= 1 << ((r - 1) % 8); b }))).collect();
                    let argb = piece.argb()?;
                    let dress = |k: &mut Kit| -> Result<u32> {
                        let new = k.take(src, item, new_id)?;
                        if let Some((model, shown)) = &plain {
                            k.set_plain(new, *model, shown)?;
                        }
                        if bare {
                            k.hide(new, &[(kit::HEAD_LAYER, [0; 32])])?;
                        }
                        if !hides.is_empty() {
                            k.hide(new, &hides)?;
                        }
                        if let Some(shade) = shade {
                            k.set_colour(new, 0)?;
                            k.set_preset(new, shade)?;
                        } else if let Some(argb) = argb {
                            k.set_colour(new, argb)?;
                        } else if let Some(t) = &piece.tint {
                            k.set_colour(new, 0)?;
                            k.set_preset(new, 0)?;
                            k.set_tint(new, unhex(&t.palette)?, t.rows)?;
                        }
                        if !decor.is_empty() {
                            k.set_tag(new, decor::TAG, &decor)?;
                        }
                        Ok(new)
                    };
                    let new = dress(&mut kit)?;
                    if !decor.is_empty() {
                        tagged.push((id, new, state, decor.clone()));
                    }
                    if let Some(ix) = index.as_mut().filter(|_| index_had.1.contains(&id)) {
                        dress(ix).context("the game's index of outfits")?;
                    }
                    Some((new, state))
                }
            };
            let relink = |k: &mut Kit| -> Result<()> {
                match (&change.was, now) {
                    (Some(was), now) => k.relink(id, unhex(was)?, now),
                    (None, Some((item, state))) => k.link(id, item, state),
                    (None, None) => Ok(()),
                }
            };
            relink(&mut kit)?;
            if let Some(ix) = index.as_mut().filter(|_| index_had.1.contains(&id)) {
                relink(ix).context("the game's index of outfits")?;
            }
        }
        let (mut raw, virt) = kit.finish()?;
        // what is written has to read as what was meant
        let again = Kit::read(raw.clone(), virt).context("the new outfit file doesn't read back")?;
        let saved_items = again.items()?;
        let saved_sets = again.outfits()?;
        let (items, sets) = (saved_items.len(), saved_sets.len());
        if !tagged.is_empty() {
            let outfits = saved_sets.into_iter().map(|o| (o.id, o)).collect();
            for (id, item, state, tags) in &tagged {
                let mut links = Vec::new();
                flatten(&outfits, *id, &mut Vec::new(), &mut links);
                ensure!(links.contains(&(*item, *state)), "printed item missing from outfit {id:08x}");
                ensure!(saved_items.iter().find(|i| i.id == *item).and_then(|i| i.tags.get(&decor::TAG)) == Some(tags),
                    "wrong print tags on item {item:08x}");
            }
        }
        let (had, had_sets) = (stock.items()?.len(), stock.outfits()?.len());
        ensure!(items >= had && sets >= had_sets, "the new outfit file lost something");
        raw.extend_from_slice(b"VCSVIRT\0");
        raw.extend_from_slice(&(virt as u64).to_le_bytes());
        write(&file.path, &raw)?;
        people.push(json!({ "name": file.name, "newItems": items - had, "newSets": sets - had_sets, "bytes": raw.len(),
            "printedItems": tagged.iter().map(|(outfit, item, state, tags)| json!({
                "outfit": hex(*outfit), "item": hex(*item), "state": hex(*state), "presets": tags.iter().copied().map(hex).collect::<Vec<_>>()
            })).collect::<Vec<_>>() }));
    }
    let mut index_items = 0;
    if let Some(ix) = index {
        let raw = ix.finish_psin()?;
        let again = Kit::read_psin(raw.clone()).context("the new index of outfits doesn't read back")?;
        let (items, sets) = (again.items()?.len(), again.outfits()?.len());
        ensure!(items >= index_had.0 && sets >= index_had.1.len(), "the new index of outfits lost something");
        index_items = items - index_had.0;
        write(&format!("{CHARACTER_PARTS}/{INDEX}"), &raw)?;
    }
    if let Some(shades) = shades {
        write(&format!("{}/{}", presets::ARCHIVE, presets::FILE), &shades.finish())?;
    }
    if let Some(all) = decorations {
        let raw = all.finish();
        let read = Decorations::read(raw.clone())?;
        for (name, zone, matrix, keys, size) in &expected_prints {
            read.check_print(*name, *zone, matrix, *keys, *size).with_context(|| format!("checking print {name:08x}"))?;
        }
        write(&format!("{}/{}", presets::ARCHIVE, decor::FILE), &raw)?;
    }
    for (path, picture) in &pictures {
        write(path, picture)?;
    }
    Ok(json!({ "files": files, "people": people, "colours": made.len() - prints, "prints": prints, "indexItems": index_items }))
}

/// Every file changed, written and read again: the rest has to be what it was.
pub fn check(game: &Path, work: &Path, names: Option<PathBuf>) -> Result<Value> {
    const NEW: u32 = 0x1234_5678;
    let wear = Wear::open(game, work, names.clone())?;
    let test = |f: &File| -> Result<()> {
        let kit = wear.kit(f)?;
        let (items, sets) = (kit.items()?, kit.outfits()?);
        let is_item = |id: u32| items.iter().any(|i| i.id == id);
        let (Some(last), Some(set)) = (items.last(), sets.iter().find(|s| s.links.iter().any(|l| is_item(l.0)))) else { return Ok(()) };
        let link = *set.links.iter().find(|l| is_item(l.0)).unwrap();
        let mut new = kit.clone();
        new.take(&kit, last.id, Some(NEW))?;
        new.set_colour(NEW, 0xFF10_2030)?;
        new.set_tag(NEW, decor::TAG, &[0x1111_1111, 0x2222_2222])?;
        new.relink(set.id, link.0, Some((NEW, link.1)))?;
        let (bytes, virt) = new.finish()?;
        let back = Kit::read(bytes, virt)?;
        let (i2, s2) = (back.items()?, back.outfits()?);
        ensure!(i2.len() == items.len() + 1 && s2.len() == sets.len(), "another number of things");
        for (a, b) in items.iter().zip(&i2) {
            let states = a.states.len() == b.states.len() && a.states.iter().zip(&b.states).all(|(x, y)| x.model == y.model && x.picture == y.picture && x.colour == y.colour);
            ensure!(a.id == b.id && a.tags == b.tags && states, "item {:08x} changed", a.id);
        }
        let n = i2.last().unwrap();
        let mut tags = last.tags.clone();
        tags.insert(decor::TAG, vec![0x1111_1111, 0x2222_2222]);
        ensure!(n.tags == tags && n.states.len() == last.states.len() && n.states.iter().all(|s| s.colour == 0xFF10_2030), "the copy isn't one");
        ensure!(s2.iter().find(|s| s.id == set.id).unwrap().links.contains(&(NEW, link.1)), "the link isn't set");
        Ok(())
    };
    let bad: Vec<String> = wear.files.par_iter().filter_map(|f| test(f).err().map(|e| format!("{}: {e:#}", f.name))).collect();

    // the index: read and written it is the same file; the outfits of the characters' files are in it as they are;
    // an item added to it is there, worn
    let stock = toc::read(&wear.reader, &game.join(CHARACTER_PARTS), INDEX)?;
    let index = Kit::read_psin(stock.clone())?;
    let again = index.clone().finish_psin()?;
    let differ = again.iter().zip(&stock).position(|(a, b)| a != b).unwrap_or(again.len().min(stock.len()));
    ensure!(again == stock, "the index changes by being read: {} bytes, not {}; from {differ:#x} on", again.len(), stock.len());
    let sets: HashMap<u32, Vec<(u32, u32)>> = index.outfits()?.into_iter().map(|o| (o.id, o.links)).collect();
    let compared: Vec<(usize, usize, usize)> = wear
        .files
        .par_iter()
        .filter_map(|f| {
            let outfits = wear.kit(f).ok()?.outfits().ok()?;
            let missing = outfits.iter().filter(|o| !sets.contains_key(&o.id)).count();
            let other = outfits.iter().filter(|o| sets.get(&o.id).is_some_and(|l| *l != o.links)).count();
            Some((outfits.len(), missing, other))
        })
        .collect();
    let (items, outfits) = (index.items()?, index.outfits()?);
    let set = outfits.iter().find(|o| o.links.iter().any(|l| items.iter().any(|i| i.id == l.0))).context("the index has no outfit")?;
    let link = *set.links.iter().find(|l| items.iter().any(|i| i.id == l.0)).unwrap();
    let mut new = index.clone();
    let from = wear.kit(&wear.files[0])?;
    let theirs = from.items()?.last().context("no items")?.id;
    new.take(&from, theirs, Some(NEW))?;
    new.set_colour(NEW, 0xFF10_2030)?;
    new.relink(set.id, link.0, Some((NEW, link.1)))?;
    let back = Kit::read_psin(new.finish_psin()?)?;
    let (i2, s2) = (back.items()?, back.outfits()?);
    ensure!(i2.len() == items.len() + 1 && s2.len() == outfits.len(), "the index: another number of things");
    let after: HashMap<u32, &kit::Item> = i2.iter().map(|i| (i.id, i)).collect();
    ensure!(items.iter().all(|a| after.get(&a.id).is_some_and(|b| a.tags == b.tags && a.states.len() == b.states.len())), "the index: an item changed");
    ensure!(after.get(&NEW).is_some_and(|n| n.states.iter().all(|s| s.colour == 0xFF10_2030)), "the index: the copy isn't one");
    ensure!(s2.iter().find(|s| s.id == set.id).unwrap().links.contains(&(NEW, link.1)), "the index: the link isn't set");
    let sum = |k: usize| compared.iter().map(|c| [c.0, c.1, c.2][k]).sum::<usize>();
    let index = json!({ "items": items.len(), "outfits": outfits.len(), "kitOutfits": sum(0), "notInIndex": sum(1), "otherInIndex": sum(2) });
    Ok(json!({ "files": wear.files.len(), "bad": bad, "index": index, "presets": presets::check(game, names)? }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mask of one's own shows the face, in who wears it alone: the game's stays as it is (VCS_GAME, VCS_WORK, VCS_NAMES).
    #[test]
    #[ignore = "needs the game"]
    fn a_copy_of_a_mask_shows_the_face() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let wear = Wear::open(&game, &work, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let (from, theirs) = (wear.kit(wear.file("ie_armcr_m_00").unwrap()).unwrap(), 0xb16c_4586);
        for psin in [false, true] {
            let mut kit = if psin { wear.index().unwrap() } else { wear.kit(wear.file("player_story000_01").unwrap()).unwrap() };
            let before = kit.items().unwrap().len();
            let started = std::time::Instant::now();
            kit.take(&from, theirs, Some(0x1234_5678)).unwrap();
            kit.hide(0x1234_5678, &[(kit::HEAD_LAYER, [0; 32])]).unwrap();
            let kit = if psin { Kit::read_psin(kit.finish_psin().unwrap()).unwrap() } else { let (d, v) = kit.finish().unwrap(); Kit::read(d, v).unwrap() };
            let items: HashMap<u32, _> = kit.items().unwrap().into_iter().map(|i| (i.id, i)).collect();
            let head = |id: u32| chain(&items, id).iter().flat_map(|i| &i.states).flat_map(|s| s.hides.clone()).filter(|h| h.0 == kit::HEAD_LAYER).map(|h| h.1.iter().map(|b| b.count_ones()).sum::<u32>()).collect::<Vec<_>>();
            let rest = |id: u32| chain(&items, id).iter().flat_map(|i| &i.states).flat_map(|s| s.hides.clone()).filter(|h| h.0 != kit::HEAD_LAYER).collect::<Vec<_>>();
            println!("index {psin}: {before} items, now {}; ours hides {:?}; {:.1} s", items.len(), head(0x1234_5678), started.elapsed().as_secs_f32());
            assert!(!head(0x1234_5678).is_empty() && head(0x1234_5678).iter().all(|n| *n == 0));
            assert_eq!(look(&chain(&items, 0x1234_5678), 0x44e2_1c90).model, look(&chain(&from.items().unwrap().into_iter().map(|i| (i.id, i)).collect(), theirs), 0x44e2_1c90).model);
            assert!(!rest(0x1234_5678).is_empty());
            // the one it is copied from: here only where someone wears it
            if items.contains_key(&0x6e69_ebeb) { assert!(head(0x6e69_ebeb).iter().all(|n| *n == 38)); }
        }
    }

    /// Which regions the game's garments hide of who wears them (item field `35ff19d7`), as lines of JSON. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn what_garments_hide() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let wear = Wear::open(&game, &work, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let people = People::open(&game, &work).unwrap();
        let models = people.models();
        for file in wear.files.iter() {
            let Some(entry) = people.index.entries.iter().find(|e| e.off == file.at) else { continue };
            let Ok(resource) = Resource::load_meta(&people.archive.path, entry) else { continue };
            let Some(meta) = Meta::parse(&resource) else { continue };
            let f = sixng_core::meta7a::field_name;
            let items: HashMap<u64, Value> = meta.objects(0xf795_e8ba).into_iter().filter_map(|o| meta.object(0xf795_e8ba, o, 0)).filter_map(|v| Some((v[f(0x6512_1749)].as_u64()?, v))).collect();
            for it in items.values() {
                let id = |h: u32| it[f(h)].as_u64().unwrap_or(0);
                let states: Vec<Value> = it[f(0xebac_f18c)].as_array().into_iter().flatten().map(|s| {
                    let model = s[f(0xe7cb_9e1b)][f(0x41ac_f8eb)].as_str().and_then(|g| u64::from_str_radix(g, 16).ok()).and_then(|g| models.get(&g)).map(|m| m.0.clone());
                    json!([s["StateName"], model, s["KitLayer"], s[f(0x35ff_19d7)], s[f(0x3b76_01de)], s[f(0x7e43_b9a9)]])
                }).collect();
                println!("{}", json!({ "kit": file.name, "id": id(0x6512_1749), "parent": id(0x080e_ec39), "rest": it[f(0x9a28_9423)], "states": states }));
            }
        }
    }
}
