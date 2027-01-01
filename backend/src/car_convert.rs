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
//! Not done here: textures, the vehicle's collision, which keeps the donor's shape, and the wheel bones (the donor's
//! wheelbase stays).

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use serde_json::{Value, json};

use crate::shine::Shine;

mod cut;
mod driver;
mod holes;
mod plate;
mod room;
mod textures;
pub(crate) mod wheels;
pub use cut::Panel;
pub use driver::{Steering, back};
pub use room::{Seat, room};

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
    /// what any other material is drawn with (`textures`), and whether it is see-through where the picture is
    pub(crate) drawn: Option<(Picture, bool)>,
    pub(crate) tag: Option<Tag>,
    /// the donor's door, bonnet or boot it was cut out for (`cut`); without it the names say
    pub(crate) opens: Option<String>,
}

impl Part {
    /// The same part with only some of its triangles.
    fn some_of(&self, triangles: &[usize]) -> Part {
        let mut to: HashMap<u32, u32> = HashMap::new();
        let mut from: Vec<usize> = Vec::new();
        let idx = triangles
            .iter()
            .flat_map(|&t| &self.idx[3 * t..3 * t + 3])
            .map(|&v| {
                *to.entry(v).or_insert_with(|| {
                    from.push(v as usize);
                    from.len() as u32 - 1
                })
            })
            .collect();
        Part {
            name: self.name.clone(),
            kind: self.kind,
            material: self.material.clone(),
            colour: self.colour,
            pos: from.iter().map(|&v| self.pos[v]).collect(),
            nrm: from.iter().map(|&v| self.nrm[v]).collect(),
            uv: self.uv.as_ref().map(|u| from.iter().map(|&v| u[v]).collect()),
            idx,
            picture: self.picture.clone(),
            drawn: self.drawn.clone(),
            tag: self.tag.clone(),
            opens: self.opens.clone(),
        }
    }
}

/// What a mesh of a Forza car is of its upgrades (`forza_parts`), in its node's `extras`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Tag {
    /// of the part of this kind that goes when an upgrade is put on; `true`: it only goes with it, and isn't of it
    /// (`forza_parts::is_loose`)
    Unit(String, bool),
    /// of the upgrade with this number: not on the car, so it is in a scene of its own; and the kind of part it is in it
    Upgrade(usize, String),
}

impl Tag {
    fn extras(&self) -> Value {
        match self {
            Tag::Unit(k, loose) => json!({ "unit": k, "loose": loose }),
            Tag::Upgrade(n, k) => json!({ "upgrade": n, "unit": k }),
        }
    }
    fn of(extras: &gltf::json::Extras) -> Option<Tag> {
        let e: Value = serde_json::from_str(extras.as_ref()?.get()).ok()?;
        let kind = e["unit"].as_str()?.to_owned();
        let loose = e["loose"] == true;
        Some(e["upgrade"].as_u64().map_or_else(|| Tag::Unit(kind.clone(), loose), |n| Tag::Upgrade(n as usize, kind.clone())))
    }
}

/// The scene of a glTF with the upgrades in it, which viewers don't show.
const UPGRADES: &str = "Upgrades";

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
    Ok(read_scene(path, skipped, false)?.0)
}

/// The car of a glTF, or its upgrades; and what the file says of them.
fn read_scene(path: &Path, skipped: &mut Vec<String>, upgrades: bool) -> Result<(Vec<Part>, Value)> {
    let bytes = std::fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    let g = gltf::Gltf::from_slice(&bytes).map_err(|e| {
        let text = String::from_utf8_lossy(&bytes[..bytes.len().min(1 << 20)]);
        if text.contains("KHR_draco_mesh_compression") || text.contains("EXT_meshopt_compression") {
            anyhow::anyhow!("the glTF is compressed (Draco or meshopt), which is not read: export it again without compression ({e})")
        } else {
            anyhow::anyhow!("reading the glTF: {e}")
        }
    })?;
    crate::gltf_files::check(&g.document)?;
    let buffers = gltf::import_buffers(&g.document, path.parent(), g.blob.clone()).context("the glTF's buffers")?;
    let doc = &g.document;
    let told = doc.as_json().extras.as_ref().and_then(|e| serde_json::from_str::<Value>(e.get()).ok()).map_or(Value::Null, |mut e| e["forza"].take());
    let scene = if upgrades { doc.scenes().find(|s| s.name() == Some(UPGRADES)) } else { doc.default_scene().or_else(|| doc.scenes().next()) };
    let scene = match scene {
        None if upgrades => return Ok((Vec::new(), told)),
        s => s.context("the glTF has no scene")?,
    };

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
        let tag = Tag::of(node.extras());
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
                Some(ns) if ns.len() == pos.len() => ns.map(|n| to_game(normalize(std::array::from_fn(|r| nm[r][0] * n[0] + nm[r][1] * n[1] + nm[r][2] * n[2])))).collect(),
                _ => smooth_normals(&pos, &idx),
            };
            let uv: Option<Vec<[f32; 2]>> = reader.read_tex_coords(0).map(|t| t.into_f32().collect());
            let base = uv.as_ref().and_then(|_| base_picture(&prim.material(), &buffers, path.parent()));
            let (picture, drawn) = if is_livery(&mat_name) { (base, None) } else { (None, base.map(|b| (b, prim.material().alpha_mode() != gltf::material::AlphaMode::Opaque))) };
            let mut kind = classify(node.name().unwrap_or(""), &parent_name, mesh.name().unwrap_or(""), &mat_name);
            let (pbr, blend) = (prim.material().pbr_metallic_roughness(), prim.material().alpha_mode() == gltf::material::AlphaMode::Blend);
            // a textured material of our own says what colour it is on the whole (write_glb)
            let own = prim.material().extras().as_ref().and_then(|e| serde_json::from_str::<Value>(e.get()).ok()).and_then(|e| serde_json::from_value(e["colour"].clone()).ok());
            let colour = prim.material().index().map(|_| (own.unwrap_or(pbr.base_color_factor()), pbr.metallic_factor()));
            if kind == Kind::Other && blend && pbr.base_color_factor()[3] < 0.7 {
                kind = Kind::Glass;
            }
            parts.push(Part { name, kind, material: mat_name, colour, pos, nrm, uv, idx, picture, drawn, tag: tag.clone(), opens: None });
        }
    }
    Ok((parts, told))
}

/// The file bytes of a material's base colour picture: in the .glb's buffers, or a file beside the glTF.
fn base_picture(m: &gltf::Material, buffers: &[gltf::buffer::Data], folder: Option<&Path>) -> Option<Picture> {
    let t = m.pbr_metallic_roughness().base_color_texture()?;
    let bytes = match t.texture().source().source() {
        gltf::image::Source::View { view, .. } => buffers.get(view.buffer().index())?.get(view.offset()..view.offset() + view.length())?.to_vec(),
        gltf::image::Source::Uri { uri, .. } => std::fs::read(crate::gltf_files::beside(folder?, uri)?).ok()?,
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
        parts.push(Part { name: format!("{} | | | {}", m.name, mat_name), kind, material: mat_name, colour: None, pos, nrm, uv, idx, picture: None, drawn: None, tag: None, opens: None });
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

/// The name of a Forza car's engine: it stays in its bay when a hood is cut out of the body, also where it stands out of it. (A name that says
/// nothing of what it is made of, unlike `engine`.)
pub(crate) const MOTOR: &str = "Motor";

const WHEEL: &[&str] = &["wheel", "tire", "tyre", "rim", "caliper", "hub", "rotor", "lugnut", "brake", "disc", "disk", "spoke"];
const NOT_WHEEL: &[&str] = &["steer", "light", "lamp", "brakelight", "spare", "pedal", "interior", "seat", "dash"];
const GLASS: &[&str] = &["glass", "window", "windshield", "windscreen", "windo"];
const NOT_GLASS: &[&str] = &["gasket", "frame", "trim", "seal", "rubber", "wiper", "regulator"];
const PAINT_MAT: &[&str] = &["paint", "carpaint", "body", "color", "colour", "livery", "lacquer", "primary", "secondary"];
const PAINT_NODE: &[&str] = &["body", "panel", "door", "hood", "bonnet", "fender", "wing", "bumper", "roof", "trunk", "boot", "quarter", "pillar", "sill", "skirt", "spoiler", "shell", "chassis"];
const OTHER: &[&str] = &[
    "light", "lamp", "interior", "seat", "dash", "chrome", "metal", "plastic", "rubber", "mirror", "carbon", "leather", "fabric", "grill",
    "grille", "mechanical", "engine", "exhaust", "under", "plate", "license", "licence", "badge", "logo", "emblem", "handle", "gasket", "trim",
    "darkmetal", "gunmetal", "softtrim", "carpet", "cloth", "alcantara", "suede", "black", "floor", "pedal", "wiper", "steer", "signal", "indicator", "reflector", "neon", "emissive", "decal",
];
/// Matched anywhere in a word ("Taillights", "Brakelight", "Headlamp").
const OTHER_IN: &[&str] = &["light", "lamp", "marker", "indicator", "blinker", "chmsl", "interior", "chrome", "mirror", "grill", "signal", "emblem", "badge", "logo", "exhaust", "engine"];

fn other_word(ws: &[String]) -> bool {
    any_word(ws, OTHER) || ws.iter().any(|w| OTHER_IN.iter().any(|s| w.contains(s)))
}

/// The finish a mesh `node` with a material `material` gets from its names alone, or "wheel".
pub(crate) fn names_say(node: &str, material: &str) -> &'static str {
    let kind = classify(node, "", node, material);
    if kind == Kind::Wheel {
        return "wheel";
    }
    finish(&Part { name: format!("{node} |  | {node} | {material}"), kind, material: material.into(), colour: None, pos: vec![], nrm: vec![], uv: None, idx: vec![], picture: None, drawn: None, tag: None, opens: None })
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

fn turned(v: [f32; 3], quarter_turns: u32) -> [f32; 3] {
    match quarter_turns % 4 {
        1 => [-v[1], v[0], v[2]],
        2 => [-v[0], -v[1], v[2]],
        3 => [v[1], -v[0], v[2]],
        _ => v,
    }
}
fn rotate_z(parts: &mut [Part], quarter_turns: u32) {
    for p in parts.iter_mut() {
        p.pos.iter_mut().for_each(|v| *v = turned(*v, quarter_turns));
        p.nrm.iter_mut().for_each(|v| *v = turned(*v, quarter_turns));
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
    /// scaled by the wheelbase; width and height go to the donor's track and tyres as far as nobody sees it (`GIVE`), and
    /// the donor's wheels to the model for the rest (`Stance`)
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
    /// how the model's wheels were told, if they were
    pub wheels_by: Option<wheels::By>,
    /// what the donor's wheels have to change by to be this car's, front and rear
    pub stance: Option<[Stance; 2]>,
    pub scale: [f32; 3],
    /// p' = (p - from) * scale + to
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub warnings: Vec<String>,
}

/// How far an axle's wheels are from the fitted model's, in metres.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Stance {
    /// each wheel further out
    pub out: f32,
    /// more radius; 0 when the model's tyres aren't known
    pub taller: f32,
}

/// The most an axis is scaled apart from the length to meet the donor's wheels: a car half as wide or tall again is no longer that car.
const GIVE: f32 = 0.04;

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
    /// the model's own lights, fitted with it
    lights: Vec<Shine>,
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
    let mut lights = if matches!(ext.as_str(), "glb" | "gltf") { crate::shine::read(model)? } else { Vec::new() };
    let orientation = orient(&mut parts, opt.yaw);
    for l in &mut lights {
        (l.at, l.to) = (turned(l.at, orientation.quarter_turns), turned(l.to, orientation.quarter_turns));
    }
    let (wheels, by) = wheels::find(&mut parts).unzip();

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
        (Some(Fit::Bounds), _, true) => Fit::Bounds,
        (Some(Fit::None), _, _) => Fit::None,
        (_, true, _) => opt.fit.unwrap_or(Fit::Wheels),
        (_, false, true) => {
            warnings.push(format!("The wheels of {} were not found, so the car is as long as the game car: check that its arches are over the wheels.", if wheels.is_none() { "the model" } else { "the game car" }));
            Fit::Uniform
        }
        (_, false, false) => Fit::None,
    };
    // of a rim or an arch the tyre isn't known for sure
    let tyres = wheels.zip(by).is_some_and(|(w, by)| wheels::with_tyres(&w, by));
    let (scale, from, to) = match (mode, both, donor) {
        (Fit::Wheels, Some((mw, dw)), _) => {
            let k = wheelbase(&dw) / wheelbase(&mw);
            let near = |s: f32| s.clamp(k * (1.0 - GIVE), k * (1.0 + GIVE));
            ([near(track(&dw) / track(&mw)), k, if tyres { near(radius(&dw) / radius(&mw)) } else { k }], centre(&mw), centre(&dw))
        }
        (Fit::Uniform, Some((mw, dw)), _) => ([wheelbase(&dw) / wheelbase(&mw); 3], centre(&mw), centre(&dw)),
        (Fit::None, Some((mw, dw)), _) => ([1.0; 3], centre(&mw), centre(&dw)),
        (_, _, Some(d)) => {
            let s: [f32; 3] = std::array::from_fn(|a| (d.body.1[a] - d.body.0[a]) / (body.1[a] - body.0[a]).max(1e-6));
            let s = match mode {
                Fit::Bounds => s,
                Fit::None => [1.0; 3],
                _ => [s[1]; 3],
            };
            let f = [(body.0[0] + body.1[0]) / 2.0, (body.0[1] + body.1[1]) / 2.0, body.0[2]];
            let t = [(d.body.0[0] + d.body.1[0]) / 2.0, (d.body.0[1] + d.body.1[1]) / 2.0, d.body.0[2]];
            (s, f, t)
        }
        _ => ([1.0; 3], [0.0; 3], [0.0; 3]),
    };
    ensure!(scale.iter().all(|s| s.is_finite() && *s > 0.0), "the fit came out as {scale:?}: the model's wheels or box are degenerate");
    let (smin, smax) = (scale.iter().cloned().fold(f32::MAX, f32::min), scale.iter().cloned().fold(f32::MIN, f32::max));
    if smax / smin > 1.2 {
        warnings.push(format!("It is stretched {:.0} % more one way than another to fit: pick a car nearer its proportions, or the fit that keeps them.", (smax / smin - 1.0) * 100.0));
    }
    if smax > 20.0 || smin < 0.05 {
        warnings.push(format!("It was scaled to {:.1} % of its size: check that the model is a car made in metres.", smax * 100.0));
    }
    let tf = |p: [f32; 3]| -> [f32; 3] { std::array::from_fn(|a| (p[a] - from[a]) * scale[a] + to[a]) };
    // a light off the car is the scene's, not one of its lamps
    lights.retain(|l| (0..3).all(|a| l.at[a] > body.0[a] - 0.15 && l.at[a] < body.1[a] + 0.15));
    for l in &mut lights {
        l.at = tf(l.at);
    }
    for p in parts.iter_mut() {
        p.pos.iter_mut().for_each(|v| *v = tf(*v));
        p.nrm.iter_mut().for_each(|n| *n = normalize(std::array::from_fn(|a| n[a] / scale[a])));
    }
    if let Some(d) = donor {
        if let Some(nb) = bbox(parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| p.pos.iter())) {
            // either way: a body past the donor's has no collision there, one short of it leaves the donor's collision where
            // nothing is drawn
            // not upwards, where it is an antenna
            let sides = (0..2).flat_map(|a| [d.body.0[a] - nb.0[a], nb.1[a] - d.body.1[a]]);
            let (over, short) = sides.fold((0f32, 0f32), |(o, s), v| (o.max(v), s.max(-v)));
            if over > 0.25 {
                warnings.push(format!("The body reaches {:.0} cm past the game car's, and that part goes through things.", over * 100.0));
            }
            if short > 0.25 {
                warnings.push(format!("The body ends {:.0} cm inside the game car's, so it bumps into things a little early.", short * 100.0));
            }
        }
    }
    let wheels_after = wheels.map(|w| w.map(|x| Wheel { centre: tf(x.centre), radius: x.radius * scale[2] }));
    // where the model has only rims, what its arches leave room for
    let arch_tyre = if tyres { None } else { wheels_after.and_then(|w| wheels::tyre_by_arches(&parts, &w)) };
    let stance = wheels_after.zip(donor.and_then(|d| d.wheels)).filter(|_| mode != Fit::Bounds).map(|(m, d)| {
        [(0, 1), (2, 3)].map(|(l, r)| Stance {
            out: ((m[r].centre[0] - m[l].centre[0]) - (d[r].centre[0] - d[l].centre[0])) / 2.0,
            taller: if tyres { (m[l].radius + m[r].radius - d[l].radius - d[r].radius) / 2.0 } else { arch_tyre.map_or(0.0, |t| t - (d[l].radius + d[r].radius) / 2.0) },
        })
    });
    Ok(Fitted { parts, model: model_report, orientation, wheels: wheels_after, fit: FitReport { mode, wheels_by: by, stance, scale, from, to, warnings }, lights })
}

// ---- the parts ----

#[derive(Default)]
pub struct Options {
    pub fit: Option<Fit>,
    pub yaw: Option<u32>,
    /// a finish of the user's per material name, in place of the one `finish` gives; "none" leaves it out
    pub finishes: HashMap<String, String>,
    /// without the pictures the model is drawn with (`textures`)
    pub plain: bool,
}

/// The finishes a material can be given (`finish`'s), and "none".
/// "livery": printed with the material's own picture (it needs UVs and a base colour texture, or it goes as paint).
/// The lamps become glass on the lamps of the game car, which light up (`lamp_of`). "gauges": where the game draws the car's
/// dials (its UVs say which each is: parts/dials.rs).
pub const FINISHES: [&str; 25] = [
    "paint", "glass", "headlight", "taillight", "brakelight", "indicator", "marker", "reverselight", "foglight", "platelight", "metal", "chrome", "darkmetal", "enginemetal",
    "enginepaint", "rubber", "plastic", "softtrim", "leather", "fabric", "carpet", "cabin", "livery", "gauges", "none",
];

/// The finishes that are lamps.
fn is_lamp(finish: &str) -> bool {
    matches!(finish, "headlight" | "taillight" | "brakelight" | "indicator" | "marker" | "reverselight" | "foglight" | "platelight")
}

/// What a part's names say of the lamp it is.
pub(crate) fn lamp_named(has: impl Fn(&[&str]) -> bool) -> Option<&'static str> {
    let light = has(&["light", "lamp"]);
    if has(&["interiorlight", "domelight", "doorlight", "bootlight", "footwell"]) || light && has(&["interior", "dome", "cabin", "cockpit"]) {
        return None;
    }
    Some(if light && has(&["plate", "license", "licence"]) {
        "platelight"
    } else if light && has(&["fog"]) {
        "foglight"
    } else if has(&["revlight", "revlamp"]) || light && has(&["reverse", "reversing", "backup"]) {
        "reverselight"
    } else if has(&["marker"]) {
        "marker"
    } else if has(&["indicator", "signal", "blinker"]) {
        "indicator"
    } else if has(&["chmsl"]) || light && has(&["brakelight", "stop"]) {
        "brakelight"
    } else if light && has(&["tail", "brake", "rear"]) {
        "taillight"
    } else if light {
        "headlight"
    } else {
        return None;
    })
}

/// What a lamp that is only called a light is, by its place along and up the fitted car (`body`): a head light at the front end, a tail light at
/// the rear one, and between them or up at the roof none, but plain glass (the Tahoe of 2026-12-22 had its cabin's lamps as head lights).
fn lamp_by_place(at: [f32; 3], body: &([f32; 3], [f32; 3])) -> Option<&'static str> {
    let part = |a: usize| (at[a] - body.0[a]) / (body.1[a] - body.0[a]).max(0.1);
    match part(1) {
        _ if part(2) > 0.75 => None,
        p if p > 0.75 => Some("headlight"),
        p if p < 0.2 => Some("taillight"),
        _ => None,
    }
}

/// The glass of a lamp by its finish: the look parts.rs gives it.
fn lens(finish: &str, front: bool) -> &'static str {
    match finish {
        "taillight" | "brakelight" => "lamp:red",
        "marker" if !front => "lamp:red",
        "indicator" | "marker" => "lamp:amber",
        _ => "lamp:clear",
    }
}

/// The donor's lamp (the piece its glass is on) that a lamp of the model at `at` lights up with: of its kind, or of the
/// kind that is next to it on most cars, at the same end of the car, the nearest. `mid`: where the car's halves meet.
/// Of a kind, one that opens with the same part as the model's lamp (`with`) comes first: a lamp on the body doesn't
/// rise with the boot (the owner's GT-R, 2026-12-21). The kind comes before that: zion2's only brake lamps are on its boot.
fn lamp_of<'a>(finish: &str, at: [f32; 3], lamps: &'a HashMap<String, [f32; 3]>, mid: f32, with: &dyn Fn(&str) -> bool) -> Option<&'a str> {
    let front = at[1] > mid;
    let kinds: &[&str] = match finish {
        "headlight" => &["headlight", "drlight", "indicator"],
        "taillight" => &["taillight", "brakelight"],
        "brakelight" => &["brakelight", "taillight"],
        "indicator" => &["indicator", "marker", "taillight", "headlight"],
        "marker" if front => &["marker", "indicator", "headlight"],
        "marker" => &["marker", "taillight", "indicator", "brakelight"],
        "foglight" => &["foglight", "drlight", "headlight"],
        "reverselight" => &["reversinglight", "taillight", "brakelight"],
        _ => &["platelight", "taillight"],
    };
    let side = |x: f32| if x.abs() < 0.12 { 0.0 } else { x.signum() };
    let far = |p: &[f32; 3]| dist2(*p, at) + if side(p[0]) * side(at[0]) < 0.0 { 100.0 } else { 0.0 };
    // the high beams are a headlight's second choice
    [false, true].iter().find_map(|&high| {
        kinds.iter().find_map(|kind| {
            let of: Vec<(&String, &[f32; 3])> = lamps.iter().filter(|(n, p)| n.starts_with(kind) && (high || !n.contains("_hi_")) && (p[1] > mid) == front).collect();
            let same: Vec<_> = of.iter().copied().filter(|(n, _)| with(n)).collect();
            (if same.is_empty() { of } else { same }).into_iter().min_by(|a, b| far(a.1).total_cmp(&far(b.1)).then(a.0.cmp(b.0))).map(|x| x.0.as_str())
        })
    })
}

/// The donor's lamps that a lamp of the model which opens with `opens` can light up with: one that swings with a door is only for a
/// lamp of that door, and a door's lamp has no other. thrax's middle indicators are on its door mirrors: the side markers of a
/// Corvette's front wings stuck out beside the open doors (2026-12-29).
fn beside(lamps: &HashMap<String, [f32; 3]>, hinges: &HashMap<String, String>, opens: Option<&str>) -> HashMap<String, [f32; 3]> {
    let door = |h: Option<&str>| h.is_some_and(|h| h.starts_with("door"));
    lamps
        .iter()
        .filter(|(n, _)| {
            let on = hinges.get(*n).map(String::as_str);
            on == opens || !door(on) && !door(opens)
        })
        .map(|(n, p)| (n.clone(), *p))
        .collect()
}

/// `found`, or the lamp the donor was lent on its lid (`parts.rs`, `LID_LAMP`; the game's own have their glass on a bone of its own) for
/// a red lamp of the lid that would stay behind in the air as it opens. A brake light there shines with the tail lights: those on the
/// body still brake.
fn lent<'a>(finish: &str, found: Option<&'a str>, lamps: &'a HashMap<String, [f32; 3]>, with: &dyn Fn(&str) -> bool) -> Option<&'a str> {
    match lamps.get_key_value(crate::parts::LID_LAMP) {
        Some((lid, _)) if matches!(finish, "taillight" | "brakelight") && with(lid) && !found.is_some_and(with) => Some(lid),
        _ => found,
    }
}

/// Whether a part is a window across the car, and not a lamp on one side.
fn across(p: &Part, body: ([f32; 3], [f32; 3])) -> bool {
    let (mid, wide) = ((body.0[0] + body.1[0]) / 2.0, body.1[0] - body.0[0]);
    bbox(p.pos.iter()).is_some_and(|b| b.0[0] < mid && b.1[0] > mid && b.1[0] - b.0[0] > 0.35 * wide)
}

/// Whether a lamp looks out to the side more than along the car.
fn looks_aside(p: &Part, tris: &[usize]) -> bool {
    let (mut x, mut y) = (0.0, 0.0);
    for &t in tris {
        let [a, b, c] = [0, 1, 2].map(|k| p.pos[p.idx[3 * t + k] as usize]);
        let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        x += (u[1] * v[2] - u[2] * v[1]).abs();
        y += (u[2] * v[0] - u[0] * v[2]).abs();
    }
    x > 1.5 * y
}

/// How far along the car the reflector made for a lamp lies behind it; none for a bulb. Not along its normals: those of a thin shell
/// look inward on one side, and the chrome came out before what shines.
fn reflector_inset(bounds: ([f32; 3], [f32; 3]), front: bool) -> Option<f32> {
    const DEPTH: f32 = 0.015;
    let span = (bounds.1[0] - bounds.0[0]).max(bounds.1[2] - bounds.0[2]);
    (span > if front { 0.04 } else { 2.0 * DEPTH }).then_some(if front { -DEPTH } else { DEPTH })
}

/// The pieces of a mesh that hang together, as lists of its triangles: corners at the same place are one.
pub(crate) fn islands(pos: &[[f32; 3]], idx: &[u32]) -> Vec<Vec<usize>> {
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut at: HashMap<[i32; 3], usize> = HashMap::new();
    let own: Vec<usize> = pos.iter().enumerate().map(|(i, p)| *at.entry(p.map(|c| (c * 5000.0).round() as i32)).or_insert(i)).collect();
    let mut up: Vec<usize> = (0..pos.len()).collect();
    for t in idx.chunks_exact(3) {
        let a = root(&mut up, own[t[0] as usize]);
        for &v in &t[1..] {
            let b = root(&mut up, own[v as usize]);
            up[b] = a;
        }
    }
    let mut out: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
    for (i, t) in idx.chunks_exact(3).enumerate() {
        out.entry(root(&mut up, own[t[0] as usize])).or_default().push(i);
    }
    out.into_values().collect()
}

impl Options {
    /// The finish of `p`: the user's for its material, else `finish`'s.
    fn finish_of<'a>(&'a self, p: &Part) -> &'a str {
        self.finishes.get(&p.material).map_or_else(|| finish(p), String::as_str)
    }
}

/// Where a car's engine is, and is heard from: the middle of what is made of an engine's metal and paint or named so, by the size of its
/// triangles. A model without one may tell where its engine smokes, which counts when it is clearly at one end (a ZR1's is by the windscreen).
fn engine_of<'a>(parts: &'a [Part], look: impl Fn(&'a Part) -> &'a str, lights: &[Shine]) -> Option<[f32; 3]> {
    let named = |p: &Part| {
        let n = p.name.to_ascii_lowercase();
        n.contains("engine") && !["bay", "cover", "hood", "lid", "bonnet", "light", "glass"].iter().any(|w| n.contains(w))
    };
    let (mut sum, mut all) = ([0f64; 3], 0f64);
    for p in parts.iter().filter(|p| p.kind != Kind::Wheel && !matches!(p.tag, Some(Tag::Upgrade(..))) && (matches!(look(p), "enginemetal" | "enginepaint") || named(p))) {
        for t in p.idx.chunks_exact(3) {
            let [a, b, c] = [0, 1, 2].map(|i| p.pos[t[i] as usize].map(f64::from));
            let (u, v): ([f64; 3], [f64; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
            let size = ((u[1] * v[2] - u[2] * v[1]).powi(2) + (u[2] * v[0] - u[0] * v[2]).powi(2) + (u[0] * v[1] - u[1] * v[0]).powi(2)).sqrt();
            all += size;
            (0..3).for_each(|k| sum[k] += size * (a[k] + b[k] + c[k]) / 3.0);
        }
    }
    // a bolt or two with an engine's finish is none
    if all > 0.5 {
        return Some([0.0, (sum[1] / all) as f32, (sum[2] / all) as f32]);
    }
    lights.iter().find(|l| l.kind == "overheat" && l.at[1].abs() > 0.5).map(|l| [0.0, l.at[1], l.at[2]])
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
    let pictured: std::collections::HashSet<String> = f.parts.iter().filter(|p| p.kind != Kind::Wheel && p.drawn.is_some()).map(|p| p.material.clone()).collect();
    let list: Vec<Value> = by
        .into_iter()
        .map(|(name, (parts, triangles, guess, wheel, colour))| {
            let now = opt.finishes.get(&name).map_or(guess, String::as_str);
            json!({ "name": name, "parts": parts, "triangles": triangles, "finish": now, "guess": guess, "wheel": wheel, "colour": colour, "picture": pictured.contains(&name) })
        })
        .collect();
    let told = match model.extension().and_then(|e| e.to_str()) {
        Some(e) if e.eq_ignore_ascii_case("glb") => gltf::Gltf::open(model).ok().and_then(|g| g.document.as_json().extras.as_ref().and_then(|e| serde_json::from_str::<Value>(e.get()).ok())).map_or(Value::Null, |mut e| e["forza"].take()),
        _ => Value::Null,
    };
    Ok(json!({ "materials": list, "finishes": FINISHES, "warnings": f.fit.warnings, "forza": told }))
}

/// What a primitive that is not a wheel should look like in the game.
fn finish(p: &Part) -> &'static str {
    if p.picture.is_some() && p.uv.is_some() {
        return "livery";
    }
    if p.material == "Gauges" && p.uv.is_some() {
        return "gauges";
    }
    if p.material == crate::fivem::CABIN {
        return "cabin";
    }
    let ws: Vec<String> = words(&p.material).into_iter().chain(words(&p.name)).collect();
    let has = |list: &[&str]| ws.iter().any(|w| list.iter().any(|s| w.contains(s)));
    // the warning lights of the dashboard are no indicators
    let mat = p.material.to_ascii_lowercase();
    if mat.contains("int_signal") || mat.contains("dash_signal") {
        return "plastic";
    }
    // a lamp's or mirror's name is that of all in it, its plastic and chrome too
    let name = p.name.to_ascii_lowercase();
    if name.contains("fog") && !mat.contains("plastic") {
        if mat.ends_with("fog") || mat.contains("fogglass") || mat.contains("fog_glass") {
            return "foglight";
        }
        if mat.ends_with("_tail") || mat.contains("reflector") {
            return "chrome";
        }
    }
    if name.contains("mirror") && mat.contains("plastic") {
        return "plastic";
    }
    if ["headlightframe", "headlight_frame", "headlampframe", "headlamp_frame"].iter().any(|s| name.contains(s)) {
        if mat.contains("plastic") {
            return "plastic";
        }
        if mat.contains("chrome") || mat.ends_with("_head") {
            return "chrome";
        }
    }
    // one named a reversing lamp is one, whatever it is painted with
    if lamp_named(has) == Some("reverselight") {
        return "reverselight";
    }
    match p.kind {
        Kind::Paint => return "paint",
        // a lamp's glass is the lamp's
        Kind::Glass => return lamp_named(has).unwrap_or("glass"),
        _ => {}
    }
    if let Some(lamp) = lamp_named(has) {
        lamp
    } else if has(&["rubber", "gasket", "seal", "tire", "tyre"]) {
        "rubber"
    } else if has(&["carpet"]) {
        "carpet"
    } else if has(&["leather"]) {
        "leather"
    } else if has(&["fabric", "cloth", "alcantara", "suede"]) {
        "fabric"
    } else if has(&["softtrim"]) {
        "softtrim"
    } else if has(&["wiper"]) {
        // Forza gives some the engine's lacquer, which in the game has the colour and the chips of the car's engine
        "plastic"
    } else if has(&["enginepaint"]) {
        "enginepaint"
    } else if has(&["enginemetal"]) {
        "enginemetal"
    } else if has(&["darkmetal", "gunmetal", "titanium"]) {
        "darkmetal"
    } else if has(&["chrome"]) {
        "chrome"
    } else if has(&["metal", "steel", "alumin", "exhaust", "engine", "mirror", "badge", "emblem", "logo"]) {
        "metal"
    } else if let Some((c, metallic)) = p.colour
        && metallic > 0.6
        && c[..3].iter().cloned().fold(0.0, f32::max) > 0.12
        && !has(&["plastic", "interior", "leather", "carbon", "black"])
    {
        "metal"
    } else if has(&["interior", "dash"]) {
        "softtrim"
    } else {
        "plastic"
    }
}

/// Which of the donor's `pieces` a primitive opens with: its door, bonnet or boot, told by its names and its side.
fn opens_with(p: &Part, pieces: &HashMap<String, [f32; 3]>) -> Option<String> {
    if p.opens.is_some() {
        return p.opens.clone();
    }
    let ws = words(&p.name);
    let has = |list: &[&str]| ws.iter().any(|w| list.iter().any(|s| w.starts_with(s)));
    let b = bbox(p.pos.iter())?;
    let mid: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
    if has(&["door"]) && b.0[0] * b.1[0] > 0.0 {
        return pieces
            .iter()
            .filter(|(n, at)| n.starts_with("door_") && at[0] * mid[0] > 0.0)
            .min_by(|x, y| (x.1[1] - mid[1]).abs().total_cmp(&(y.1[1] - mid[1]).abs()).then_with(|| x.0.cmp(y.0)))
            .map(|x| x.0.clone());
    }
    if !has(&["hood", "bonnet", "trunk", "tailgate", "hatch", "bootlid"]) {
        return None;
    }
    // the lid at that end: `bonnet` is the engine's, which the Comet S2 and the Zorrusso have at the back, and their `boot` is in front
    ["bonnet", "bonnet_mesh", "boot", "boot_mesh"].iter().find(|n| pieces.get(**n).is_some_and(|at| at[1] * mid[1] > 0.0)).map(|n| n.to_string())
}

/// How the file of a converted car's own wheel ends, beside its parts. The Wheel Editor knows it by that: its face is at the low end of its axle.
const OWN_WHEEL: &str = ".rim.glb";

/// Fits `model` onto the donor (`donor_glb`: vicerpf's glTF of it with its wheels; `body`: its box; `pieces`: its parts
/// with their middles; `lamps`: those with the glass of its lamps) and writes it to `out` as one glTF for each finish
/// and opening part, and for each lamp of the donor that one of the model's lights up with. The report has the model's
/// own lights too, where they shine from on the fitted car.
/// `hinges`: of those lamps, the door, bonnet or boot each opens with. `panels`: the donor's doors, bonnet and boot; the
/// ones that no part of the model is named as are cut out of its body, where it has shut lines for them. `seats`: its front
/// seats, which have to go down when the model's roof is lower. `steering`: its steering wheel, whose place the model's takes.
#[allow(clippy::too_many_arguments)]
pub fn split(model: &Path, donor_glb: &Path, body: ([f32; 3], [f32; 3]), pieces: &HashMap<String, [f32; 3]>, lamps: &HashMap<String, [f32; 3]>, hinges: &HashMap<String, String>, panels: &[Panel], seats: &[Seat], steering: Option<&Steering>, opt: &Options, out: &Path) -> Result<Value> {
    let donor = Donor { wheels: donor_wheels(&read_vicerpf_glb(&std::fs::read(donor_glb).with_context(|| format!("reading {}", donor_glb.display()))?)?), body };
    let mut f = load_and_fit(model, Some(&donor), opt)?;
    guess_paint(&mut f.parts, &mut f.fit.warnings);
    for (m, look) in &opt.finishes {
        ensure!(FINISHES.contains(&look.as_str()), "{m}: {look} is not a finish ({})", FINISHES.join(", "));
    }
    let turned = room::glass_out(&mut f.parts, opt);
    let behind = room::backing(&mut f.parts, opt);
    f.parts.retain(|p| !p.idx.is_empty());
    let cuts = cut::open(&mut f.parts, panels, pieces, opt);
    let driver = driver::fit(&mut f.parts, steering, seats.first().and_then(|s| Some((s.at, s.back?))));
    std::fs::create_dir_all(out)?;
    let own_wheel = out.join(format!("{}{OWN_WHEEL}", model.file_stem().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_file(&own_wheel);
    let own_wheel = match f.wheels.as_ref().and_then(|w| driver::wheel(&f.parts, w)) {
        Some(groups) => {
            write_glb(&own_wheel, &groups, "Vice City Studio (a converted car's own wheel)")?;
            Some(own_wheel)
        }
        None => None,
    };
    let seats: Vec<Seat> = seats.iter().map(|s| Seat { at: [s.at[0], s.at[1] + driver.ahead, s.at[2]], ..*s }).collect();
    let seats = room::seats(&f.parts, &seats);
    if seats.missing > 0.02 {
        // what is seen first comes first
                    f.fit.warnings.insert(0, format!("The roof is {:.0} cm too low for the people in it, and their heads show through: pick a car with a lower roof.", seats.missing * 100.0));
    }
    // the upgrades go where they are on the model's own car
    let (mut more, told) = match model.extension().and_then(|e| e.to_str()) {
        Some(e) if ["glb", "gltf"].iter().any(|x| e.eq_ignore_ascii_case(x)) => read_scene(model, &mut Vec::new(), true)?,
        _ => Default::default(),
    };
    more.retain(|p| !p.idx.is_empty() && matches!(p.tag, Some(Tag::Upgrade(..))));
    rotate_z(&mut more, f.orientation.quarter_turns);
    for p in &mut more {
        p.pos.iter_mut().for_each(|v| *v = std::array::from_fn(|a| (v[a] - f.fit.from[a]) * f.fit.scale[a] + f.fit.to[a]));
        p.nrm.iter_mut().for_each(|n| *n = normalize(std::array::from_fn(|a| n[a] / f.fit.scale[a])));
    }
    let mut groups: std::collections::BTreeMap<(Option<Tag>, Option<String>, &str), Group> = Default::default();
    let own = bbox(f.parts.iter().flat_map(|p| &p.pos)).unwrap_or(body);
    for l in f.lights.iter_mut().filter(|l| l.kind == "plate") {
        let d = plate::out(&f.parts, l.at, l.to);
        l.at = std::array::from_fn(|a| l.at[a] + l.to[a] * d);
    }
    let mut fitted: Vec<Part> = std::mem::take(&mut f.parts).into_iter().chain(more).collect();
    let (prints, carried) = textures::carry(&mut fitted, opt, &mut f.fit.warnings);
    if f.lights.iter().all(|l| l.kind != "engine")
        && let Some(at) = engine_of(&fitted, |p| opt.finish_of(p), &f.lights)
    {
        f.lights.push(Shine { kind: "engine".into(), at, to: [0.0, 0.0, 1.0], colour: None, count: 1 });
    }
    // under a hand's breadth is a seam or the edge of a trim
    let holes: Vec<holes::Hole> = holes::find(&fitted, opt).into_iter().filter(|h| h.size >= 60.0).take(12).collect();
    if let Some(h) = holes.first() {
        let more = if holes.len() == 1 { "in one place".to_owned() } else { format!("in {} places, the largest", holes.len()) };
        f.fit.warnings.push(format!("One can see through the car {more} at the {}.", holes::place(h.at, own)));
    }
    // the colour of most of what is in the cabin's own
    let cabin = fitted.iter().filter(|p| opt.finish_of(p) == "cabin").filter_map(|p| Some((p.idx.len(), p.colour?.0))).max_by_key(|c| c.0).map(|c| screen_hex(c.1));
    for p in fitted.iter().filter(|p| p.kind != Kind::Wheel && opt.finish_of(p) != "none") {
        let mut look = opt.finish_of(p);
        if look == "livery" {
            if p.uv.is_none() || p.picture.is_none() {
                // what is drawn by a picture of its own lies over it
                if p.drawn.is_none() {
                    f.fit.warnings.push(format!("{} has no picture for a livery, so it is paint.", p.material));
                }
                look = "paint";
            }
        }
        if look == "gauges" && p.uv.is_none() {
            f.fit.warnings.push(format!("Nothing says where the gauges of {} are, so it is plastic.", p.material));
            look = "plastic";
        }
        // a backlight is the rear window
        let node = p.name.split('|').next().unwrap_or("").to_ascii_lowercase();
        if node.contains("backlight") && across(p, body) && p.material.to_ascii_lowercase().contains("glass") && !opt.finishes.contains_key(&p.material) {
            look = "glass";
        }
        if is_lamp(look) {
            let mid = (body.0[1] + body.1[1]) / 2.0;
            // what the model's lamp opens with, named as the donor's bone it hangs on
            let opens = opens_with(p, pieces).map(|h| h.trim_end_matches("_mesh").to_owned());
            let with = |n: &str| hinges.get(n) == opens.as_ref();
            let lamps = &beside(lamps, hinges, opens.as_deref());
            let mut put = |on: Option<&str>, look: &'static str, tris: &[usize], inset: [f32; 3]| {
                let g = groups.entry((p.tag.clone(), on.map(str::to_owned), look)).or_insert_with(|| Group::new(String::new(), None, [0.6, 0.6, 0.6, 1.0]));
                let mut to: HashMap<u32, u32> = HashMap::new();
                for &t in tris {
                    for &v in &p.idx[3 * t..3 * t + 3] {
                        let i = *to.entry(v).or_insert_with(|| {
                            let (a, n) = (p.pos[v as usize], p.nrm[v as usize]);
                            g.pos.push(std::array::from_fn(|k| a[k] + inset[k]));
                            g.nrm.push(n);
                            g.pos.len() as u32 - 1
                        });
                        g.idx.push(i);
                    }
                }
            };
            for tris in islands(&p.pos, &p.idx) {
                let b = bbox(tris.iter().flat_map(|&t| &p.idx[3 * t..3 * t + 3]).map(|&v| &p.pos[v as usize])).unwrap();
                let at: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
                let front = at[1] > mid;
                // the user's own choice stands, and what is named a head light is one
                let named = [&p.name, &p.material].iter().any(|n| n.to_ascii_lowercase().contains("head"));
                let look = if look == "headlight" && !named && !opt.finishes.contains_key(&p.material) { lamp_by_place(at, &own) } else { Some(look) };
                let Some(look) = look else {
                    put(None, "glass", &tris, [0.0; 3]);
                    continue;
                };
                // a strip across the car shines on both sides
                let halves: Vec<(f32, Vec<usize>)> = if b.0[0] < -0.3 && b.1[0] > 0.3 {
                    let left = |t: &usize| p.idx[3 * t..3 * t + 3].iter().map(|&v| p.pos[v as usize][0]).sum::<f32>() < 0.0;
                    let (l, r): (Vec<usize>, Vec<usize>) = tris.iter().copied().partition(left);
                    vec![(b.0[0] / 2.0, l), (b.1[0] / 2.0, r)]
                } else {
                    vec![(at[0], tris.clone())]
                };
                for (x, half) in halves.iter().filter(|h| !h.1.is_empty()) {
                    let on = lent(look, lamp_of(look, [*x, at[1], at[2]], lamps, mid, &with), lamps, &with);
                    put(on, lens(look, front), half, [0.0; 3]);
                }
                // many models have a lamp as one closed shape with a picture on it: see-through, it would show the
                // inside of the body, so it gets a reflector behind it
                // in the axis it looks along, toward the car's middle
                let aside = looks_aside(p, &tris);
                let middle = (body.0[0] + body.1[0]) / 2.0;
                let (axis, inward) = if aside { (0, at[0] > middle) } else { (1, front) };
                let seen = if aside { ([b.0[1], b.0[0], b.0[2]], [b.1[1], b.1[0], b.1[2]]) } else { b };
                let Some(inset) = reflector_inset(seen, inward) else { continue };
                let inset: [f32; 3] = std::array::from_fn(|k| if k == axis { inset } else { 0.0 });
                let reach = if inward { -0.25 } else { 0.25 };
                let lo: [f32; 3] = std::array::from_fn(|k| if k == axis { b.0[k].min(b.0[k] + reach) } else { b.0[k] - 0.02 });
                let hi: [f32; 3] = std::array::from_fn(|k| if k == axis { b.1[k].max(b.1[k] + reach) } else { b.1[k] + 0.02 });
                let behind = fitted
                    .iter()
                    .filter(|q| match (&q.tag, &p.tag) {
                        (Some(Tag::Upgrade(a, _)), Some(Tag::Upgrade(b, _))) => a == b,
                        (q, _) => !matches!(q, Some(Tag::Upgrade(..))),
                    })
                    .filter(|q| q.kind != Kind::Wheel && !matches!(opt.finish_of(q), "paint" | "glass" | "livery" | "none") && !is_lamp(opt.finish_of(q)))
                    .flat_map(|q| &q.pos)
                    .filter(|v| (0..3).all(|k| v[k] > lo[k] && v[k] < hi[k]))
                    .take(12)
                    .count();
                if behind < 12 {
                    put(None, "chrome", &tris, inset);
                }
            }
            continue;
        }
        let key = (p.tag.clone(), opens_with(p, pieces), look);
        let g = groups.entry(key).or_insert_with(|| Group::new(String::new(), None, [0.6, 0.6, 0.6, 1.0]));
        let base = g.pos.len() as u32;
        g.pos.extend_from_slice(&p.pos);
        g.nrm.extend_from_slice(&p.nrm);
        g.idx.extend(p.idx.iter().map(|i| i + base));
        if look == "gauges" {
            g.uv.get_or_insert_with(Vec::new).extend_from_slice(p.uv.as_ref().unwrap());
        }
        if look == "livery" {
            g.uv.get_or_insert_with(Vec::new).extend_from_slice(p.uv.as_ref().unwrap());
            g.picture = p.picture.clone();
        }
    }
    for p in prints {
        let g = groups.entry((p.tag.clone(), opens_with(&p, pieces), "livery")).or_insert_with(|| Group::new(String::new(), None, [0.6, 0.6, 0.6, 1.0]));
        let base = g.pos.len() as u32;
        g.pos.extend_from_slice(&p.pos);
        g.nrm.extend_from_slice(&p.nrm);
        g.idx.extend(p.idx.iter().map(|i| i + base));
        g.uv.get_or_insert_with(Vec::new).extend(p.uv.unwrap_or_default());
        g.picture = p.picture;
    }
    std::fs::create_dir_all(out)?;
    let mut list = Vec::new();
    for ((tag, on, look), mut g) in groups {
        let of = match &tag {
            None => String::new(),
            Some(Tag::Unit(k, false)) => format!("{k}."),
            Some(Tag::Unit(k, true)) => format!("{k}.loose."),
            Some(Tag::Upgrade(n, k)) => format!("upgrade{n}.{k}."),
        };
        g.name = format!("{of}{}{}", on.as_ref().map_or(String::new(), |b| format!("{b}-")), look.replace(':', "-"));
        let file = out.join(format!("{}.glb", g.name));
        let triangles = g.idx.len() / 3;
        let name = g.name.clone();
        write_glb(&file, &[g], "Vice City Studio (a converted car's parts)")?;
        let (unit, upgrade, loose) = match tag {
            None => (None, None, false),
            Some(Tag::Unit(k, loose)) => (Some(k), None, loose),
            Some(Tag::Upgrade(n, k)) => (Some(k), Some(n), false),
        };
        list.push(json!({ "name": name.strip_prefix(&of).unwrap_or(&name), "file": file, "finish": look, "on": on, "triangles": triangles, "unit": unit, "upgrade": upgrade, "loose": loose }));
    }
    let lights: Vec<Value> = f.lights.iter().map(|l| json!({ "kind": l.kind, "at": to_gltf(l.at), "to": to_gltf(l.to), "colour": l.colour, "count": l.count })).collect();
    Ok(json!({ "parts": list, "lights": lights, "forza": told, "model": f.model, "orientation": f.orientation, "modelWheels": f.wheels, "donorWheels": donor.wheels, "fit": f.fit, "cuts": cuts, "seats": seats, "holes": holes, "driver": driver::told(&driver, own_wheel.as_deref()), "behind": behind, "textures": carried, "glassTurned": turned, "cabin": cabin }))
}

/// A linear colour as RRGGBB on the screen.
pub(crate) fn screen_hex(c: [f32; 4]) -> String {
    format!("{:02X}{:02X}{:02X}", screen_byte(c[0]), screen_byte(c[1]), screen_byte(c[2]))
}

/// A linear colour's part as a picture has it.
pub(crate) fn screen_byte(v: f32) -> u8 {
    ((if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }).clamp(0.0, 1.0) * 255.0).round() as u8
}

/// How near the model is to a donor (`wheels`: the centres of its wheel bones, `body`: its box): 0 is the same.
/// Wheels count first, as the body has to sit on them, then length and roof height.
pub struct Measures {
    pub wheelbase: f32,
    pub track: f32,
    pub length: f32,
    pub roof: f32,
    /// doors on each side, 1 or 2, where that is known
    pub doors: Option<usize>,
    /// whether tail or brake lamps open with the boot, where that is known
    pub lid_lamps: Option<bool>,
}

/// What a donor with another number of doors, or without lamps on its lid, counts as in [`Measures::off`]: rear doors that
/// stay shut are worse than a tenth of the wheelbase, lamps can be put on a lid.
const OTHER_DOORS: f32 = 0.12;
const OTHER_LID: f32 = 0.04;

/// The doors on a side of a model, by the names and places of its parts: none named, none known.
fn doors_of(parts: &[Part], wheelbase: f32) -> Option<usize> {
    let mut mids: Vec<f32> = Vec::new();
    for p in parts.iter().filter(|p| words(&p.name).iter().any(|w| w.starts_with("door"))) {
        let Some(b) = bbox(p.pos.iter()) else { continue };
        // a panel on one side: no handle, and no pair of doors in one part
        if b.0[0] * b.1[0] > 0.0 && b.0[0] < 0.0 && b.1[1] - b.0[1] > 0.2 * wheelbase {
            mids.push((b.0[1] + b.1[1]) / 2.0);
        }
    }
    let (lo, hi) = mids.iter().fold((f32::MAX, f32::MIN), |(l, h), &y| (l.min(y), h.max(y)));
    (!mids.is_empty()).then_some(if hi - lo > 0.2 * wheelbase { 2 } else { 1 })
}

/// Whether lamps of a model open with its boot, by the names of its parts: no boot of its own, not known.
fn lamps_on_lid(parts: &[Part]) -> Option<bool> {
    let has = |p: &Part, list: &[&str]| words(&p.name).iter().chain(&words(&p.material)).any(|w| list.iter().any(|s| w.starts_with(s)));
    let lid: Vec<&Part> = parts.iter().filter(|p| words(&p.name).iter().any(|w| ["trunk", "tailgate", "hatch", "bootlid", "boot"].iter().any(|s| w.starts_with(s)))).collect();
    (!lid.is_empty()).then(|| lid.iter().any(|p| has(p, &["taillight", "taillamp", "brakelight", "tail", "brake", "light", "lamp"])))
}

impl Measures {
    pub fn of(wheels: [[f32; 3]; 4], body: ([f32; 3], [f32; 3])) -> Self {
        let w = wheels.map(|centre| Wheel { centre, radius: 0.0 });
        Measures { wheelbase: wheelbase(&w), track: track(&w), length: body.1[1] - body.0[1], roof: body.1[2] - centre(&w)[2], doors: None, lid_lamps: None }
    }
    /// The model's own, in its file's units.
    pub fn of_model(model: &Path) -> Result<Self> {
        let f = load_and_fit(model, None, &Options { fit: None, yaw: None, ..Default::default() })?;
        let w = f.wheels.context("its wheels were not found: no part is named wheel, tyre or rim")?;
        let body = bbox(f.parts.iter().filter(|p| p.kind != Kind::Wheel).flat_map(|p| p.pos.iter())).context("the model is only wheels")?;
        let x = Self::of(w.map(|w| w.centre), body);
        Ok(Measures { doors: doors_of(&f.parts, x.wheelbase), lid_lamps: lamps_on_lid(&f.parts), ..x })
    }
    /// The model may be in any unit, so shapes are compared: everything by the wheelbase, which then counts by itself
    /// when the unit is metres.
    pub fn off(&self, model: &Measures) -> f32 {
        let k = model.wheelbase.max(1e-6);
        let k = if (1.5..6.5).contains(&k) { 1.0 } else { self.wheelbase / k };
        let off = |a: f32, b: f32| (a / (b * k).max(1e-6) - 1.0).abs();
        off(self.wheelbase, model.wheelbase) + off(self.track, model.track) + 0.5 * off(self.length, model.length) + off(self.roof, model.roof)
            + if self.doors.zip(model.doors).is_some_and(|(a, b)| a != b) { OTHER_DOORS } else { 0.0 }
            + if self.lid_lamps == Some(false) && model.lid_lamps == Some(true) { OTHER_LID } else { 0.0 }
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
    pub(crate) tag: Option<Tag>,
}

impl Group {
    pub(crate) fn new(name: String, material: Option<String>, rgba: [f32; 4]) -> Group {
        Group { name, material, rgba, pos: Vec::new(), nrm: Vec::new(), idx: Vec::new(), uv: None, picture: None, tag: None }
    }
}

pub(crate) fn write_glb(path: &Path, groups: &[Group], generator: &str) -> Result<()> {
    write_glb_lit(path, groups, &[], Value::Null, generator)
}

/// `write_glb` with the model's lights and what is told of its upgrades (`extras.forza`).
pub(crate) fn write_glb_lit(path: &Path, groups: &[Group], lights: &[Shine], told: Value, generator: &str) -> Result<()> {
    let mut bin: Vec<u8> = Vec::new();
    let mut accessors = Vec::new();
    let mut views = Vec::new();
    let mut meshes = Vec::new();
    let mut materials = Vec::new();
    let mut nodes = Vec::new();
    let (mut images, mut textures) = (Vec::new(), Vec::new());
    let mut aside: Vec<usize> = Vec::new();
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
                // what is printed lies over the paint, which shows through its clear places
                material["alphaMode"] = json!(if is_livery(g.material.as_ref().unwrap_or(&g.name)) { "BLEND" } else { "MASK" });
            }
        }
        materials.push(material);
        meshes.push(json!({ "name": g.name, "primitives": [{ "attributes": attributes, "indices": a - 1, "material": materials.len() - 1 }] }));
        let mut node = json!({ "name": g.name, "mesh": meshes.len() - 1 });
        if let Some(tag) = &g.tag {
            node["extras"] = tag.extras();
            if matches!(tag, Tag::Upgrade(..)) {
                aside.push(nodes.len());
            }
        }
        nodes.push(node);
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let lit = crate::shine::write(lights, &mut nodes);
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": generator },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes, "meshes": meshes, "materials": materials, "accessors": accessors, "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !aside.is_empty() {
        doc["scenes"] = json!([{ "nodes": (0..doc["nodes"].as_array().map_or(0, Vec::len)).filter(|n| !aside.contains(n)).collect::<Vec<_>>() }, { "name": UPGRADES, "nodes": aside }]);
    }
    if !told.is_null() {
        doc["extras"] = json!({ "forza": told });
    }
    if !images.is_empty() {
        doc["images"] = json!(images);
        doc["textures"] = json!(textures);
    }
    if let Some(lit) = lit {
        doc["extensions"] = lit;
        doc["extensionsUsed"] = json!(["KHR_lights_punctual"]);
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
        let part = |material: &str| Part { name: "trim".into(), kind: Kind::Other, material: material.into(), colour: None, pos: vec![], nrm: vec![], uv: None, idx: vec![], picture: None, drawn: None, tag: None, opens: None };
        let mut opt = Options { fit: None, yaw: None, plain: false, finishes: HashMap::new() };
        assert_eq!(opt.finish_of(&part("Chrome")), "chrome");
        for (material, finish) in [("Leather", "leather"), ("Carpet", "carpet"), ("Fabric", "fabric"), ("Softtrim", "softtrim"), ("Enginepaint", "enginepaint"), ("Enginemetal", "enginemetal"), ("Darkmetal", "darkmetal"), ("Metal", "metal"), ("Plastic", "plastic"), ("Interior_black", "softtrim")] {
            assert_eq!(names_say("Body", material), finish, "{material}");
            assert_eq!(names_say("DoorLF", material), finish, "{material}");
        }
        opt.finishes.insert("Chrome".into(), "paint".into());
        opt.finishes.insert("Floor".into(), "none".into());
        assert_eq!(opt.finish_of(&part("Chrome")), "paint");
        assert_eq!(opt.finish_of(&part("Floor")), "none");
        assert_eq!(opt.finish_of(&part("Rubber_seal")), "rubber");
        assert!(FINISHES.contains(&"none") && FINISHES.iter().all(|f| *f == "none" || ["paint", "glass", "metal", "chrome", "darkmetal", "enginemetal", "enginepaint", "rubber", "plastic", "softtrim", "leather", "fabric", "carpet", "cabin", "livery", "gauges"].contains(f) || is_lamp(f)));
    }

    /// What of a Forza car belongs to an upgrade comes back from the .glb as it was told, and isn't on the car.
    #[test]
    fn upgrades_are_beside_the_car() {
        let file = std::env::temp_dir().join(format!("vcs-upgrades-{}.glb", std::process::id()));
        let group = |name: &str, tag: Option<Tag>| Group {
            name: name.into(), material: Some("Paint".into()), rgba: [1.0; 4], pos: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], nrm: vec![[0.0, 0.0, 1.0]; 3], idx: vec![0, 1, 2], uv: None, picture: None, tag,
        };
        let tags = [None, Some(Tag::Unit("bonnet".into(), false)), Some(Tag::Unit("bumper_f".into(), true)), Some(Tag::Upgrade(0, "bonnet".into())), Some(Tag::Upgrade(3, "spoiler".into()))];
        let groups: Vec<Group> = tags.iter().enumerate().map(|(i, t)| group(&format!("Part{i}"), t.clone())).collect();
        write_glb_lit(&file, &groups, &[], json!({ "car": "x" }), "a test").unwrap();
        let (on, told) = read_scene(&file, &mut Vec::new(), false).unwrap();
        let (more, _) = read_scene(&file, &mut Vec::new(), true).unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(told["car"], "x");
        assert_eq!(on.iter().map(|p| p.tag.clone()).collect::<Vec<_>>(), tags[..3]);
        assert_eq!(more.iter().map(|p| p.tag.clone()).collect::<Vec<_>>(), tags[3..]);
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
    fn a_red_lamp_of_the_lid_goes_on_the_one_lent_there() {
        let lamps: HashMap<String, [f32; 3]> = [("brakelight_l_glass", [-0.7, -1.9, 0.3]), ("taillight_l_glass", [-0.4, -1.9, 0.2]), ("reversinglight_l_glass", [-0.3, -1.9, 0.3]), ("taillight_m", [0.0, -1.9, 0.4])].map(|(n, p)| (n.to_string(), p)).into();
        let of = |finish, lid: bool| {
            let with = move |n: &str| (n == "taillight_m") == lid;
            lent(finish, lamp_of(finish, [-0.3, -1.95, 0.3], &lamps, 0.0, &with), &lamps, &with)
        };
        assert_eq!((of("taillight", true), of("brakelight", true), of("reverselight", true)), (Some("taillight_m"), Some("taillight_m"), Some("reversinglight_l_glass")));
        assert_eq!((of("taillight", false), of("brakelight", false)), (Some("taillight_l_glass"), Some("brakelight_l_glass")));
    }

    #[test]
    fn a_light_is_the_lamp_of_its_end_of_the_car() {
        let car = ([-1.0, -2.5, 0.0], [1.0, 2.5, 1.9]);
        let of = |y, z| lamp_by_place([0.6, y, z], &car);
        assert_eq!([of(2.3, 0.8), of(-2.3, 0.9), of(0.2, 1.2), of(-2.2, 1.7)], [Some("headlight"), Some("taillight"), None, None]);
    }

    #[test]
    fn a_doors_lamp_is_only_for_that_door() {
        let lamps: HashMap<String, [f32; 3]> = ["indicator_lm_glass", "headlight_l_glass", "taillight_l_glass"].map(|n| (n.to_owned(), [-0.9, 1.0, 0.0])).into();
        let hinges: HashMap<String, String> = [("indicator_lm_glass", "door_dside_f"), ("taillight_l_glass", "boot")].map(|(n, h)| (n.to_owned(), h.to_owned())).into();
        let of = |opens| {
            let mut l: Vec<String> = beside(&lamps, &hinges, opens).into_keys().collect();
            l.sort();
            l
        };
        assert_eq!(of(None), ["headlight_l_glass", "taillight_l_glass"]);
        assert_eq!(of(Some("door_dside_f")), ["indicator_lm_glass"]);
        assert!(of(Some("door_pside_f")).is_empty());
        assert_eq!(lamp_of("marker", [-0.9, 1.8, 0.2], &beside(&lamps, &hinges, None), 0.0, &|_| true), Some("headlight_l_glass"));
    }

    #[test]
    fn lamps_find_the_lamp_of_the_game_car_beside_them() {
        let lamps: HashMap<String, [f32; 3]> = [
            ("headlight_l_glass", [-0.6, 1.9, 0.0]),
            ("headlight_r_glass", [0.6, 1.9, 0.0]),
            ("headlight_hi_l_glass", [-0.5, 2.0, 0.0]),
            ("indicator_lf_glass", [-0.7, 1.8, 0.0]),
            ("taillight_l_glass", [-0.6, -2.1, 0.1]),
            ("taillight_r_glass", [0.6, -2.1, 0.1]),
            ("brakelight_r_glass", [0.5, -2.2, 0.1]),
        ]
        .map(|(n, p)| (n.to_owned(), p))
        .into();
        let of = |finish, at| lamp_of(finish, at, &lamps, 0.0, &|_| true);
        assert_eq!(of("headlight", [-0.5, 2.1, 0.0]), Some("headlight_l_glass"));
        assert_eq!(of("headlight", [0.4, 2.1, 0.0]), Some("headlight_r_glass"));
        assert_eq!(of("marker", [-0.8, 1.6, 0.0]), Some("indicator_lf_glass"));
        assert_eq!(of("marker", [0.8, -1.7, 0.0]), Some("taillight_r_glass"));
        assert_eq!(of("foglight", [0.5, 2.1, -0.3]), Some("headlight_r_glass"));
        assert_eq!(of("platelight", [0.0, -2.2, 0.0]).map(|n| n.starts_with("taillight")), Some(true));
        assert_eq!((lens("marker", true), lens("marker", false), lens("foglight", true)), ("lamp:amber", "lamp:red", "lamp:clear"));
        // of a kind, the one on the same part: the body's brake lamp, though the boot's is nearer; but a kind the body has
        // none of still is the boot's
        let mut lamps = lamps;
        lamps.insert("brakelight_m_glass".to_owned(), [0.4, -2.15, 0.1]);
        lamps.insert("reversinglight_r_glass".to_owned(), [0.45, -2.15, 0.0]);
        let on_boot = |n: &str| n == "brakelight_m_glass" || n == "reversinglight_r_glass";
        let body = |n: &str| !on_boot(n);
        assert_eq!(lamp_of("brakelight", [0.42, -2.15, 0.1], &lamps, 0.0, &|_| true), Some("brakelight_m_glass"));
        assert_eq!(lamp_of("brakelight", [0.42, -2.15, 0.1], &lamps, 0.0, &body), Some("brakelight_r_glass"));
        assert_eq!(lamp_of("brakelight", [0.42, -2.15, 0.1], &lamps, 0.0, &on_boot), Some("brakelight_m_glass"));
        assert_eq!(lamp_of("reverselight", [0.45, -2.15, 0.0], &lamps, 0.0, &body), Some("reversinglight_r_glass"));
        let words = |w: &'static str| lamp_named(move |list: &[&str]| list.iter().any(|s| w.contains(s)));
        assert_eq!(words("LXRaltezza_revlight"), Some("reverselight"));
        assert_eq!(["headlight_glass", "taillight", "rear_light_l", "interiorlight", "sidemarker", "turnsignal_lf", "reverselight", "chrome"].map(words), [Some("headlight"), Some("taillight"), Some("taillight"), None, Some("marker"), Some("indicator"), Some("reverselight"), None]);
    }

    #[test]
    fn assembly_materials_remain_separate() {
        let of = |name: &str, mat: &str| finish(&Part {
            name: name.into(), kind: Kind::Other, material: mat.into(), colour: None,
            pos: vec![], nrm: vec![], uv: None, idx: vec![], picture: None, tag: None, drawn: None, opens: None,
        });
        assert_eq!(of("neo_fog_R","model_evofog"),"foglight");
        assert_eq!(of("neo_fog_R","model_tail"),"chrome");
        assert_eq!(of("neo_fog_R","plastic_grain"),"plastic");
        assert_eq!(of("mirror_L_base","plastic_grain"),"plastic");
        assert_eq!(of("mirror_L","mirror"),"metal");
        assert_eq!(of("headlightframe_R","body_chrome"),"chrome");
        assert_eq!(of("headlightframe_L","plastic_grain"),"plastic");
        assert_eq!(of("headlight_L","headlight_on"),"headlight");
    }

    #[test]
    fn a_side_lamp_looks_aside_and_a_lamp_is_no_window() {
        let part = |pos: Vec<[f32; 3]>| Part { name: "x".into(), kind: Kind::Other, material: "m".into(), colour: None, nrm: vec![[1.0, 0.0, 0.0]; pos.len()], pos, uv: None, idx: vec![0, 1, 2], picture: None, tag: None, drawn: None, opens: None };
        assert!(looks_aside(&part(vec![[0.9, 1.5, 0.3], [0.9, 1.6, 0.3], [0.9, 1.5, 0.35]]), &[0]));
        assert!(!looks_aside(&part(vec![[0.5, 2.0, 0.3], [0.6, 2.0, 0.3], [0.5, 2.0, 0.35]]), &[0]));
        let body = ([-0.9, -2.2, 0.0], [0.9, 2.2, 1.3]);
        assert!(across(&part(vec![[-0.6, -1.5, 0.8], [0.6, -1.5, 0.8], [0.0, -1.2, 1.1]]), body));
        assert!(!across(&part(vec![[-0.7, -2.1, 0.5], [-0.4, -2.1, 0.5], [-0.5, -2.1, 0.6]]), body));
    }

    #[test]
    fn reflector_stays_inside_the_lamp() {
        let bulb = ([0.6325, -2.146, 0.4025], [0.6512, -2.117, 0.4209]);
        assert_eq!(reflector_inset(bulb, false), None);
        assert_eq!(reflector_inset(bulb, true), None);
        assert_eq!(reflector_inset(([0.4, 1.7, 0.12], [0.65, 1.8, 0.28]), true), Some(-0.015));
        let pane = ([0.499, -2.222, 0.284], [0.614, -2.175, 0.336]);
        assert_eq!(reflector_inset(pane, false), Some(0.015));
    }

    #[test]
    fn islands_hang_together_by_place() {
        // two triangles that share an edge but no vertex, and one on its own
        let pos = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [5.0, 0.0, 0.0], [6.0, 0.0, 0.0], [5.0, 1.0, 0.0]];
        let mut found = islands(&pos, &[0, 1, 2, 3, 4, 5, 6, 7, 8]);
        found.sort();
        assert_eq!(found, vec![vec![0, 1], vec![2]]);
    }

    #[test]
    fn only_separate_parts_open() {
        let part = |name: &str, min: [f32; 3], max: [f32; 3]| Part {
            name: name.into(), kind: Kind::Paint, material: "Paint".into(), colour: None,
            pos: vec![min, max], nrm: vec![[0.0, 0.0, 1.0]; 2], uv: None, idx: vec![0, 1, 0], picture: None, drawn: None, tag: None, opens: None,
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
        // a car with its engine in the back: its bonnet is there, and its boot in front
        let turned: HashMap<String, [f32; 3]> = [("bonnet_mesh", [0.0, -1.9, 0.8]), ("boot_mesh", [0.0, 1.4, 0.7])].map(|(n, at)| (n.to_string(), at)).into();
        assert_eq!(opens_with(&part("Hood", [-0.8, 1.0, 0.7], [0.8, 2.0, 0.9]), &turned).as_deref(), Some("boot_mesh"));
        assert_eq!(opens_with(&part("Trunk", [-0.8, -2.0, 0.7], [0.8, -1.5, 0.9]), &turned).as_deref(), Some("bonnet_mesh"));
        // one joined mesh, or both doors in one object: nothing opens
        assert_eq!(opens(&part("Car", [-1.0, -2.2, 0.0], [1.0, 2.2, 1.4])), None);
        assert_eq!(opens(&part("Doors", [-1.0, 0.0, 0.3], [1.0, 0.8, 1.0])), None);
    }

    #[test]
    fn the_engine_is_heard_from_where_the_model_has_it() {
        let block = |name: &str, material: &str, y: f32| Part {
            name: name.into(), kind: Kind::Other, material: material.into(), colour: None,
            pos: vec![[-0.5, y - 0.5, 0.5], [0.5, y - 0.5, 0.5], [0.5, y + 0.5, 0.5], [-0.5, y + 0.5, 0.5]], nrm: vec![[0.0, 0.0, 1.0]; 4], uv: None, idx: vec![0, 1, 2, 0, 2, 3], picture: None, drawn: None, tag: None, opens: None,
        };
        let smoke = |y: f32| [Shine { kind: "overheat".into(), at: [0.1, y, 0.9], to: [0.0, 0.0, 1.0], colour: None, count: 1 }];
        fn of(parts: &[Part], lights: &[Shine]) -> Option<[f32; 3]> {
            engine_of(parts, |p| finish(p), lights).map(|a| a.map(|v| (v * 100.0).round() / 100.0))
        }
        // by its finish or by its name, and not what only covers it
        assert_eq!(of(&[block("Body", "Enginemetal", 1.2), block("Body", "Paint", -1.0)], &smoke(-1.0)), Some([0.0, 1.2, 0.5]));
        assert_eq!(of(&[block("V8_engine", "x", 1.4), block("engine_cover", "x", -1.0)], &[]), Some([0.0, 1.4, 0.5]));
        assert_eq!(of(&[block("Body", "Paint", 0.0)], &smoke(-1.5)), Some([0.0, -1.5, 0.9]));
        assert_eq!(of(&[block("Body", "Paint", 0.0)], &smoke(0.06)), None);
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
        let plain = Part { picture: None, drawn: None, ..Part { name: p.name.clone(), kind: Kind::Paint, material: p.material.clone(), colour: None, pos: p.pos.clone(), nrm: p.nrm.clone(), uv: p.uv.clone(), idx: p.idx.clone(), picture: None, drawn: None, tag: None, opens: None } };
        assert_eq!(finish(&plain), "paint");
    }
}
