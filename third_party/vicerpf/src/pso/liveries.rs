//! The liveries the tuning shops sell for one vehicle (`vicerpf liveries`), for Vice City Studio: a part of the vehicle's names a
//! look (its own file, vehicleinfostr.zmt), and the look names its pictures.

use super::cars::File;
use super::Doc;
use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use vicerpf_core::hash::joaat;

const ALL: u32 = 0xB411_FA7E;
const PART: u32 = 0x0CAE_F606;
/// What a livery's part puts on, and the look it names.
const ON: u32 = 0x44CC_9D8C;
const ON_LOOK: u32 = 0x5EB5_E655;
/// The slots of liveries: pictures over the whole car, and designs in colours of the buyer's choice.
pub const SLOTS: [(u32, &str); 2] = [(0x805D_8F10, "picture"), (0x4626_8FEE, "design")];
pub const LOOK: u32 = 0xB071_76AB;
/// A look's textures: two kinds of mask (which design is where, and with red at 1 the picture) and the picture in full colour.
const MASKS: [u32; 2] = [0x4363_C5D0, 0x8AA8_268C];
const PICTURE: u32 = 0x5985_B36D;
/// What else decides how a look's picture shows: which designs are the car's own paint, which take the picture, which are blended or
/// of three tones, and the finish.
const REST: [u32; 7] = [0x3B97_F9DA, 0x0CA3_D8DD, 0x825B_DF52, 0x75C3_4D79, 0xC897_2740, 0xD23A_BE1A, 0xAF45_AAEB];
/// Of a part: the shop's item, and which shops have it.
const ITEM: u32 = 0x73B5_9518;
const SHOPS: u32 = 0x5F64_8F4F;
/// The item database's list of what each item's texts are, the kind that is its name, and the texts' keys.
const TEXTS: u32 = 0x50B2_97C8;
const TEXTS_OF: u32 = 0x063F_A3F2;
const TEXT: u32 = 0xC9B8_217D;
const TEXT_KEYS: u32 = 0x3342_9E55;
const NAME: u32 = 0x7318_6832;

/// `info` and `looks`: the vehicle's vehicleinfo.zmt and vehicleinfostr.zmt; `items`: the item databases (the decoded bytes and the
/// size of the virtual block); `texts`: the texts by their keys.
pub fn dump(info: (&[u8], u64), looks: (&[u8], u64), items: &[(Vec<u8>, u64)], texts: &HashMap<u32, String>) -> Result<Value> {
    let name = joaat("name");
    let doc = Doc::parse(info.0, info.1)?.context("vehicleinfo.zmt is not of the kind read here")?;
    let f = File::open(&doc)?;
    let (mut on, mut parts) = (HashMap::<u32, u32>::new(), Vec::new());
    for s in f.list(f.root, ALL) {
        let Some(n) = f.hash(s, name) else { continue };
        if s.0 == ON {
            on.insert(n, f.hash(s, ON_LOOK).unwrap_or(0));
        } else if s.0 == PART {
            if let Some((_, kind)) = f.hash(s, joaat("slot")).and_then(|of| SLOTS.iter().find(|x| x.0 == of)) {
                parts.push((n, *kind, f.hash(s, ITEM).unwrap_or(0), f.wide(s, SHOPS).unwrap_or(0), f.hashes_of(s, 0x61E1_E572)));
            }
        }
    }
    let names = names(items, texts)?;
    let doc = Doc::parse(looks.0, looks.1)?.context("vehicleinfostr.zmt is not of the kind read here")?;
    let f = File::open(&doc)?;
    let looks: HashMap<u32, (u32, usize)> = f.list(f.root, ALL).into_iter().filter(|s| s.0 == LOOK).filter_map(|s| Some((f.hash(s, name)?, s))).collect();
    let out: Vec<Value> = parts
        .iter()
        .filter_map(|(part, kind, item, shops, puts)| {
            let look = puts.iter().find_map(|o| on.get(o).filter(|l| looks.contains_key(l)))?;
            let of = |m: u32| f.wide(looks[look], m).map(|h| format!("{h:016x}"));
            // as a mod's `.vcsadd` names the values it changes
            let was: serde_json::Map<String, Value> = MASKS.iter().chain([&PICTURE]).chain(&REST).map(|m| (format!("{m:08X}"), f.text(looks[look], *m).into())).collect();
            Some(json!({ "part": format!("{part:08X}"), "look": format!("{look:08X}"), "kind": kind, "name": names.get(item), "sold": *shops != 0,
                "masks": [of(MASKS[0])?, of(MASKS[1])?], "picture": of(PICTURE)?, "was": was }))
        })
        .collect();
    Ok(json!({ "liveries": out }))
}

/// What the shops call their items.
fn names(items: &[(Vec<u8>, u64)], texts: &HashMap<u32, String>) -> Result<HashMap<u32, String>> {
    let mut out = HashMap::new();
    for (d, virt) in items {
        let doc = Doc::parse(d, *virt)?.context("an item database is not of the kind read here")?;
        let f = File::open(&doc)?;
        for of in f.list(f.root, TEXTS) {
            let Some(s) = f.inner(of, TEXTS_OF) else { continue };
            let Some(item) = f.wide(s, joaat("key")) else { continue };
            // its name, else another text that only is there for some
            let mut all: Vec<(bool, String)> = f.list(s, TEXT).into_iter()
                .filter_map(|t| Some((f.wide(t, joaat("type"))? as u32 != NAME, f.far_hashes(t, TEXT_KEYS).iter().find_map(|k| texts.get(k)).cloned()?)))
                .collect();
            all.sort_by_key(|t| t.0);
            if let Some((_, text)) = all.into_iter().next() {
                out.entry(item as u32).or_insert(text);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// VICERPF_GAME_DIR=... cargo test --release shop_liveries -- --ignored
    #[test]
    #[ignore = "reads the game: VICERPF_GAME_DIR"]
    fn the_elegys_shop_liveries_have_their_names_and_pictures() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let out = std::env::temp_dir().join(format!("vicerpf-liveries-{}.json", std::process::id()));
        crate::liveries(&ctx, &dir, "elegy", &out).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&out).unwrap()).unwrap();
        std::fs::remove_file(&out).unwrap();
        let all = v["liveries"].as_array().unwrap();
        let of = |look: &str| all.iter().find(|l| l["look"] == look).unwrap();
        let (picture, design) = (of("A70837BA"), of("425EA015"));
        assert_eq!((picture["name"].as_str(), picture["kind"].as_str(), picture["sold"].as_bool()), (Some("Pixel Overdose"), Some("picture"), Some(true)));
        assert_eq!((design["name"].as_str(), design["kind"].as_str()), (Some("CSI Anime Special Edition 2"), Some("design")));
        // a design of stripes has no picture; what a shop sells has a name
        assert_eq!(of("85DF18F6")["picture"], "0000000000000000");
        assert!(design["picture"] != "0000000000000000" && all.iter().all(|l| !l["sold"].as_bool().unwrap() || l["name"].is_string()));
    }
}
