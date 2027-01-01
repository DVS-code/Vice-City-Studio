//! The lights a car model has of its own: where each of its lamps shines from, which way and in what colour. They go
//! from a game's car into the converter as a glTF's own lights (KHR_lights_punctual), so that a model made in Blender
//! can bring its lights too.
//!
//! Forza's are in `Lights.bin` beside the car's scene: u32 0xDEADBEEF, u32 1, u32 count and the models they are on (u32
//! length, path, u16), u32 count and the lights, 76 bytes each: u32 the preset (crc32 of its lower-case name), u16 when it
//! is on (`kind_of`), u16 what it is (0 a glow, 1 a beam of the computer's cars, 2 a beam), u32 the model, then twice a
//! place (three floats, 0) and a turn (x, y, z, w) that takes +z to where it shines. `LightPresets.bin` has the presets:
//! "LDFB", u32 size, u32 3, u32 count, the hashes, then a block each: u32 its size, u32 fields, and the fields (u8 id, u8
//! size, the value), padded to four bytes. Field 0 is 1 for a beam, 2 a beam's colour and 17 a glow's. All 705 cars of Forza Horizon 6
//! read to the last byte (2026-12-19).

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use crate::car_convert::{IDENTITY, Mat4, apply, lamp_named, mul, normalize, to_game, to_gltf};

/// A lamp that shines. Its place and direction are in the converter's space: x right, +y front (or back: see `read`), z up.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shine {
    /// as the game's bones are called: headlight, highbeam, taillight, brakelight, indicator, marker, reversinglight,
    /// foglight, drlight, platelight; and what isn't a lamp but goes to a place of the car as they do: exhaust (where the
    /// fumes come out), plate (the middle of a number plate), overheat (where a broken engine smokes)
    pub kind: String,
    pub at: [f32; 3],
    pub to: [f32; 3],
    /// the brightest part is 1; None: the model doesn't say
    pub colour: Option<[f32; 3]>,
    /// how many lights of the model it stands for
    pub count: usize,
}

/// The brightest part of a colour made 1.
fn bright(c: [f32; 3]) -> [f32; 3] {
    let most = c.iter().cloned().fold(0.0, f32::max);
    if most > 0.0 { c.map(|v| (v / most).clamp(0.0, 1.0)) } else { [1.0; 3] }
}

fn amber(c: [f32; 3]) -> bool {
    c[0] > 0.8 && c[1] > 0.2 && c[1] < 0.75 && c[2] < 0.25
}

// ---- in a glTF ----

/// The glTF's nodes, lights and extension for `lights`: a spot light a lamp, named by its kind.
pub fn write(lights: &[Shine], nodes: &mut Vec<Value>) -> Option<Value> {
    if lights.is_empty() {
        return None;
    }
    let mut list = Vec::new();
    for l in lights {
        let (at, to) = (to_gltf(l.at), normalize(to_gltf(l.to)));
        let mut light = json!({ "name": format!("Light {}", l.kind), "type": "spot", "color": l.colour.unwrap_or([1.0; 3]), "spot": { "innerConeAngle": 0.4, "outerConeAngle": 0.9 } });
        light["extras"] = json!({ "lamp": l.kind, "coloured": l.colour.is_some(), "count": l.count });
        nodes.push(json!({ "name": format!("Light {}", l.kind), "translation": at, "rotation": from_back(to), "extensions": { "KHR_lights_punctual": { "light": list.len() } } }));
        list.push(light);
    }
    Some(json!({ "KHR_lights_punctual": { "lights": list } }))
}

/// The turn (x, y, z, w) that takes a glTF light's own way, -z, to `to`.
fn from_back(to: [f32; 3]) -> [f32; 4] {
    // half way between the two
    let q = [to[1], -to[0], 0.0, 1.0 - to[2]];
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n < 1e-4 { [0.0, 1.0, 0.0, 0.0] } else { q.map(|v| v / n) }
}

/// The lamps among a glTF's lights: those this app wrote, and others whose node or light is called like a lamp (a
/// scene's own lamps, "Key light" or "Sun", are not the car's). In the space `car_convert::read_gltf` reads the meshes to.
pub fn read(path: &Path) -> Result<Vec<Shine>> {
    let g = gltf::Gltf::from_slice(&std::fs::read(path).with_context(|| format!("reading {}", path.display()))?).context("reading the glTF")?;
    crate::gltf_files::check(&g.document)?;
    let Some(scene) = g.document.default_scene().or_else(|| g.document.scenes().next()) else { return Ok(Vec::new()) };
    let mut out = Vec::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, IDENTITY)).collect();
    while let Some((n, up)) = stack.pop() {
        let m = mul(&up, &n.transform().matrix());
        stack.extend(n.children().map(|c| (c, m)));
        let Some(light) = n.light() else { continue };
        if matches!(light.kind(), gltf::khr_lights_punctual::Kind::Directional) {
            continue;
        }
        let own: Option<Value> = light.extras().as_ref().and_then(|e| serde_json::from_str(e.get()).ok()).filter(|e: &Value| e["lamp"].is_string());
        let name = format!("{} {}", n.name().unwrap_or(""), light.name().unwrap_or(""));
        let kind = match &own {
            Some(e) => e["lamp"].as_str().unwrap().to_owned(),
            None => match named(&name) {
                Some(k) => k.to_owned(),
                None => continue,
            },
        };
        let (zero, ahead) = (apply(&m, [0.0; 3]), apply(&m, [0.0, 0.0, -1.0]));
        out.push(Shine {
            kind,
            at: to_game(zero),
            to: normalize(to_game(std::array::from_fn(|k| ahead[k] - zero[k]))),
            colour: own.as_ref().is_none_or(|e| e["coloured"] != json!(false)).then(|| bright(light.color())),
            count: own.as_ref().and_then(|e| e["count"].as_u64()).unwrap_or(1) as usize,
        });
    }
    Ok(out)
}

/// The kind of lamp a light's name tells of.
fn named(name: &str) -> Option<&'static str> {
    let n: String = name.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let has = |words: &[&str]| words.iter().any(|w| n.contains(w));
    if has(&["drl", "daytime", "daylight"]) {
        return Some("drlight");
    }
    if has(&["highbeam", "hibeam", "mainbeam", "headlighthi"]) {
        return Some("highbeam");
    }
    Some(match lamp_named(has)? {
        "reverselight" => "reversinglight",
        // "light" alone says nothing of the lamp
        "headlight" if !has(&["head", "lowbeam", "front"]) => return None,
        k => k,
    })
}

// ---- Forza's ----

/// What a light of a Forza car is for, by when it is on and the model it is on; None: nothing the game has a lamp for
/// (the cabin's, a police car's, a far-away stand-in).
fn kind_of(when: u16, model: &str, colour: [f32; 3]) -> Option<&'static str> {
    let on = |words: &[&str]| words.iter().any(|w| model.contains(w));
    if on(&["interio"]) {
        return None;
    }
    if on(&["platelight"]) {
        return Some("platelight");
    }
    Some(match when {
        13 | 71 if on(&["fog"]) => "foglight",
        13 | 71 | 37 => "headlight",
        17 => "highbeam",
        18 | 48 => "foglight",
        15 => "drlight",
        // the lamps that are on with the parking lights: amber ones are the front's indicators too
        70 if amber(colour) => "indicator",
        70 if on(&["tail"]) => "taillight",
        70 => "marker",
        32 | 69 => "taillight",
        0 => "brakelight",
        1 => "reversinglight",
        20 | 21 => "indicator",
        47 => "platelight",
        _ => return None,
    })
}

fn u32_at(b: &[u8], p: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(b.get(p..p + 4).context("it ends early")?.try_into().unwrap()))
}
fn floats<const N: usize>(b: &[u8], p: usize) -> Result<[f32; N]> {
    let b = b.get(p..p + 4 * N).context("it ends early")?;
    Ok(std::array::from_fn(|k| f32::from_le_bytes(b[4 * k..4 * k + 4].try_into().unwrap())))
}

/// The presets' colours by their hash.
fn presets(b: &[u8]) -> Result<HashMap<u32, [f32; 3]>> {
    ensure!(b.get(..4) == Some(b"LDFB"), "these aren't light presets");
    let n = u32_at(b, 12)? as usize;
    let mut out = HashMap::new();
    let mut p = 16 + 4 * n;
    for k in 0..n {
        let hash = u32_at(b, 16 + 4 * k)?;
        let (size, fields) = (u32_at(b, p)? as usize, u32_at(b, p + 4)?);
        let mut q = p + 8;
        let (mut beam, mut glow, mut is_beam) = (None, None, false);
        for _ in 0..fields {
            let (id, len) = (*b.get(q).context("it ends early")?, *b.get(q + 1).context("it ends early")? as usize);
            if len == 12 && (id == 2 || id == 17) {
                let c = floats::<3>(b, q + 2)?;
                if id == 2 { beam = Some(c) } else { glow = Some(c) }
            }
            if (id, len) == (0, 1) {
                is_beam = b.get(q + 2) == Some(&1);
            }
            q += 2 + len;
        }
        // most have both, one of them left from what it was made of
        if let Some(c) = if is_beam { beam.or(glow) } else { glow.or(beam) }.filter(|c| c.iter().all(|v| v.is_finite())) {
            out.insert(hash, bright(c));
        }
        ensure!(size >= 8, "a light preset of {size} bytes");
        p += size;
    }
    Ok(out)
}

/// The lamps of a Forza car from its `Lights.bin` and `LightPresets.bin`: one for each side and kind of each of its
/// lamps' models, in the middle of its lights. As `forza::car` writes the car: x turned round, -z front.
pub fn forza(lights: &[u8], of: &[u8]) -> Result<Vec<Shine>> {
    ensure!(u32_at(lights, 0)? == 0xDEAD_BEEF && u32_at(lights, 4)? == 1, "these aren't a car's lights");
    let colours = presets(of)?;
    let mut p = 12;
    let mut models: Vec<String> = Vec::new();
    for _ in 0..u32_at(lights, 8)? {
        let n = u32_at(lights, p)? as usize;
        let path = String::from_utf8_lossy(lights.get(p + 4..p + 4 + n).context("it ends early")?).to_lowercase().replace('\\', "/");
        models.push(path.rsplit('/').next().unwrap_or("").trim_end_matches(".modelbin").to_owned());
        p += 4 + n + 2;
    }
    let count = u32_at(lights, p)? as usize;
    p += 4;
    ensure!(count.checked_mul(76).is_some_and(|n| n <= lights.len() - p), "it ends early");
    // by kind, model and side: the beams, and the glows, which say better where the lamp is
    type Sum = (usize, [f32; 3], [f32; 3], usize, [f32; 3]);
    let mut lamps: BTreeMap<(&'static str, usize, i8), [Sum; 2]> = BTreeMap::new();
    for k in 0..count {
        let at = p + 76 * k;
        let (hash, when, model) = (u32_at(lights, at)?, u32_at(lights, at + 4)?, u32_at(lights, at + 8)? as usize);
        let (when, what) = (when as u16, when >> 16);
        let colour = colours.get(&hash).copied();
        let name = models.get(model).map_or("", |m| m.as_str());
        let Some(kind) = kind_of(when, name, colour.unwrap_or([1.0; 3])).filter(|_| what != 1) else { continue };
        let [x, y, z] = floats::<3>(lights, at + 12)?;
        let [a, b, c, w] = floats::<4>(lights, at + 28)?;
        // +z turned
        let to = [2.0 * (a * c + b * w), 2.0 * (b * c - a * w), 1.0 - 2.0 * (a * a + b * b)];
        if ![x, y, z, to[0], to[1], to[2]].iter().all(|v| v.is_finite() && v.abs() < 50.0) {
            continue;
        }
        let side = if x.abs() < 0.12 { 0 } else if x < 0.0 { -1 } else { 1 };
        let s = &mut lamps.entry((kind, model, side)).or_default()[usize::from(what == 0)];
        s.0 += 1;
        for (sum, v) in s.1.iter_mut().zip([x, y, z]) {
            *sum += v;
        }
        for (sum, v) in s.2.iter_mut().zip(to) {
            *sum += v;
        }
        if let Some(c) = colour {
            s.3 += 1;
            for (sum, v) in s.4.iter_mut().zip(c) {
                *sum += v;
            }
        }
    }
    let turn = |v: [f32; 3]| [-v[0], -v[2], v[1]];
    let mut out: Vec<Shine> = lamps
        .into_iter()
        .map(|((kind, _, _), [beam, glow])| {
            let s = if glow.0 > 0 { glow } else { beam };
            Shine {
                kind: kind.into(),
                at: turn(s.1.map(|v| v / s.0 as f32)),
                to: normalize(turn(s.2)),
                colour: (s.3 > 0).then(|| bright(s.4)),
                count: beam.0 + glow.0,
            }
        })
        .filter(|s| s.to.iter().any(|v| v.abs() > 0.1))
        .collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.count));
    Ok(out)
}

/// What a Forza car's `Locators.xml` tells the places of: the ends of its exhausts and its engine's smoke, with the way
/// they blow. Those of a bumper that isn't on the car are left out.
pub fn forza_places(xml: &str) -> Vec<Shine> {
    let turn = |v: [f32; 3]| [-v[0], -v[2], v[1]];
    xml.split("<Locator ")
        .skip(1)
        .filter_map(|l| {
            let of = |from: &str, name: &str| {
                let at = l.find(from)?;
                let part = &l[at..at + l[at..].find('>')?];
                let v = part.find(&format!("{name}=\"")).map(|i| &part[i + name.len() + 2..])?;
                Some(&v[..v.find('"')?])
            };
            let name = of("<Name ", "value")?.to_ascii_lowercase();
            let kind = if name.starts_with("carlocator_exhaust") { "exhaust" } else if name == "carlocator_enginesmoke" { "overheat" } else { return None };
            if let (Some(id), Some(stock)) = (of("<UpgradeInfo ", "PartId"), of("<UpgradeInfo ", "ParentUpgradeId")) {
                if id != "-1" && id != stock {
                    return None;
                }
            }
            let row = |r: usize| -> Option<[f32; 3]> {
                let mut v = [0.0f32; 3];
                for (k, v) in v.iter_mut().enumerate() {
                    *v = of("<SceneTransform ", &format!("value._{r}{}", k + 1))?.parse().ok().filter(|f: &f32| f.is_finite())?;
                }
                Some(v)
            };
            let (at, to) = (row(4)?, row(3)?);
            (at.iter().all(|v| v.abs() < 50.0) && to.iter().any(|v| v.abs() > 0.1)).then(|| Shine { kind: kind.into(), at: turn(at), to: normalize(turn(to)), colour: None, count: 1 })
        })
        .collect()
}

/// The place of a number plate from its triangles, in the space lamps are in (y along the car): the middle of it, and the
/// way its face looks at the end of the car it is at.
pub fn plate(pos: &[[f32; 3]], idx: &[u32]) -> Option<Shine> {
    let b = crate::car_convert::bbox(idx.iter().map(|&i| &pos[i as usize]))?;
    let at: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
    let end = at[1].signum();
    let mut to = [0.0f32; 3];
    for t in idx.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| pos[t[k] as usize]);
        let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        // either side of a triangle may be its front
        let s = if n[1] * end < 0.0 { -1.0 } else { 1.0 };
        let size = n.iter().map(|v| v * v).sum::<f32>().sqrt();
        if size > 0.0 && n[1].abs() > 0.5 * size {
            to.iter_mut().zip(n).for_each(|(t, n)| *t += s * n);
        }
    }
    to.iter().any(|v| v.abs() > 1e-7).then(|| Shine { kind: "plate".into(), at, to: normalize(to), colour: None, count: 1 })
}

// ---- GTA V's ----

/// The lamp a GTA V car's bone is, which the game hangs its light on.
pub fn gta_lamp(bone: &str) -> Option<&'static str> {
    let b = bone.to_ascii_lowercase();
    // the lamps of a light bar: a police car of this game flashes its own there
    if b.strip_prefix("siren").is_some_and(|n| n.parse::<u8>().is_ok()) {
        return Some("extra");
    }
    Some(match b.trim_end_matches(|c: char| c.is_ascii_digit()).split('_').next()? {
        "headlight" => "headlight",
        "taillight" => "taillight",
        "brakelight" => "brakelight",
        "indicator" => "indicator",
        "reversinglight" => "reversinglight",
        "platelight" => "platelight",
        "exhaust" if b["exhaust".len()..].trim_start_matches('_').bytes().all(|c| c.is_ascii_digit()) => "exhaust",
        "overheat" => "overheat",
        "engine" if b == "engine" => "engine",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A preset "1" of amber, a model and one light on it.
    fn forza_files(when: u32, model: &str) -> (Vec<u8>, Vec<u8>) {
        let mut b = Vec::new();
        for v in [0xDEAD_BEEFu32, 1, 1, model.len() as u32] {
            b.extend(v.to_le_bytes());
        }
        b.extend(model.as_bytes());
        b.extend([1, 0]);
        for v in [1u32, 1, when, 0] {
            b.extend(v.to_le_bytes());
        }
        for _ in 0..2 {
            // half a turn about y: it shines back
            for v in [-0.5f32, 0.6, 1.9, 0.0, 0.0, -1.0, 0.0, 0.0] {
                b.extend(v.to_le_bytes());
            }
        }
        let mut p = b"LDFB".to_vec();
        for v in [0u32, 3, 1, 1, 24, 1] {
            p.extend(v.to_le_bytes());
        }
        p.extend([17, 12]);
        for v in [2.0f32, 1.0, 0.0] {
            p.extend(v.to_le_bytes());
        }
        p.extend([0, 0]);
        (b, p)
    }

    #[test]
    fn forza_lights_are_read() {
        let (b, p) = forza_files(69, "game:\\media\\cars\\x\\taillightl_a.modelbin");
        let l = forza(&b, &p).unwrap();
        assert_eq!(l.len(), 1);
        assert_eq!((l[0].kind.as_str(), l[0].at, l[0].colour, l[0].count), ("taillight", [0.5, -1.9, 0.6], Some([1.0, 0.5, 0.0]), 1));
        // Forza's front is +z; the car is written with it at -y
        assert!(l[0].to[1] > 0.999, "{:?}", l[0].to);
        // what the game has no lamp for, and what is no such file
        assert!(forza(&forza_files(49, "lightbar_a.modelbin").0, &p).unwrap().is_empty());
        assert!(forza(&b[..b.len() - 8], &p).is_err() && forza(&p, &p).is_err() && forza(&b, &b).is_err());
    }

    #[test]
    fn lights_go_through_a_gltf() {
        let dir = std::env::temp_dir().join(format!("vcs-shine-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.glb");
        let mut g = crate::car_convert::Group::new("Body".into(), None, [1.0; 4]);
        (g.pos, g.nrm, g.idx) = (vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2]);
        let some = [
            Shine { kind: "headlight".into(), at: [0.5, 2.0, 0.6], to: [0.0, 1.0, 0.0], colour: Some([1.0, 0.7, 0.4]), count: 4 },
            Shine { kind: "taillight".into(), at: [-0.5, -2.0, 0.6], to: [0.0, -1.0, 0.0], colour: None, count: 1 },
            Shine { kind: "platelight".into(), at: [0.0, -2.0, 0.6], to: [0.0, -0.6, -0.8], colour: None, count: 1 },
        ];
        crate::car_convert::write_glb_lit(&file, &[g], &some, serde_json::Value::Null, "test").unwrap();
        let mut back = read(&file).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        back.sort_by(|a, b| a.kind.cmp(&b.kind));
        assert_eq!(back.len(), 3);
        for (a, b) in [(&some[0], &back[0]), (&some[2], &back[1]), (&some[1], &back[2])] {
            let near = |x: [f32; 3], y: [f32; 3]| (0..3).all(|k| (x[k] - y[k]).abs() < 1e-5);
            assert!(a.kind == b.kind && near(a.at, b.at) && near(a.to, b.to) && a.colour == b.colour && a.count == b.count, "{a:?} {b:?}");
        }
    }

    #[test]
    fn names_tell_lamps_from_a_scenes_lights() {
        assert_eq!(named("Headlight_L Spot"), Some("headlight"));
        assert_eq!(named("front light"), Some("headlight"));
        assert_eq!(named("High beam left"), Some("highbeam"));
        assert_eq!(named("DRL_R"), Some("drlight"));
        assert_eq!(named("tail light"), Some("taillight"));
        assert_eq!(named("reverse light"), Some("reversinglight"));
        assert!(["Key light", "Sun", "Area", "Light", "Light.001", "interior light"].iter().all(|n| named(n).is_none()));
        assert_eq!(gta_lamp("indicator_lf"), Some("indicator"));
        assert_eq!(gta_lamp("door_dside_f"), None);
        assert_eq!((gta_lamp("siren3"), gta_lamp("siren_glass3"), gta_lamp("sirens")), (Some("extra"), None, None));
        assert_eq!((gta_lamp("exhaust"), gta_lamp("exhaust_2"), gta_lamp("exhaust_16"), gta_lamp("exhaust_pipe")), (Some("exhaust"), Some("exhaust"), Some("exhaust"), None));
    }

    #[test]
    fn forza_locators_are_read() {
        let one = |name: &str, part: &str, stock: &str| {
            format!(
                "<Locator Version=\"3\">\r\n <Name value=\"{name}\"/> <SceneTransform value._11=\"1.0\" value._31=\"-0.5\" value._32=\"0.0\" value._33=\"-0.866\" value._34=\"0\" value._41=\"-0.7\" value._42=\"0.18\" value._43=\"-2.22\"/>\
                 <UpgradeInfo IsUpgradable=\"1\" PartType=\"RearBumper\" UpgradeLevel=\"1\" PartId=\"{part}\" ParentUpgradeId=\"{stock}\"/></Locator>"
            )
        };
        let all = ["<CarLocators Version=\"2\">".to_owned(), one("carLocator_Exhaust_001", "-1", "-1"), one("carLocator_Exhaust_002", "9001", "9000"), one("carLocator_Exhaust_003", "9000", "9000"), one("Audio_Exhaust", "-1", "-1"), one("carLocator_engineSmoke", "-1", "-1")].concat();
        let l = forza_places(&all);
        assert_eq!(l.iter().map(|s| s.kind.as_str()).collect::<Vec<_>>(), ["exhaust", "exhaust", "overheat"]);
        // written as the car is: x turned round, the front at -y
        assert_eq!(l[0].at, [0.7, 2.22, 0.18]);
        assert!((l[0].to[0] - 0.5).abs() < 1e-3 && (l[0].to[1] - 0.866).abs() < 1e-3, "{:?}", l[0].to);
        assert!(forza_places("<Locator <Name value=\"carLocator_Exhaust_1").is_empty());
    }

    #[test]
    fn a_plate_looks_away_from_the_car() {
        // two triangles leaning back, at the +y end, whichever way they are wound
        let pos = [[-0.15, 2.0, 0.4], [0.15, 2.0, 0.4], [0.15, 1.95, 0.5], [-0.15, 1.95, 0.5]];
        for idx in [[0, 1, 2, 0, 2, 3], [0, 2, 1, 0, 3, 2]] {
            let p = plate(&pos, &idx).unwrap();
            assert_eq!(p.kind, "plate");
            assert!((p.at[1] - 1.975).abs() < 1e-6 && (p.at[2] - 0.45).abs() < 1e-6, "{:?}", p.at);
            assert!(p.to[1] > 0.85 && p.to[2] > 0.4, "{:?}", p.to);
        }
        assert!(plate(&pos, &[]).is_none() && plate(&[[0.0; 3]; 3], &[0, 1, 2]).is_none());
    }
}
