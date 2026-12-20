//! A vehicle with upgrades on it, to look at: the app's tools all show what the Part Editor has fitted. Nothing of the
//! game or of a mod is changed here: it is done on the glTF of the car (`vehicle-finish`'s, or `part-scene`'s).
//!
//! In the game an upgrade hides bones of the car's model by their number (joaat), and what is on them isn't drawn. So
//! the triangles on those go, and the upgrades' own models come in, each with the materials it has in its own file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::car_convert::{self as cc, Mat4};
use crate::parts::{Glb, Model, Pieces, matrix};

/// What a car has on.
#[derive(Deserialize)]
pub struct Plan {
    /// the bones nothing is drawn on
    #[serde(default)]
    pub hide: Vec<u32>,
    #[serde(default)]
    pub add: Vec<Add>,
    /// the colour (linear) the models have where they have the car's paint
    #[serde(default)]
    pub paint: Option<Vec<f64>>,
}

/// A model on the car.
#[derive(Deserialize)]
pub struct Add {
    pub name: String,
    pub glb: PathBuf,
    /// the meshes of it that are meant; none: all of them
    #[serde(default)]
    pub pieces: Vec<String>,
    /// from its own place to the one on the car, in glTF's axes
    #[serde(default)]
    pub matrix: Option<Vec<f32>>,
    /// one colour (linear, with alpha) in place of its materials
    #[serde(default)]
    pub colour: Option<[f32; 4]>,
}

/// The models' paint, and the colour the car they go on has in its place.
struct Paint {
    was: Vec<f64>,
    now: Vec<Value>,
}

impl Paint {
    /// The car's paint is the plain colour of its paint shader's materials.
    fn of(m: &Model, out: &Glb, plan: &Plan) -> Option<Self> {
        let was = plan.paint.clone().filter(|p| p.len() == 3)?;
        let painted = |x: &&Value| {
            let shader = x["name"].as_str().and_then(|n| n.strip_prefix("drawable0_shader")).and_then(|n| n.parse::<usize>().ok());
            shader.and_then(|s| m.shaders.first()?.get(s)) == Some(&crate::vehicle::PAINT) && x["pbrMetallicRoughness"]["baseColorTexture"].is_null()
        };
        let now = out.doc["materials"].as_array()?.iter().find(painted)?["pbrMetallicRoughness"]["baseColorFactor"].as_array()?.clone();
        (now.len() == 4).then_some(Paint { was, now })
    }
    fn put(&self, m: &mut Value) {
        // not by `[]`, which would put a null where there is nothing: a glTF with one can't be read
        let Some(pbr) = m.get_mut("pbrMetallicRoughness").filter(|p| p.get("baseColorTexture").is_none()) else { return };
        // paints are given in 255 steps
        if let Some(f) = pbr.get_mut("baseColorFactor").and_then(Value::as_array_mut).filter(|f| f.len() == 4 && (0..3).all(|k| f[k].as_f64().is_some_and(|v| (v - self.was[k]).abs() < 0.003))) {
            f[..3].clone_from_slice(&self.now[..3]);
        }
    }
}

/// `glb`, a glTF of the model `m`, with the upgrades of `plan` on it, in the paint it has.
pub fn dress(m: &Model, glb: &[u8], plan: &Plan) -> Result<(Vec<u8>, Value)> {
    let names: HashSet<String> = (0..m.bones.len()).filter(|&i| plan.hide.contains(&m.bones[i].hash)).map(|i| m.bone_name(Some(i as u16))).collect();
    let mut out = Glb::open(glb)?;
    let hidden = if names.is_empty() { 0 } else { hide(m, glb, &mut out, &names)? };
    let paint = Paint::of(m, &out, plan);
    let mut files: HashMap<&Path, Source> = HashMap::new();
    let mut added = 0;
    for a in &plan.add {
        if !files.contains_key(a.glb.as_path()) {
            files.insert(&a.glb, Source::open(&a.glb)?);
        }
        added += files.get_mut(a.glb.as_path()).unwrap().put(a, paint.as_ref(), &mut out)?;
    }
    Ok((out.write()?, json!({ "hidden": hidden, "added": added })))
}

/// Takes the triangles on the bones `names` out; how many they were.
fn hide(m: &Model, glb: &[u8], out: &mut Glb, names: &HashSet<String>) -> Result<usize> {
    let g = gltf::Gltf::from_slice(glb).context("reading the glTF")?;
    let blob = g.blob.clone().unwrap_or_default();
    let pieces = Pieces::of(m);
    let mut gone = 0;
    for node in g.document.nodes() {
        let Some(mesh) = node.mesh() else { continue };
        // a car in pieces has a mesh a bone, named after it
        let whole = mesh.name().is_some_and(|n| names.contains(n));
        let joints: Vec<String> = node.skin().map(|s| s.joints().map(|j| j.name().unwrap_or("").to_owned()).collect()).unwrap_or_default();
        let mut left = Vec::new();
        for p in mesh.primitives() {
            let r = p.reader(|_| Some(&blob));
            let Some(pos) = r.read_positions().map(|p| p.collect::<Vec<_>>()) else { continue };
            let idx: Vec<u32> = r.read_indices().map_or_else(|| (0..pos.len() as u32).collect(), |i| i.into_u32().collect());
            let js: Option<Vec<[u16; 4]>> = r.read_joints(0).map(|j| j.into_u16().collect());
            let ws: Option<Vec<[f32; 4]>> = r.read_weights(0).map(|w| w.into_f32().collect());
            let drawable = Pieces::drawable(p.material().name());
            let on = |v: usize| names.contains(&pieces.name(&joints, drawable, &pos, js.as_deref(), ws.as_deref(), v));
            // without joints it is all on one bone
            let one = js.is_none().then(|| whole || on(0));
            let keep: Vec<u32> = idx.chunks_exact(3).filter(|t| !one.unwrap_or_else(|| whole || on(t[0] as usize))).flatten().copied().collect();
            gone += (idx.len() - keep.len()) / 3;
            let mut was = out.meshes[mesh.index()]["primitives"][p.index()].clone();
            if keep.is_empty() {
                continue;
            }
            if keep.len() < idx.len() {
                was["indices"] = json!(out.indices(&keep));
            }
            left.push(was);
        }
        // a mesh can't be without primitives: its node goes without it
        if left.is_empty() {
            if let Some(n) = out.nodes[node.index()].as_object_mut() {
                n.remove("mesh");
                n.remove("skin");
            }
        } else {
            out.meshes[mesh.index()]["primitives"] = json!(left);
        }
    }
    Ok(gone)
}

/// A glTF binary models are taken from, and what of it is in the car's already.
struct Source {
    json: Value,
    g: gltf::Gltf,
    blob: Vec<u8>,
    made: HashMap<(&'static str, usize), usize>,
}

impl Source {
    fn open(path: &Path) -> Result<Self> {
        let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        let g = gltf::Gltf::from_slice(&bytes).with_context(|| format!("reading {}", path.display()))?;
        ensure!(bytes.starts_with(b"glTF"), "{}: not a glTF binary", path.display());
        let n = u32::from_le_bytes(bytes[12..16].try_into()?) as usize;
        let json = serde_json::from_slice(bytes.get(20..20 + n).context("glTF: JSON chunk cut short")?)?;
        let blob = g.blob.clone().unwrap_or_default();
        Ok(Source { json, g, blob, made: HashMap::new() })
    }

    /// Puts the model of `a` on the car as a mesh named after it; how many triangles that is.
    fn put(&mut self, a: &Add, paint: Option<&Paint>, out: &mut Glb) -> Result<usize> {
        let place = matrix(&a.matrix)?;
        let g = self.g.clone();
        let mut world: HashMap<usize, Mat4> = HashMap::new();
        let scene = g.document.default_scene().or_else(|| g.document.scenes().next()).with_context(|| format!("{} has no scene", a.glb.display()))?;
        let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, cc::IDENTITY)).collect();
        while let Some((n, up)) = stack.pop() {
            let m = cc::mul(&up, &n.transform().matrix());
            world.insert(n.index(), m);
            stack.extend(n.children().map(|c| (c, m)));
        }
        let blob = std::mem::take(&mut self.blob);
        let mut prims = Vec::new();
        let (mut plain, mut triangles) = (None, 0);
        for node in g.document.nodes() {
            let (Some(mesh), Some(&at)) = (node.mesh(), world.get(&node.index())) else { continue };
            if !a.pieces.is_empty() && !a.pieces.iter().any(|p| Some(p.as_str()) == mesh.name()) {
                continue;
            }
            // a skinned mesh is where its joints have it at rest, whatever its node says
            let rest = node.skin().and_then(|s| {
                let back = s.reader(|_| Some(&blob)).read_inverse_bind_matrices().and_then(|mut i| i.next()).unwrap_or(cc::IDENTITY);
                Some(cc::mul(world.get(&s.joints().next()?.index())?, &back))
            });
            let to = cc::mul(&place, &rest.unwrap_or(at));
            let (turn, det) = cc::normal_matrix(&to);
            for p in mesh.primitives().filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
                let r = p.reader(|_| Some(&blob));
                let Some(pos) = r.read_positions().map(|v| v.map(|v| cc::apply(&to, v)).collect::<Vec<_>>()) else { continue };
                let mut idx: Vec<u32> = r.read_indices().map_or_else(|| (0..pos.len() as u32).collect(), |i| i.into_u32().collect());
                idx.truncate(idx.len() / 3 * 3);
                if idx.is_empty() || idx.iter().any(|&i| i as usize >= pos.len()) {
                    continue;
                }
                if det < 0.0 {
                    idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
                }
                let nrm: Vec<[f32; 3]> = match r.read_normals() {
                    Some(n) => n.map(|n| crate::mesh_store::unit(std::array::from_fn(|r| turn[r][0] * n[0] + turn[r][1] * n[1] + turn[r][2] * n[2]))).collect(),
                    None => cc::smooth_normals(&pos, &idx),
                };
                let uv: Option<Vec<[f32; 2]>> = r.read_tex_coords(0).map(|t| t.into_f32().collect());
                let material = match (a.colour, p.material().index()) {
                    (Some(c), _) => Some(*plain.get_or_insert_with(|| push(out, "materials", one_colour(&a.name, c, paint)))),
                    (None, Some(i)) => Some(self.material(i, &a.name, paint, &blob, out)?),
                    (None, None) => None,
                };
                triangles += idx.len() / 3;
                prims.push(out.primitive(&pos, &nrm, uv.as_ref(), &idx, material));
            }
        }
        self.blob = blob;
        ensure!(!prims.is_empty(), "{} has nothing to see of {}", a.glb.display(), a.name);
        out.mesh(&a.name, prims);
        out.show_last();
        for k in ["extensionsUsed", "extensionsRequired"] {
            for x in self.json[k].as_array().into_iter().flatten() {
                if !out.doc[k].as_array().is_some_and(|l| l.contains(x)) {
                    push(out, k, x.clone());
                }
            }
        }
        Ok(triangles)
    }

    /// A material with its pictures, taken over once.
    fn material(&mut self, i: usize, name: &str, paint: Option<&Paint>, blob: &[u8], out: &mut Glb) -> Result<usize> {
        if let Some(&at) = self.made.get(&("materials", i)) {
            return Ok(at);
        }
        let mut m = self.json["materials"][i].clone();
        // the car's own are told by their names
        m["name"] = json!(format!("{name}: {}", m["name"].as_str().unwrap_or("material")));
        self.textures(&mut m, blob, out)?;
        if let Some(p) = paint {
            p.put(&mut m);
        }
        let at = push(out, "materials", m);
        self.made.insert(("materials", i), at);
        Ok(at)
    }

    fn textures(&mut self, v: &mut Value, blob: &[u8], out: &mut Glb) -> Result<()> {
        for (k, x) in v.as_object_mut().into_iter().flatten() {
            match x["index"].as_u64().filter(|_| k.ends_with("Texture")) {
                Some(i) => x["index"] = json!(self.texture(i as usize, blob, out)?),
                None if x.is_object() => self.textures(x, blob, out)?,
                None => {}
            }
        }
        Ok(())
    }

    fn texture(&mut self, i: usize, blob: &[u8], out: &mut Glb) -> Result<usize> {
        if let Some(&at) = self.made.get(&("textures", i)) {
            return Ok(at);
        }
        let mut t = self.json["textures"][i].clone();
        if let Some(s) = t["source"].as_u64().map(|s| s as usize) {
            t["source"] = json!(match self.made.get(&("images", s)) {
                Some(&at) => at,
                None => {
                    let mut image = self.json["images"][s].clone();
                    if let Some(v) = image["bufferView"].as_u64() {
                        let v = &self.json["bufferViews"][v as usize];
                        let (at, len) = (v["byteOffset"].as_u64().unwrap_or(0) as usize, v["byteLength"].as_u64().unwrap_or(0) as usize);
                        image["bufferView"] = json!(out.view(blob.get(at..at + len).context("an image past the glTF's end")?, None));
                    }
                    let at = push(out, "images", image);
                    self.made.insert(("images", s), at);
                    at
                }
            });
        }
        if let Some(s) = t["sampler"].as_u64() {
            t["sampler"] = json!(push(out, "samplers", self.json["samplers"][s as usize].clone()));
        }
        let at = push(out, "textures", t);
        self.made.insert(("textures", i), at);
        Ok(at)
    }
}

fn push(out: &mut Glb, list: &str, v: Value) -> usize {
    if !out.doc[list].is_array() {
        out.doc[list] = json!([]);
    }
    let l = out.doc[list].as_array_mut().unwrap();
    l.push(v);
    l.len() - 1
}

fn one_colour(name: &str, c: [f32; 4], paint: Option<&Paint>) -> Value {
    let mut m = json!({ "name": name, "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": c, "metallicFactor": 0.2, "roughnessFactor": 0.5 } });
    if c[3] < 1.0 {
        m["alphaMode"] = json!("BLEND");
    }
    if let Some(p) = paint {
        p.put(&mut m);
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    const SQUARE: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
    const UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

    fn car() -> Vec<u8> {
        let mut g = Glb::default();
        g.doc["materials"] = json!([{ "name": "drawable0_shader0", "pbrMetallicRoughness": { "baseColorFactor": [0.0, 0.25, 0.0, 1.0] } }]);
        for name in ["bonnet", "bodyshell"] {
            let p = g.primitive(&SQUARE, &[[0.0, 0.0, 1.0]; 4], None, &[0, 1, 2, 0, 2, 3], Some(0));
            g.mesh(name, vec![p]);
        }
        g.finish("test").unwrap()
    }

    fn model(bones: &[&str]) -> Model {
        Model::bare(bones)
    }

    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("vcs-fitted-{}-{name}.glb", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        path
    }

    #[test]
    fn an_upgrade_takes_the_place_of_what_it_hides() {
        // an upgrade of two meshes, one with a picture, of which one is meant; mirrored and moved
        let mut g = Glb::default();
        let view = g.view(b"picture", None);
        g.doc["images"] = json!([{ "bufferView": view, "mimeType": "image/png" }]);
        g.doc["samplers"] = json!([{ "wrapS": 10497 }]);
        g.doc["textures"] = json!([{ "source": 0, "sampler": 0 }]);
        g.doc["materials"] = json!([{ "name": "a" }, { "name": "drawable0_shader3", "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } }]);
        for (name, material) in [("other", 0), ("hood", 1)] {
            let p = g.primitive(&SQUARE, &[[0.0, 0.0, 1.0]; 4], Some(&UV.to_vec()), &[0, 1, 2, 0, 2, 3], Some(material));
            g.mesh(name, vec![p]);
        }
        let path = file("hood", &g.finish("test").unwrap());
        let mirrored = vec![-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 2.0, 0.0, 1.0];
        // the car is green, the upgrade was looked at on a red one
        let add = |name: &str, colour| Add { name: name.into(), glb: path.clone(), pieces: vec!["hood".into()], matrix: Some(mirrored.clone()), colour };
        let plan = Plan { hide: vec![vicerpf_core::hash::joaat("bonnet")], add: vec![add("futo_bonnet_a", None), add("plain", Some([0.5, 0.0, 0.0, 0.5])), add("chrome", Some([0.9, 0.9, 0.9, 1.0]))], paint: Some(vec![0.501, 0.0, 0.0]) };
        let mut m = model(&["chassis", "bonnet", "bodyshell"]);
        m.shaders = vec![vec![crate::vehicle::PAINT]];
        let (done, report) = dress(&m, &car(), &plan).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(report, json!({ "hidden": 2, "added": 6 }));

        let g = gltf::Gltf::from_slice(&done).unwrap();
        let blob = g.blob.clone().unwrap();
        let shown: Vec<_> = g.document.default_scene().unwrap().nodes().filter_map(|n| n.mesh()).map(|m| m.name().unwrap().to_owned()).collect();
        assert_eq!(shown, ["bodyshell", "futo_bonnet_a", "plain", "chrome"]);
        let hood = g.document.meshes().find(|m| m.name() == Some("futo_bonnet_a")).unwrap();
        let p = hood.primitives().next().unwrap();
        let r = p.reader(|_| Some(&blob));
        assert_eq!(r.read_positions().unwrap().collect::<Vec<_>>(), [[5.0, 2.0, 0.0], [4.0, 2.0, 0.0], [4.0, 3.0, 0.0], [5.0, 3.0, 0.0]]);
        // mirrored, it still faces the same way
        assert_eq!(r.read_indices().unwrap().into_u32().collect::<Vec<_>>(), [0, 2, 1, 0, 3, 2]);
        assert_eq!(r.read_normals().unwrap().next().unwrap(), [0.0, 0.0, 1.0]);
        // its picture came along, and its name isn't taken for one of the car's own
        assert_eq!(p.material().name(), Some("futo_bonnet_a: drawable0_shader3"));
        let picture = p.material().pbr_metallic_roughness().base_color_texture().unwrap().texture().source().source();
        let gltf::image::Source::View { view, .. } = picture else { panic!("no picture") };
        assert_eq!(&blob[view.offset()..view.offset() + view.length()], b"picture");
        // what had the paint has the car's, nothing else
        let colour = |name: &str| g.document.materials().find(|m| m.name() == Some(name)).map(|m| (m.pbr_metallic_roughness().base_color_factor(), m.alpha_mode())).unwrap();
        assert_eq!(colour("plain"), ([0.0, 0.25, 0.0, 0.5], gltf::material::AlphaMode::Blend));
        assert_eq!(colour("chrome"), ([0.9, 0.9, 0.9, 1.0], gltf::material::AlphaMode::Opaque));

        // materials that say nothing of a colour stay as they are, and the glTF can be read
        let all = file("vents", &{
            let mut g = Glb::default();
            g.doc["materials"] = json!([{ "name": "b", "pbrMetallicRoughness": { "roughnessFactor": 0.8 } }, { "name": "c" }]);
            for i in 0..2 {
                let p = g.primitive(&SQUARE, &[[0.0, 0.0, 1.0]; 4], None, &[0, 1, 2, 0, 2, 3], Some(i));
                g.mesh("vents", vec![p]);
            }
            g.finish("test").unwrap()
        });
        let plan = Plan { hide: vec![], add: vec![Add { name: "v".into(), glb: all.clone(), pieces: vec![], matrix: None, colour: None }], paint: Some(vec![1.0, 1.0, 1.0]) };
        let (done, _) = dress(&m, &car(), &plan).unwrap();
        std::fs::remove_file(&all).unwrap();
        let g = gltf::Gltf::from_slice(&done).unwrap();
        let names: Vec<_> = g.document.materials().filter_map(|m| m.name().map(str::to_owned)).collect();
        assert_eq!(names, ["drawable0_shader0", "v: b", "v: c"]);
    }

    /// On a car that isn't in pieces a bone's triangles are told by their joints.
    #[test]
    fn a_bone_of_a_skinned_car_is_hidden() {
        let mut g = Glb::default();
        let pos = [SQUARE, SQUARE].concat();
        let mut p = g.primitive(&pos, &[[0.0, 0.0, 1.0]; 8], None, &[0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], None);
        let joints: Vec<u8> = (0..8).flat_map(|v| [(v / 4) as u8, 0, 0, 0]).collect();
        let view = g.view(&joints, None);
        g.accessors.push(json!({ "bufferView": view, "componentType": 5121, "count": 8, "type": "VEC4" }));
        p["attributes"]["JOINTS_0"] = json!(g.accessors.len() - 1);
        p["attributes"]["WEIGHTS_0"] = json!(g.floats(&[[1.0f32, 0.0, 0.0, 0.0]; 8], false));
        g.mesh("body", vec![p]);
        g.nodes[0]["skin"] = json!(0);
        g.nodes.push(json!({ "name": "bodyshell" }));
        g.nodes.push(json!({ "name": "boot" }));
        g.doc["skins"] = json!([{ "joints": [1, 2] }]);
        let car = g.finish("test").unwrap();

        let m = model(&["bodyshell", "boot"]);
        let hide = |bones: &[&str]| {
            let plan = Plan { hide: bones.iter().map(|b| vicerpf_core::hash::joaat(b)).collect(), add: Vec::new(), paint: None };
            let (done, report) = dress(&m, &car, &plan).unwrap();
            let g = gltf::Gltf::from_slice(&done).unwrap();
            let blob = g.blob.clone().unwrap();
            let left: Vec<u32> = g.document.nodes().filter_map(|n| n.mesh()).flat_map(|m| m.primitives().flat_map(|p| p.reader(|_| Some(&blob)).read_indices().unwrap().into_u32().collect::<Vec<_>>()).collect::<Vec<_>>()).collect();
            (left, report["hidden"].as_u64().unwrap())
        };
        assert_eq!(hide(&["boot"]), (vec![0, 1, 2, 0, 2, 3], 2));
        assert_eq!(hide(&["spoiler"]), (vec![0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7], 0));
        // all of it: the node stays, without a mesh
        assert_eq!(hide(&["boot", "bodyshell"]), (vec![], 4));
    }
}
