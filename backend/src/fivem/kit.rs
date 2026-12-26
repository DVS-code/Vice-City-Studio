//! GTA V tuning kits: the parts a pack's `carcols.meta` sells for a car, each a `.yft` of its own beside the car's, as upgrades of
//! the converted car (`Tag::Upgrade`), which the app puts into the shop's slots as it does Forza's.
//!
//! A kit's part has its model's name, its kind (`VMT_BUMPER_F`), the car's bone it hangs on, which its meshes are measured from, more
//! models that come with it, and the bones of the car that go for it. A car's kits are named in `carvariations.meta`.

use super::*;

/// The most parts of a kit that are read, and the most triangles of one: an option of the game has fewer.
const MOST_PARTS: usize = 60;
pub(super) const MOST_TRIANGLES: usize = 60_000;

pub(super) struct Part {
    pub models: Vec<String>,
    pub label: String,
    /// the kind of part it is, as `forza_parts` names them
    pub kind: &'static str,
    /// the shop's slot, or none like it
    pub slot: Option<&'static str>,
    pub bone: String,
    /// the bones of the car whose pieces go for it
    pub hides: Vec<String>,
}

/// The kind and the slot of a part of a tuning kit. None: nothing to see on a car (engines, horns, suspensions) or nothing of it here.
fn kind_of(vmt: &str) -> Option<(&'static str, Option<&'static str>)> {
    Some(match vmt.trim().strip_prefix("VMT_")? {
        "BUMPER_F" => ("bumper_f", Some("bumper_f")),
        "BUMPER_R" => ("bumper_r", Some("bumper_r")),
        "BONNET" => ("bonnet", Some("bonnet")),
        "SPOILER" => ("spoiler", Some("spoiler")),
        "SKIRT" => ("skirts", Some("skirt_splitter")),
        "EXHAUST" => ("exhaust", Some("exhaust")),
        "CHASSIS" => ("rollcage", Some("interior_rollcage")),
        "ROOF" => ("roof", Some("roof")),
        "WING_L" => ("other", Some("wing_l")),
        "WING_R" => ("other", Some("wing_r")),
        "GRILL" | "CHASSIS2" | "CHASSIS3" | "CHASSIS4" | "CHASSIS5" | "TRUNK" | "ENGINEBAY1" | "ENGINEBAY2" | "ENGINEBAY3" | "PLTHOLDER" | "PLTVANITY" | "DOOR_L" | "DOOR_R" => ("other", None),
        "INTERIOR1" | "INTERIOR2" | "INTERIOR3" | "INTERIOR4" | "INTERIOR5" | "SEATS" | "STEERING" | "KNOB" | "PLAQUE" | "ICE" => ("interior", None),
        _ => return None,
    })
}

/// What stands between `<name>` and its end, each time.
fn all<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    text.split(&open).skip(1).filter_map(|t| t.split_once(&close).map(|t| t.0)).collect()
}

fn one(text: &str, name: &str) -> String {
    all(text, name).first().map_or(String::new(), |t| t.trim().to_owned())
}

/// The metas of a pack near its models: up to the folder with its manifest.
pub(super) fn metas(folder: &Path, starts: &str) -> Vec<String> {
    first_metas(folder, starts, |of| (!of.is_empty()).then_some(of)).unwrap_or_default()
}

/// What `take` makes of the metas in `folder` or, while it makes nothing, in those above, up to the one with the pack's manifest.
pub(super) fn first_metas<T>(folder: &Path, starts: &str, take: impl Fn(Vec<String>) -> Option<T>) -> Option<T> {
    // a pack can have thousands of models in one folder; without a manifest it can lie among all of somebody's files
    let (mut folders_left, mut files_left) = (400, 20_000);
    let mut below: Option<&Path> = None;
    for up in folder.ancestors().take(3) {
        let mut out = Vec::new();
        let mut folders = vec![(up.to_owned(), 0)];
        while let Some((f, deep)) = folders.pop() {
            folders_left -= 1;
            for e in std::fs::read_dir(&f).into_iter().flatten().flatten() {
                files_left -= 1;
                if folders_left < 0 || files_left < 0 {
                    return take(out);
                }
                let n = e.file_name().to_string_lossy().to_lowercase();
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    if deep < 2 && below != Some(e.path().as_path()) {
                        folders.push((e.path(), deep + 1));
                    }
                } else if n.starts_with(starts) && n.ends_with(".meta") && e.metadata().is_ok_and(|m| m.len() < 8 << 20) {
                    out.extend(std::fs::read(e.path()).ok().map(|t| String::from_utf8_lossy(&t).into_owned()));
                }
            }
        }
        // a pack has its manifest at the top: other cars' files are above it
        let made = take(out);
        if made.is_some() || ["fxmanifest.lua", "__resource.lua"].iter().any(|m| up.join(m).is_file()) {
            return made;
        }
        below = Some(up);
    }
    None
}

/// The parts for the car `name`: of the kits its variations name; `there` says whether a model is in the pack.
pub(super) fn parts(variations: &[String], carcols: &[String], name: &str, there: impl Fn(&str) -> bool) -> Vec<Part> {
    let mine = |v: &String| {
        let car = v.split("<modelName>").skip(1).find(|c| c.split('<').next().is_some_and(|n| n.trim().eq_ignore_ascii_case(name)))?;
        let kits = all(car, "kits").first().map(|k| all(k, "Item").iter().map(|k| k.trim().to_lowercase()).collect::<Vec<_>>())?;
        Some(kits)
    };
    let kits: Vec<String> = variations.iter().filter_map(mine).flatten().collect();
    let mut out: Vec<Part> = Vec::new();
    for text in carcols {
        // a kit runs from its name to the next one's
        for kit in text.split("<kitName>").skip(1) {
            if !kits.contains(&kit.split('<').next().unwrap_or("").trim().to_lowercase()) {
                continue;
            }
            let Some(list) = all(kit, "visibleMods").first().copied() else { continue };
            for m in list.split("<modelName>").skip(1) {
                let model = m.split('<').next().unwrap_or("").trim().to_lowercase();
                let Some((kind, slot)) = kind_of(&one(m, "type")) else { continue };
                let items = |n: &str| all(m, n).first().map(|l| all(l, "Item").iter().map(|i| i.trim().to_lowercase()).filter(|i| !i.is_empty()).collect::<Vec<_>>()).unwrap_or_default();
                let models: Vec<String> = std::iter::once(model.clone()).chain(items("linkedModels")).filter(|m| there(m)).collect();
                if models.is_empty() || out.len() >= MOST_PARTS {
                    continue;
                }
                // most packs give a key of their text file, which says nothing here
                let label = Some(one(m, "modShopLabel")).filter(|l| l.contains(' ')).unwrap_or_else(|| model.strip_prefix(&format!("{name}_")).unwrap_or(&model).replace('_', " "));
                out.push(Part { models, label, kind, slot, bone: one(m, "bone").to_lowercase(), hides: items("turnOffBones") });
            }
        }
    }
    out
}

/// The bone of `hides` that `bone` is on or hangs from.
pub(super) fn hidden_with(bones: &[Bone], bone: usize, hides: &[String]) -> Option<String> {
    std::iter::successors(Some(bone), |&b| bones.get(b)?.parent).take(bones.len()).filter_map(|b| bones.get(b)).find(|b| hides.contains(&b.name)).map(|b| b.name.clone())
}

/// A part's meshes, on the bone it hangs on (their places are measured from it), and their materials after those there are.
pub(super) fn chunks_of(folder: &Path, p: &Part, bones: &[Bone], shaders: &mut Vec<Shader>) -> Result<Vec<Chunk>> {
    let on = bones.iter().position(|b| b.name == p.bone).or_else(|| bones.iter().position(|b| b.name == "bodyshell")).unwrap_or(0);
    let place = bones.get(on).map_or(IDENTITY, |b| b.world);
    let mut out = Vec::new();
    for model in &p.models {
        let r = Res::read(&folder.join(format!("{model}.yft")), 162, false)?;
        let drawable = r.ptr(BASE + 0x30)?;
        ensure!(drawable != 0, "there is no model in {model}.yft");
        let its = r.ptr(drawable + 0x18).ok().filter(|s| *s != 0).and_then(|s| skeleton(&r, s).ok()).unwrap_or_default();
        let from = shaders.len();
        shaders.extend(super::shaders(&r, r.ptr(drawable + 0x10)?)?);
        out.extend(chunks(&r, drawable, &its)?.into_iter().map(|mut c| {
            c.shader += from;
            c.bone = on;
            c.moved(&place)
        }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VARIATIONS: &str = "<Item><modelName>supra</modelName><colors><Item><indices content=\"char_array\">1 2</indices></Item></colors><kits><Item>101_supra_modkit</Item></kits></Item><Item><modelName>other</modelName><kits><Item>9_other_modkit</Item></kits></Item>";
    const CARCOLS: &str = "<Kits><Item><kitName>9_other_modkit</kitName><visibleMods><Item><modelName>other_bumf_1</modelName><type>VMT_BUMPER_F</type></Item></visibleMods></Item>\
        <Item><kitName>101_supra_modkit</kitName><id value=\"101\" /><visibleMods>\
        <Item><modelName>supra_bumf_1</modelName><modShopLabel>SUP_BF1</modShopLabel><linkedModels><Item>supra_bumf_1b</Item><Item>supra_gone</Item></linkedModels><turnOffBones><Item>bumper_f</Item><Item>misc_a</Item></turnOffBones><type>VMT_BUMPER_F</type><bone>chassis</bone></Item>\
        <Item><modelName>supra_wing</modelName><modShopLabel>Big wing</modShopLabel><linkedModels /><turnOffBones /><type>VMT_SPOILER</type><bone>boot</bone></Item>\
        <Item><modelName>supra_horn</modelName><type>VMT_HORN</type></Item><Item><modelName>supra_gone</modelName><type>VMT_SKIRT</type></Item></visibleMods></Item></Kits>";

    /// However many models are beside it, and the pack's own before what is above it.
    #[test]
    fn metas_are_found_in_a_large_pack() {
        let dir = std::env::temp_dir().join(format!("vcs-metas-{}", std::process::id()));
        let (stream, data) = (dir.join("pack").join("stream"), dir.join("pack").join("data"));
        std::fs::create_dir_all(&stream).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        (0..900).for_each(|i| std::fs::write(stream.join(format!("car{i}.yft")), "").unwrap());
        std::fs::write(data.join("carcols.meta"), "own").unwrap();
        std::fs::write(dir.join("carcols.meta"), "above").unwrap();
        let found = metas(&stream, "carcols");
        let further = first_metas(&stream, "carcols", |of| of.contains(&"above".to_owned()).then_some(()));
        std::fs::write(dir.join("pack").join("fxmanifest.lua"), "").unwrap();
        let ends = first_metas(&stream, "carcols", |of| of.contains(&"above".to_owned()).then_some(()));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((found, further, ends), (vec!["own".to_owned()], Some(()), None));
    }

    #[test]
    fn a_cars_kit_is_read() {
        let list = parts(&[VARIATIONS.into()], &[CARCOLS.into()], "supra", |m| m != "supra_gone");
        let told: Vec<_> = list.iter().map(|p| (p.label.as_str(), p.kind, p.slot, p.bone.as_str(), p.models.len(), p.hides.len())).collect();
        assert_eq!(told, [("bumf 1", "bumper_f", Some("bumper_f"), "chassis", 2, 2), ("Big wing", "spoiler", Some("spoiler"), "boot", 1, 0)]);
        assert!(parts(&[VARIATIONS.into()], &[CARCOLS.into()], "nobody", |_| true).is_empty());
    }

    #[test]
    fn what_hangs_on_a_hidden_bone_goes_too() {
        let b = |name: &str, parent| Bone { name: name.into(), parent, tag: 0, world: IDENTITY };
        let bones = [b("chassis", None), b("bumper_f", Some(0)), b("misc_a", Some(1)), b("boot", Some(0))];
        let hides = ["bumper_f".to_owned()];
        assert_eq!([0, 1, 2, 3].map(|i| hidden_with(&bones, i, &hides).is_some()), [false, true, true, false]);
    }
}
