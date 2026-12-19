//! Car conversion: a car model from outside the game (glTF/GLB or OBJ) made into parts for a donor GTA VI car.
//!
//! 1. Read the model: every node's transform baked in, glTF's y up turned to the game's z up as vicerpf does
//!    (game = x, -z, y). Each primitive keeps the names of its node, the node's parent, its mesh and its material.
//! 2. Tell each primitive's kind from those names: paint (body panels), glass, wheel (tyre, rim, brake), or other.
//! 3. Turn it to face the game's +y: along its longest side, front told by named parts (head lights, windscreen,
//!    "front") against rear ones (tail lights, boot, "rear"); without names, glTF's own rule (the front faces +z).
//! 4. Find its four wheels (wheel-named triangles below the middle of the car, grouped by corner).
//! 5. Fit it onto the donor: by default each axis scaled so its wheels land on the donor's wheel bones (track,
//!    wheelbase, and tyre radius for the height), then moved there.
//! 6. Sort it by finish (paint, glass, metal, plastic, rubber, lamps) and by what opens (doors, bonnet, boot), and
//!    write a glTF a group. The Part Editor puts them on the donor in place of its body (parts.rs); the donor's wheels,
//!    which are models of their own, stay.
//!
//! Not done here: textures, the vehicle's collision and its ray-tracing copy, which keep the donor's shape, and the
//! wheel bones (the donor's wheelbase stays).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};

// ---- the model in ----

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Paint,
    Glass,
    Other,
    Wheel,
}

/// A primitive of the imported model, in the game's axes (z up), in metres as the file has them.
pub(crate) struct Part {
    pub(crate) name: String,
    kind: Kind,
    pub(crate) material: String,
    /// the material's colour and how metallic it is, when the file says
    colour: Option<([f32; 4], f32)>,
    pub(crate) pos: Vec<[f32; 3]>,
    pub(crate) nrm: Vec<[f32; 3]>,
    pub(crate) uv: Option<Vec<[f32; 2]>>,
    pub(crate) idx: Vec<u32>,
    /// a livery's picture (its file's bytes, PNG or JPEG): the base colour texture of a material named for a livery
    pub(crate) picture: Option<Picture>,
}

/// A picture's file bytes, shared by the parts that use it.
pub(crate) type Picture = std::sync::Arc<Vec<u8>>;

/// Whether a material is a livery's: pictures printed on the car (Forza's `livery_sticker`, a converted car's "Livery").
pub(crate) fn is_livery(material: &str) -> bool {
    material.to_lowercase().contains("livery")
}

pub(crate) type Mat4 = [[f32; 4]; 4];
pub(crate) const IDENTITY: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

/// a * b, column-major as glTF writes matrices
pub(crate) fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    std::array::from_fn(|c| std::array::from_fn(|r| (0..4).map(|k| a[k][r] * b[c][k]).sum()))
}
pub(crate) fn apply(m: &Mat4, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|r| m[0][r] * p[0] + m[1][r] * p[1] + m[2][r] * p[2] + m[3][r])
}
/// The inverse transpose of the upper 3x3 (for normals) and its determinant.
pub(crate) fn normal_matrix(m: &Mat4) -> ([[f32; 3]; 3], f32) {
    let a = |r: usize, c: usize| m[c][r];
    let det = a(0, 0) * (a(1, 1) * a(2, 2) - a(1, 2) * a(2, 1)) - a(0, 1) * (a(1, 0) * a(2, 2) - a(1, 2) * a(2, 0))
        + a(0, 2) * (a(1, 0) * a(2, 1) - a(1, 1) * a(2, 0));
    let inv_det = if det.abs() > 1e-20 { 1.0 / det } else { 0.0 };
    // cofactor matrix / det = inverse transpose
    let cof = |r: usize, c: usize| {
        let (r1, r2) = ((r + 1) % 3, (r + 2) % 3);
        let (c1, c2) = ((c + 1) % 3, (c + 2) % 3);
        (a(r1, c1) * a(r2, c2) - a(r1, c2) * a(r2, c1)) * inv_det
    };
    (std::array::from_fn(|r| std::array::from_fn(|c| cof(r, c))), det)
}
pub(crate) fn normalize(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 1.0] }
}
/// glTF's y up to the game's z up, as vicerpf converts (its glTF is game (x, z, -y))
pub(crate) fn to_game(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[2], v[1]]
}
pub(crate) fn to_gltf(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}

/// Area-weighted vertex normals of a triangle list.
pub(crate) fn smooth_normals(pos: &[[f32; 3]], idx: &[u32]) -> Vec<[f32; 3]> {
    let mut n = vec![[0f32; 3]; pos.len()];
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let (u, v) = (sub(b, a), sub(c, a));
        let f = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        for &i in t {
            for k in 0..3 {
                n[i as usize][k] += f[k];
            }
        }
    }
    n.into_iter().map(normalize).collect()
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn read_gltf(path: &Path, skipped: &mut Vec<String>) -> Result<Vec<Part>> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let g = gltf::Gltf::from_slice(&bytes).map_err(|e| {
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 20)]);
        if text.contains("KHR_draco_mesh_compression") || text.contains("EXT_meshopt_compression") {
            anyhow::anyhow!("the glTF is compressed (Draco or meshopt), which is not read: export it again without compression ({e})")
        } else {
            anyhow::anyhow!("reading the glTF: {e}")
        }
    })?;
    let buffers = gltf::import_buffers(&g.document, path.parent(), g.blob.clone()).context("the glTF's buffers")?;
    let doc = &g.document;
    let scene = doc.default_scene().or_else(|| doc.scenes().next()).context("the glTF has no scene")?;

    // every node's matrix in the scene, and its parent
    let mut world: HashMap<usize, Mat4> = HashMap::new();
    let mut parent: HashMap<usize, usize> = HashMap::new();
    let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, IDENTITY)).collect();
    while let Some((n, up)) = stack.pop() {
        let m = mul(&up, &n.transform().matrix());
        world.insert(n.index(), m);
        for c in n.children() {
            parent.insert(c.index(), n.index());
            stack.push((c, m));
        }
    }

    let mut parts = Vec::new();
    for node in doc.nodes() {
        let (Some(mesh), Some(node_m)) = (node.mesh(), world.get(&node.index()).copied()) else { continue };
        // a skinned mesh's node transform does not count (glTF): its rest pose is its first joint's matrix times that
        // joint's inverse bind matrix
        let m = match node.skin() {
            Some(skin) => {
                let ibm = skin.reader(|b| Some(&buffers[b.index()])).read_inverse_bind_matrices().and_then(|mut i| i.next()).unwrap_or(IDENTITY);
                match skin.joints().next().and_then(|j| world.get(&j.index())) {
                    Some(jm) => mul(jm, &ibm),
                    None => node_m,
                }
            }
            None => node_m,
        };
        let (nm, det) = normal_matrix(&m);
        let parent_name = parent.get(&node.index()).and_then(|&p| doc.nodes().nth(p)).and_then(|p| p.name().map(str::to_owned)).unwrap_or_default();
        for prim in mesh.primitives() {
            let mat_name = prim.material().name().unwrap_or("").to_owned();
            let name = format!("{} | {} | {} | {}", node.name().unwrap_or(""), parent_name, mesh.name().unwrap_or(""), mat_name);
            if prim.mode() != gltf::mesh::Mode::Triangles {
                skipped.push(format!("{name}: not a triangle list ({:?})", prim.mode()));
                continue;
            }
            let reader = prim.reader(|b| Some(&buffers[b.index()]));
            let Some(ps) = reader.read_positions() else { continue };
            let pos: Vec<[f32; 3]> = ps.map(|p| to_game(apply(&m, p))).collect();
            let mut idx: Vec<u32> = match reader.read_indices() {
                Some(i) => i.into_u32().collect(),
                None => (0..pos.len() as u32).collect(),
            };
            idx.truncate(idx.len() / 3 * 3);
            if idx.iter().any(|&i| i as usize >= pos.len()) {
                skipped.push(format!("{name}: indices past its vertices"));
                continue;
            }
            if det < 0.0 {
                for t in idx.chunks_exact_mut(3) {
                    t.swap(1, 2);
                }
            }
            let nrm = match reader.read_normals() {
                Some(ns) => ns.map(|n| to_game(normalize(std::array::from_fn(|r| nm[r][0] * n[0] + nm[r][1] * n[1] + nm[r][2] * n[2])))).collect(),
                None => smooth_normals(&pos, &idx),
            };
            let uv: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
            let picture = if is_livery(&mat_name) && uv.is_some() { base_picture(&prim.material(), &buffers, path.parent()) } else { None };
            let mut kind = classify(node.name().unwrap_or(""), &parent_name, mesh.name().unwrap_or(""), &mat_name);
            let (pbr, blend) = (prim.material().pbr_metallic_roughness(), prim.material().alpha_mode() == gltf::material::AlphaMode::Blend);
            // a textured material of our own says what colour it is on the whole (write_glb)
            let own = prim.material().extras().as_ref().and_then(|e| serde_json::from_str::<Value>(e.get()).ok()).and_then(|e| serde_json::from_value(e["colour"].clone()).ok());
            let colour = prim.material().index().map(|_| (own.unwrap_or(pbr.base_color_factor()), pbr.metallic_factor()));
            if kind == Kind::Other && blend && pbr.base_color_factor()[3] < 0.7 {
                kind = Kind::Glass;
            }
            parts.push(Part { name, kind, material: mat_name, colour, pos, nrm, uv, idx, picture });
        }
    }
    Ok(parts)
}

/// The file bytes of a material's base colour picture: in the .glb's buffers, or a file beside the glTF.
fn base_picture(m: &gltf::Material, buffers: &[gltf::buffer::Data], folder: Option<&Path>) -> Option<Picture> {
    let t = m.pbr_metallic_roughness().base_color_texture()?;
    let bytes = match t.texture().source().source() {
        gltf::image::Source::View { view, .. } => buffers.get(view.buffer().index())?.get(view.offset()..view.offset() + view.length())?.to_vec(),
        gltf::image::Source::Uri { uri, .. } if !uri.starts_with("data:") => std::fs::read(folder?.join(uri.replace("%20", " "))).ok()?,
        _ => return None,
    };
    Some(std::sync::Arc::new(bytes))
}

pub(crate) fn read_obj(path: &Path) -> Result<Vec<Part>> {
    let (models, materials) = tobj::load_obj(path, &tobj::LoadOptions { triangulate: true, single_index: true, ignore_points: true, ignore_lines: true, ..Default::default() })
        .with_context(|| format!("reading {}", path.display()))?;
    let materials = materials.unwrap_or_default();
    let mut parts = Vec::new();
    for m in models {
        let mesh = &m.mesh;
        // OBJ has no up axis of its own: taken as y up, as most exporters write it
        let pos: Vec<[f32; 3]> = mesh.positions.chunks_exact(3).map(|p| to_game([p[0], p[1], p[2]])).collect();
        let idx = mesh.indices.clone();
        let nrm = if mesh.normals.len() == mesh.positions.len() {
            mesh.normals.chunks_exact(3).map(|n| to_game(normalize([n[0], n[1], n[2]]))).collect()
        } else {
            smooth_normals(&pos, &idx)
        };
        // an OBJ's v runs up, the game's and glTF's down
        let uv = (mesh.texcoords.len() / 2 == pos.len() && !pos.is_empty()).then(|| mesh.texcoords.chunks_exact(2).map(|t| [t[0], 1.0 - t[1]]).collect());
        let mat_name = mesh.material_id.and_then(|i| materials.get(i)).map(|m| m.name.clone()).unwrap_or_default();
        let kind = classify(&m.name, "", "", &mat_name);
        parts.push(Part { name: format!("{} | | | {}", m.name, mat_name), kind, material: mat_name, colour: None, pos, nrm, uv, idx, picture: None });
    }
    Ok(parts)
}

/// The words of a name: split at anything not a letter or digit and where lower case turns to upper case.
fn words(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if !ch.is_alphanumeric() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = false;
            continue;
        }
        if ch.is_uppercase() && prev_lower && !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
        prev_lower = ch.is_lowercase() || ch.is_ascii_digit();
        cur.extend(ch.to_lowercase());
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn any_word(ws: &[String], starts: &[&str]) -> bool {
    ws.iter().any(|w| starts.iter().any(|s| w.starts_with(s)))
}

const WHEEL: &[&str] = &["wheel", "tire", "tyre", "rim", "caliper", "hub", "rotor", "lugnut", "brake", "disc", "disk", "spoke"];
const NOT_WHEEL: &[&str] = &["steer", "light", "lamp", "brakelight", "spare", "pedal", "interior", "seat", "dash"];
const GLASS: &[&str] = &["glass", "window", "windshield", "windscreen", "windo"];
const NOT_GLASS: &[&str] = &["gasket", "frame", "trim", "seal", "rubber", "wiper", "regulator"];
const PAINT_MAT: &[&str] = &["paint", "carpaint", "body", "color", "colour", "livery", "lacquer", "primary", "secondary"];
const PAINT_NODE: &[&str] = &["body", "panel", "door", "hood", "bonnet", "fender", "wing", "bumper", "roof", "trunk", "boot", "quarter", "pillar", "sill", "skirt", "spoiler", "shell", "chassis"];
const OTHER: &[&str] = &[
    "light", "lamp", "interior", "seat", "dash", "chrome", "metal", "plastic", "rubber", "mirror", "carbon", "leather", "fabric", "grill",
    "grille", "mechanical", "engine", "exhaust", "under", "plate", "license", "licence", "badge", "logo", "emblem", "handle", "gasket", "trim",
    "black", "floor", "pedal", "wiper", "steer", "signal", "indicator", "reflector", "neon", "emissive", "decal",
];
/// Matched anywhere in a word ("Taillights", "Brakelight", "Headlamp").
const OTHER_IN: &[&str] = &["light", "lamp", "interior", "chrome", "mirror", "grill", "signal", "emblem", "badge", "logo", "exhaust", "engine"];

fn other_word(ws: &[String]) -> bool {
    any_word(ws, OTHER) || ws.iter().any(|w| OTHER_IN.iter().any(|s| w.contains(s)))
}

/// The finish a mesh `node` with a material `material` gets from its names alone, or "wheel".
pub(crate) fn names_say(node: &str, material: &str) -> &'static str {
    let kind = classify(node, "", node, material);
    if kind == Kind::Wheel {
        return "wheel";
    }
    finish(&Part { name: format!("{node} |  | {node} | {material}"), kind, material: material.into(), colour: None, pos: vec![], nrm: vec![], uv: None, idx: vec![], picture: None })
}

/// Whether a name has a word that says where on a car something is, or what it opens with.
pub(crate) fn names_place(name: &str) -> bool {
    let ws = words(name);
    any_word(&ws, FRONT) || any_word(&ws, REAR) || any_word(&ws, &["door", "hatch", "tailgate", "bootlid"])
}

/// A primitive's kind from its names: its node's, its node's parent's, its mesh's and its material's.
fn classify(node: &str, parent: &str, mesh: &str, material: &str) -> Kind {
    let mw = words(material);
    let nw: Vec<String> = words(node).into_iter().chain(words(mesh)).collect();
    let pw = words(parent);
    let all: Vec<String> = mw.iter().chain(&nw).chain(&pw).cloned().collect();
    // a word in the list, or one of the short ones exactly (brake, disc: "brakelight" is a light)
    let wheelish = |ws: &[String]| {
        ws.iter().any(|w| WHEEL.iter().any(|s| if s.len() <= 5 { w == s || w.starts_with(s) && w[s.len()..].chars().all(|c| c.is_ascii_digit() || c == 's') } else { w.starts_with(s) }))
            && !any_word(ws, NOT_WHEEL)
    };
    if (wheelish(&mw) || wheelish(&nw) || wheelish(&pw)) && !any_word(&all, NOT_WHEEL) {
        return Kind::Wheel;
    }
    if any_word(&mw, GLASS) && !any_word(&mw, NOT_GLASS) {
        return Kind::Glass;
    }
    if any_word(&mw, PAINT_MAT) && !other_word(&mw) {
        return Kind::Paint;
    }
    if other_word(&mw) {
        return Kind::Other;
    }
    // the material says nothing: the node's and mesh's names
    if any_word(&nw, GLASS) && !any_word(&nw, NOT_GLASS) {
        return Kind::Glass;
    }
    if any_word(&nw, PAINT_NODE) && !other_word(&nw) {
        return Kind::Paint;
    }
    Kind::Other
}

// ---- orientation, wheels, fit ----

pub(crate) fn bbox<'a>(ps: impl Iterator<Item = &'a [f32; 3]>) -> Option<([f32; 3], [f32; 3])> {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    let mut any = false;
    for p in ps {
        any = true;
        for a in 0..3 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    any.then_some((lo, hi))
}

fn rotate_z(parts: &mut [Part], quarter_turns: u32) {
    let f = |v: [f32; 3]| match quarter_turns % 4 {
        1 => [-v[1], v[0], v[2]],
        2 => [-v[0], -v[1], v[2]],
        3 => [v[1], -v[0], v[2]],
        _ => v,
    };
    for p in parts.iter_mut() {
        p.pos.iter_mut().for_each(|v| *v = f(*v));
        p.nrm.iter_mut().for_each(|v| *v = f(*v));
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Orientation {
    /// quarter turns about the up axis applied in all (0 to 3, a quarter turn = 90 degrees counter-clockwise)
    pub quarter_turns: u32,
    /// how the front was told: "names", "gltf" (glTF's rule: the front faces +z), "asked" (--yaw) or "unknown"
    pub front_from: String,
    pub along_x: bool,
}

const FRONT: &[&str] = &["head", "front", "windshield", "windscreen", "bonnet", "hood", "grill", "grille", "frontbumper"];
const REAR: &[&str] = &["tail", "rear", "back", "boot", "trunk", "exhaust", "reverse", "brakelight", "stoplight"];

/// Turns the model so its length lies along y and its front faces +y; `extra` quarter turns after that.
fn orient(parts: &mut [Part], extra: Option<u32>) -> Orientation {
    let b = bbox(parts.iter().flat_map(|p| p.pos.iter())).unwrap_or(([0.0; 3], [0.0; 3]));
    let along_x = b.1[0] - b.0[0] > (b.1[1] - b.0[1]) * 1.1;
    let mut turns = 0;
    if along_x {
        rotate_z(parts, 1);
        turns = 1;
    }
    // front against rear: where the named parts lie along y
    let mut f = (0f64, 0usize);
    let mut r = (0f64, 0usize);
    for p in parts.iter() {
        let ws = words(&p.name);
        let Some(pb) = bbox(p.pos.iter()) else { continue };
        let cy = (pb.0[1] + pb.1[1]) as f64 / 2.0;
        let (isf, isr) = (any_word(&ws, FRONT), any_word(&ws, REAR));
        if isf && !isr {
            f = (f.0 + cy, f.1 + 1);
        } else if isr && !isf {
            r = (r.0 + cy, r.1 + 1);
        }
    }
    let front_from;
    if f.1 > 0 && r.1 > 0 {
        front_from = "names";
        if f.0 / (f.1 as f64) < r.0 / (r.1 as f64) {
            rotate_z(parts, 2);
            turns += 2;
        }
    } else if !along_x {
        // glTF: "the front of an asset faces +Z", which is the game's -y
        front_from = "gltf";
        rotate_z(parts, 2);
        turns += 2;
    } else {
        front_from = "unknown";
    }
    let mut o = Orientation { quarter_turns: turns % 4, front_from: front_from.into(), along_x };
    if let Some(e) = extra {
        if e % 4 != 0 {
            rotate_z(parts, e);
            o.quarter_turns = (o.quarter_turns + e) % 4;
            o.front_from = format!("{front_from}, then {} quarter turn(s) asked", e % 4);
        }
    }
    o
}

#[derive(Serialize, Clone, Copy, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Wheel {
    pub centre: [f32; 3],
    pub radius: f32,
}

/// The four wheels, in the order left front, right front, left rear, right rear (left is -x, front +y).
pub type Wheels = [Wheel; 4];

fn corner(c: [f32; 3], mid: [f32; 3]) -> usize {
    (if c[0] < mid[0] { 0 } else { 1 }) + if c[1] >= mid[1] { 0 } else { 2 }
}

/// The model's wheels: the triangles of its wheel parts below the middle of its height, by corner. Wheel-named
/// triangles above that are taken as not wheels (other).
fn find_wheels(parts: &mut [Part]) -> Option<Wheels> {
    let all = bbox(parts.iter().flat_map(|p| p.pos.iter()))?;
    let mid: [f32; 3] = std::array::from_fn(|a| (all.0[a] + all.1[a]) / 2.0);
    let zcut = all.0[2] + 0.55 * (all.1[2] - all.0[2]);
    let grow = |slot: &mut Option<([f32; 3], [f32; 3])>, tb: ([f32; 3], [f32; 3])| {
        *slot = Some(match *slot {
            Some(b) => (std::array::from_fn(|a| b.0[a].min(tb.0[a])), std::array::from_fn(|a| b.1[a].max(tb.1[a]))),
            None => tb,
        });
    };
    // per corner: every wheel triangle, and the tyres' alone (the radius, where tyres are named)
    let mut boxes: [Option<([f32; 3], [f32; 3])>; 4] = [None; 4];
    let mut tyres: [Option<([f32; 3], [f32; 3])>; 4] = [None; 4];
    for p in parts.iter_mut().filter(|p| p.kind == Kind::Wheel) {
        let Some(pb) = bbox(p.pos.iter()) else { continue };
        let c: [f32; 3] = std::array::from_fn(|a| (pb.0[a] + pb.1[a]) / 2.0);
        if c[2] > zcut {
            p.kind = Kind::Other;
            continue;
        }
        let tyre = any_word(&words(&p.name), &["tire", "tyre"]);
        // a part may hold more than one wheel: by triangle
        for t in p.idx.chunks_exact(3) {
            let tri = [p.pos[t[0] as usize], p.pos[t[1] as usize], p.pos[t[2] as usize]];
            let tc: [f32; 3] = std::array::from_fn(|a| (tri[0][a] + tri[1][a] + tri[2][a]) / 3.0);
            let k = corner(tc, mid);
            let tb = bbox(tri.iter()).unwrap();
            grow(&mut boxes[k], tb);
            if tyre {
                grow(&mut tyres[k], tb);
            }
        }
    }
    let mut out = [Wheel { centre: [0.0; 3], radius: 0.0 }; 4];
    for k in 0..4 {
        let b = tyres[k].or(boxes[k])?;
        // the height alone: a wheel's axle is level, but a front wheel may be modelled steered
        out[k] = Wheel { centre: std::array::from_fn(|a| (b.0[a] + b.1[a]) / 2.0), radius: (b.1[2] - b.0[2]) / 2.0 };
    }
    Some(out)
}

fn track(w: &Wheels) -> f32 {
    ((w[1].centre[0] - w[0].centre[0]) + (w[3].centre[0] - w[2].centre[0])) / 2.0
}
fn wheelbase(w: &Wheels) -> f32 {
    ((w[0].centre[1] + w[1].centre[1]) - (w[2].centre[1] + w[3].centre[1])) / 2.0
}
fn centre(w: &Wheels) -> [f32; 3] {
    std::array::from_fn(|a| w.iter().map(|x| x.centre[a]).sum::<f32>() / 4.0)
}
fn radius(w: &Wheels) -> f32 {
    w.iter().map(|x| x.radius).sum::<f32>() / 4.0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Fit {
    /// each axis scaled so the wheels land on the donor's: track (x), wheelbase (y), tyre radius (z)
    Wheels,
    /// one scale, from the wheelbase; wheels centred on the donor's
    Uniform,
    /// each axis scaled to the donor body's box
    Bounds,
    /// no scale; moved onto the donor's wheels (or its box)
    None,
}

impl std::str::FromStr for Fit {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        Ok(match s {
            "wheels" => Fit::Wheels,
            "uniform" => Fit::Uniform,
            "bounds" => Fit::Bounds,
            "none" => Fit::None,
            _ => bail!("--fit is wheels, uniform, bounds or none"),
        })
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FitReport {
    pub mode: Fit,
    pub scale: [f32; 3],
    /// p' = (p - from) * scale + to
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub warnings: Vec<String>,
}

// ---- the donor ----

/// What the converter needs of the donor car, from vicerpf's glTF of its `_hi` fragment (with its wheels) and the
/// fragment's own layout.
pub struct Donor {
    pub wheels: Option<Wheels>,
    pub body: ([f32; 3], [f32; 3]),
}

/// A glTF read for its triangles (game axes): per primitive its material, vertices and the mesh's name.
struct GlbPrims {
    prims: Vec<(String, usize, Vec<[f32; 3]>)>,
    /// world positions of named nodes (game axes)
    nodes: HashMap<String, [f32; 3]>,
}

fn read_vicerpf_glb(bytes: &[u8]) -> Result<GlbPrims> {
    let g = gltf::Gltf::from_slice(bytes).context("reading the donor's glTF")?;
    let buffers = gltf::import_buffers(&g.document, None, g.blob.clone()).context("the donor glTF's buffers")?;
    let doc = &g.document;
    let mut nodes = HashMap::new();
    if let Some(scene) = doc.default_scene().or_else(|| doc.scenes().next()) {
        let mut stack: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, IDENTITY)).collect();
        while let Some((n, up)) = stack.pop() {
            let m = mul(&up, &n.transform().matrix());
            if let Some(name) = n.name() {
                nodes.insert(name.to_owned(), to_game([m[3][0], m[3][1], m[3][2]]));
            }
            stack.extend(n.children().map(|c| (c, m)));
        }
    }
    let mut prims = Vec::new();
    for mesh in doc.meshes() {
        for p in mesh.primitives() {
            let r = p.reader(|b| Some(&buffers[b.index()]));
            let Some(ps) = r.read_positions() else { continue };
            prims.push((mesh.name().unwrap_or("").to_owned(), p.material().index().unwrap_or(usize::MAX), ps.map(to_game).collect()));
        }
    }
    Ok(GlbPrims { prims, nodes })
}

/// The donor's wheels: centres at its wheel bones (`wheel_lf`, `wheel_rf`, `wheel_lr`, `wheel_rr`), radius from the
/// wheel models vicerpf hung there (drawables after the first), else 0.35 m.
fn donor_wheels(g: &GlbPrims) -> Option<Wheels> {
    let names = ["wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr"];
    let mut out = [Wheel { centre: [0.0; 3], radius: 0.35 }; 4];
    for (k, n) in names.iter().enumerate() {
        out[k].centre = *g.nodes.get(*n)?;
    }
    // wheel models: meshes named <entry>_<n>, n >= 1
    let mut r: [f32; 4] = [0.0; 4];
    for (name, _, ps) in &g.prims {
        let n = name.rsplit('_').next().and_then(|s| s.parse::<u32>().ok());
        if !matches!(n, Some(n) if n >= 1) {
            continue;
        }
        let Some(b) = bbox(ps.iter()) else { continue };
        let c: [f32; 3] = std::array::from_fn(|a| (b.0[a] + b.1[a]) / 2.0);
        let k = (0..4).min_by(|&x, &y| dist2(out[x].centre, c).total_cmp(&dist2(out[y].centre, c))).unwrap();
        r[k] = r[k].max((b.1[2] - b.0[2]) / 2.0);
    }
    for k in 0..4 {
        if r[k] > 0.05 {
            out[k].radius = r[k];
        }
    }
    Some(out)
}

fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).powi(2)).sum()
}

/// The model, read, oriented, its wheels found and fitted onto the donor, in the donor's place.
struct Fitted {
    parts: Vec<Part>,
    model: Value,
    orientation: Orientation,
    wheels: Option<Wheels>,
    fit: FitReport,
}

fn load_and_fit(model: &Path, donor: Option<&Donor>, opt: &Options) -> Result<Fitted> {
    let ext = model.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut skipped = Vec::new();
    let mut parts = match ext.as_str() {
        "glb" | "gltf" => read_gltf(model, &mut skipped)?,
        "obj" => read_obj(model)?,
        "fbx" => bail!("FBX is not read: export the model to glTF binary (.glb) first (Blender: File > Export > glTF 2.0)"),
        _ => bail!("{}: a .glb, .gltf or .obj is read", model.display()),
    };
    parts.retain(|p| !p.idx.is_empty());
    ensure!(!parts.is_empty(), "the model has no triangles");
    let orientation = orient(&mut parts, opt.yaw);
    let wheels = find_wheels(&mut parts);

    let count = |k: Kind| parts.iter().filter(|p| p.kind == k).map(|p| p.idx.len() / 3).sum::<usize>();
    let model_report = json!({
        "file": model,
        "parts": parts.len(),
        "vertices": parts.iter().map(|p| p.pos.len()).sum::<usize>(),
        "triangles": parts.iter().map(|p| p.idx.len() / 3).sum::<usize>(),
        "trianglesByKind": { "paint": count(Kind::Paint), "glass": count(Kind::Glass), "other": count(Kind::Other), "wheel": count(Kind::Wheel) },
        "box": bbox(parts.iter().flat_map(|p| p.pos.iter())),
        "skipped": skipped,
        "partKinds": parts.iter().map(|p| json!({ "name": p.name, "kind": p.kind, "triangles": p.idx.len() / 3 })).collect::<Vec<_>>(),
    });

    // the fit
    let body = bbox(parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| p.pos.iter())).context("the model is only wheels")?;
    let mut warnings = Vec::new();
    let both = wheels.zip(donor.and_then(|d| d.wheels));
    let mode = match (opt.fit, both.is_some(), donor.is_some()) {
        (Some(m @ (Fit::Wheels | Fit::Uniform)), false, _) => {
            warnings.push(format!("{m:?} fit asked, but the wheels of {} were not found: fitted to the donor's box", if wheels.is_none() { "the model" } else { "the donor" }));
            Fit::Bounds
        }
        (Some(m), _, _) => m,
        (None, true, _) => Fit::Wheels,
        (None, false, true) => {
            warnings.push("the model's wheels were not found (no part named wheel/tyre/rim): fitted to the donor's box; pick wheel positions by hand or name the wheel parts".into());
            Fit::Bounds
        }
        (None, false, false) => Fit::None,
    };
    let (scale, from, to) = match (mode, both, donor) {
        (Fit::Wheels, Some((mw, dw)), _) => {
            let s = [track(&dw) / track(&mw), wheelbase(&dw) / wheelbase(&mw), radius(&dw) / radius(&mw)];
            (s, centre(&mw), centre(&dw))
        }
        (Fit::Uniform, Some((mw, dw)), _) => ([wheelbase(&dw) / wheelbase(&mw); 3], centre(&mw), centre(&dw)),
        (Fit::None, Some((mw, dw)), _) => ([1.0; 3], centre(&mw), centre(&dw)),
        (_, _, Some(d)) => {
            let s: [f32; 3] = if mode == Fit::Bounds { std::array::from_fn(|a| (d.body.1[a] - d.body.0[a]) / (body.1[a] - body.0[a]).max(1e-6)) } else { [1.0; 3] };
            let f = [(body.0[0] + body.1[0]) / 2.0, (body.0[1] + body.1[1]) / 2.0, body.0[2]];
            let t = [(d.body.0[0] + d.body.1[0]) / 2.0, (d.body.0[1] + d.body.1[1]) / 2.0, d.body.0[2]];
            (s, f, t)
        }
        _ => ([1.0; 3], [0.0; 3], [0.0; 3]),
    };
    ensure!(scale.iter().all(|s| s.is_finite() && *s > 0.0), "the fit came out as {scale:?}: the model's wheels or box are degenerate");
    let (smin, smax) = (scale.iter().cloned().fold(f32::MAX, f32::min), scale.iter().cloned().fold(f32::MIN, f32::max));
    if smax / smin > 1.2 {
        warnings.push(format!("the axes were scaled unevenly ({:.2}, {:.2}, {:.2}): a donor nearer this car's proportions would distort it less, or use --fit uniform", scale[0], scale[1], scale[2]));
    }
    if smax > 20.0 || smin < 0.05 {
        warnings.push(format!("scaled by {smin:.3} to {smax:.3}: the model is in other units (centimetres?) or not a car"));
    }
    let tf = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|a| (p[a] - from[a]) * scale[a] + to[a]) };
    for p in parts.iter_mut() {
        p.pos.iter_mut().for_each(|v| *v = tf(*v));
        p.nrm.iter_mut().for_each(|n| *n = normalize(std::array::from_fn(|a| n[a] / scale[a])));
    }
    if let Some(d) = donor {
        if let Some(nb) = bbox(parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| p.pos.iter())) {
            // either way: a body past the donor's has no shadow or collision there, one short of it leaves the donor's
            // shadow and collision where nothing is drawn (both seen as blocky light: run 6 taller, run 9 smaller)
            let sides: Vec<(f32, String)> = (0..3)
                .flat_map(|a| {
                    let axis = ["x", "y", "z"][a];
                    [(d.body.0[a] - nb.0[a], format!("-{axis}")), (nb.1[a] - d.body.1[a], format!("+{axis}"))]
                })
                .collect();
            let list = |v: Vec<String>| v.join(", ");
            let over: Vec<String> = sides.iter().filter(|(o, _)| *o > 0.25).map(|(o, side)| format!("{side} by {o:.2} m")).collect();
            let short: Vec<String> = sides.iter().filter(|(o, _)| *o < -0.25).map(|(o, side)| format!("{side} by {:.2} m", -o)).collect();
            if !over.is_empty() {
                warnings.push(format!(
                    "the fitted body reaches past the donor's ({}): the donor's collision and ray-tracing copy keep its old shape, so expect blocky light/shadow and collisions that don't match there",
                    list(over)
                ));
            }
            if !short.is_empty() {
                warnings.push(format!(
                    "the fitted body falls short of the donor's ({}): the donor's collision and ray-tracing copy keep its old shape, so expect the donor's shadow and blocky light where no body is drawn, and collisions with the missing part",
                    list(short)
                ));
            }
            // the donor's seats stay where they are: a much lower roof leaves the occupants' heads out in the open
            let low = d.body.1[2] - nb.1[2];
            if low > 0.15 {
                warnings.push(format!(
                    "the fitted roof is {low:.2} m below the donor's: the donor's seats stay, so the driver's and passengers' heads show through the roof; pick a donor whose roof is within 0.15 m (Suggest ranks by roof height)"
                ));
            }
        }
    }
    let wheels_after = wheels.map(|w| w.map(|x| Wheel { centre: tf(x.centre), radius: x.radius * scale[2] }));
    Ok(Fitted { parts, model: model_report, orientation, wheels: wheels_after, fit: FitReport { mode, scale, from, to, warnings } })
}

// ---- the parts ----

pub struct Options {
    pub fit: Option<Fit>,
    pub yaw: Option<u32>,
    /// a finish of the user's per material name, in place of the one `finish` gives; "none" leaves it out
    pub finishes: HashMap<String, String>,
}

/// The finishes a material can be given (`finish`'s), and "none".
/// "livery": printed with the material's own picture (it needs UVs and a base colour texture, or it goes as paint).
pub const FINISHES: [&str; 9] = ["paint", "glass", "headlight", "taillight", "metal", "rubber", "plastic", "livery", "none"];

impl Options {
    /// The finish of `p`: the user's for its material, else `finish`'s.
    fn finish_of<'a>(&'a self, p: &Part) -> &'a str {
        self.finishes.get(&p.material).map_or_else(|| finish(p), String::as_str)
    }
}

/// When nothing of the model is named as bodywork, the light or coloured parts are, or else everything; the warning
/// says so.
fn guess_paint(parts: &mut [Part], warnings: &mut Vec<String>) {
    if parts.iter().any(|p| p.kind == Kind::Paint) {
        return;
    }
    let bright = |p: &Part| p.colour.is_none_or(|(c, _)| c[..3].iter().cloned().fold(0.0, f32::max) > 0.1) && finish(p) == "plastic";
    let any = parts.iter().any(|p| p.kind == Kind::Other && bright(p));
    for p in parts.iter_mut().filter(|p| p.kind == Kind::Other) {
        if !any || bright(p) {
            p.kind = Kind::Paint;
        }
    }
    warnings.push("No part of the model is named as bodywork: the finishes are guesses.".into());
}

/// Each material of `model` as `split` takes it: its triangles, the finish it gets, and whether it is a wheel (the
/// donor's wheels stay).
pub fn materials(model: &Path, opt: &Options) -> Result<Value> {
    let mut f = load_and_fit(model, None, opt)?;
    guess_paint(&mut f.parts, &mut f.fit.warnings);
    let mut by: std::collections::BTreeMap<String, (usize, usize, &str, bool, Option<[f32; 4]>)> = Default::default();
    for p in &f.parts {
        let m = by.entry(p.material.clone()).or_insert((0, 0, finish(p), true, p.colour.map(|c| c.0)));
        m.0 += 1;
        m.1 += p.idx.len() / 3;
        m.3 &= p.kind == Kind::Wheel;
    }
    let list: Vec<Value> = by
        .into_iter()
        .map(|(name, (parts, triangles, guess, wheel, colour))| {
            let now = opt.finishes.get(&name).map_or(guess, String::as_str);
            json!({ "name": name, "parts": parts, "triangles": triangles, "finish": now, "guess": guess, "wheel": wheel, "colour": colour })
        })
        .collect();
    Ok(json!({ "materials": list, "finishes": FINISHES, "warnings": f.fit.warnings }))
}

/// What a primitive that is not a wheel should look like in the game.
fn finish(p: &Part) -> &'static str {
    if p.picture.is_some() && p.uv.is_some() {
        return "livery";
    }
    match p.kind {
        Kind::Paint => return "paint",
        Kind::Glass => return "glass",
        _ => {}
    }
    let ws: Vec<String> = words(&p.material).into_iter().chain(words(&p.name)).collect();
    let has = |list: &[&str]| ws.iter().any(|w| list.iter().any(|s| w.contains(s)));
    if has(&["taillight", "brakelight", "tailight", "taillamp"]) || has(&["tail", "brake", "rear"]) && has(&["light", "lamp"]) {
        "taillight"
    } else if has(&["headlight", "headlamp", "light", "lamp", "signal", "indicator"]) {
        "headlight"
    } else if has(&["rubber", "gasket", "seal", "tire", "tyre"]) {
        "rubber"
    } else if has(&["chrome", "metal", "steel", "alumin", "exhaust", "engine", "mirror", "badge", "emblem", "logo"]) {
        "metal"
    } else if let Some((c, metallic)) = p.colour
        && metallic > 0.6
        && c[..3].iter().cloned().fold(0.0, f32::max) > 0.12
        && !has(&["plastic", "interior", "leather", "carbon", "black"])
    {
        "metal"
    } else {
        "plastic"
    }
}

/// Which of the donor's `pieces` a primitive opens with: its door, bonnet or boot, told by its names and its side.
fn opens_with(p: &Part, pieces: &HashMap<String, [f32; 3]>) -> Option<String> {
    let ws = words(&p.name);
    let has = |list: &[&str]| ws.iter().any(|w| list.iter().any(|s| w.starts_with(s)));
    let b = bbox(p.pos.iter())?;
    let mid: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
    if has(&["door"]) && b.0[0] * b.1[0] > 0.0 {
        return pieces
            .iter()
            .filter(|(n, at)| n.starts_with("door_") && at[0] * mid[0] > 0.0)
            .min_by(|x, y| (x.1[1] - mid[1]).abs().total_cmp(&(y.1[1] - mid[1]).abs()))
            .map(|x| x.0.clone());
    }
    let one_of = |names: &[&str]| names.iter().find(|n| pieces.contains_key(**n)).map(|n| n.to_string());
    if has(&["hood", "bonnet"]) && mid[1] > 0.0 {
        one_of(&["bonnet", "bonnet_mesh"])
    } else if has(&["trunk", "tailgate", "hatch", "bootlid"]) && mid[1] < 0.0 {
        one_of(&["boot", "boot_mesh"])
    } else {
        None
    }
}

/// Fits `model` onto the donor (`donor_glb`: vicerpf's glTF of it with its wheels; `body`: its box; `pieces`: its parts
/// with their middles) and writes it to `out` as one glTF for each finish and opening part.
pub fn split(model: &Path, donor_glb: &Path, body: ([f32; 3], [f32; 3]), pieces: &HashMap<String, [f32; 3]>, opt: &Options, out: &Path) -> Result<Value> {
    let donor = Donor { wheels: donor_wheels(&read_vicerpf_glb(&std::fs::read(donor_glb).with_context(|| format!("reading {}", donor_glb.display()))?)?), body };
    let mut f = load_and_fit(model, Some(&donor), opt)?;
    guess_paint(&mut f.parts, &mut f.fit.warnings);
    for (m, look) in &opt.finishes {
        ensure!(FINISHES.contains(&look.as_str()), "{m}: {look} is not a finish ({})", FINISHES.join(", "));
    }
    let mut groups: std::collections::BTreeMap<(Option<String>, &str), Group> = Default::default();
    // one picture for a car's livery: the game car's livery is one texture
    let livery: Option<Picture> = f.parts.iter().filter(|p| opt.finish_of(p) == "livery").filter_map(|p| p.picture.clone()).next();
    for p in f.parts.iter().filter(|p| p.kind != Kind::Wheel && opt.finish_of(p) != "none") {
        let mut look = opt.finish_of(p);
        if look == "livery" {
            match (&p.uv, &p.picture, &livery) {
                (Some(_), Some(a), Some(b)) if a == b => {}
                (Some(_), Some(_), _) => {
                    f.fit.warnings.push(format!("{}: a second livery picture, left out (a car has one)", p.material));
                    continue;
                }
                _ => {
                    f.fit.warnings.push(format!("{}: no picture or UVs for a livery, so it is paint", p.material));
                    look = "paint";
                }
            }
        }
        let key = (opens_with(p, pieces), look);
        let g = groups.entry(key).or_insert_with(|| Group::new(String::new(), None, [0.6, 0.6, 0.6, 1.0]));
        let base = g.pos.len() as u32;
        g.pos.extend_from_slice(&p.pos);
        g.nrm.extend_from_slice(&p.nrm);
        g.idx.extend(p.idx.iter().map(|i| i + base));
        if look == "livery" {
            g.uv.get_or_insert_with(Vec::new).extend_from_slice(p.uv.as_ref().unwrap());
            g.picture = p.picture.clone();
        }
    }
    std::fs::create_dir_all(out)?;
    let mut list = Vec::new();
    for ((on, look), mut g) in groups {
        g.name = format!("{}{look}", on.as_ref().map_or(String::new(), |b| format!("{b}-")));
        let file = out.join(format!("{}.glb", g.name));
        let triangles = g.idx.len() / 3;
        let name = g.name.clone();
        write_glb(&file, &[g], "Vice City Studio (a converted car's parts)")?;
        list.push(json!({ "name": name, "file": file, "finish": look, "on": on, "triangles": triangles }));
    }
    Ok(json!({ "parts": list, "model": f.model, "orientation": f.orientation, "modelWheels": f.wheels, "donorWheels": donor.wheels, "fit": f.fit }))
}

/// How near the model is to a donor (`wheels`: the centres of its wheel bones, `body`: its box): 0 is the same.
/// Wheels count first, as the body has to sit on them, then length and roof height.
pub struct Measures {
    pub wheelbase: f32,
    pub track: f32,
    pub length: f32,
    pub roof: f32,
}

impl Measures {
    pub fn of(wheels: [[f32; 3]; 4], body: ([f32; 3], [f32; 3])) -> Self {
        let w = wheels.map(|centre| Wheel { centre, radius: 0.0 });
        Measures { wheelbase: wheelbase(&w), track: track(&w), length: body.1[1] - body.0[1], roof: body.1[2] - centre(&w)[2] }
    }
    /// The model's own, in its file's units.
    pub fn of_model(model: &Path) -> Result<Self> {
        let f = load_and_fit(model, None, &Options { fit: None, yaw: None, finishes: HashMap::new() })?;
        let w = f.wheels.context("its wheels were not found: no part is named wheel, tyre or rim")?;
        let body = bbox(f.parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| p.pos.iter())).context("the model is only wheels")?;
        Ok(Self::of(w.map(|w| w.centre), body))
    }
    /// The model may be in any unit, so shapes are compared: everything by the wheelbase, which then counts by itself
    /// when the unit is metres.
    pub fn off(&self, model: &Measures) -> f32 {
        let k = model.wheelbase.max(1e-6);
        let k = if (1.5..6.5).contains(&k) { 1.0 } else { self.wheelbase / k };
        let off = |a: f32, b: f32| (a / (b * k).max(1e-6) - 1.0).abs();
        off(self.wheelbase, model.wheelbase) + off(self.track, model.track) + 0.5 * off(self.length, model.length) + off(self.roof, model.roof)
    }
}

/// One mesh of a preview glTF: positions and normals in the game's axes, triangles, a colour.
pub(crate) struct Group {
    pub(crate) name: String,
    /// its material's name, where it isn't the mesh's
    pub(crate) material: Option<String>,
    pub(crate) rgba: [f32; 4],
    pub(crate) pos: Vec<[f32; 3]>,
    pub(crate) nrm: Vec<[f32; 3]>,
    pub(crate) idx: Vec<u32>,
    /// UVs and the picture they are on (a livery's), written into the .glb
    pub(crate) uv: Option<Vec<[f32; 2]>>,
    pub(crate) picture: Option<Picture>,
}

impl Group {
    pub(crate) fn new(name: String, material: Option<String>, rgba: [f32; 4]) -> Group {
        Group { name, material, rgba, pos: Vec::new(), nrm: Vec::new(), idx: Vec::new(), uv: None, picture: None }
    }
}

pub(crate) fn write_glb(path: &Path, groups: &[Group], generator: &str) -> Result<()> {
    let mut bin: Vec<u8> = Vec::new();
    let mut accessors = Vec::new();
    let mut views = Vec::new();
    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut nodes = Vec::new();
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    for g in groups.iter().filter(|g| !g.idx.is_empty()) {
        let pos: Vec<[f32; 3]> = g.pos.iter().map(|v| to_gltf(*v)).collect();
        let nrm: Vec<[f32; 3]> = g.nrm.iter().map(|v| to_gltf(*v)).collect();
        let mut view = |bytes: &[u8], target: u32| -> usize {
            while bin.len() % 4 != 0 {
                bin.push(0);
            }
            views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len(), "target": target }));
            bin.extend_from_slice(bytes);
            views.len() - 1
        };
        let b = bbox(pos.iter()).unwrap();
        let pv = view(&pos.iter().flat_map(|v| v.iter().flat_map(|x| x.to_le_bytes())).collect::<Vec<u8>>(), 34962);
        let nv = view(&nrm.iter().flat_map(|v| v.iter().flat_map(|x| x.to_le_bytes())).collect::<Vec<u8>>(), 34962);
        let iv = view(&g.idx.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), 34963);
        accessors.push(json!({ "bufferView": pv, "componentType": 5126, "count": pos.len(), "type": "VEC3", "min": b.0, "max": b.1 }));
        accessors.push(json!({ "bufferView": nv, "componentType": 5126, "count": nrm.len(), "type": "VEC3" }));
        accessors.push(json!({ "bufferView": iv, "componentType": 5125, "count": g.idx.len(), "type": "SCALAR" }));
        let a = accessors.len();
        let mut attributes = json!({ "POSITION": a - 3, "NORMAL": a - 2 });
        let mut material = json!({ "name": g.material.as_ref().unwrap_or(&g.name), "doubleSided": true, "alphaMode": if g.rgba[3] < 1.0 { "BLEND" } else { "OPAQUE" }, "pbrMetallicRoughness": { "baseColorFactor": g.rgba, "metallicFactor": 0.1, "roughnessFactor": 0.6 } });
        if let Some(uv) = g.uv.as_ref().filter(|uv| uv.len() == g.pos.len()) {
            let uvv = view(&uv.iter().flat_map(|v| v.iter().flat_map(|x| x.to_le_bytes())).collect::<Vec<u8>>(), 34962);
            accessors.push(json!({ "bufferView": uvv, "componentType": 5126, "count": uv.len(), "type": "VEC2" }));
            attributes["TEXCOORD_0"] = json!(accessors.len() - 1);
            if let Some(p) = &g.picture {
                while bin.len() % 4 != 0 {
                    bin.push(0);
                }
                views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": p.len() }));
                bin.extend_from_slice(p);
                let mime = if p.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
                images.push(json!({ "bufferView": views.len() - 1, "mimeType": mime }));
                textures.push(json!({ "source": images.len() - 1 }));
                material["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": textures.len() - 1 });
                material["pbrMetallicRoughness"]["baseColorFactor"] = json!([1.0, 1.0, 1.0, 1.0]);
                material["extras"] = json!({ "colour": g.rgba });
                material["alphaMode"] = json!("MASK");
            }
        }
        materials.push(material);
        meshes.push(json!({ "name": g.name, "primitives": [{ "attributes": attributes, "indices": a - 1, "material": materials.len() - 1 }] }));
        nodes.push(json!({ "name": g.name, "mesh": meshes.len() - 1 }));
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": generator },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes, "meshes": meshes, "materials": materials, "accessors": accessors, "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
    }
    let mut js = serde_json::to_vec(&doc)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, out).with_context(|| format!("writing {}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_materials_finish_can_be_chosen() {
        let part = |material: &str| Part { name: "trim".into(), kind: Kind::Other, material: material.into(), colour: None, pos: vec![], nrm: vec![], uv: None, idx: vec![], picture: None };
        let mut opt = Options { fit: None, yaw: None, finishes: HashMap::new() };
        assert_eq!(opt.finish_of(&part("Chrome")), "metal");
        opt.finishes.insert("Chrome".into(), "paint".into());
        opt.finishes.insert("Floor".into(), "none".into());
        assert_eq!(opt.finish_of(&part("Chrome")), "paint");
        assert_eq!(opt.finish_of(&part("Floor")), "none");
        assert_eq!(opt.finish_of(&part("Rubber_seal")), "rubber");
        assert!(FINISHES.contains(&"none") && FINISHES.iter().all(|f| *f == "none" || ["paint", "glass", "headlight", "taillight", "metal", "rubber", "plastic", "livery"].contains(f)));
    }

    #[test]
    fn names_tell_kinds() {
        assert_eq!(classify("WheelFrontLRim", "WheelFrontL", "", "Rim1"), Kind::Wheel);
        assert_eq!(classify("", "WheelFrontL", "", "Tireside"), Kind::Wheel);
        assert_eq!(classify("BodyTaillights", "", "", "Brakelight"), Kind::Other);
        assert_eq!(classify("InteriorSteeringWheel01", "InteriorSteeringCylinder", "", "Interior 3 Carmine"), Kind::Other);
        assert_eq!(classify("BodyHood", "BodyUnderside", "", "Paint 1 Carmine"), Kind::Paint);
        assert_eq!(classify("BodyDoorRWindow", "", "", "Glass"), Kind::Glass);
        assert_eq!(classify("BodyDoorRWindowGasket", "", "", ""), Kind::Other);
        assert_eq!(classify("BodyUnderside", "", "", "Mechanical"), Kind::Other);
        assert_eq!(classify("door_lf", "", "", "Material.001"), Kind::Paint);
        assert_eq!(classify("body", "", "", "trim"), Kind::Other);
        assert_eq!(classify("InteriorPedalBrake", "BodyUnderside", "", "Floormat"), Kind::Other);
        assert_eq!(classify("BodyWindshieldWipers", "BodyUnderside", "", ""), Kind::Other);
    }

    /// Doors, bonnet and boot open only when each is an object of its own: the converter hangs a part on the donor's
    /// door, bonnet or boot by its name and its side. A car joined into one mesh (a common .obj export) has none,
    /// and both doors joined in one object cross the middle and open with neither (reported by wrld, 2026-12-16).
    #[test]
    fn only_separate_parts_open() {
        let part = |name: &str, min: [f32; 3], max: [f32; 3]| Part {
            name: name.into(), kind: Kind::Paint, material: "Paint".into(), colour: None,
            pos: vec![min, max], nrm: vec![[0.0, 0.0, 1.0]; 2], uv: None, idx: vec![0, 1, 0], picture: None,
        };
        let pieces: HashMap<String, [f32; 3]> = [
            ("door_dside_f", [-0.9, 0.3, 0.6]), ("door_pside_f", [0.9, 0.3, 0.6]), ("door_dside_r", [-0.9, -0.6, 0.6]),
            ("door_pside_r", [0.9, -0.6, 0.6]), ("bonnet", [0.0, 1.5, 0.8]), ("boot", [0.0, -1.8, 0.8]),
        ].into_iter().map(|(n, at)| (n.to_string(), at)).collect();
        let opens = |p: &Part| opens_with(p, &pieces);
        assert_eq!(opens(&part("DoorFrontLeft", [-1.0, 0.0, 0.3], [-0.8, 0.8, 1.0])).as_deref(), Some("door_dside_f"));
        assert_eq!(opens(&part("door_rr", [0.8, -1.0, 0.3], [1.0, -0.2, 1.0])).as_deref(), Some("door_pside_r"));
        assert_eq!(opens(&part("Hood", [-0.8, 1.0, 0.7], [0.8, 2.0, 0.9])).as_deref(), Some("bonnet"));
        assert_eq!(opens(&part("Trunk_Lid", [-0.8, -2.0, 0.7], [0.8, -1.5, 0.9])).as_deref(), Some("boot"));
        // one joined mesh, or both doors in one object: nothing opens
        assert_eq!(opens(&part("Car", [-1.0, -2.2, 0.0], [1.0, 2.2, 1.4])), None);
        assert_eq!(opens(&part("Doors", [-1.0, 0.0, 0.3], [1.0, 0.8, 1.0])), None);
    }

    #[test]
    fn matrices_compose() {
        let t: Mat4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [1.0, 2.0, 3.0, 1.0]];
        let s: Mat4 = [[2.0, 0.0, 0.0, 0.0], [0.0, 2.0, 0.0, 0.0], [0.0, 0.0, 2.0, 0.0], [0.0, 0.0, 0.0, 1.0]];
        assert_eq!(apply(&mul(&t, &s), [1.0, 1.0, 1.0]), [3.0, 4.0, 5.0]);
        let (n, det) = normal_matrix(&s);
        assert!((det - 8.0).abs() < 1e-6 && (n[0][0] - 0.5).abs() < 1e-6);
    }

    /// A livery group's UVs and picture go into its .glb and come back out of it: the finish is "livery".
    #[test]
    fn a_livery_keeps_its_uvs_and_picture_through_a_glb() {
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 128])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let picture: Picture = std::sync::Arc::new(png);
        let mut g = Group::new("Body".into(), Some("Livery".into()), [1.0; 4]);
        g.pos = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
        g.nrm = vec![[0.0, -1.0, 0.0]; 3];
        g.idx = vec![0, 1, 2];
        g.uv = Some(vec![[0.1, 0.2], [0.3, 0.4], [0.5, 0.6]]);
        g.picture = Some(picture.clone());
        let file = std::env::temp_dir().join(format!("vcs-livery-glb-{}.glb", std::process::id()));
        write_glb(&file, &[g], "test").unwrap();
        let parts = read_gltf(&file, &mut Vec::new()).unwrap();
        std::fs::remove_file(&file).ok();
        assert_eq!(parts.len(), 1);
        let p = &parts[0];
        assert_eq!(p.uv.as_deref(), Some(&[[0.1, 0.2], [0.3, 0.4], [0.5, 0.6]][..]));
        assert_eq!(p.picture.as_deref(), Some(&*picture));
        assert_eq!(finish(p), "livery");
        // without its picture it is the paint it was
        let plain = Part { picture: None, ..Part { name: p.name.clone(), kind: Kind::Paint, material: p.material.clone(), colour: None, pos: p.pos.clone(), nrm: p.nrm.clone(), uv: p.uv.clone(), idx: p.idx.clone(), picture: None } };
        assert_eq!(finish(&plain), "paint");
    }
}
