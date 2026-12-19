//! A character's face skins (item 18, skin textures and face tattoos): which store texture the game paints each of
//! its heads with, so that a picture can be put in its place.
//!
//! Head drawables bind no textures. A material preset of packs.rpf names the heads it is for and the face's colour
//! texture (albedo) and normal map, which are pictures of the loose `data/ttdb/**/*.ttpf` stores (sixng `headskin`).
//! A head that no preset names is `auto`: the app shows it with a face of the same kind, but what the game paints it
//! with is not known, so changing that picture would change someone else's face.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use anyhow::{Result, anyhow};
use openvi_formats as ovf;
use serde_json::{Value, json};
use sixng_core::export::Workspace;
use sixng_core::meta7a::joaat;
use sixng_core::{headskin, texture, ttpf};

/// The faces of `name`'s heads, the default head first.
pub fn faces(game: &Path, work: &Path, name: &str) -> Result<Value> {
    // sets sixng's work folder, where the head table is kept
    let _ = Workspace::new(game, work);
    let mut parts = ovf::characters::character_parts(game, work, name)?.parts;
    parts.retain(|p| headskin::is_head(&p.name));
    parts.sort_by_key(|p| !p.default);
    let skins = headskin::get(game).map_err(|e| anyhow!("the faces' table: {e}"))?;
    let stores = ttpf::global(game);
    // the names of heads, by joaat, for those that share a face
    let index = ovf::index_cache::load(&work.join("index"), ovf::characters::CHARACTER_PARTS)?;
    let names: HashMap<u32, &str> = index.entries.iter().filter_map(|e| e.name.as_deref()).filter(|n| headskin::is_head(n)).map(|n| (joaat(&n.to_ascii_lowercase()), n)).collect();
    let mut heads = Vec::new();
    for part in &parts {
        let Some(choice) = skins.choose(&part.name, 0, |h| stores.get(h).is_some()) else {
            heads.push(json!({ "part": part.name, "default": part.default, "linked": false, "note": "no face texture found" }));
            continue;
        };
        let picture = |hash: u64| -> Value {
            let Some((store, tex)) = stores.get(hash) else { return Value::Null };
            let path = store.path.strip_prefix(game).unwrap_or(&store.path).to_string_lossy().replace('\\', "/");
            json!({
                "name": format!("{hash:016x}"),
                "store": path,
                "width": tex.width,
                "height": tex.height,
                "format": texture::dxgi_name(tex.dxgi_format),
                "mips": tex.mips(),
                "slices": tex.slices(),
            })
        };
        let linked = choice.source == "linked";
        // every head a preset gives this face: what a change of it changes
        let shared: BTreeSet<String> = skins
            .by_head
            .iter()
            .filter(|(_, list)| list.iter().any(|s| s.albedo == choice.skin.albedo))
            .map(|(head, _)| names.get(head).map_or_else(|| format!("0x{head:08x}"), |n| n.to_string()))
            .collect();
        heads.push(json!({
            "part": part.name,
            "default": part.default,
            "linked": linked,
            "albedo": picture(choice.skin.albedo),
            "normal": if choice.skin.normal == 0 { Value::Null } else { picture(choice.skin.normal) },
            "sharedBy": if linked { shared.into_iter().collect::<Vec<_>>() } else { Vec::new() },
            "note": if linked { Value::Null } else { json!(format!("no preset of the game names this head; shown with a face of the {} group", choice.group)) },
        }));
    }
    Ok(json!({ "character": name, "heads": heads }))
}
