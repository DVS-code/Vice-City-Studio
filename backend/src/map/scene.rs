//! A .glb of several objects, as a map made in Blender is, taken apart: each different mesh a .glb of its own, and where each object
//! stands. Copies of one mesh, turned, moved or resized, share it.

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

type M3 = [[f64; 3]; 3];

/// The most different models one file is taken apart into, and the most their pictures may take: each has its own copy of those it shows.
const MOST: usize = 256;
const MOST_PICTURES: u64 = 2 << 30;

fn times(a: &M3, b: &M3) -> M3 {
    std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| a[r][k] * b[k][c]).sum()))
}

fn on(m: &M3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|r| (0..3).map(|k| m[r][k] * v[k]).sum())
}

/// What a node does without moving, as a turn and what is left of it (sizes, slants, a mirror): `turn * rest`. None when it flattens.
fn turn(m: &M3) -> Option<(M3, M3)> {
    let col = |c: usize| [m[0][c], m[1][c], m[2][c]];
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let unit = |a: [f64; 3]| Some(dot(a, a).sqrt()).filter(|l| *l > 1e-9).map(|l| a.map(|v| v / l));
    let x = unit(col(0))?;
    let y = col(1);
    let y = unit(std::array::from_fn(|k| y[k] - dot(y, x) * x[k]))?;
    let z = [x[1] * y[2] - x[2] * y[1], x[2] * y[0] - x[0] * y[2], x[0] * y[1] - x[1] * y[0]];
    let r: M3 = std::array::from_fn(|k| [x[k], y[k], z[k]]);
    let back: M3 = std::array::from_fn(|a| std::array::from_fn(|b| r[b][a]));
    let rest = times(&back, m);
    (rest[2][2].abs() > 1e-9).then_some((r, rest))
}

/// One mesh with one shape: its number in the file, and what of its node is built into it.
struct Model {
    mesh: usize,
    rest: M3,
    /// the point of it (its node's rest applied) that becomes its origin
    foot: [f64; 3],
    name: String,
}

/// Takes `glb` apart into the folder `out`. What is returned: the models (`file`, `name`), and the `places`: which model, and its matrix
/// as sixteen numbers, a row vector's, in the file's axes (Y up). Nothing is written, and both are empty, for a file of one object.
pub fn apart(glb: &Path, out: &Path) -> Result<Value> {
    let bytes = std::fs::read(glb).with_context(|| format!("reading {}", glb.display()))?;
    let n = bytes.get(12..16).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).context("a .glb cut short")?;
    let theirs: Value = serde_json::from_slice(bytes.get(20..20 + n).context("a .glb cut short")?)?;
    let blob = bytes.get(28 + n..).unwrap_or(&[]);
    let beside = glb.parent().unwrap_or(Path::new(""));
    let (models, places) = sorted(&theirs)?;
    let none = json!({ "models": [], "places": [], "different": models.len() });
    if places.len() < 2 || models.len() > MOST || models.iter().map(|m| pictures(&theirs, beside, m.mesh)).sum::<u64>() > MOST_PICTURES {
        return Ok(none);
    }
    std::fs::create_dir_all(out)?;
    let mut taken = HashSet::<String>::new();
    let mut files: Vec<(PathBuf, &Model)> = Vec::new();
    for m in &models {
        // a second wall is wall_2, unless a mesh has that name itself
        let name = (1..).map(|k| if k == 1 { m.name.clone() } else { format!("{}_{k}", m.name) }).find(|n| !taken.contains(n)).unwrap();
        files.push((out.join(format!("{name}.glb")), m));
        taken.insert(name);
    }
    use rayon::prelude::*;
    files.par_iter().try_for_each(|(file, m)| -> Result<()> { Ok(crate::write_whole(file, &one(&theirs, blob, beside, m)?)?) })?;
    Ok(json!({
        "models": files.iter().map(|(f, m)| json!({ "file": f, "name": m.name })).collect::<Vec<_>>(),
        "places": places.iter().map(|(m, at)| json!({ "model": m, "at": at })).collect::<Vec<_>>(),
        "different": models.len(),
    }))
}

/// The different models of a file, and each object's: which, and its matrix.
fn sorted(json: &Value) -> Result<(Vec<Model>, Vec<(usize, [f64; 16])>)> {
    // each mesh and shape, with the largest an object has it in; and each object's: which, its size, its turn and where it is
    let mut shapes: Vec<(usize, M3)> = Vec::new();
    let mut known: BTreeMap<(usize, [i64; 12]), usize> = BTreeMap::new();
    let mut objects = Vec::new();
    for (mesh, m) in crate::geometry_edit::placed_meshes(json)? {
        if mesh_box(json, mesh).is_none() {
            continue;
        }
        let m = m.unwrap_or(std::array::from_fn(|r| std::array::from_fn(|c| (r == c) as u8 as f64)));
        let flat: M3 = std::array::from_fn(|r| std::array::from_fn(|c| m[r][c]));
        let Some((r, rest)) = turn(&flat) else { continue };
        // the same shape in another size is the same model: which way each axis goes, and how much longer than the first it is
        let long: [f64; 3] = std::array::from_fn(|c| (0..3).map(|a| rest[a][c] * rest[a][c]).sum::<f64>().sqrt());
        let key = std::array::from_fn(|i| if i < 9 { (rest[i / 3][i % 3] / long[i % 3] * 1000.0).round() } else { ((long[i - 9] / long[0]).ln() * 1000.0).round() } as i64);
        let i = *known.entry((mesh, key)).or_insert_with(|| {
            shapes.push((mesh, rest));
            shapes.len() - 1
        });
        if long[0] > shapes[i].1[0][0] {
            shapes[i].1 = rest;
        }
        objects.push((i, long[0], r, [m[0][3], m[1][3], m[2][3]]));
    }
    // the largest one's size is built into the model: what the game knows of it (its collision) is made in metres
    let models: Vec<Model> = shapes
        .into_iter()
        .map(|(mesh, rest)| {
            let (lo, hi) = mesh_box(json, mesh).unwrap();
            let corners: Vec<[f64; 3]> = (0..8).map(|k| on(&rest, std::array::from_fn(|a| if k >> a & 1 == 0 { lo[a] } else { hi[a] }))).collect();
            let low: [f64; 3] = std::array::from_fn(|a| corners.iter().map(|c| c[a]).fold(f64::MAX, f64::min));
            let high: [f64; 3] = std::array::from_fn(|a| corners.iter().map(|c| c[a]).fold(f64::MIN, f64::max));
            // an origin of its own stays; one that isn't at the model (all of a map about one point) becomes the middle of its foot
            let away = (0..3).any(|a| low[a] > (high[a] - low[a]) * 0.5 + 0.5 || high[a] < -(high[a] - low[a]) * 0.5 - 0.5);
            let foot = if away { [(low[0] + high[0]) / 2.0, low[1], (low[2] + high[2]) / 2.0] } else { [0.0; 3] };
            Model { mesh, rest, foot, name: named(json, mesh) }
        })
        .collect();
    let mut places = Vec::new();
    for (i, size, r, to) in objects {
        let size = size / models[i].rest[0][0];
        let foot = on(&r, models[i].foot.map(|v| v * size));
        let mut at = [0.0; 16];
        for a in 0..3 {
            for b in 0..3 {
                at[4 * a + b] = r[b][a] * size;
            }
            at[12 + a] = to[a] + foot[a];
        }
        at[15] = 1.0;
        places.push((i, at));
    }
    Ok((models, places))
}

/// How many bytes the pictures take that a mesh's materials show.
fn pictures(json: &Value, beside: &Path, mesh: usize) -> u64 {
    let shown = |p: &Value| json["textures"][json["materials"][p["material"].as_u64()? as usize]["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64()? as usize]["source"].as_u64();
    let images: HashSet<u64> = json["meshes"][mesh]["primitives"].as_array().into_iter().flatten().filter_map(shown).collect();
    let size = |i: &u64| {
        let i = &json["images"][*i as usize];
        match i["bufferView"].as_u64() {
            Some(v) => json["bufferViews"][v as usize]["byteLength"].as_u64(),
            None => i["uri"].as_str().filter(|u| !u.starts_with("data:")).and_then(|u| Some(std::fs::metadata(beside.join(u)).ok()?.len())),
        }
    };
    images.iter().filter_map(size).sum()
}

/// A mesh's box, from what its positions say of theirs; None without triangles.
fn mesh_box(json: &Value, mesh: usize) -> Option<([f64; 3], [f64; 3])> {
    let mut found: Option<([f64; 3], [f64; 3])> = None;
    for p in json["meshes"][mesh]["primitives"].as_array()?.iter().filter(|p| p["mode"].as_u64().unwrap_or(4) == 4) {
        let a = &json["accessors"][p["attributes"]["POSITION"].as_u64()? as usize];
        let of = |key: &str| -> Option<[f64; 3]> { Some([a[key][0].as_f64()?, a[key][1].as_f64()?, a[key][2].as_f64()?]) };
        let (lo, hi) = (of("min")?, of("max")?);
        let (l, h) = found.unwrap_or((lo, hi));
        found = Some((std::array::from_fn(|k| l[k].min(lo[k])), std::array::from_fn(|k| h[k].max(hi[k]))));
    }
    found
}

/// A mesh's name for a file: small letters, digits and _.
fn named(json: &Value, mesh: usize) -> String {
    let given = json["meshes"][mesh]["name"].as_str().unwrap_or("");
    let s: String = given.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).take(32).collect();
    let s = s.trim_matches('_');
    if s.is_empty() { format!("object_{mesh}") } else { s.to_string() }
}

/// One mesh of the file as a .glb of its own, with the pictures its materials show.
fn one(theirs: &Value, blob: &[u8], beside: &Path, m: &Model) -> Result<Vec<u8>> {
    let mut bin = Vec::<u8>::new();
    let mut views = Vec::<Value>::new();
    let mut put = |bytes: &[u8], stride: Option<u64>| {
        bin.resize(bin.len().next_multiple_of(4), 0);
        let mut v = json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() });
        if let Some(s) = stride {
            v["byteStride"] = json!(s);
        }
        views.push(v);
        bin.extend_from_slice(bytes);
        views.len() - 1
    };
    let of_view = |i: u64| -> Result<&[u8]> {
        let v = &theirs["bufferViews"][i as usize];
        let from = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        blob.get(from..from + v["byteLength"].as_u64().context("a view without a length")? as usize).context("a .glb cut short")
    };
    let mut accessors = Vec::<Value>::new();
    let mut known = HashMap::<u64, usize>::new();
    let mut take = |i: u64, accessors: &mut Vec<Value>, put: &mut dyn FnMut(&[u8], Option<u64>) -> usize| -> Result<usize> {
        if let Some(k) = known.get(&i) {
            return Ok(*k);
        }
        let a = &theirs["accessors"][i as usize];
        let v = a["bufferView"].as_u64().context("an accessor without a view")?;
        let stride = theirs["bufferViews"][v as usize]["byteStride"].as_u64();
        let width = match a["componentType"].as_u64() { Some(5120 | 5121) => 1, Some(5122 | 5123) => 2, _ => 4 } * match a["type"].as_str() { Some("SCALAR") => 1, Some("VEC2") => 2, Some("VEC3") => 3, _ => 4 };
        let count = a["count"].as_u64().unwrap_or(0) as usize;
        let from = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = if count == 0 { 0 } else { stride.map_or(width, |s| s as usize) * (count - 1) + width };
        // only its own bytes: exporters put every mesh's points in one view
        let at = put(of_view(v)?.get(from..from + len).context("a .glb cut short")?, stride);
        let mut a = a.clone();
        a["bufferView"] = json!(at);
        a["byteOffset"] = json!(0);
        accessors.push(a);
        known.insert(i, accessors.len() - 1);
        Ok(accessors.len() - 1)
    };
    let (mut materials, mut textures, mut images) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new());
    let mut looks = HashMap::<u64, usize>::new();
    let mut primitives = Vec::new();
    for p in theirs["meshes"][m.mesh]["primitives"].as_array().into_iter().flatten() {
        let mut to = json!({ "attributes": {} });
        if let Some(mode) = p["mode"].as_u64() {
            to["mode"] = json!(mode);
        }
        for (key, i) in p["attributes"].as_object().into_iter().flatten().filter(|(k, _)| !k.starts_with("JOINTS") && !k.starts_with("WEIGHTS")) {
            to["attributes"][key] = json!(take(i.as_u64().context("an attribute's number")?, &mut accessors, &mut put)?);
        }
        if let Some(i) = p["indices"].as_u64() {
            to["indices"] = json!(take(i, &mut accessors, &mut put)?);
        }
        if let Some(i) = p["material"].as_u64() {
            to["material"] = json!(match looks.get(&i) {
                Some(k) => *k,
                None => {
                    // the picture it shows, and no other: the map takes no more
                    let mut look = json!({});
                    for key in ["name", "alphaMode", "alphaCutoff", "doubleSided", "pbrMetallicRoughness"] {
                        if let Some(v) = theirs["materials"][i as usize].get(key) {
                            look[key] = v.clone();
                        }
                    }
                    if let Some(pbr) = look["pbrMetallicRoughness"].as_object_mut() {
                        pbr.remove("metallicRoughnessTexture");
                        if let Some(t) = pbr.get("baseColorTexture").and_then(|t| t["index"].as_u64()) {
                            let image = &theirs["images"][theirs["textures"][t as usize]["source"].as_u64().unwrap_or(u64::MAX) as usize];
                            let bytes = match image["bufferView"].as_u64() {
                                Some(v) => Some(of_view(v)?.to_vec()),
                                None => image["uri"].as_str().filter(|u| !u.starts_with("data:")).and_then(|u| std::fs::read(beside.join(u)).ok()),
                            };
                            match bytes {
                                Some(b) => {
                                    let kind = if b.starts_with(b"\x89PNG") { "image/png" } else { "image/jpeg" };
                                    images.push(json!({ "bufferView": put(&b, None), "mimeType": kind }));
                                    textures.push(json!({ "source": images.len() - 1 }));
                                    pbr["baseColorTexture"]["index"] = json!(textures.len() - 1);
                                }
                                None => drop(pbr.remove("baseColorTexture")),
                            }
                        }
                    }
                    materials.push(look);
                    looks.insert(i, materials.len() - 1);
                    materials.len() - 1
                }
            });
        }
        primitives.push(to);
    }
    // glTF's matrix goes column by column
    let matrix: Vec<f64> = (0..16).map(|i| match (i / 4, i % 4) {
        (3, 3) => 1.0,
        (3, r) => -m.foot[r],
        (_, 3) => 0.0,
        (c, r) => m.rest[r][c],
    }).collect();
    let mut json = json!({
        "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0, "name": m.name, "matrix": matrix }],
        "meshes": [{ "name": m.name, "primitives": primitives }], "accessors": accessors, "bufferViews": views, "buffers": [{ "byteLength": bin.len() }],
    });
    for (key, list) in [("materials", materials), ("textures", textures), ("images", images)] {
        if !list.is_empty() {
            json[key] = json!(list);
        }
    }
    super::pack_glb(&json, &bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three objects of one mesh (as it is, turned and twice as large, mirrored) and one of a mesh modelled 100 m away.
    #[test]
    fn copies_share_a_model_and_stand_where_they_stood() {
        let bin: Vec<u8> = [[0.0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 2.0, 1.0], [100.0, 5.0, 0.0], [102.0, 5.0, 0.0], [100.0, 6.0, 4.0]].iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let json = json!({
            "asset": { "version": "2.0" },
            "nodes": [{ "mesh": 0 }, { "mesh": 0, "translation": [5, 0, 0], "rotation": [0, 0.70710678, 0, 0.70710678], "scale": [2, 2, 2] }, { "mesh": 0, "scale": [-1, 1, 1] }, { "mesh": 1 }],
            "meshes": [{ "name": "A b", "primitives": [{ "attributes": { "POSITION": 0 } }] }, { "primitives": [{ "attributes": { "POSITION": 1 } }] }],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [1, 2, 1] },
                { "bufferView": 0, "byteOffset": 36, "componentType": 5126, "count": 3, "type": "VEC3", "min": [100, 5, 0], "max": [102, 6, 4] }],
            "bufferViews": [{ "buffer": 0, "byteLength": bin.len() }], "buffers": [{ "byteLength": bin.len() }],
        });
        let whole = super::super::pack_glb(&json, &bin).unwrap();
        let dir = std::env::temp_dir().join(format!("vcs-scene-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("all.glb"), &whole).unwrap();
        let told = apart(&dir.join("all.glb"), &dir.join("out")).unwrap();
        assert_eq!(told["models"].as_array().unwrap().len(), 3);
        assert_eq!(told["places"].as_array().unwrap().iter().map(|p| p["model"].as_u64().unwrap()).collect::<Vec<_>>(), [0, 0, 1, 2]);
        // each object's points, put where its place says, are those of the whole
        let game = |v: [f32; 3]| [v[0] as f64, v[2] as f64, -v[1] as f64];
        let all: Vec<[f64; 3]> = crate::geometry_edit::read_glb(&whole).unwrap().iter().flat_map(|p| p.positions.iter().map(|v| game(*v))).collect();
        let mut found = Vec::new();
        for p in told["places"].as_array().unwrap() {
            let m = &told["models"][p["model"].as_u64().unwrap() as usize];
            let at: Vec<f64> = p["at"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
            for v in crate::geometry_edit::read_glb(&std::fs::read(m["file"].as_str().unwrap()).unwrap()).unwrap().iter().flat_map(|p| p.positions.clone()) {
                let v = game(v);
                found.push(std::array::from_fn::<f64, 3, _>(|c| (0..3).map(|r| v[r] * at[4 * r + c]).sum::<f64>() + at[12 + c]));
            }
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(all.len(), found.len());
        for (a, b) in all.iter().zip(&found) {
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-3), "{a:?} {b:?}");
        }
    }

    /// A house in centimetres: its models are as large as its largest object, walls of another thickness are others, and no two models
    /// have the same file.
    #[test]
    fn a_model_is_as_large_as_its_object() {
        let bin: Vec<u8> = [[0.0f32, 0.0, 0.0], [0.1, 0.0, 0.0], [0.0, 0.1, 0.1]].iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        let mesh = |name: &str| json!({ "name": name, "primitives": [{ "attributes": { "POSITION": 0 } }] });
        let json = json!({
            "asset": { "version": "2.0" },
            "nodes": [{ "mesh": 0, "scale": [50, 50, 50] }, { "mesh": 0, "scale": [100, 100, 100] }, { "mesh": 1, "scale": [0.01, 0.03, 0.002] }, { "mesh": 1, "scale": [0.01, 0.03, 0.0024] },
                { "mesh": 1, "scale": [0.02, 0.06, 0.004] }, { "mesh": 2 }],
            "meshes": [mesh("Wall"), mesh("wall"), mesh("wall_2")],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3", "min": [0, 0, 0], "max": [0.1, 0.1, 0.1] }],
            "bufferViews": [{ "buffer": 0, "byteLength": bin.len() }], "buffers": [{ "byteLength": bin.len() }],
        });
        let (models, places) = sorted(&json).unwrap();
        assert_eq!(places.iter().map(|p| p.0).collect::<Vec<_>>(), [0, 0, 1, 2, 1, 3]);
        assert!((models[0].rest[0][0] - 100.0).abs() < 1e-9 && (places[0].1[0] - 0.5).abs() < 1e-9 && (places[1].1[0] - 1.0).abs() < 1e-9);
        assert!((models[1].rest[1][1] - 0.06).abs() < 1e-9 && (places[2].1[5] - 0.5).abs() < 1e-9);
        let dir = std::env::temp_dir().join(format!("vcs-scene-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("all.glb"), super::super::pack_glb(&json, &bin).unwrap()).unwrap();
        let told = apart(&dir.join("all.glb"), &dir.join("out")).unwrap();
        let files: HashSet<&str> = told["models"].as_array().unwrap().iter().map(|m| m["file"].as_str().unwrap()).collect();
        let there = std::fs::read_dir(dir.join("out")).unwrap().count();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!((files.len(), there), (4, 4));
    }
}
