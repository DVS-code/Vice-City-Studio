//! The window stickers the vehicles' shops offer (`vicerpf stickers`), for Vice City Studio: the groups of them each vehicle has, the
//! sticker of each part with its picture and colours, and where on the glass it is.

use super::cars::File;
use super::Doc;
use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use vicerpf_core::hash::joaat;

const ALL: u32 = 0xB411_FA7E;
const RECIPE: u32 = 0x5101_9114;
const KIT: u32 = 0x7881_4510;
/// What many kits have, under one name.
const COLLECTION: u32 = 0x02EB_C22C;
/// A kit's list of the groups of parts its shop offers, the lists of stickers among them: all 964 of the game's are in these, none in
/// `381BAF1B` beside it, which names single parts. A list put there is not in the shop (the owner's GT-R, 2026-12-21).
const GROUPS: u32 = 0xAB8E_6E7D;
/// A kit's sets of mods: collections, each with groups of its own.
const SETS: u32 = 0xAEB6_536D;
const GROUP: u32 = 0x6336_8D27;
const PART: u32 = 0x0CAE_F606;
const PLACE: u32 = 0x86CD_F3DF;
const STICKER: u32 = 0xED9C_F5DF;
/// The slots of stickers on glass: the windscreen, its sunstrip, the rear window, small ones on that, the side windows.
const SLOTS: [(u32, &str); 5] = [(0xAE62_93FD, "windscreen"), (0x6AE7_2F96, "sunstrip"), (0x574A_C2CD, "rear"), (0x12E6_7559, "small"), (0xB341_236F, "sides")];

fn hex(h: u32) -> String {
    format!("{h:08X}")
}

fn hexes(h: impl IntoIterator<Item = u32>) -> Vec<String> {
    h.into_iter().map(hex).collect()
}

/// `lights`, `common` and `layouts`: lights_and_vehicleinfo.zmt, common_vehicle.zmt and sticker_layout_presets.zmt (the decoded
/// bytes and the size of the virtual block). Only what the vehicles share counts: a vehicle's own stickers are in no shop.
pub fn dump(lights: (&[u8], u64), common: (&[u8], u64), layouts: (&[u8], u64)) -> Result<Value> {
    let parse = |d: (&'static str, (&[u8], u64))| -> Result<()> { Doc::parse(d.1.0, d.1.1)?.with_context(|| format!("{} is not of the kind read here", d.0)).map(|_| ()) };
    parse(("lights_and_vehicleinfo.zmt", lights))?;
    parse(("common_vehicle.zmt", common))?;
    parse(("sticker_layout_presets.zmt", layouts))?;
    let docs = [Doc::parse(lights.0, lights.1)?.unwrap(), Doc::parse(common.0, common.1)?.unwrap(), Doc::parse(layouts.0, layouts.1)?.unwrap()];
    let files = [File::open(&docs[0])?, File::open(&docs[1])?];
    let (name, slot) = (joaat("name"), joaat("slot"));
    let mut kits = BTreeMap::<u32, BTreeSet<u32>>::new();
    // what a kit or a collection names; a group's parts; of a part on glass, the slot and what it puts on
    let (mut holds, mut groups, mut parts) = (HashMap::<u32, Vec<u32>>::new(), HashMap::<u32, Vec<u32>>::new(), HashMap::<u32, (&str, Vec<u32>)>::new());
    let (mut places, mut stickers) = (HashMap::<u32, [u32; 3]>::new(), HashMap::<u32, (u32, usize)>::new());
    // a kit's list as it stands, to add to (kits are all in the file of the vehicles)
    let mut offers = HashMap::<u32, Vec<u32>>::new();
    for (k, f) in files.iter().enumerate() {
        for s in f.list(f.root, ALL) {
            let Some(n) = f.hash(s, name) else { continue };
            match s.0 {
                RECIPE if k == 0 => {
                    if let Some(kit) = f.hash(s, 0x7204_A391).filter(|h| *h != 0) {
                        kits.entry(f.hash(s, 0xFB1F_80FF).unwrap_or(0)).or_default().insert(kit);
                    }
                }
                KIT | COLLECTION => {
                    // only what the shop reads: a group named in another list of the kit is not in it
                    holds.entry(n).or_insert_with(|| [GROUPS, SETS].into_iter().flat_map(|l| f.hashes_of(s, l)).collect());
                    if s.0 == KIT && k == 0 {
                        offers.entry(n).or_insert_with(|| f.hashes_of(s, GROUPS));
                    }
                }
                GROUP if k == 1 => {
                    groups.entry(n).or_insert_with(|| f.hashes_of(s, 0xBF34_0AAB));
                }
                PART if k == 1 => {
                    let of = f.hash(s, slot).unwrap_or(0);
                    if let Some((_, window)) = SLOTS.iter().find(|w| w.0 == of) {
                        parts.entry(n).or_insert_with(|| (window, f.hashes_of(s, 0x61E1_E572)));
                    }
                }
                PLACE if k == 1 => {
                    places.entry(n).or_insert_with(|| [0xB13F_2C2F, 0x2F19_C989, 0x22C1_0B34].map(|m| f.hash(s, m).unwrap_or(0)));
                }
                STICKER if k == 1 => {
                    stickers.entry(n).or_insert(s);
                }
                _ => {}
            }
        }
    }
    let f = &files[1];
    let sticker = |n: u32| -> Option<Value> {
        let s = *stickers.get(&n)?;
        let colours: Vec<u32> = [0x9DBB_D803, 0x9B5D_CD73, 0xB575_2AE0].into_iter().map(|c| f.hash(s, c).unwrap_or(0)).collect();
        Some(json!({ "picture": format!("{:016x}", f.wide(s, 0x3950_A760)?), "tint": f.text(s, 0x54EC_9205) == "true", "colours": colours }))
    };
    // a part's one sticker: the other things it puts on take away what is in the way of it
    let (mut out, mut used) = (Map::new(), BTreeMap::new());
    let mut shapes = BTreeSet::new();
    for (n, (window, on)) in parts.iter().collect::<BTreeMap<_, _>>() {
        let Some((at, p)) = on.iter().find_map(|o| Some((o, places.get(o)?))) else { continue };
        let Some(s) = sticker(p[2]) else { continue };
        used.insert(hex(p[2]), s);
        shapes.insert((p[0], p[1]));
        out.insert(hex(*n), json!({ "window": window, "on": hexes(on.iter().copied()), "place": hex(*at), "sticker": hex(p[2]), "layout": format!("{}/{}", hex(p[0]), hex(p[1])) }));
    }
    groups.retain(|_, g| g.iter().any(|p| out.contains_key(&hex(*p))));
    let mut offered = BTreeSet::new();
    let cars: Map<String, Value> = kits.iter()
        .filter_map(|(v, its)| {
            let mut of: Vec<u32> = Vec::new();
            let named = its.iter().filter_map(|k| holds.get(k)).flatten();
            for h in named.flat_map(|h| std::iter::once(h).chain(holds.get(h).into_iter().flatten())) {
                if groups.contains_key(h) && !of.contains(h) {
                    of.push(*h);
                    offered.insert(*h);
                }
            }
            (!of.is_empty()).then(|| (hex(*v), Value::from(hexes(of))))
        })
        .collect();
    let groups: BTreeMap<String, Vec<String>> = groups.into_iter().filter(|g| offered.contains(&g.0)).map(|(n, p)| (hex(n), hexes(p))).collect();
    // each vehicle's kits and what their lists hold: a mod puts a list of stickers more into them
    let kit_lists: Map<String, Value> = kits.iter()
        .map(|(v, its)| (hex(*v), Value::from(its.iter().filter_map(|k| Some(json!({ "kit": hex(*k), "offers": hexes(offers.get(k)?.iter().copied()) }))).collect::<Vec<_>>())))
        .collect();
    let shown: BTreeSet<&String> = groups.values().flatten().collect();
    out.retain(|n, _| shown.contains(n));
    let on: BTreeSet<String> = out.values().filter_map(|p| Some(p["sticker"].as_str()?.to_owned())).collect();
    used.retain(|n, _| on.contains(n));
    Ok(json!({ "cars": cars, "kits": kit_lists, "groups": groups, "parts": out, "stickers": used, "layouts": on_glass(&File::open(&docs[2])?, &shapes) }))
}

/// Where on the glass a sticker of each layout and shape is: in the glass's last UV set (stream 31), `at` is its middle and `size`
/// how far it reaches; `panes` are the numbers of the windows that show it (the first byte of the glass's stream 24).
fn on_glass(f: &File, wanted: &BTreeSet<(u32, u32)>) -> Map<String, Value> {
    let mut out = Map::new();
    for l in f.list(f.root, 0x3274_D53F) {
        let Some(layout) = f.hash(l, 0xACEC_22BE) else { continue };
        for s in f.list(l, 0xC19C_0DE4) {
            let Some(shape) = f.hash(s, 0xACEC_22BE).filter(|h| wanted.contains(&(layout, *h))) else { continue };
            let n = |m| f.text(s, m).parse::<f32>().unwrap_or(0.0);
            let (times, by) = ([n(0x9D2F_F2B1), n(0x8EED_562C)], [n(0x26BA_B388), n(0x79DD_59CC)]);
            if times.iter().any(|t| *t <= 0.0) {
                continue;
            }
            out.entry(format!("{}/{}", hex(layout), hex(shape))).or_insert_with(|| json!({
                "at": by.map(|b| 0.5 - b), "size": times.map(|t| 1.0 / t), "panes": f.numbers(s, 0x20B7_57B6),
            }));
        }
    }
    out
}
