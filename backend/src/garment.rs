//! Clothes from outside the game (`garment_source.rs`) in the place of a garment of the game.
//!
//! 1. Pose: the bones of the source are told by their names, and every vertex goes with them to where the game's body
//!    has that bone at rest. Clothes without bones are laid over the garment they replace, by their boxes.
//! 2. Colours: the game paints clothes by up to eight materials, each with a fabric and a colour (presets.rs), and has
//!    no picture of their colours. So each triangle gets the colour its picture has there, and these are gathered into
//!    a few materials.
//! 3. Weights: each vertex follows the bones that the nearest vertices of the old garment and of the body follow. A
//!    model has a list of the bones it uses, by the hash of their names, and its vertices number that list.
//! 4. The mesh takes the place of the garment's, in each of its three files (`+hi`, plain, `+lo`) and at each level of
//!    detail, made lighter for those that are. All streams that aren't its shape are copied from near old vertices.
//!
//! A garment's own textures hold its folds and seams, which would show on the new one. The new one is pointed at
//! textures the game has that are of one colour: flat folds, no wear.
//!
//! Pictures of the user's on it, or on a garment of the game, are printed the way the game prints its own (decor.rs).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sixng_core::drawable;
use sixng_core::meta7a::joaat;
use sixng_core::pedskel::{self, PedSkeleton};
use sixng_core::resource::Resource;

use crate::car_convert::{Group, to_game, to_gltf, write_glb};
use crate::garment_source::{self as gs, Source};
use crate::geometry_edit as ge;
use crate::mesh_store::{self as ms, Mesh, Stream, cross, dot, unit};
use crate::decor::{self, Cloth, Print, Sheet};
use crate::people::{self, People};
use crate::{kit, parts, toc, wear};

mod accessory;
mod watch;

const PACKS: &str = "packs.rpf";
/// The three files of a garment.
const FILES: [&str; 3] = ["", "+hi", "+lo"];
/// A texture that says which material a spot is: with it, the vertices don't.
const MATERIAL_ID: &str = "8adb8480";
/// Textures of one colour, for what a garment shows of its folds, its surface and its wear: parameter, texture. All
/// three are clothes' own in the game (a backpack's straps, plain tights).
const FLAT: [(&str, u64); 3] = [("1e77bf4c", 0x079d_ec27_675d_998c), ("c6f46e79", 0x58ce_9cf0_e39a_c155), ("739e3d0d", 0x488f_1cf8_890e_2b4f)];
pub const MATERIALS: usize = 8;

type V3 = [f32; 3];
type M3 = [V3; 3];

// ---- the plan ----

fn one() -> V3 {
    [1.0; 3]
}
fn four() -> usize {
    4
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    #[serde(default)]
    pub source: PathBuf,
    /// the model it takes the place of: `tshirtcrewneck_mr1_012_regular_cc_tu_short_full`
    pub replaces: String,
    /// its meshes to take, by number; none: all
    #[serde(default)]
    pub parts: Option<Vec<usize>>,
    /// colours to make of it, 1 to 8
    #[serde(default = "four")]
    pub colours: usize,
    /// width, height and depth
    #[serde(default = "one")]
    pub scale: V3,
    /// metres, to its left, up and forward
    #[serde(default, rename = "move")]
    pub shift: V3,
    /// degrees, seen from above
    #[serde(default)]
    pub turn: f32,
    /// models of the body under it, to take weights from too
    #[serde(default)]
    pub body: Vec<String>,
    /// it can be a whole person, with a head, hands and feet: they follow their own bones, and what it covers is told
    #[serde(default)]
    pub whole: bool,
    /// pictures printed on its front or back, the first underneath
    #[serde(default)]
    pub pictures: Vec<Print>,
    /// `replaces` itself with pictures on it: nothing is made in its place
    #[serde(default)]
    pub in_place: bool,
    /// it keeps the picture of its file, seen from the front and from the back, as prints over all of it
    #[serde(default)]
    pub keep_picture: bool,
    /// `#rrggbb` of each of its materials, for the flat picture of it
    #[serde(default)]
    pub shown: Vec<String>,
    #[serde(default)]
    accessory_lod: Option<accessory::Options>,
    watch: Option<watch::Options>,
}

// ---- where things are ----

#[derive(Serialize, Deserialize)]
struct Places(BTreeMap<String, String>);

fn places(reader: &toc::Reader, game: &Path, work: &Path) -> Result<Places> {
    wear::kept(game, work, "garments", || {
        let all = toc::list(reader, &game.join(PACKS), PACKS)?;
        let named = all.into_iter().map(|(e, _)| e).filter(|e| e.named && e.ext.as_deref() == Some("zdd") && e.path.contains("/models/"));
        Ok(Places(named.filter_map(|e| Some((e.path.rsplit('/').next()?.trim_end_matches(".zdd").to_lowercase(), e.path.clone()))).collect()))
    })
}

/// A model file of the game, opened.
struct Open {
    d: Vec<u8>,
    virt: usize,
    l: ge::Layout,
    shaders: Vec<drawable::Shader>,
}

impl Open {
    fn read(reader: &toc::Reader, game: &Path, path: &str) -> Result<Self> {
        let (d, virt) = toc::read_resource(reader, &game.join(PACKS), path.strip_prefix("packs.rpf/").unwrap_or(path))?;
        let l = ge::layout(&d, virt)?;
        let r = Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let shaders = drawable::find_shaders(&r);
        Ok(Self { d, virt, l, shaders })
    }

    fn u32(&self, o: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.d.get(o..o + 4)?.try_into().ok()?))
    }

    fn ptr(&self, o: usize) -> Option<usize> {
        let p = u64::from_le_bytes(self.d.get(o..o + 8)?.try_into().ok()?);
        (0x5000_0000..0x5000_0000 + self.virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    }

    /// The bones a model uses, by the hashes of their names; its vertices number this list.
    fn bones(&self, model: usize) -> Option<Vec<u32>> {
        let n = u16::from_le_bytes(self.d.get(model + 0x14..model + 0x16)?.try_into().ok()?) as usize;
        let at = self.ptr(model + 0x28)?;
        let v: Vec<u32> = (0..n).map(|k| self.u32(at + 4 * k)).collect::<Option<_>>()?;
        (n > 0 && v.windows(2).all(|w| w[0] < w[1])).then_some(v)
    }

    /// Does this shader tell the materials by the vertices?
    fn by_vertex(&self, shader: usize) -> bool {
        self.shaders.get(shader).is_some_and(|s| {
            let has = |p: &str| s.textures.iter().any(|t| t.param_hash == p);
            FLAT.iter().all(|f| has(f.0)) && !s.textures.iter().any(|t| t.param_hash == MATERIAL_ID && t.hash64 != "5d7a3a87cc19967d")
        })
    }

    /// Does this geometry's every vertex give its material, as 4 times its number and 2 in the second byte of colour
    /// 24? Not all do whose shader would: `tshirtcrewneck_mr1_029_disheveled` has 255 there, and a garment written
    /// into it with material numbers was drawn black (run g19, 2026-12-17).
    fn numbered(&self, geometry: usize) -> bool {
        ms::read(&self.d, self.virt, self.l.buffers[geometry].g)
            .is_ok_and(|m| m.stream(24).is_some_and(|s| s.size == 4 && s.data.chunks_exact(4).all(|c| c[1] % 4 == 2 && c[1] < 4 * MATERIALS as u8)))
    }

    /// Points the garment's own textures at the flat ones.
    fn flatten(&mut self) -> usize {
        let mut n = 0;
        for s in &self.shaders {
            for t in &s.textures {
                let Some(flat) = FLAT.iter().find(|f| f.0 == t.param_hash) else { continue };
                // the record: parameter slots at +0x10, each to its texture at +0x30, which has the hash at +8
                let at = self.ptr(s.record_off as usize + 0x10).and_then(|a| self.ptr(a + 8 * t.param)).and_then(|t| self.ptr(t + 0x30));
                if let Some(at) = at.filter(|&a| format!("{:016x}", u64::from_le_bytes(self.d[a + 8..a + 16].try_into().unwrap())) == t.hash64) {
                    self.d[at + 8..at + 16].copy_from_slice(&flat.1.to_le_bytes());
                    n += 1;
                }
            }
        }
        n
    }
}

/// Can a garment be replaced: its files are there, it is skinned as clothes are, and its vertices give their materials.
/// With each, the room of its top level: the triangles of the geometries there that can take a garment. A converted
/// garment gets no more than that (see `fill`), so the more there is, the more of it is kept.
pub fn places_for(game: &Path, work: &Path, names: Option<PathBuf>, fit: &str, watches: bool) -> Result<Value> {
    if watches {
        let reader = toc::Reader::new(game, names)?;
        return watch::slots(&reader, game, &places(&reader, game, work)?, fit);
    }
    #[derive(Serialize, Deserialize)]
    struct Fine(Vec<(String, usize)>);
    let fine: Fine = wear::kept(game, work, &format!("garments_room2_{fit}_"), || {
        eprintln!("{}", json!({ "status": "Looking which clothes can be replaced (once)" }));
        let reader = toc::Reader::new(game, names)?;
        let all = places(&reader, game, work)?;
        let tag = format!("_{fit}_");
        let mine: Vec<&String> = all.0.keys().filter(|n| n.contains(&tag) && !n.contains('+')).collect();
        let good = |name: &str| -> Option<usize> {
            let o = Open::read(&reader, game, &all.0[name]).ok()?;
            let (_, m) = o.l.models.iter().find(|m| m.0 == 0)?;
            o.bones(m.at)?;
            let room: usize = o.l.models.iter().filter(|m| m.0 == 0).filter(|(_, m)| o.bones(m.at).is_some())
                .flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders))
                .filter(|(g, s)| o.by_vertex(**s) && o.numbered(**g))
                .filter_map(|(g, _)| ms::triangles(&o.d, o.virt, o.l.buffers[*g].g).ok())
                .sum();
            (room > 0).then_some(room)
        };
        Ok(Fine(mine.into_par_iter().filter_map(|n| Some((n.clone(), good(n)?))).collect()))
    })?;
    let room: serde_json::Map<String, Value> = fine.0.iter().map(|(n, r)| (n.clone(), json!(r))).collect();
    Ok(json!({ "fit": fit, "models": fine.0.iter().map(|f| &f.0).collect::<Vec<_>>(), "room": room }))
}

// ---- bones ----

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Joint {
    Hips,
    Spine,
    Neck,
    Head,
    Clavicle,
    Arm,
    Forearm,
    Hand,
    Thigh,
    Calf,
    Foot,
    Toe,
}
use Joint::*;

/// 0: the middle, 1: left, 2: right
type Side = usize;

/// What a bone is, by its name (Forza's, Mixamo's, VRM's, Unreal's, Blender's and the game's own ways of naming).
fn joint(name: &str) -> Option<(Joint, Side)> {
    let name = name.rsplit([':', '|']).next()?;
    // words: at what isn't a letter, and where capitals begin
    let mut words: Vec<String> = vec![String::new()];
    let mut low = false;
    for c in name.chars() {
        if !c.is_ascii_alphabetic() || (c.is_ascii_uppercase() && low) {
            words.push(String::new());
        }
        if c.is_ascii_alphabetic() {
            words.last_mut().unwrap().push(c.to_ascii_lowercase());
        }
        low = c.is_ascii_lowercase();
    }
    let mut side = 0;
    words.retain(|w| {
        match w.as_str() {
            "l" | "left" => side = 1,
            "r" | "right" => side = 2,
            _ => return !w.is_empty() && !["skel", "bip", "bone", "def", "mixamorig", "cc", "base", "j", "c", "org", "jnt", "joint"].contains(&w.as_str()),
        }
        false
    });
    let all = words.concat();
    for (s, w) in [(1, "left"), (2, "right")] {
        if side == 0 && all.starts_with(w) {
            side = s;
        }
    }
    let has = |list: &[&str]| list.iter().any(|w| all.contains(w));
    if has(&["twist", "corrective", "helper", "cloth", "dress", "skirt", "pole", "target", "prop", "roll", "thumb", "index", "middle", "ring", "pinky", "little", "finger", "eye", "jaw", "breast", "hair", "acromion", "scapula"]) || words.iter().any(|w| w == "ik" || w == "end" || w == "nub") {
        return None;
    }
    let found = if has(&["forearm", "lowerarm", "lowarm", "elbow"]) {
        Forearm
    } else if has(&["shoulder", "clavicle", "collar"]) {
        Clavicle
    } else if has(&["arm"]) && !has(&["armature"]) {
        Arm
    } else if has(&["hand", "wrist"]) {
        Hand
    } else if has(&["thigh", "upleg", "upperleg"]) || (side > 0 && has(&["hip"])) {
        Thigh
    } else if has(&["calf", "shin", "knee", "leg"]) {
        Calf
    } else if has(&["foot", "ankle"]) {
        Foot
    } else if has(&["toe", "ball"]) {
        Toe
    } else if has(&["pelvis", "hips", "hip"]) {
        Hips
    } else if has(&["spine", "chest", "torso", "abdomen", "waist"]) {
        Spine
    } else if has(&["neck"]) {
        Neck
    } else if has(&["head"]) {
        Head
    } else {
        return None;
    };
    let paired = matches!(found, Clavicle | Arm | Forearm | Hand | Thigh | Calf | Foot | Toe);
    (paired == (side > 0)).then_some((found, side))
}

/// The bone of the game's hand that a finger's bone is, by its name: `LeftHandIndex1`, `f_index.01.L`, `J_Bip_L_Thumb2`,
/// `leftMiddleProximal`, `Bip01 L Finger11`.
fn finger(name: &str) -> Option<String> {
    let name = name.rsplit([':', '|']).next()?;
    let mut words: Vec<String> = vec![String::new()];
    let mut before = ' ';
    for c in name.chars() {
        if !c.is_ascii_alphanumeric() || (c.is_ascii_uppercase() && !before.is_ascii_uppercase()) || c.is_ascii_digit() != before.is_ascii_digit() {
            words.push(String::new());
        }
        if c.is_ascii_alphanumeric() {
            words.last_mut().unwrap().push(c.to_ascii_lowercase());
        }
        before = c;
    }
    let side = words.iter().find_map(|w| match w.as_str() { "l" | "left" => Some('L'), "r" | "right" => Some('R'), _ => None })?;
    if words.iter().any(|w| w == "end" || w == "nub") {
        return None;
    }
    let number = words.iter().rev().find_map(|w| w.parse::<usize>().ok());
    if words.iter().any(|w| w == "finger") {
        // 3ds Max's: the finger, then its joint, which the first has none of
        let digits = words.iter().rev().find(|w| w.parse::<usize>().is_ok())?.as_bytes();
        let (which, at) = match *digits { [f] => (f - b'0', 0), [f, j] => (f - b'0', j - b'0'), _ => return None };
        return (which < 5 && at < 3).then(|| format!("SKEL_{side}_Finger{which}{}", if which == 0 { at } else { at + 1 }));
    }
    let which = words.iter().find_map(|w| match w.as_str() { "thumb" => Some(0), "index" => Some(1), "middle" | "mid" => Some(2), "ring" => Some(3), "pinky" | "little" => Some(4), _ => None })?;
    let said = |w: &str| words.iter().any(|x| x == w);
    let at = if said("metacarpal") { 0 } else if said("proximal") { 1 } else if said("intermediate") { 2 } else if said("distal") { if which == 0 { 2 } else { 3 } } else {
        let n = number?;
        if which == 0 { n.saturating_sub(1).min(2) } else { n.min(3) }
    };
    Some(format!("SKEL_{side}_Finger{which}{at}"))
}

type Joints = HashMap<(Joint, Side), V3>;

fn mid(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| (a[k] + b[k]) / 2.0)
}
fn minus(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}

/// Where the trunk starts (between the thighs) and ends (the neck).
fn trunk(j: &Joints) -> Option<(V3, V3)> {
    let pair = |joint: Joint| Some(mid(*j.get(&(joint, 1))?, *j.get(&(joint, 2))?));
    Some((pair(Thigh).or_else(|| j.get(&(Hips, 0)).copied())?, j.get(&(Neck, 0)).copied().or_else(|| pair(Arm)).or_else(|| j.get(&(Head, 0)).copied())?))
}

/// The game's body at rest, in glTF's axes.
fn body_joints(skel: &PedSkeleton) -> Joints {
    let mut out = Joints::new();
    let mut put = |key: (Joint, Side), name: String| {
        if let Some(p) = skel.by_hash.get(&joaat(&name.to_lowercase())).and_then(|&i| place_of(&skel.bones[i])) {
            out.insert(key, p);
        }
    };
    put((Hips, 0), "SKEL_Pelvis".into());
    put((Neck, 0), "SKEL_Neck0".into());
    put((Head, 0), "SKEL_Head".into());
    for (s, l) in [(1, "L"), (2, "R")] {
        for (j, n) in [(Clavicle, "Clavicle"), (Arm, "UpperArm"), (Forearm, "Forearm"), (Hand, "Hand"), (Thigh, "Thigh"), (Calf, "Calf"), (Foot, "Foot"), (Toe, "Toe0")] {
            put((j, s), format!("SKEL_{l}_{n}"));
        }
    }
    out
}

fn place_of(b: &drawable::Bone) -> Option<V3> {
    b.pivot.or_else(|| b.bind_matrix.map(|m| [m[12], m[13], m[14]])).map(to_gltf)
}

/// The turn that takes direction `a` to `b` by the shortest way (rows).
fn turn_to(a: V3, b: V3) -> M3 {
    let (a, b) = (unit(a), unit(b));
    let v = cross(a, b);
    let c = dot(a, b);
    if c < -0.9999 {
        return [[-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, -1.0]];
    }
    let k = 1.0 / (1.0 + c);
    let x = [[0.0, -v[2], v[1]], [v[2], 0.0, -v[0]], [-v[1], v[0], 0.0]];
    std::array::from_fn(|r| std::array::from_fn(|q| (r == q) as u8 as f32 + x[r][q] + k * (0..3).map(|i| x[r][i] * x[i][q]).sum::<f32>()))
}

const STRAIGHT: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn turned(m: &M3, v: V3) -> V3 {
    std::array::from_fn(|r| dot(m[r], v))
}

/// How what hangs on one bone moves.
#[derive(Clone, Copy)]
enum Way {
    /// from here to there, longer along the bone, turned
    Limb { from: V3, to: V3, along: V3, long: f32, wide: f32, turn: M3 },
    /// the trunk: its own width and height, and where its middle line is at each height
    Trunk { from: (V3, V3), to: (V3, V3), wide: f32, deep: f32 },
}

impl Way {
    fn place(&self, v: V3) -> V3 {
        match self {
            Way::Limb { from, to, along, long, wide, turn } => {
                let d = minus(v, *from);
                let a = dot(d, *along);
                let t = turned(turn, std::array::from_fn(|k| (d[k] - along[k] * a) * wide + along[k] * a * long));
                std::array::from_fn(|k| to[k] + t[k])
            }
            Way::Trunk { from, to, wide, deep } => {
                let t = (v[1] - from.0[1]) / (from.1[1] - from.0[1]);
                let on = |l: &(V3, V3), k: usize| l.0[k] + (l.1[k] - l.0[k]) * t.clamp(-0.3, 1.2);
                [on(to, 0) + (v[0] - on(from, 0)) * wide, to.0[1] + (to.1[1] - to.0[1]) * t, on(to, 2) + (v[2] - on(from, 2)) * deep]
            }
        }
    }

    fn direct(&self, n: V3) -> V3 {
        match self {
            Way::Limb { turn, .. } => turned(turn, n),
            Way::Trunk { .. } => n,
        }
    }
}

/// How each bone's part of the source goes onto the game's body; None when its bones don't say where its trunk is.
fn ways(from: &Joints, to: &Joints) -> Option<HashMap<(Joint, Side), Way>> {
    let (a, b) = (trunk(from)?, trunk(to)?);
    let (la, lb) = (a.1[1] - a.0[1], b.1[1] - b.0[1]);
    if la.abs() < 1e-6 {
        return None;
    }
    let size = |p: Joint, q: Joint, s: Side| Some((length(minus(*from.get(&(q, s))?, *from.get(&(p, s))?)), length(minus(*to.get(&(q, s))?, *to.get(&(p, s))?))));
    // how much larger the game's body is, over all bones that both have
    let mut sum = (la.abs(), lb);
    for (p, q) in [(Arm, Forearm), (Forearm, Hand), (Thigh, Calf), (Calf, Foot)] {
        for s in [1, 2] {
            if let Some((x, y)) = size(p, q, s) {
                sum = (sum.0 + x, sum.1 + y);
            }
        }
    }
    let whole = sum.1 / sum.0;
    let across = |j: &Joints| Some(length(minus(*j.get(&(Arm, 1))?, *j.get(&(Arm, 2))?)));
    let wide = across(from).zip(across(to)).map_or(whole, |(x, y)| (y / x).clamp(whole * 0.85, whole * 1.15));
    let still = |at: V3, there: V3| Way::Limb { from: at, to: there, along: [0.0, 1.0, 0.0], long: whole, wide: whole, turn: STRAIGHT };
    let mut out = HashMap::new();
    let middle = Way::Trunk { from: a, to: b, wide, deep: whole };
    for j in [Hips, Spine] {
        out.insert((j, 0), middle);
    }
    for j in [Neck, Head] {
        if let (Some(x), Some(y)) = (from.get(&(j, 0)), to.get(&(j, 0))) {
            out.insert((j, 0), still(*x, *y));
        }
    }
    for s in [1, 2] {
        if let (Some(x), Some(y)) = (from.get(&(Arm, s)), to.get(&(Arm, s))) {
            out.insert((Clavicle, s), still(*x, *y));
        }
        for (p, q, last) in [(Arm, Forearm, false), (Forearm, Hand, true), (Thigh, Calf, false), (Calf, Foot, false), (Foot, Toe, true)] {
            let (Some(&x), Some(&y), Some(&xe), Some(&ye)) = (from.get(&(p, s)), to.get(&(p, s)), from.get(&(q, s)), to.get(&(q, s))) else { continue };
            let (d, e) = (minus(xe, x), minus(ye, y));
            if length(d) < 1e-6 {
                continue;
            }
            let way = |from: V3, to: V3, long: f32| Way::Limb { from, to, along: unit(d), long, wide: whole, turn: turn_to(d, e) };
            out.insert((p, s), way(x, y, length(e) / length(d)));
            // the end goes on as the bone before it
            if last {
                out.insert((q, s), way(xe, ye, whole));
            }
        }
        if let (None, Some(&x), Some(&y)) = (out.get(&(Foot, s)), from.get(&(Foot, s)), to.get(&(Foot, s))) {
            out.insert((Foot, s), still(x, y));
        }
    }
    Some(out)
}

// ---- the new garment ----

/// What moves together, to keep a sleeve from following the hip it lies beside: 1 and 2 the arms, 3 and 4 the legs.
fn limb(j: (Joint, Side)) -> u8 {
    match j.0 {
        Arm | Forearm | Hand => j.1 as u8,
        Thigh | Calf | Foot | Toe => 2 + j.1 as u8,
        _ => 0,
    }
}

/// A garment ready to be put in: in the game's axes.
#[derive(Default)]
pub struct Made {
    pos: Vec<V3>,
    nrm: Vec<V3>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    /// its material, and the limb it belongs to when that is known
    material: Vec<u8>,
    limb: Vec<Option<u8>>,
    /// sRGB, of each material
    colours: Vec<[u8; 3]>,
    /// by its own bones, or only laid over the old one
    posed: bool,
    /// whether each vertex is of the side seen from behind: a triangle's corners all are, or none, so no print is torn between the two
    back: Vec<bool>,
    /// where each vertex lies on the picture its file brings (`lay_open`), in metres as `pos`; empty: where it is
    lay: Vec<V3>,
    /// whether another cloth covers it, so that it has a place of its own there, `below` the front or the back
    under: Vec<bool>,
    below: [f32; 2],
    /// what its file's pictures show of it, front and back
    own: Vec<(&'static str, decor::Layer)>,
    /// how much each vertex of a whole person follows the bones of its head, hands and feet, as its file says; empty: not known
    ends: Vec<Vec<(u32, f32)>>,
}

fn boxed<'a>(ps: impl Iterator<Item = &'a V3>) -> (V3, V3) {
    ps.fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), p| (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))))
}

/// Moves the two sides of one sheet, a triangle for each in the very same place, a little apart: made lighter, points in one place are
/// one, and of each two such triangles either went. The lenses of Forza's aviators were stars [game].
fn apart(m: &mut Made) {
    let place = |t: &[u32]| {
        let mut at = [t[0], t[1], t[2]].map(|v| m.pos[v as usize].map(|x| (x * 20000.0).round() as i32));
        at.sort();
        at
    };
    let mut of: HashMap<[[i32; 3]; 3], usize> = HashMap::new();
    m.idx.chunks_exact(3).for_each(|t| *of.entry(place(t)).or_default() += 1);
    let twins: HashSet<u32> = m.idx.chunks_exact(3).filter(|t| of[&place(t)] > 1).flatten().copied().collect();
    for v in twins {
        let v = v as usize;
        m.pos[v] = std::array::from_fn(|k| m.pos[v][k] + m.nrm[v][k] * 0.0003);
    }
}

fn make(plan: &Plan, source: Source, skel: &PedSkeleton, old: (V3, V3)) -> Result<Made> {
    let Source { parts, bones, arms, placed } = source;
    let take = |i: usize| plan.parts.as_ref().is_none_or(|p| p.contains(&i));
    let mut parts: Vec<gs::Part> = parts.into_iter().enumerate().filter(|(i, p)| take(*i) && !p.behind).map(|p| p.1).collect();
    ensure!(!parts.is_empty(), "no part of the model is chosen");
    let to = body_joints(skel);
    // arms held another way than the game's body holds them
    for a in &arms {
        let s = if a.left { 1 } else { 2 };
        let (Some(&x), Some(&y)) = (to.get(&(Arm, s)), to.get(&(Hand, s))) else { continue };
        let turn = turn_to(a.along, minus(y, x));
        for (i, p) in parts.iter_mut().enumerate() {
            let of = plan.parts.as_ref().map_or(i, |l| { let mut l = l.clone(); l.sort_unstable(); l.dedup(); l[i] });
            for (v, share) in a.shares[of].iter().enumerate().filter(|x| *x.1 > 0.0) {
                let there = turned(&turn, minus(p.pos[v], a.shoulder));
                p.pos[v] = std::array::from_fn(|k| p.pos[v][k] + (a.shoulder[k] + there[k] - p.pos[v][k]) * share);
                let n = turned(&turn, p.nrm[v]);
                p.nrm[v] = unit(std::array::from_fn(|k| p.nrm[v][k] + (n[k] - p.nrm[v][k]) * share));
            }
        }
    }
    refine(&mut parts, plan.colours > 1);
    // lace gets its holes and a logo its outline, as far as the triangles are small enough for them
    parts.iter_mut().for_each(gs::leave_out_clear);

    // what each bone is, or the nearest one above it that is known
    let own: Vec<Option<(Joint, Side)>> = bones.iter().map(|b| joint(&b.name)).collect();
    let mut joints = Joints::new();
    for (b, j) in bones.iter().zip(&own) {
        if let Some(j) = j {
            joints.entry(*j).or_insert(b.at);
        }
    }
    let known = |mut i: usize| {
        for _ in 0..bones.len() {
            if own[i].is_some() {
                return own[i];
            }
            i = bones[i].parent?;
        }
        None
    };
    let known: Vec<(Joint, Side)> = (0..bones.len()).map(|i| known(i).unwrap_or((Spine, 0))).collect();
    let ways = if parts.iter().any(|p| !p.skin.is_empty()) { ways(&joints, &to) } else { None };

    let mut m = Made { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), idx: Vec::new(), material: Vec::new(), limb: Vec::new(), colours: Vec::new(), posed: ways.is_some(), back: Vec::new(), lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(), ends: Vec::new() };
    // the bones of the game's that the ends of the limbs follow: a hand only when the file has its fingers, for else the
    // game's own hand knows better where they bend
    let ends: Vec<Option<u32>> = if plan.whole && m.posed {
        let has = |n: &str| Some(joaat(&n.to_lowercase())).filter(|h| skel.by_hash.contains_key(h));
        let digits: Vec<Option<u32>> = bones.iter().map(|b| if b.name.starts_with("SKEL_") && b.name.contains("_Finger") { has(&b.name) } else { finger(&b.name).and_then(|n| has(&n)) }).collect();
        let fingers = digits.iter().flatten().count() >= 10;
        (0..bones.len())
            .map(|i| {
                let l = if known[i].1 == 1 { "L" } else { "R" };
                match known[i].0 {
                    Head => has("SKEL_Head"),
                    Foot => has(&format!("SKEL_{l}_Foot")),
                    Toe => has(&format!("SKEL_{l}_Toe0")),
                    Hand if fingers => {
                        let mut at = Some(i);
                        while let Some(b) = at.filter(|&b| own[b].is_none()) {
                            if digits[b].is_some() {
                                return digits[b];
                            }
                            at = bones[b].parent;
                        }
                        has(&format!("SKEL_{l}_Hand"))
                    }
                    _ => None,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut shade = Vec::new();
    let any_uv = parts.iter().all(|p| p.uv.len() == p.pos.len());
    // each triangle's part and its corners there
    let from: Vec<(usize, [u32; 3])> = parts.iter().enumerate().flat_map(|(i, p)| p.idx.chunks_exact(3).map(move |t| (i, [t[0], t[1], t[2]]))).collect();
    for p in &parts {
        let first = m.pos.len() as u32;
        for v in 0..p.pos.len() {
            let (mut at, mut n, mut mine) = (p.pos[v], p.nrm[v], None);
            if let Some(ways) = &ways {
                let weights = p.skin.get(v).map_or(&[][..], |w| w);
                let way = |mut j: (Joint, Side)| loop {
                    if let Some(w) = ways.get(&j) {
                        return *w;
                    }
                    j = match j.0 {
                        Hand => (Forearm, j.1),
                        Forearm => (Arm, j.1),
                        Arm => (Clavicle, j.1),
                        Toe => (Foot, j.1),
                        Foot => (Calf, j.1),
                        Calf => (Thigh, j.1),
                        _ => (Spine, 0),
                    };
                };
                let sum: f32 = weights.iter().map(|w| w.1).sum();
                let (mut q, mut d, mut votes) = ([0.0; 3], [0.0; 3], [0.0f32; 5]);
                for &(b, w) in weights {
                    let j = known[b as usize];
                    let way = way(j);
                    let (a, b) = (way.place(at), way.direct(n));
                    (0..3).for_each(|k| (q[k], d[k]) = (q[k] + a[k] * w / sum, d[k] + b[k] * w / sum));
                    votes[limb(j) as usize] += w;
                }
                if sum > 0.0 {
                    (at, n) = (q, unit(d));
                    mine = (0..5u8).max_by(|a, b| votes[*a as usize].total_cmp(&votes[*b as usize]));
                } else {
                    at = way((Spine, 0)).place(at);
                }
            }
            m.pos.push(at);
            m.nrm.push(n);
            m.limb.push(mine);
            if !ends.is_empty() {
                let weights = p.skin.get(v).map_or(&[][..], |w| w);
                let sum: f32 = weights.iter().map(|w| w.1).sum();
                let mut of: BTreeMap<u32, f32> = BTreeMap::new();
                for &(b, w) in weights {
                    if let Some(bone) = ends[b as usize] {
                        *of.entry(bone).or_default() += w / sum;
                    }
                }
                m.ends.push(of.into_iter().collect());
            }
            m.uv.push(if any_uv { p.uv[v] } else { [0.0; 2] });
        }
        m.idx.extend(p.idx.iter().map(|i| i + first));
        shade.extend(p.idx.chunks_exact(3).map(|t| colour_of(p, t)));
    }

    if !m.posed && placed {
        // its shoulders to the body's, and less and less down to the hips
        let of = |s: Side| Some((arms.iter().find(|a| a.left == (s == 1))?.shoulder, *to.get(&(Arm, s))?));
        if let (Some((a, x)), Some((b, y))) = (of(1), of(2)) {
            let (here, there) = (mid(a, b), mid(x, y));
            let wide = ((x[0] - y[0]) / (a[0] - b[0])).clamp(0.85, 1.15);
            for p in &mut m.pos {
                let k = (p[1] / here[1].max(0.1)).clamp(0.0, 1.0);
                *p = [there[0] + (p[0] - here[0]) * (1.0 + (wide - 1.0) * k), p[1] + (there[1] - here[1]).clamp(-0.12, 0.12) * k, p[2] + (there[2] - here[2]).clamp(-0.08, 0.08) * k];
            }
        }
    } else if !m.posed {
        // without a skeleton its size is all there is to go by. Most are made to the size of people, in one unit or
        // another; it hangs where the old one does, shoes stand where those do
        let new = boxed(m.pos.iter());
        let most = |b: &(V3, V3)| (0..3).map(|k| b.1[k] - b.0[k]).fold(0.0, f32::max);
        let same = most(&old) / most(&new).max(1e-6);
        let k = [1.0, 0.01, 0.0254, 0.1, 0.001].into_iter().find(|k| (0.6..1.7).contains(&(same / k))).unwrap_or(same);
        let (a, b) = (mid(new.0, new.1), mid(old.0, old.1));
        let (from, to) = if sixng_core::pedlook::slot_of(&plan.replaces.to_lowercase()) == "feet" { (new.0[1], old.0[1]) } else { (new.1[1], old.1[1]) };
        m.pos.iter_mut().for_each(|p| *p = [b[0] + (p[0] - a[0]) * k, to + (p[1] - from) * k, b[2] + (p[2] - a[2]) * k]);
    }

    // what the user changed, about the middle of it
    let c = { let b = boxed(m.pos.iter()); mid(b.0, b.1) };
    let (sin, cos) = plan.turn.to_radians().sin_cos();
    for (p, n) in m.pos.iter_mut().zip(&mut m.nrm) {
        let d: V3 = std::array::from_fn(|k| (p[k] - c[k]) * plan.scale[k]);
        *p = [c[0] + d[0] * cos + d[2] * sin + plan.shift[0], c[1] + d[1] + plan.shift[1], c[2] - d[0] * sin + d[2] * cos + plan.shift[2]];
        let d: V3 = std::array::from_fn(|k| n[k] / plan.scale[k].abs().max(1e-3));
        *n = unit([d[0] * cos + d[2] * sin, d[1], -d[0] * sin + d[2] * cos]);
    }
    if !any_uv {
        // laid on flat from the side it faces, a metre each
        for (v, uv) in m.uv.iter_mut().enumerate() {
            let (p, n) = (m.pos[v], m.nrm[v].map(f32::abs));
            *uv = if n[1] > n[0] && n[1] > n[2] { [p[0], p[2]] } else if n[0] > n[2] { [p[2], p[1]] } else { [p[0], p[1]] };
        }
    }
    paint(&mut m, &shade, plan.colours.clamp(1, MATERIALS));
    apart(&mut m);
    m.pos.iter_mut().for_each(|p| *p = to_game(*p));
    m.nrm.iter_mut().for_each(|p| *p = to_game(*p));
    if plan.keep_picture && parts.iter().any(|p| p.picture.is_some()) {
        lay_open(&mut m, &shade);
        m.own = [("Front", 1.0), ("Back", -1.0)].into_iter().filter_map(|(side, sign)| Some((side, own_picture(&m, &parts, &from, sign)?))).collect();
        // what lies on the cloth like a print is in the picture now; as a shape of its own the cloth would show through it
        let laid = laid_on(&m, &from, parts.len());
        if laid.contains(&true) {
            m.idx = m.idx.chunks_exact(3).zip(&from).filter(|(_, f)| !laid[f.0]).flat_map(|(t, _)| t.iter().copied()).collect();
        }
    }
    Ok(m)
}

/// What one sees of a garment from the front (`sign` 1) or the back, in the pictures of its file: `from` has each triangle's
/// part and its corners there. It goes on a little past the garment's edges, for its lighter forms are not as wide everywhere.
fn own_picture(m: &Made, parts: &[gs::Part], from: &[(usize, [u32; 3])], sign: f32) -> Option<decor::Layer> {
    const LONG: f32 = 2048.0;
    const PAST: usize = 10;
    let mine: Vec<usize> = (0..from.len()).filter(|t| m.back[m.idx[3 * t] as usize] == (sign < 0.0)).collect();
    let to = |v: u32| { let p = m.lies(v as usize); [p[0] * sign, p[2], -p[1] * sign] };
    let b = boxed(mine.iter().flat_map(|t| &m.idx[3 * t..3 * t + 3]).map(|v| to(*v)).collect::<Vec<_>>().iter());
    let size = [b.1[0] - b.0[0], b.1[1] - b.0[1]];
    let k = (LONG - 2.0 * PAST as f32) / size[0].max(size[1]);
    if mine.is_empty() || !k.is_finite() {
        return None;
    }
    let (w, h) = ((size[0] * k).ceil() as usize + 2 * PAST, (size[1] * k).ceil() as usize + 2 * PAST);
    let mut px = vec![[0u8; 4]; w * h];
    let mut depth = vec![f32::MIN; w * h];
    let mut folds = mine.iter().any(|t| parts[from[*t].0].relief.is_some()).then(|| vec![decor::LEVEL; w * h]);
    for t in mine {
        let q = [0, 1, 2].map(|i| { let p = to(m.idx[3 * t + i]); [(p[0] - b.0[0]) * k + PAST as f32, (b.1[1] - p[1]) * k + PAST as f32, p[2]] });
        let (p, corners) = (&parts[from[t].0], from[t].1);
        let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
        if area.abs() < 1e-6 {
            continue;
        }
        let relief = parts[from[t].0].relief.as_deref().filter(|_| folds.is_some() && p.uv.len() == p.pos.len());
        let lean = relief.map(|_| leaning(corners.map(|v| p.uv[v as usize]), [0, 1, 2].map(|i| m.pos[m.idx[3 * t + i] as usize]), q.map(|q| [q[0], q[1]])));
        let span = |k: usize, most: usize| (q.iter().map(|q| q[k]).fold(f32::MAX, f32::min).floor().max(0.0) as usize, (q.iter().map(|q| q[k]).fold(f32::MIN, f32::max).ceil() as usize).min(most - 1));
        let ((x0, x1), (y0, y1)) = (span(0, w), span(1, h));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((q[1][0] - fx) * (q[2][1] - fy) - (q[2][0] - fx) * (q[1][1] - fy)) / area;
                let w1 = ((q[2][0] - fx) * (q[0][1] - fy) - (q[0][0] - fx) * (q[2][1] - fy)) / area;
                let at = [w0, w1, 1.0 - w0 - w1];
                let z = (0..3).map(|i| at[i] * q[i][2]).sum::<f32>();
                if at.iter().any(|a| *a < -1e-4) || z <= depth[y * w + x] {
                    continue;
                }
                let c = match &p.picture {
                    Some(i) if p.uv.len() == p.pos.len() => i.sharp(std::array::from_fn(|k| (0..3).map(|i| at[i] * p.uv[corners[i] as usize][k]).sum())),
                    _ => Some([255.0; 3]),
                };
                // through a hole one sees what is behind it
                let Some(c) = c else { continue };
                depth[y * w + x] = z;
                let [r, g, b] = std::array::from_fn(|k| (c[k] * p.colour[k] as f32 / 255.0).round().clamp(0.0, 255.0) as u8);
                px[y * w + x] = [r, g, b, 255];
                if let Some(folds) = &mut folds {
                    folds[y * w + x] = match (relief, lean) {
                        (Some(r), Some(lean)) => {
                            let uv = std::array::from_fn(|k| (0..3).map(|i| at[i] * p.uv[corners[i] as usize][k]).sum());
                            let (own, [metal, rough]) = (r.lean(uv), r.shine(uv));
                            let to: [f32; 2] = std::array::from_fn(|k| own[0] * lean[0][k] + own[1] * lean[1][k]);
                            let long = to[0].hypot(to[1]).max(1.0);
                            let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
                            [byte(to[0] / long / 2.0 + 0.502), byte(to[1] / long / 2.0 + 0.502), byte(metal), byte(rough)]
                        }
                        _ => decor::LEVEL,
                    };
                }
            }
        }
    }
    let mut edge: Vec<usize> = (0..px.len()).filter(|&i| px[i][3] > 0).collect();
    for _ in 0..PAST {
        let mut next = Vec::new();
        for i in edge {
            let (x, y) = (i % w, i / w);
            for (a, b) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if a < w && b < h && px[b * w + a][3] == 0 {
                    px[b * w + a] = px[i];
                    if let Some(folds) = &mut folds {
                        folds[b * w + a] = folds[i];
                    }
                    next.push(b * w + a);
                }
            }
        }
        edge = next;
    }
    let picture = image::RgbaImage::from_raw(w as u32, h as u32, px.into_iter().flatten().collect())?;
    let past = PAST as f32 / k;
    let centre = [b.0[0] - past + w as f32 / k / 2.0, b.1[1] + past - h as f32 / k / 2.0];
    let folds = folds.and_then(|f| image::RgbaImage::from_raw(w as u32, h as u32, f.into_iter().flatten().collect()));
    Some(decor::Layer::flat(picture, centre, [w as f32 / k, h as f32 / k]).with(folds))
}

/// Which parts of the garment are no more than something laid flat on the rest, up to 6 mm above it: a print, a patch, a label.
fn laid_on(m: &Made, from: &[(usize, [u32; 3])], parts: usize) -> Vec<bool> {
    const STEP: f32 = 0.005;
    let mut out = vec![false; parts];
    if parts < 2 {
        return out;
    }
    let cell = |p: &V3| p.map(|v| (v / 0.008).floor() as i32);
    let mut near: HashMap<[i32; 3], Vec<(usize, V3)>> = HashMap::new();
    let mut spots: Vec<Vec<(V3, V3)>> = vec![Vec::new(); parts];
    let mut areas = vec![0.0f32; parts];
    for (t, f) in from.iter().enumerate() {
        let q = [0, 1, 2].map(|k| m.pos[m.idx[3 * t + k] as usize]);
        let n = cross(minus(q[1], q[0]), minus(q[2], q[0]));
        areas[f.0] += length(n) / 2.0;
        let mean = std::array::from_fn(|k| (0..3).map(|c| m.nrm[m.idx[3 * t + c] as usize][k]).sum::<f32>());
        let n = if dot(n, mean) < 0.0 { n.map(|v| -v) } else { n };
        let steps = ((0..3).map(|k| length(minus(q[k], q[(k + 1) % 3]))).fold(0.0, f32::max) / STEP).ceil().clamp(1.0, 60.0) as usize;
        for (i, j) in (0..steps).flat_map(|i| (0..steps - i).map(move |j| (i, j))) {
            let (a, b) = ((i as f32 + 1.0 / 3.0) / steps as f32, (j as f32 + 1.0 / 3.0) / steps as f32);
            let p: V3 = std::array::from_fn(|k| q[0][k] * (1.0 - a - b) + q[1][k] * a + q[2][k] * b);
            near.entry(cell(&p)).or_default().push((f.0, p));
            spots[f.0].push((p, unit(n)));
        }
    }
    let whole: f32 = areas.iter().sum();
    for part in 0..parts {
        if spots[part].is_empty() || areas[part] > 0.3 * whole {
            continue;
        }
        let over = |(p, n): &(V3, V3)| {
            let c = cell(p);
            (0..27).any(|d| {
                let at = [c[0] + d % 3 - 1, c[1] + d / 3 % 3 - 1, c[2] + d / 9 - 1];
                near.get(&at).is_some_and(|l| l.iter().any(|(of, q)| {
                    let d = minus(*p, *q);
                    let up = dot(d, *n);
                    *of != part && !out[*of] && (0.0001..0.006).contains(&up) && dot(d, d) - up * up < STEP * STEP
                }))
            })
        };
        let step = spots[part].len().div_ceil(4000);
        let some: Vec<_> = spots[part].iter().step_by(step).collect();
        out[part] = some.iter().filter(|s| over(s)).count() * 100 >= some.len() * 92;
    }
    out
}

/// Which ways a triangle's own picture runs to the right and down, told as ways right and down another picture of it: a bump map's leanings
/// on the first are those of the second times these. `uv` its corners on the first, `at` in space, `on` on the second (down is positive).
fn leaning(uv: [[f32; 2]; 3], at: [V3; 3], on: [[f32; 2]; 3]) -> [[f32; 2]; 2] {
    // the ways in space of a step right and one down a picture, along the surface
    let ways = |c: &[[f32; 2]; 3]| -> [V3; 2] {
        let (a, b) = ([c[1][0] - c[0][0], c[1][1] - c[0][1]], [c[2][0] - c[0][0], c[2][1] - c[0][1]]);
        let (p, q) = (minus(at[1], at[0]), minus(at[2], at[0]));
        let side = (a[0] * b[1] - a[1] * b[0]).signum();
        [std::array::from_fn(|k| (p[k] * b[1] - q[k] * a[1]) * side), std::array::from_fn(|k| (q[k] * a[0] - p[k] * b[0]) * side)].map(unit)
    };
    let ([right, down], [x, y]) = (ways(&uv), ways(&on));
    // the second's frame is square, as the game makes it
    let y = unit(std::array::from_fn(|k| y[k] - x[k] * dot(x, y)));
    [right, down].map(|w| [dot(w, x), dot(w, y)])
}

/// Opens the garment out for the picture of its own. One look at the front and one at the back leave a sleeve's or a side's edge a few pixels,
/// which then smear over it: what turns away is moved out by the way around its curve (about `ROUND`), so it gets its share. And cloth that
/// lies under other cloth and isn't its colour (under a lapel, a collar, an arm) would show the picture of what covers it: it goes below.
fn lay_open(m: &mut Made, shade: &[[u8; 3]]) {
    const CELL: f32 = 0.006;
    const ROUND: f32 = 0.06;
    let tris = m.idx.len() / 3;
    let corners = |m: &Made, t: usize| [0, 1, 2].map(|k| m.pos[m.idx[3 * t + k] as usize]);
    let area = |q: &[V3; 3]| length(cross(minus(q[1], q[0]), minus(q[2], q[0]))) / 2.0;
    // what one sees of each side: the nearest triangle of each square, and how near
    let mut seen: HashMap<(bool, i32, i32), (f32, usize)> = HashMap::new();
    let places = |m: &Made, t: usize| {
        let (q, back) = (corners(m, t), m.back[m.idx[3 * t] as usize]);
        let n = (((0..3).map(|k| length(minus(q[k], q[(k + 1) % 3]))).fold(0.0, f32::max) / CELL).ceil() as usize).clamp(1, 40);
        (0..n).flat_map(move |i| (0..n - i).map(move |j| {
            let (a, b) = ((i as f32 + 1.0 / 3.0) / n as f32, (j as f32 + 1.0 / 3.0) / n as f32);
            let p: V3 = std::array::from_fn(|k| q[0][k] * (1.0 - a - b) + q[1][k] * a + q[2][k] * b);
            ((back, (p[0] / CELL).floor() as i32, (p[2] / CELL).floor() as i32), if back { p[1] } else { -p[1] })
        }))
    };
    for t in 0..tris {
        for (cell, near) in places(m, t) {
            let e = seen.entry(cell).or_insert((near, t));
            if near > e.0 {
                *e = (near, t);
            }
        }
    }
    let (mut under, mut other, mut whole) = (vec![false; tris], 0.0, 0.0);
    for t in 0..tris {
        // within one square a steep piece is as deep as it is steep
        let q = corners(m, t);
        let n = cross(minus(q[1], q[0]), minus(q[2], q[0]));
        let deep = 0.012 + 2.0 * CELL * n[0].hypot(n[2]) / n[1].abs().max(1e-9);
        let (mut all, mut hid, mut unlike) = (0, 0, 0);
        for (cell, near) in places(m, t) {
            let (top, by) = seen[&cell];
            all += 1;
            if top - near > deep {
                hid += 1;
                unlike += (0..3).any(|k| shade[t][k].abs_diff(shade[by][k]) > 24) as usize;
            }
        }
        under[t] = 2 * hid > all;
        let a = area(&corners(m, t));
        whole += a;
        if under[t] && 2 * unlike > hid {
            other += a;
        }
    }

    // the way the cloth turns at each place, from what is seen of it: a lining looks inward
    let cell = |p: &V3| p.map(|v| (v / 0.02).floor() as i32);
    let mut ways: HashMap<[i32; 3], V3> = HashMap::new();
    for t in (0..tris).filter(|&t| !under[t]) {
        let q = corners(m, t);
        let (n, a) = (unit(std::array::from_fn(|k| (0..3).map(|c| m.nrm[m.idx[3 * t + c] as usize][k]).sum())), area(&q));
        let to = ways.entry(cell(&std::array::from_fn(|k| (q[0][k] + q[1][k] + q[2][k]) / 3.0))).or_default();
        (0..3).for_each(|k| to[k] += n[k] * a);
    }
    m.lay = m
        .pos
        .par_iter()
        .map(|p| {
            let (c, mut n) = (cell(p), [0.0f32; 3]);
            for d in 0..343 {
                let d = [d % 7 - 3, d / 7 % 7 - 3, d / 49 - 3];
                let far = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]) as f32;
                if let Some(w) = ways.get(&std::array::from_fn(|k| c[k] + d[k])).filter(|_| far <= 9.5) {
                    (0..3).for_each(|k| n[k] += w[k] * (1.0 - far / 12.0));
                }
            }
            if dot(n, n) < 1e-14 {
                return *p;
            }
            let n = unit(n);
            let out = |v: f32| ROUND * (v.clamp(-1.0, 1.0).asin() - v);
            [p[0] + out(n[0]), p[1], p[2] + out(n[2])]
        })
        .collect();

    // little of another colour is covered: the whole sheet is for what one sees
    if other < whole * 0.01 {
        m.under = vec![false; m.pos.len()];
        return;
    }
    let mut to: HashMap<(u32, bool), u32> = HashMap::new();
    let mut from = Vec::with_capacity(m.pos.len());
    for i in 0..m.idx.len() {
        let (v, u) = (m.idx[i], under[i / 3]);
        m.idx[i] = *to.entry((v, u)).or_insert_with(|| {
            from.push((v as usize, u));
            from.len() as u32 - 1
        });
    }
    fn pick<T: Clone>(list: &mut Vec<T>, from: &[(usize, bool)]) {
        if !list.is_empty() {
            *list = from.iter().map(|f| list[f.0].clone()).collect();
        }
    }
    (pick(&mut m.pos, &from), pick(&mut m.nrm, &from), pick(&mut m.uv, &from), pick(&mut m.material, &from), pick(&mut m.limb, &from));
    (pick(&mut m.back, &from), pick(&mut m.lay, &from), pick(&mut m.ends, &from));
    m.under = from.iter().map(|f| f.1).collect();
    m.below = [false, true].map(|back| {
        let edge = |under: bool, first: f32, more: fn(f32, f32) -> f32| (0..m.pos.len()).filter(|&v| m.back[v] == back && m.under[v] == under).map(|v| m.lay[v][2]).fold(first, more);
        let (low, high) = (edge(false, f32::MAX, f32::min), edge(true, f32::MIN, f32::max));
        if low < f32::MAX && high > f32::MIN { low - high - 0.02 } else { 0.0 }
    });
}

/// Splits the triangles over which the picture changes, for a colour is a whole triangle's: else letters would have the
/// outlines of the cloth's triangles. Without `colours` only where it has holes. An edge is split for both its sides, so no gap opens.
fn refine(parts: &mut [gs::Part], colours: bool) {
    const MOST: usize = 36_000;
    let b = boxed(parts.iter().flat_map(|p| &p.pos));
    let least = (0..3).map(|k| b.1[k] - b.0[k]).fold(0.0, f32::max) / 200.0;
    for _ in 0..3 {
        let all: usize = parts.iter().map(|p| p.idx.len() / 3).sum();
        let mut left = MOST.saturating_sub(all) / 3;
        for p in parts.iter_mut().filter(|p| p.picture.as_ref().is_some_and(|i| colours || i.has_holes())) {
            let picture = p.picture.clone().unwrap();
            let key = |v: u32| p.pos[v as usize].map(|x| (x / least * 50.0).round() as i32);
            let edge = |a: u32, b: u32| { let (a, b) = (key(a), key(b)); (a.min(b), a.max(b)) };
            let mut split = HashSet::new();
            for t in p.idx.chunks_exact(3) {
                let at = |a: [f32; 3]| {
                    let uv = std::array::from_fn(|k| (0..3).map(|i| p.uv[t[i] as usize][k] * a[i]).sum());
                    // the edge of a hole is one too
                    if picture.is_clear(uv) { [9.0; 3] } else if colours { seen(picture.at(uv)) } else { [0.0; 3] }
                };
                let long = |a: usize, b: usize| length(minus(p.pos[t[a] as usize], p.pos[t[b] as usize])) > least;
                if left == 0 || !(long(0, 1) || long(1, 2) || long(2, 0)) {
                    continue;
                }
                let some = [at([0.34, 0.33, 0.33]), at([0.8, 0.1, 0.1]), at([0.1, 0.8, 0.1]), at([0.1, 0.1, 0.8]), at([0.45, 0.45, 0.1]), at([0.1, 0.45, 0.45]), at([0.45, 0.1, 0.45])];
                if some.iter().any(|c| { let d = minus(*c, some[0]); dot(d, d) > 0.02 }) {
                    left -= 1;
                    for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                        split.insert(edge(t[a], t[b]));
                    }
                }
            }
            if split.is_empty() {
                continue;
            }
            let old = std::mem::take(&mut p.idx);
            let marks: Vec<[bool; 3]> = old.chunks_exact(3).map(|t| [(0, 1), (1, 2), (2, 0)].map(|(a, b)| split.contains(&edge(t[a], t[b])))).collect();
            let mut made: HashMap<(u32, u32), u32> = HashMap::new();
            let mut half = |p: &mut gs::Part, a: u32, b: u32| {
                *made.entry((a.min(b), a.max(b))).or_insert_with(|| {
                    let (a, b) = (a as usize, b as usize);
                    p.pos.push(mid(p.pos[a], p.pos[b]));
                    p.nrm.push(unit(mid(p.nrm[a], p.nrm[b])));
                    p.uv.push(std::array::from_fn(|k| (p.uv[a][k] + p.uv[b][k]) / 2.0));
                    if !p.skin.is_empty() {
                        let mut w: Vec<(u16, f32)> = p.skin[a].iter().map(|w| (w.0, w.1 / 2.0)).collect();
                        for x in &p.skin[b] {
                            match w.iter_mut().find(|w| w.0 == x.0) {
                                Some(w) => w.1 += x.1 / 2.0,
                                None => w.push((x.0, x.1 / 2.0)),
                            }
                        }
                        p.skin.push(w);
                    }
                    p.pos.len() as u32 - 1
                })
            };
            let mut idx = Vec::with_capacity(old.len() * 2);
            for (t, m) in old.chunks_exact(3).zip(marks) {
                // turned so that the split edges come first
                let n = m.iter().filter(|m| **m).count();
                let k = match n {
                    1 => m.iter().position(|m| *m).unwrap(),
                    2 => (m.iter().position(|m| !*m).unwrap() + 1) % 3,
                    _ => 0,
                };
                let [a, b, c] = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
                match n {
                    0 => idx.extend([a, b, c]),
                    1 => {
                        let x = half(p, a, b);
                        idx.extend([a, x, c, x, b, c]);
                    }
                    2 => {
                        let (x, y) = (half(p, a, b), half(p, b, c));
                        idx.extend([x, b, y, a, x, y, a, y, c]);
                    }
                    _ => {
                        let (x, y, z) = (half(p, a, b), half(p, b, c), half(p, c, a));
                        idx.extend([a, x, z, x, b, y, z, y, c, x, y, z]);
                    }
                }
            }
            p.idx = idx;
        }
    }
}

/// The colour a triangle has from its picture, over some places of it.
fn colour_of(p: &gs::Part, t: &[u32]) -> [u8; 3] {
    let Some(picture) = &p.picture else { return p.colour };
    let uv = |k: usize| p.uv[t[k] as usize];
    let (mut sum, mut n) = ([0u32; 3], 0);
    const AT: [[f32; 3]; 7] = [[0.34, 0.33, 0.33], [0.6, 0.2, 0.2], [0.2, 0.6, 0.2], [0.2, 0.2, 0.6], [0.45, 0.45, 0.1], [0.1, 0.45, 0.45], [0.45, 0.1, 0.45]];
    for a in AT {
        let at = std::array::from_fn(|k| (0..3).map(|i| uv(i)[k] * a[i]).sum());
        if !picture.is_clear(at) {
            let c = picture.at(at);
            (0..3).for_each(|k| sum[k] += c[k] as u32);
            n += 1;
        }
    }
    if n == 0 && let Some(at) = picture.seen_on([0, 1, 2].map(uv)) {
        (sum, n) = (picture.at(at).map(u32::from), 1);
    }
    std::array::from_fn(|k| (sum[k] as f32 / n.max(1) as f32 * p.colour[k] as f32 / 255.0).round() as u8)
}

/// As the eye tells colours apart (Oklab).
fn seen(c: [u8; 3]) -> V3 {
    let l = c.map(|v| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
    let q = [0.412_221_47 * l[0] + 0.536_332_55 * l[1] + 0.051_445_995 * l[2], 0.211_903_5 * l[0] + 0.680_699_5 * l[1] + 0.107_396_96 * l[2], 0.088_302_46 * l[0] + 0.281_718_85 * l[1] + 0.629_978_7 * l[2]].map(f32::cbrt);
    [0.210_454_26 * q[0] + 0.793_617_8 * q[1] - 0.004_072_047 * q[2], 1.977_998_5 * q[0] - 2.428_592_2 * q[1] + 0.450_593_7 * q[2], 0.025_904_037 * q[0] + 0.782_771_77 * q[1] - 0.808_675_77 * q[2]]
}

/// Colours nearer than this (squared) are the same.
const CLOSE: f32 = 0.0056;

/// Gathers the triangles' colours into at most `want` materials, the largest first, and parts the vertices by them.
fn paint(m: &mut Made, shade: &[[u8; 3]], want: usize) {
    let area: Vec<f32> = m.idx.chunks_exact(3).map(|t| length(cross(minus(m.pos[t[1] as usize], m.pos[t[0] as usize]), minus(m.pos[t[2] as usize], m.pos[t[0] as usize]))).max(1e-9)).collect();
    // light and shade in the picture aren't colours of the cloth: they count for less
    let lab: Vec<V3> = shade.iter().map(|c| { let c = seen(*c); [c[0] * 0.6, c[1], c[2]] }).collect();
    let far = |a: V3, b: V3| { let d = minus(a, b); dot(d, d) };
    // the middle colour first, then each time the one that most is far from
    let total: f32 = area.iter().sum();
    let mut centres: Vec<V3> = vec![std::array::from_fn(|k| lab.iter().zip(&area).map(|(c, a)| c[k] * a).sum::<f32>() / total)];
    while centres.len() < want {
        let off = |c: V3| centres.iter().map(|x| far(*x, c)).fold(f32::MAX, f32::min);
        let next = (0..lab.len()).max_by(|&a, &b| (off(lab[a]) * area[a].sqrt()).total_cmp(&(off(lab[b]) * area[b].sqrt())));
        match next.map(|i| lab[i]).filter(|c| off(*c) > CLOSE) {
            Some(c) => centres.push(c),
            None => break,
        }
    }
    let nearest = |centres: &[V3], c: V3| (0..centres.len()).min_by(|&a, &b| far(centres[a], c).total_cmp(&far(centres[b], c))).unwrap();
    let mut of: Vec<usize>;
    let mut round = 0;
    loop {
        round += 1;
        of = lab.iter().map(|c| nearest(&centres, *c)).collect();
        for (i, c) in centres.iter_mut().enumerate() {
            let mine = || of.iter().enumerate().filter(|o| *o.1 == i).map(|o| o.0);
            let sum: f32 = mine().map(|t| area[t]).sum();
            if sum > 0.0 {
                *c = std::array::from_fn(|k| mine().map(|t| lab[t][k] * area[t]).sum::<f32>() / sum);
            }
        }
        if round < 16 {
            continue;
        }
        // two that came to lie beside each other are one
        let pair = (0..centres.len()).flat_map(|a| (0..a).map(move |b| (a, b))).find(|&(a, b)| far(centres[a], centres[b]) < CLOSE);
        match pair {
            Some((a, _)) => { centres.remove(a); }
            None => break,
        }
    }

    // a triangle alone among others of one colour takes theirs
    let mut spot: HashMap<[i32; 3], u32> = HashMap::new();
    let at: Vec<u32> = m.pos.iter().map(|p| { let n = spot.len() as u32; *spot.entry(p.map(|v| (v * 5000.0).round() as i32)).or_insert(n) }).collect();
    let mut sides: HashMap<(u32, u32), Vec<usize>> = HashMap::new();
    for (t, v) in m.idx.chunks_exact(3).enumerate() {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let (a, b) = (at[v[a] as usize], at[v[b] as usize]);
            sides.entry((a.min(b), a.max(b))).or_default().push(t);
        }
    }
    for _ in 0..2 {
        let before = of.clone();
        for (t, v) in m.idx.chunks_exact(3).enumerate() {
            let mut near: Vec<usize> = Vec::new();
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (at[v[a] as usize], at[v[b] as usize]);
                near.extend(sides[&(a.min(b), a.max(b))].iter().filter(|x| **x != t).map(|x| before[*x]));
            }
            if near.len() >= 2 && near.iter().all(|n| *n == near[0]) {
                of[t] = near[0];
            }
        }
    }

    // the largest first; the colour of each is the mean of its triangles'
    let mut order: Vec<(f32, usize)> = (0..centres.len()).map(|i| (of.iter().zip(&area).filter(|o| *o.0 == i).map(|o| o.1).sum(), i)).filter(|s: &(f32, usize)| s.0 > 0.0).collect();
    order.sort_by(|a, b| b.0.total_cmp(&a.0));
    m.colours = order
        .iter()
        .map(|(sum, i)| std::array::from_fn(|k| (of.iter().enumerate().filter(|o| *o.1 == *i).map(|(t, _)| shade[t][k] as f32 * area[t]).sum::<f32>() / sum).round() as u8))
        .collect();
    let number: HashMap<usize, u8> = order.iter().enumerate().map(|(n, o)| (o.1, n as u8)).collect();

    let mut to: HashMap<(u32, u8, bool), u32> = HashMap::new();
    let (mut pos, mut nrm, mut uv, mut lim, mut ends) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // it faces +z here
    let behind: Vec<bool> = m.idx.chunks_exact(3).map(|t| t.iter().map(|&v| m.nrm[v as usize][2]).sum::<f32>() < 0.0).collect();
    for (i, v) in m.idx.iter_mut().enumerate() {
        let (c, back) = (number[&of[i / 3]], behind[i / 3]);
        *v = *to.entry((*v, c, back)).or_insert_with(|| {
            let o = *v as usize;
            (pos.push(m.pos[o]), nrm.push(m.nrm[o]), uv.push(m.uv[o]), lim.push(m.limb[o]), m.material.push(c), m.back.push(back));
            ends.extend(m.ends.get(o).cloned());
            pos.len() as u32 - 1
        });
    }
    (m.pos, m.nrm, m.uv, m.limb, m.ends) = (pos, nrm, uv, lim, ends);
}

// ---- pictures printed on it ----

/// Where a garment made here has its prints: the front about (0.25, 0.5) of those UVs, the back about (0.75, 0.5), a
/// fifth of them a metre, which keeps the steps of their short form under a millimetre.
fn laid_out(p: V3, back: bool) -> [f32; 2] {
    let (middle, sign) = if back { (0.75, -1.0) } else { (0.25, 1.0) };
    [middle + p[0] * sign * 0.2, 0.5 - p[2] * 0.2]
}

impl Made {
    /// Where a vertex lies on the garment's own picture; for one of the `back`, and `under` another cloth or not.
    fn place(&self, v: usize, back: bool, under: bool) -> V3 {
        let p = self.lay.get(v).unwrap_or(&self.pos[v]);
        [p[0], p[1], p[2] + if under { self.below[back as usize] } else { 0.0 }]
    }

    fn lies(&self, v: usize) -> V3 {
        self.place(v, self.back[v], self.under.get(v) == Some(&true))
    }

    /// What one sees of it: pictures of the user's go on that.
    fn cloth(&self) -> Cloth {
        let under = |v: usize| self.under.get(v) == Some(&true);
        let all = 0..self.pos.len();
        Cloth {
            pos: all.clone().map(|v| self.lies(v)).collect(),
            nrm: all.clone().map(|v| if under(v) { [0.0; 3] } else { self.nrm[v] }).collect(),
            uv: all.map(|v| laid_out(self.lies(v), self.back[v])).collect(),
            idx: self.idx.chunks_exact(3).filter(|t| !under(t[0] as usize)).flatten().copied().collect(),
        }
    }
}

/// The side a garment's triangle faces, from its corners'.
fn facing(m: &Cloth, t: &[u32]) -> V3 {
    unit(std::array::from_fn(|k| t.iter().map(|&v| m.nrm[v as usize][k]).sum()))
}

/// The garment seen from the front (left) and the back (right), in its colours: where the pictures came to lie.
fn layout(m: &Cloth, colour: impl Fn(u32) -> [u8; 3], sheets: &[Sheet], at: &Path) -> Result<()> {
    const S: usize = 512;
    let pictures = sheets.iter().map(|s| Ok((s.matrix, image::open(&s.picture).with_context(|| format!("reading {}", s.picture.display()))?.to_rgba8()))).collect::<Result<Vec<_>>>()?;
    // its places are the game's here: up is z, the body faces -y
    let b = boxed(m.pos.iter());
    let (wide, high) = ((b.1[0] - b.0[0]).max(1e-3), (b.1[2] - b.0[2]).max(1e-3));
    let k = (S as f32 * 0.92) / wide.max(high);
    let mut px = vec![[0u8; 4]; S * 2 * S];
    let mut depth = vec![f32::MIN; S * 2 * S];
    for (half, sign) in [(0usize, 1.0f32), (1, -1.0)] {
        let to = |p: V3| [S as f32 / 2.0 + (p[0] - (b.0[0] + b.1[0]) / 2.0) * k * sign, S as f32 / 2.0 - (p[2] - (b.0[2] + b.1[2]) / 2.0) * k, -p[1] * sign];
        for t in m.idx.chunks_exact(3) {
            let n = facing(m, t);
            let lit = 0.35 + 0.65 * (-n[1] * sign).max(0.0);
            let c = colour(t[0]).map(|v| v as f32);
            let q = [0, 1, 2].map(|k| to(m.pos[t[k] as usize]));
            let uv = [0, 1, 2].map(|k| m.uv[t[k] as usize]);
            let area = (q[1][0] - q[0][0]) * (q[2][1] - q[0][1]) - (q[2][0] - q[0][0]) * (q[1][1] - q[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let x0 = q.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let x1 = (q.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil() as usize).min(S - 1);
            let y0 = q.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
            let y1 = (q.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil() as usize).min(S - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((q[1][0] - fx) * (q[2][1] - fy) - (q[2][0] - fx) * (q[1][1] - fy)) / area;
                    let w1 = ((q[2][0] - fx) * (q[0][1] - fy) - (q[0][0] - fx) * (q[2][1] - fy)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let z = w0 * q[0][2] + w1 * q[1][2] + w2 * q[2][2];
                    let i = y * S * 2 + half * S + x;
                    if z > depth[i] {
                        depth[i] = z;
                        let uv = [0, 1].map(|k| w0 * uv[0][k] + w1 * uv[1][k] + w2 * uv[2][k]);
                        let mut c = c;
                        for (m, picture) in &pictures {
                            let p = decor::place(m, uv);
                            if p.iter().all(|v| (0.0..1.0).contains(v)) {
                                let over = picture.get_pixel((p[0] * picture.width() as f32) as u32, (p[1] * picture.height() as f32) as u32).0;
                                let a = over[3] as f32 / 255.0;
                                c = std::array::from_fn(|k| c[k] * (1.0 - a) + over[k] as f32 * a);
                            }
                        }
                        let [r, g, b] = c.map(|v| (v * lit).round() as u8);
                        px[i] = [r, g, b, 255];
                    }
                }
            }
        }
    }
    if let Some(p) = at.parent() {
        std::fs::create_dir_all(p)?;
    }
    image::RgbaImage::from_raw((S * 2) as u32, S as u32, px.into_iter().flatten().collect()).context("layout")?.save(at).with_context(|| format!("writing {}", at.display()))
}

#[derive(Deserialize)]
struct Small {
    model: String,
    /// `#rrggbb` of its materials; null: not known
    #[serde(default)]
    colours: Vec<Option<String>>,
    out: PathBuf,
}

/// Small pictures of garments of the game from the front, each in its colours: `plan` is a list of models, colours and files. One that can't
/// be drawn is left out.
pub fn small_pictures(game: &Path, work: &Path, names: Option<PathBuf>, plan: &Path) -> Result<Value> {
    const N: usize = 128;
    let wanted: Vec<Small> = serde_json::from_slice(&std::fs::read(plan)?).context("the list of garments")?;
    let reader = toc::Reader::new(game, names)?;
    let places = places(&reader, game, work)?;
    let one = |w: &Small| -> Result<()> {
        let model = w.model.to_lowercase();
        let path = places.0.get(&model).or(places.0.get(&format!("{model}+hi"))).context("the game has none")?;
        let o = Open::read(&reader, game, path)?;
        let colours: Vec<[f32; 3]> = w.colours.iter().map(|c| c.as_ref().and_then(|c| wear::rgb(c).ok()).map_or([150.0; 3], |c| c.map(|v| v as f32))).collect();
        let mut tris: Vec<([V3; 3], [f32; 3])> = Vec::new();
        for (_, m) in o.l.models.iter().filter(|m| m.0 == 0) {
            for &g in &m.geoms {
                let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g)?;
                let numbers = mesh.stream(24).filter(|s| s.size == 4);
                for t in mesh.idx.chunks_exact(3) {
                    let number = numbers.and_then(|s| s.data.get(t[0] as usize * 4 + 1)).filter(|c| **c != 255).map_or(0, |c| (c / 4) as usize);
                    tris.push((std::array::from_fn(|k| mesh.pos[t[k] as usize]), colours.get(number).or(colours.first()).copied().unwrap_or([150.0; 3])));
                }
            }
        }
        ensure!(!tris.is_empty(), "it has no mesh");
        // what is seen, a square of it: gloves and earrings lie on both sides of the body, and one is enough
        let b = boxed(tris.iter().flat_map(|t| &t.0));
        let pair = b.1[0] - b.0[0] > 4.0 * (b.1[2] - b.0[2]).max(b.1[1] - b.0[1]);
        if pair {
            tris.retain(|t| t.0[0][0] > 0.0);
        }
        // shoes from the side, for from the front they are only toes
        let side = sixng_core::pedlook::slot_of(&model) == "feet";
        let to = |p: V3| if side { [-p[1], p[2], p[0]] } else { [p[0], p[2], -p[1]] };
        let q: Vec<V3> = tris.iter().flat_map(|t| t.0.map(to)).collect();
        let b = boxed(q.iter());
        let k = N as f32 * 0.94 / (b.1[0] - b.0[0]).max(b.1[1] - b.0[1]).max(1e-3);
        // four samples a pixel
        let n = 2 * N;
        let mut px = vec![[0.0f32; 4]; n * n];
        let mut depth = vec![f32::MIN; n * n];
        for (q, (_, colour)) in q.chunks_exact(3).zip(&tris) {
            let at = [0, 1, 2].map(|i| [(q[i][0] - (b.0[0] + b.1[0]) / 2.0) * 2.0 * k + N as f32, N as f32 - (q[i][1] - (b.0[1] + b.1[1]) / 2.0) * 2.0 * k]);
            let normal = unit(cross(minus(q[1], q[0]), minus(q[2], q[0])));
            let lit = 0.45 + 0.55 * (normal[2].abs() * 0.75 + (normal[1] * normal[2].signum() * 0.5).max(0.0)).min(1.0);
            let area = (at[1][0] - at[0][0]) * (at[2][1] - at[0][1]) - (at[2][0] - at[0][0]) * (at[1][1] - at[0][1]);
            if area.abs() < 1e-6 {
                continue;
            }
            let span = |c: usize| (at.iter().map(|p| p[c]).fold(f32::MAX, f32::min).floor().max(0.0) as usize, (at.iter().map(|p| p[c]).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(n - 1));
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            for (y, x) in (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (y, x))) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((at[1][0] - fx) * (at[2][1] - fy) - (at[2][0] - fx) * (at[1][1] - fy)) / area;
                let w1 = ((at[2][0] - fx) * (at[0][1] - fy) - (at[0][0] - fx) * (at[2][1] - fy)) / area;
                let w = [w0, w1, 1.0 - w0 - w1];
                let z = (0..3).map(|i| w[i] * q[i][2]).sum::<f32>();
                if w.iter().all(|w| *w >= 0.0) && z > depth[y * n + x] {
                    depth[y * n + x] = z;
                    px[y * n + x] = [colour[0] * lit, colour[1] * lit, colour[2] * lit, 1.0];
                }
            }
        }
        let small = image::RgbaImage::from_fn(N as u32, N as u32, |x, y| {
            let (x, y) = (x as usize * 2, y as usize * 2);
            let s = [y * n + x, y * n + x + 1, (y + 1) * n + x, (y + 1) * n + x + 1].iter().fold([0.0f32; 4], |a, i| std::array::from_fn(|k| a[k] + px[*i][k]));
            image::Rgba([0, 1, 2, 3].map(|k| if k == 3 { (s[3] * 63.75) as u8 } else { (s[k] / s[3].max(1.0)).round().min(255.0) as u8 }))
        });
        if let Some(p) = w.out.parent() {
            std::fs::create_dir_all(p)?;
        }
        small.save(&w.out)?;
        Ok(())
    };
    let made = wanted.par_iter().filter(|w| one(w).inspect_err(|e| eprintln!("{}: {e:#}", w.model)).is_ok()).count();
    Ok(json!({ "made": made }))
}

// ---- weights ----

/// A vertex of the game's own clothes or body, to take weights from.
struct Near {
    pos: V3,
    nrm: V3,
    bones: Vec<(u32, f32)>,
    limb: Option<u8>,
    /// the garment's own go before the body's
    body: bool,
}

/// Keep weights on their own limb; the torso may blend into an arm or leg at its joint.
fn same_limb(a: Option<u8>, b: Option<u8>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) if x != 0 && y != 0 => x == y,
        _ => true,
    }
}

/// Which limb each bone of the body belongs to, by its hash.
fn limbs(skel: &PedSkeleton) -> HashMap<u32, u8> {
    let of = |mut i: usize| {
        for _ in 0..skel.bones.len() {
            if let Some(j) = skel.bones[i].name.starts_with("SKEL_").then(|| joint(&skel.bones[i].name)).flatten() {
                return limb(j);
            }
            match skel.bones[i].parent {
                Some(p) => i = p as usize,
                None => break,
            }
        }
        0
    };
    skel.by_hash.iter().map(|(h, i)| (*h, of(*i))).collect()
}

/// The bone of the skeleton itself that one of its helpers hangs on (`SKEL_Head` for a lip).
fn plain(bone: u32, skel: &PedSkeleton) -> u32 {
    let mut at = skel.by_hash.get(&bone).copied();
    for _ in 0..skel.bones.len() {
        let Some(i) = at else { break };
        if skel.bones[i].name.starts_with("SKEL_") {
            return joaat(&skel.bones[i].name.to_lowercase());
        }
        at = skel.bones[i].parent.map(|p| p as usize);
    }
    bone
}

fn gather(o: &Open, lod: usize, limbs: &HashMap<u32, u8>, body: bool, out: &mut Vec<Near>) -> Result<()> {
    for (_, m) in o.l.models.iter().filter(|m| m.0 == lod) {
        let Some(bones) = o.bones(m.at) else { continue };
        for &g in &m.geoms {
            let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g)?;
            for (v, pos) in mesh.pos.iter().enumerate() {
                let own: Vec<(u32, f32)> = mesh.bones(v).into_iter().filter_map(|(b, w)| Some((*bones.get(b as usize)?, w as f32 / 255.0))).collect();
                if own.is_empty() {
                    continue;
                }
                let mut votes = [0.0f32; 5];
                let mut told = false;
                for (b, w) in &own {
                    if let Some(&l) = limbs.get(b) {
                        votes[l as usize] += w;
                        told = true;
                    }
                }
                let limb = told.then(|| (0..5u8).max_by(|a, b| votes[*a as usize].total_cmp(&votes[*b as usize])).unwrap());
                out.push(Near { pos: *pos, nrm: mesh.normal(v).unwrap_or([0.0; 3]), bones: own, limb, body });
            }
        }
    }
    Ok(())
}

/// Does much of a garment lie far from every vertex known to follow bones, where those of `other` lie near?
fn bare(m: &Made, near: &[Near], other: &[Near]) -> bool {
    let few: Vec<V3> = m.pos.iter().copied().step_by((m.pos.len() / 1500).max(1)).collect();
    let least = |p: V3, of: &[Near]| of.iter().map(|q| minus(p, q.pos)).map(|d| dot(d, d)).fold(f32::MAX, f32::min).sqrt();
    let far = few.par_iter().filter(|&&p| { let d = least(p, near); d > 0.07 && least(p, other) < d * 0.6 }).count();
    far * 25 > few.len()
}

/// The vertices of a garment that follow the bones of the body alone.
fn on_the_body(reader: &toc::Reader, game: &Path, path: &str, limbs: &HashMap<u32, u8>) -> Option<Vec<Near>> {
    let mut all = Vec::new();
    gather(&Open::read(reader, game, path).ok()?, 0, limbs, true, &mut all).ok()?;
    for v in &mut all {
        v.bones.retain(|b| limbs.contains_key(&b.0));
        let sum: f32 = v.bones.iter().map(|b| b.1).sum();
        if sum < 0.8 {
            v.bones.clear();
        }
        v.bones.iter_mut().for_each(|b| b.1 /= sum);
    }
    all.retain(|v| !v.bones.is_empty());
    Some(all)
}

/// How much of each limb vertices lie along, in cells of 6 cm.
fn reach(all: &[Near]) -> [usize; 4] {
    std::array::from_fn(|l| all.iter().filter(|v| v.limb == Some(l as u8 + 1)).map(|v| v.pos.map(|x| (x / 0.06).floor() as i32)).collect::<HashSet<_>>().len())
}

/// The vertices of the garment of a build that covers the arms (or the legs) best and follows the body's bones there: most follow bones
/// of their own cloth, which few others have. What hugs the body does, underwear for sport and diving suits; else any that does.
fn covering(reader: &toc::Reader, game: &Path, places: &Places, fit: &str, legs: bool, limbs: &HashMap<u32, u8>) -> Vec<Near> {
    let close: &[&str] = if legs { &["basebottoms", "mannequinlowerbody", "fullbodyscuba"] } else { &["basetops", "mannequinupperbody", "fullbodyscuba"] };
    let least = |all: &[Near]| { let r = reach(all); if legs { r[2].min(r[3]) } else { r[0].min(r[1]) } };
    let of_build = format!("_{fit}_");
    let best = |hugs: bool| {
        places
            .0
            .par_iter()
            .filter(|(n, _)| n.contains(&of_build) && !n.contains('+') && close.iter().any(|c| n.starts_with(c)) == hugs)
            .filter_map(|(n, path)| on_the_body(reader, game, path, limbs).map(|v| (least(&v), n, v)))
            .max_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(a.1)))
            .filter(|b| b.0 >= 30)
            .map(|b| b.2)
    };
    best(true).or_else(|| best(false)).unwrap_or_default()
}

/// The bones each vertex follows: those of the few that lie nearest and belong to the same limb.
fn weigh(m: &Made, near: &[Near]) -> Vec<Vec<(u32, f32)>> {
    (0..m.pos.len())
        .into_par_iter()
        .map(|v| {
            let (p, n, limb) = (m.pos[v], m.nrm[v], m.limb[v]);
            let mut best: [(f32, usize); 4] = [(f32::MAX, usize::MAX); 4];
            for pass in 0..2 {
                for (i, q) in near.iter().enumerate() {
                    if pass == 0 && !same_limb(limb, q.limb) {
                        continue;
                    }
                    let d = minus(p, q.pos);
                    let mut far = dot(d, d);
                    if far >= best[3].0 {
                        continue;
                    }
                    far += 0.0004 * (1.0 - dot(n, q.nrm)) + if q.body { 0.0002 } else { 0.0 };
                    if let (Some(a), Some(b)) = (limb, q.limb)
                        && a != b
                    {
                        // shoulders and hips can blend into the trunk
                        far += 0.0025;
                    }
                    if far < best[3].0 {
                        best[3] = (far, i);
                        best.sort_by(|a, b| a.0.total_cmp(&b.0));
                    }
                }
                if best[0].1 != usize::MAX {
                    break;
                }
            }
            // Sum in bone ID order. A random iteration order changes the f32 total by a few
            // ulps, enough for numbered() to round a one-byte influence down to zero.
            let mut sum: BTreeMap<u32, f32> = BTreeMap::new();
            for (far, i) in best.iter().filter(|b| b.1 != usize::MAX) {
                for (b, w) in &near[*i].bones {
                    *sum.entry(*b).or_default() += w / (far + 1e-5);
                }
            }
            let mut all: Vec<(u32, f32)> = sum.into_iter().collect();
            let total: f32 = all.iter().map(|w| w.1).sum();
            all.iter_mut().for_each(|w| w.1 /= total);
            // the share of a whole person's head, hands and feet is as its file has it
            if let Some(ends) = m.ends.get(v).filter(|e| !e.is_empty()) {
                let rest = (1.0 - ends.iter().map(|e| e.1).sum::<f32>()).max(0.0);
                all.iter_mut().for_each(|w| w.1 *= rest);
                for &(bone, w) in ends {
                    match all.iter_mut().find(|a| a.0 == bone) {
                        Some(a) => a.1 += w,
                        None => all.push((bone, w)),
                    }
                }
                all.retain(|w| w.1 > 0.0);
            }
            all.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
            all
        })
        .collect()
}

/// Is a surface to be met from `at` in nearly every direction but down?
fn around(at: V3, pos: &[V3], idx: &[u32]) -> bool {
    const RAYS: usize = 150;
    let near: Vec<[V3; 3]> = idx.chunks_exact(3).map(|t| [0, 1, 2].map(|k| minus(pos[t[k] as usize], at))).filter(|t| t.iter().any(|p| length(*p) < 0.6)).collect();
    let met = (0..RAYS)
        .filter(|&i| {
            let y = 1.0 - 1.4 * (i as f32 + 0.5) / RAYS as f32;
            let (r, a) = ((1.0 - y * y).sqrt(), i as f32 * 2.399_963_2);
            let d = [r * a.cos(), y, r * a.sin()];
            near.iter().any(|[a, b, c]| {
                // on the same side of its three edges as seen from here, and ahead
                let (u, v, w) = (dot(d, cross(*a, *b)), dot(d, cross(*b, *c)), dot(d, cross(*c, *a)));
                let sum = u + v + w;
                sum.abs() > 1e-12 && u * sum >= 0.0 && v * sum >= 0.0 && w * sum >= 0.0 && dot(*a, cross(*b, *c)) / sum > 0.0
            })
        })
        .count();
    met * 100 >= RAYS * 95
}

/// The parts of the body that a garment hides whole, so that the character's own only show through: `head`, `hands`, `feet`.
/// Told by where it is on the game's body at rest, not by its bones: a hood follows the head and hides none of it.
fn covers(pos: &[V3], idx: &[u32], skel: &PedSkeleton) -> Vec<&'static str> {
    let to = body_joints(skel);
    let pos: Vec<V3> = pos.iter().map(|p| to_gltf(*p)).collect();
    let mut out = Vec::new();
    if let Some(h) = to.get(&(Head, 0)) {
        // its nose and eyes, and the top of it
        let face = pos.iter().filter(|p| (p[0] - h[0]).abs() < 0.05 && (0.03..0.13).contains(&(p[1] - h[1])) && (0.06..0.3).contains(&(p[2] - h[2]))).count();
        let top = pos.iter().any(|p| (p[0] - h[0]).abs() < 0.08 && p[1] - h[1] > 0.13);
        // or all around it, however few points it has
        if face >= 3 && top || around(std::array::from_fn(|k| h[k] + [0.0, 0.08, 0.03][k]), &pos, idx) {
            out.push("head");
        }
    }
    // the ends of the fingers: along the forearm, past the hand
    let hand = |s: Side| {
        let (Some(&elbow), Some(&wrist)) = (to.get(&(Forearm, s)), to.get(&(Hand, s))) else { return false };
        let along = unit(minus(wrist, elbow));
        pos.iter().any(|p| { let d = minus(*p, wrist); let a = dot(d, along); (0.13..0.3).contains(&a) && length(std::array::from_fn(|k| d[k] - along[k] * a)) < 0.12 })
    };
    if hand(1) && hand(2) {
        out.push("hands");
    }
    let foot = |s: Side| to.get(&(Toe, s)).is_some_and(|t| pos.iter().filter(|p| (p[0] - t[0]).abs() < 0.07 && p[1] < t[1] + 0.05 && p[2] - t[2] > -0.03).count() >= 3);
    if foot(1) && foot(2) {
        out.push("feet");
    }
    out
}

const LOOKS: usize = 32;

/// Triangles by where they are, to find what a way to look meets without trying each: boxes in boxes, halved by their longest side.
struct Seen {
    /// lower and upper corner; the first of its two boxes (the other is next to it), or its triangles: from where in `of`, how many
    boxes: Vec<(V3, V3, usize, usize)>,
    of: Vec<[V3; 3]>,
}

impl Seen {
    fn new(mut of: Vec<[V3; 3]>) -> Self {
        let mut boxes = vec![([0.0; 3], [0.0; 3], 0, of.len())];
        let mut at = 0;
        while at < boxes.len() {
            let (from, n) = (boxes[at].2, boxes[at].3);
            let mine = &mut of[from..from + n];
            let (lo, hi) = mine.iter().flatten().fold(([f32::MAX; 3], [f32::MIN; 3]), |(a, b), p| (std::array::from_fn(|k| a[k].min(p[k])), std::array::from_fn(|k| b[k].max(p[k]))));
            // a hair larger, for what lies in a side of it
            (boxes[at].0, boxes[at].1) = (lo.map(|v| v - 1e-5), hi.map(|v| v + 1e-5));
            if n > 8 {
                let k = (0..3).max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b]))).unwrap();
                let middle = |t: &[V3; 3]| t[0][k] + t[1][k] + t[2][k];
                mine.select_nth_unstable_by(n / 2, |a, b| middle(a).total_cmp(&middle(b)));
                (boxes[at].2, boxes[at].3) = (boxes.len(), 0);
                boxes.extend([([0.0; 3], [0.0; 3], from, n / 2), ([0.0; 3], [0.0; 3], from + n / 2, n - n / 2)]);
            }
            at += 1;
        }
        Self { boxes, of }
    }

    /// Whether the way from `from` meets one of them.
    fn meets(&self, from: V3, way: V3) -> bool {
        let mut left = vec![0];
        while let Some(i) = left.pop() {
            let (lo, hi, first, n) = self.boxes[i];
            let (mut near, mut far) = (0.0f32, f32::MAX);
            for k in 0..3 {
                if way[k].abs() < 1e-9 {
                    if from[k] < lo[k] || from[k] > hi[k] {
                        far = -1.0;
                    }
                    continue;
                }
                let (a, b) = ((lo[k] - from[k]) / way[k], (hi[k] - from[k]) / way[k]);
                (near, far) = (near.max(a.min(b)), far.min(a.max(b)));
            }
            if near > far {
                continue;
            }
            if n == 0 && first > 0 {
                left.extend([first, first + 1]);
            } else if self.of[first..first + n].iter().any(|t| meets(from, way, t)) {
                return true;
            }
        }
        false
    }
}

fn meets(from: V3, way: V3, [a, b, c]: &[V3; 3]) -> bool {
    let (e, f) = (minus(*b, *a), minus(*c, *a));
    let h = cross(way, f);
    let d = dot(e, h);
    if d.abs() < 1e-12 {
        return false;
    }
    let s = minus(from, *a);
    let u = dot(s, h) / d;
    let q = cross(s, e);
    let v = dot(way, q) / d;
    u >= 0.0 && v >= 0.0 && u + v <= 1.0 && dot(f, q) / d > 0.0
}

/// Of `LOOKS` ways to look from the skin at `p`, which faces `n`, how many go past the garment.
fn looks_past(p: V3, n: V3, m: &Seen) -> usize {
    let from: V3 = std::array::from_fn(|k| p[k] + n[k] * 0.002);
    let mut past = 0;
    for i in 0..LOOKS {
        // evenly over the half of the sphere around the normal
        let (z, turn) = (1.0 - (2 * i + 1) as f32 / (2 * LOOKS) as f32, i as f32 * 2.399_963);
        let side = unit(cross(n, if n[0].abs() < 0.7 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
        let other = cross(n, side);
        let (r, z) = ((1.0 - z * z).sqrt(), z.max(0.05));
        let way: V3 = std::array::from_fn(|k| n[k] * z + (side[k] * turn.cos() + other[k] * turn.sin()) * r);
        past += !m.meets(from, way) as usize;
    }
    past
}

/// The regions of the bodies of the game that a garment hides whole, for the game to leave them out (`Kit::hide`): every vertex of a
/// body says which region it is in (stream 26, its first byte), and an item names those it hides by layer. The game's garments name
/// what they cover themselves: a jacket worn open in the place of a closed shirt showed no chest, and skin came through a hoodie [game].
fn hidden(r: &Ready, game: &Path, fit: &str) -> Vec<(u32, Vec<u8>)> {
    let mut cloth = people::Cloth::default();
    let all: Vec<[V3; 3]> = r.made.idx.chunks_exact(3).map(|t| [t[0], t[1], t[2]].map(|v| r.made.pos[v as usize])).collect();
    all.iter().for_each(|[a, b, c]| cloth.add(*a, *b, *c));
    let seen_past = Seen::new(all);
    let of = |start: &str| -> Option<Vec<u8>> {
        let body = ["nude_cull", "nude_full", "full"].iter().map(|end| format!("{start}_{fit}_000_{end}")).find(|n| r.places.0.contains_key(n))?;
        // the vertices in it, those under cloth that one still sees beside an opening, and those in the open; a triangle is of one region
        let mut of: BTreeMap<u8, [usize; 3]> = BTreeMap::new();
        for path in FILES.iter().filter(|end| !end.contains("lo")).filter_map(|end| r.places.0.get(&format!("{body}{end}"))) {
            let o = Open::read(&r.reader, game, path).ok()?;
            for &g in o.l.models.iter().filter(|m| m.0 == 0).flat_map(|m| &m.1.geoms) {
                let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g).ok()?;
                let regions = mesh.stream(26)?;
                let seen: Vec<(bool, bool)> = (0..mesh.pos.len())
                    .into_par_iter()
                    .map(|v| {
                        let Some(n) = mesh.normal(v) else { return (false, true) };
                        let (past, covered) = (looks_past(mesh.pos[v], n, &seen_past), cloth.covers(mesh.pos[v], n, 0.03));
                        // skin level with the cloth sees nearly everything, and would come through it
                        (covered && past > LOOKS / 8 && past < LOOKS * 3 / 4, !covered && past > LOOKS / 8)
                    })
                    .collect();
                for (v, (beside, open)) in seen.into_iter().enumerate() {
                    let e = of.entry(regions.data[v * regions.size]).or_default();
                    e[0] += 1;
                    e[1] += beside as usize;
                    e[2] += open as usize;
                }
            }
        }
        Some(of.into_iter().filter(|(_, [all, beside, open])| *open == 0 && beside * 8 <= *all).map(|x| x.0).collect())
    };
    let (upper, lower) = (of("hand"), of("feet"));
    // the hair of the body has the regions of its skin
    let hair = upper.clone();
    [(kit::UPPER_LAYER, upper), (kit::BODY_HAIR_LAYER, hair), (kit::LOWER_LAYER, lower)].into_iter().filter_map(|(l, r)| Some((l, r?))).collect()
}

/// Which of `among` does for `bone` when a list hasn't got it: the one that lies nearest of the same limb, for the bones of the arms and
/// legs themselves are in few lists and a hand would end up on the collarbone; or the one it hangs on.
fn stand_in(bone: u32, among: &mut dyn Iterator<Item = u32>, limbs: &HashMap<u32, u8>, skel: &PedSkeleton) -> Option<u32> {
    let of = |b: u32| skel.by_hash.get(&b).map(|&i| &skel.bones[i]);
    let at = |b: u32| of(b).and_then(|b| b.bind_matrix).map(|m| [m[12], m[13], m[14]]);
    let all: Vec<u32> = among.filter(|&b| b != bone).collect();
    let here = at(bone);
    // what swings or belongs to an ear moves by itself
    let good = |b: u32| of(b).is_some_and(|b| !["SEC_", "EarRig", "EarJaw"].iter().any(|s| b.name.starts_with(s)));
    let near = all.iter().copied().filter(|b| good(*b) && limbs.get(b) == limbs.get(&bone)).filter_map(|b| { let d = minus(at(b)?, here?); Some((dot(d, d), b)) });
    if let Some((_, b)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
        return Some(b);
    }
    let mut up = of(bone)?.parent;
    for _ in 0..skel.bones.len() {
        let b = &skel.bones[up? as usize];
        let h = joaat(&b.name.to_lowercase());
        if all.contains(&h) {
            return Some(h);
        }
        up = b.parent;
    }
    None
}

/// The bones that `weights` need most, by their hashes in order, as many as `old` has: the ones left out give theirs to a neighbour.
/// With fewer than that the list is filled from `old`.
fn listed(weights: &[Vec<(u32, f32)>], old: &[u32], skel: &PedSkeleton) -> Vec<u32> {
    let limbs = limbs(skel);
    let mut need: BTreeMap<u32, f32> = BTreeMap::new();
    for &(b, w) in weights.iter().flatten().filter(|w| skel.by_hash.contains_key(&w.0) || old.contains(&w.0)) {
        *need.entry(b).or_default() += w;
    }
    while need.len() > old.len() {
        let (&least, &w) = need.iter().min_by(|a, b| a.1.total_cmp(b.1)).unwrap();
        need.remove(&least);
        if let Some(b) = stand_in(least, &mut need.keys().copied(), &limbs, skel) {
            *need.get_mut(&b).unwrap() += w;
        }
    }
    for &b in old {
        if need.len() == old.len() {
            break;
        }
        need.entry(b).or_insert(0.0);
    }
    need.into_keys().collect()
}

/// For each bone of `weights` that `list` hasn't got, the one of it that does instead.
fn instead(weights: &[Vec<(u32, f32)>], list: &[u32], skel: &PedSkeleton) -> HashMap<u32, u32> {
    let limbs = limbs(skel);
    let absent: HashSet<u32> = weights.iter().flatten().map(|w| w.0).filter(|b| list.binary_search(b).is_err()).collect();
    absent.into_iter().filter_map(|b| Some((b, stand_in(b, &mut list.iter().copied(), &limbs, skel)?))).collect()
}

/// Weights by the numbers of a model's own list of bones, of 255, at most `most`; a bone it doesn't have gives its
/// weight to the one that does `instead`.
fn numbered(weights: &[(u32, f32)], list: &[u32], instead: &HashMap<u32, u32>, most: usize) -> Vec<(u16, u8)> {
    let mut sum: BTreeMap<u16, f32> = BTreeMap::new();
    for (bone, w) in weights {
        if let Ok(i) = list.binary_search(instead.get(bone).unwrap_or(bone)) {
            *sum.entry(i as u16).or_default() += w;
        }
    }
    let mut all: Vec<(u16, f32)> = sum.into_iter().collect();
    all.sort_by(|a, b| b.1.total_cmp(&a.1));
    all.truncate(most);
    let total: f32 = all.iter().map(|w| w.1).sum();
    if !(total > 0.0) {
        return Vec::new();
    }
    let mut out: Vec<(u16, u8)> = all.iter().map(|w| (w.0, (w.1 / total * 255.0).floor() as u8)).collect();
    let left = 255 - out.iter().map(|w| w.1 as u32).sum::<u32>();
    out[0].1 += left as u8;
    out.retain(|w| w.1 > 0);
    out
}

fn put_weights(mesh: &mut Mesh, v: usize, weights: &[(u16, u8)]) -> Result<()> {
    for s in mesh.streams.iter_mut().filter(|s| matches!(s.slot, 16 | 17 | 20 | 21)) {
        let at = s.size * v;
        s.data[at..at + s.size].fill(0);
        let first = if matches!(s.slot, 17 | 21) { 4 } else { 0 };
        for (k, &(bone, w)) in weights.iter().skip(first).take(4).enumerate() {
            if s.slot < 20 {
                s.data[at + k] = w;
                continue;
            }
            let width = s.size / 4;
            ensure!(matches!(width, 1 | 2 | 4) && (width > 1 || bone < 256), "its bones are numbered in another way");
            s.data[at + width * k] = bone as u8;
            if width > 1 {
                s.data[at + width * k + 1] = (bone >> 8) as u8;
            }
        }
    }
    Ok(())
}

// ---- into the game's files ----

/// The vertex slot of the UVs that lay the game's stitches on clothes.
const STITCHES: usize = 30;

/// Where cloth without stitches lies in [`STITCHES`]. A sheet of stitches has them in strips that run along v: on the game's seams u
/// stays about 0.42 or 0.6 and v runs by 40 to 60 a metre. Its plain cloth lies between them, most of it at u 0.26 to 0.37, and moves
/// slowly there, as here (test `stitches_of_the_games`).
fn unstitched(p: V3) -> [f32; 2] {
    [0.31 + (p[0] + p[1]) * 0.04, 0.5 + p[2] * 0.4]
}

/// How many UV units go to a metre, in the middle.
fn density(pos: &[V3], uv: &[[f32; 2]], idx: &[u32]) -> f32 {
    let mut all: Vec<f32> = idx
        .chunks_exact(3)
        .filter_map(|t| {
            let (a, b) = (t[0] as usize, t[1] as usize);
            let d = length(minus(pos[b], pos[a]));
            let u = ((uv[b][0] - uv[a][0]).powi(2) + (uv[b][1] - uv[a][1]).powi(2)).sqrt();
            (d > 1e-5 && u > 1e-7).then_some(u / d)
        })
        .collect();
    all.sort_by(f32::total_cmp);
    all.get(all.len() / 2).copied().unwrap_or(1.0)
}

fn uv_set(old: &Mesh, slot: usize) -> Option<Vec<[f32; 2]>> {
    let s = old.stream(slot)?;
    Mesh { pos: old.pos.clone(), streams: vec![Stream { slot: 28, ..s.clone() }], idx: Vec::new(), follows: None }.uvs()
}

/// The triangles `idx` of the vertices `keep`, with those that the front and the back share parted again: a mesh made lighter
/// has one of each; so do covered cloth and the rest. Whether each is of the back and covered, too.
fn sided(m: &Made, keep: &[usize], idx: &[u32]) -> (Vec<usize>, Vec<[bool; 2]>, Vec<u32>) {
    let mut to: HashMap<(usize, [bool; 2]), u32> = HashMap::new();
    let (mut out, mut back) = (Vec::with_capacity(keep.len()), Vec::with_capacity(keep.len()));
    let idx = idx
        .chunks_exact(3)
        .flat_map(|t| {
            let t = [0, 1, 2].map(|k| keep[t[k] as usize]);
            let behind = t.iter().map(|&v| m.nrm[v][1]).sum::<f32>() > 0.0;
            let under = t.iter().filter(|&&v| m.under.get(v) == Some(&true)).count() > 1;
            t.map(|v| (v, [behind, under]))
        })
        .map(|(v, behind)| {
            *to.entry((v, behind)).or_insert_with(|| {
                out.push(v);
                back.push(behind);
                out.len() as u32 - 1
            })
        })
        .collect();
    (out, back, idx)
}

/// How the UVs of a garment lie on the game's weaves: as fine as the old garment's, and the same all over it. With a scale of its own for
/// each geometry the cloth changed along a jagged line where two of them meet [game].
struct Weave {
    middle: [f32; 2],
    times: [(usize, f32); 2],
}

impl Weave {
    fn of(m: &Made, olds: &[Mesh]) -> Weave {
        let middle: [f32; 2] = std::array::from_fn(|k| {
            let (lo, hi) = m.uv.iter().fold((f32::MAX, f32::MIN), |(a, b), u| (a.min(u[k]), b.max(u[k])));
            (lo + hi) / 2.0
        });
        let reach = m.uv.iter().flat_map(|u| [(u[0] - middle[0]).abs(), (u[1] - middle[1]).abs()]).fold(1e-6, f32::max);
        let own = density(&m.pos, &m.uv, &m.idx);
        let times = [28, 31].map(|slot| {
            let theirs: Vec<(f32, f32)> = olds.iter().filter_map(|o| Some((density(&o.pos, &uv_set(o, slot)?, &o.idx), o.idx.len() as f32))).collect();
            let of_all = theirs.iter().map(|t| t.0 * t.1).sum::<f32>() / theirs.iter().map(|t| t.1).sum::<f32>().max(1.0);
            // the short form goes from -4 to 4
            let short = olds.iter().any(|o| o.stream(slot).is_some_and(|s| s.size == 4));
            (slot, if short { (of_all / own).min(3.9 / reach) } else { of_all / own })
        });
        Weave { middle, times }
    }
}

/// A piece of the garment (`spread`) in the form of `old`, a mesh of the game's.
fn formed(m: &Made, weave: Option<&Weave>, weights: &[Vec<(u32, f32)>], old: &Mesh, list: &[u32], skel: &PedSkeleton) -> Result<Mesh> {
    let near: Vec<usize> = m
        .pos
        .par_iter()
        .map(|&p| {
            let far = |o: usize| { let d = minus(old.pos[o], p); dot(d, d) };
            (0..old.pos.len()).min_by(|&a, &b| far(a).total_cmp(&far(b))).unwrap_or(0)
        })
        .collect();
    let streams = old.streams.iter().map(|s| Stream { data: near.iter().flat_map(|&o| s.data[s.size * o..s.size * (o + 1)].iter().copied()).collect(), ..s.clone() }).collect();
    let mut new = Mesh { pos: m.pos.clone(), streams, idx: m.idx.clone(), follows: None };
    // Bone numbers of 4 bytes carry more than the number in some of the game's vertices: its low 12 bits are the
    // bone, and the rest (marked by 0xB21 at the top of the fourth) ties the vertex to something of the old garment's.
    // Copied onto other vertices that pulls them far away (run g9), so every vertex here follows its bones only.
    for s in new.streams.iter_mut().filter(|s| matches!(s.slot, 20 | 21) && s.size == 16) {
        for w in s.data.chunks_exact_mut(4) {
            let b = u32::from_le_bytes(w.try_into().unwrap()) & 0xFFF;
            w.copy_from_slice(&b.to_le_bytes());
        }
    }

    if let Some(weave) = weave {
        for (slot, k) in weave.times {
            for (v, u) in m.uv.iter().enumerate() {
                new.set_uv(v, [(u[0] - weave.middle[0]) * k, (u[1] - weave.middle[1]) * k], slot..=slot);
            }
        }
        if uv_set(old, STITCHES).is_some() {
            for (v, &p) in m.pos.iter().enumerate() {
                new.set_uv(v, unstitched(p), STITCHES..=STITCHES);
            }
        }
        // where pictures printed on it lie
        if uv_set(old, decor::SLOT).is_some() {
            for (v, &p) in m.pos.iter().enumerate() {
                new.set_uv(v, laid_out(m.lay.get(v).copied().unwrap_or(p), m.back[v]), decor::SLOT..=decor::SLOT);
            }
        }
    } else {
        // The watch atlas is already laid out. Leave the other sets and colour bytes alone.
        for (v, &uv) in m.uv.iter().enumerate() {
            new.set_uv(v, uv, 28..=28);
        }
    }
    let places = if old.stream(17).is_some() && old.stream(21).is_some() { 8 } else { 4 };
    let instead = instead(weights, list, skel);
    for v in 0..m.pos.len() {
        new.set_normal(v, m.nrm[v]);
        let w = numbered(&weights[v], list, &instead, places);
        if !w.is_empty() {
            put_weights(&mut new, v, &w)?;
        }
        for s in new.streams.iter_mut() {
            let at = s.size * v;
            match (s.slot, s.size) {
                // the material, in the second colour: 4 times its number and 2
                (24, 4) if weave.is_some() => s.data[at + 1] = 4 * m.material[v] + 2,
                // Stream 33 (on some levels of clothes) stays the nearest old vertex's, as copied above. Its first
                // two bytes look like a half float that is never 0 in the game's clothes (about 1.4 to 15); writing
                // 0 there gave huge spiky planes around the player in game (runs g1/g2, 2026-12-17).
                _ => {}
            }
        }
    }
    new.remake_tangents(0..m.pos.len());
    if let Some(t) = new.stream(9).filter(|s| s.size == 4).map(|s| s.data.clone())
        && let Some(s) = new.streams.iter_mut().find(|s| s.slot == 11 && s.size == 4)
    {
        s.data = t;
    }
    Ok(new)
}

struct Ready {
    watch: Option<watch::Atlas>,
    reader: toc::Reader,
    places: Places,
    skel: &'static PedSkeleton,
    made: Made,
    near: Vec<Near>,
    placed: bool,
    whole: bool,
}

fn ready(game: &Path, work: &Path, names: Option<PathBuf>, plan: &Plan) -> Result<Ready> {
    let reader = toc::Reader::new(game, names)?;
    let places = places(&reader, game, work)?;
    let model = plan.replaces.to_lowercase();
    let path = places.0.get(&model).with_context(|| format!("the game has no {model}"))?;
    // makes the index of the models known to SixNG, which looks for the skeleton in it
    let _people = People::open(game, work)?;
    let fit = model.split('_').find(|t| sixng_core::outfit::is_fit(t)).with_context(|| format!("{model} isn't clothes"))?;
    let skel = pedskel::get(game, fit.starts_with('f')).context("the game's skeleton wasn't found")?;
    let limbs = limbs(skel);
    let mut near = Vec::new();
    gather(&Open::read(&reader, game, path)?, 0, &limbs, false, &mut near)?;
    ensure!(!near.is_empty(), "{model} isn't clothes that follow bones");
    if let Some(options) = &plan.watch {
        let watch = Some(options.load()?);
        let made = watch::source(&plan.source)?;
        return Ok(Ready { reader, places, skel, made, near, placed: true, whole: false, watch });
    }
    let b = boxed(near.iter().map(|n| &n.pos));
    let (p, q) = (to_gltf(b.0), to_gltf(b.1));
    let old = (std::array::from_fn(|k| p[k].min(q[k])), std::array::from_fn(|k| p[k].max(q[k])));
    let mut body: Vec<String> = plan.body.iter().map(|b| b.to_lowercase()).collect();
    if plan.whole {
        for start in ["hand_", "feet_"] {
            let all = ["nude_cull", "nude_full", "full"].map(|end| format!("{start}{fit}_000_{end}"));
            body.extend(all.into_iter().find(|n| places.0.contains_key(n)));
        }
        let head = format!("head_{fit}_base_000_");
        body.extend(places.0.keys().find(|n| n.starts_with(&head) && n.ends_with("_full") && !n.contains("eyes")).cloned());
    }
    for body in &body {
        if let Some(path) = places.0.get(body) {
            let first = near.len();
            gather(&Open::read(&reader, game, path)?, 0, &limbs, true, &mut near)?;
            // another head has no use for this one's cheeks and lips
            if body.starts_with("head_") {
                near[first..].iter_mut().for_each(|n| n.bones.iter_mut().for_each(|b| b.0 = plain(b.0, skel)));
            }
        }
    }
    let mut source = gs::read(&plan.source)?;
    if plan.accessory_lod.as_ref().is_some_and(|options| options.body_space) {
        ensure!(source.bones.is_empty() && source.parts.iter().all(|p| p.skin.is_empty()), "body-space input must be static");
        source.placed = true;
        source.arms.clear();
    }
    let placed = source.placed;
    let made = make(plan, source, skel, old)?;
    // long sleeves in the place of a tank top, or trousers in that of shorts: nothing of the piece says how they follow the limb, so
    // one of the game's that covers it does
    for legs in [false, true] {
        if made.pos.iter().step_by(7).filter(|p| near.iter().all(|n| length(minus(**p, n.pos)) > 0.07)).count() * 7 * 25 < made.pos.len() {
            break;
        }
        let other = covering(&reader, game, &places, fit, legs, &limbs);
        if bare(&made, &near, &other) {
            near.extend(other);
        }
    }
    Ok(Ready { reader, places, skel, made, near, placed, whole: plan.whole, watch: None })
}

/// A garment of the game as it is seen nearest, and the number of each vertex's material.
fn cloth_of(reader: &toc::Reader, places: &Places, game: &Path, model: &str) -> Result<(Cloth, Vec<u8>)> {
    let path = places.0.get(&format!("{model}+hi")).or(places.0.get(model)).with_context(|| format!("the game has no {model}"))?;
    let o = Open::read(reader, game, path)?;
    let (mut cloth, mut material) = (Cloth::default(), Vec::new());
    for (_, m) in o.l.models.iter().filter(|m| m.0 == 0) {
        for &g in &m.geoms {
            let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g)?;
            let Some(uv) = uv_set(&mesh, decor::SLOT) else { continue };
            let first = cloth.pos.len() as u32;
            let numbers = mesh.stream(24).filter(|s| s.size == 4);
            for v in 0..mesh.pos.len() {
                cloth.pos.push(mesh.pos[v]);
                cloth.nrm.push(mesh.normal(v).unwrap_or([0.0, 0.0, 1.0]));
                material.push(numbers.and_then(|s| s.data.get(v * 4 + 1)).map_or(0, |c| c / 4));
            }
            cloth.uv.extend(uv);
            cloth.idx.extend(mesh.idx.iter().map(|i| i + first));
        }
    }
    ensure!(!cloth.idx.is_empty(), "{model} isn't laid out for pictures");
    Ok((cloth, material))
}

fn hex(c: &[u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// What is in a file: its meshes, for the user to choose from.
pub fn parts_of(source: &Path) -> Result<Value> {
    let s = gs::read(source)?;
    let all: HashSet<(Joint, Side)> = s.bones.iter().filter_map(|b| joint(&b.name)).collect();
    let parts: Vec<Value> = s
        .parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.behind)
        .map(|(i, p)| {
            let mut sum = [0.0f64; 3];
            let n = (p.idx.len() / 3).div_ceil(500).max(1);
            let some: Vec<[u8; 3]> = p.idx.chunks_exact(3).step_by(n).map(|t| colour_of(p, t)).collect();
            some.iter().for_each(|c| (0..3).for_each(|k| sum[k] += c[k] as f64 / some.len() as f64));
            json!({ "number": i, "name": p.name, "material": p.material, "triangles": p.idx.len() / 3, "colour": hex(&sum.map(|v| v.round() as u8)), "picture": p.picture.is_some(), "skinned": !p.skin.is_empty() })
        })
        .collect();
    Ok(json!({ "parts": parts, "bones": s.bones.len(), "known": all.len() }))
}

/// Puts the garment in the place of the one it replaces: its files go to their places under `out`, with a picture of
/// it (`preview`, a GLB with a material a colour, in the game's place and size) and, as `flat`, a PNG of it seen from
/// the front and the back.
pub fn build(game: &Path, work: &Path, names: Option<PathBuf>, plan: &Plan, preview: Option<&Path>, out: Option<&Path>, flat: Option<&Path>, prints: Option<&Path>, lod_preview: Option<&Path>) -> Result<Value> {
    watch::validate(plan, lod_preview)?;
    ensure!(plan.watch.is_none() || (prints.is_none() && flat.is_none()), "watch uses its own atlas instead of clothing prints");
    let mut trial = accessory::Trial::start(plan, lod_preview)?;
    let sheets = |cloth: &Cloth, own: &[(&str, decor::Layer)]| match prints {
        Some(folder) => decor::sheets(cloth, own, &plan.pictures, folder),
        None => Ok(Vec::new()),
    };
    if plan.in_place {
        let reader = toc::Reader::new(game, names)?;
        let (cloth, material) = cloth_of(&reader, &places(&reader, game, work)?, game, &plan.replaces.to_lowercase())?;
        let sheets = sheets(&cloth, &[])?;
        if let Some(at) = flat {
            let colours: Vec<[u8; 3]> = plan.shown.iter().map(|c| wear::rgb(c)).collect::<Result<_>>()?;
            let colour = |v: u32| colours.get(material[v as usize] as usize).or(colours.first()).copied().unwrap_or([128; 3]);
            layout(&cloth, colour, &sheets, at)?;
        }
        return Ok(json!({ "files": [], "colours": [], "posed": true, "prints": sheets }));
    }
    let r = ready(game, work, names, plan)?;
    let m = &r.made;
    let cloth = m.cloth();
    let sheets = sheets(&cloth, &m.own)?;
    if let Some(at) = flat {
        layout(&cloth, |v| m.colours[m.material[v as usize] as usize], &sheets, at)?;
    }
    if let Some(at) = preview {
        if let Some(atlas) = &r.watch {
            let group = Group { name: "watch".into(), material: Some("watch".into()), rgba: [1.; 4], pos: m.pos.clone(), nrm: m.nrm.clone(), idx: m.idx.clone(), uv: Some(m.uv.clone()), picture: Some(atlas.image()), tag: None };
            if let Some(p) = at.parent() {
                std::fs::create_dir_all(p)?;
            }
            write_glb(at, &[group], "VCS watch")?;
        } else {
            write_preview(m, at)?;
        }
    }
    let mut files = Vec::new();
    if out.is_some() || trial.is_some() {
        let mut pending = Vec::new();
        let weights = weigh(m, &r.near);
        let model = plan.replaces.to_lowercase();
        for end in FILES {
            let Some(path) = r.places.0.get(&format!("{model}{end}")) else { continue };
            let (bytes, levels) = fill_level(&r, game, path, &weights, end, trial.as_mut()).with_context(|| format!("{model}{end}"))?;
            pending.push((path, bytes, levels));
        }
        ensure!(r.watch.is_none() || pending.len() == FILES.len(), "incomplete watch slot");
        if let Some(trial) = trial {
            trial.finish()?;
        }
        if let Some(out) = out {
            if let Some(atlas) = &r.watch {
                atlas.write(out, &mut files)?;
            }
            for (path, bytes, levels) in pending {
                let at = out.join(path.split('/').collect::<PathBuf>());
                std::fs::create_dir_all(at.parent().unwrap())?;
                std::fs::write(&at, &bytes).with_context(|| format!("writing {}", at.display()))?;
                files.push(json!({ "path": path, "bytes": bytes.len(), "triangles": levels }));
            }
        }
    }
    let b = boxed(m.pos.iter());
    let model = plan.replaces.to_lowercase();
    let fit = model.split('_').find(|t| sixng_core::outfit::is_fit(t)).unwrap_or_default();
    Ok(json!({
        // only for the files: it looks from every point of the body
        "hides": out.filter(|_| r.watch.is_none()).map(|_| hidden(&r, game, fit)),
        "files": files, "colours": m.colours.iter().map(hex).collect::<Vec<_>>(), "posed": m.posed || r.placed, "keeps": !m.own.is_empty(), "covers": if plan.whole { covers(&m.pos, &m.idx, r.skel) } else { Vec::new() }, "triangles": m.idx.len() / 3, "vertices": m.pos.len(),
        "size": minus(b.1, b.0), "prints": sheets,
    }))
}

/// The preview GLB of a garment: a group of each material, in its colour, with the UVs its prints are laid by.
fn write_preview(m: &Made, at: &Path) -> Result<()> {
    let groups: Vec<Group> = m
        .colours
        .iter()
        .enumerate()
        .map(|(c, rgb)| {
            let mut to: HashMap<u32, u32> = HashMap::new();
            let (mut pos, mut nrm, mut uv) = (Vec::new(), Vec::new(), Vec::new());
            let mine = m.idx.chunks_exact(3).filter(|t| m.material[t[0] as usize] as usize == c).flatten();
            let idx = mine.map(|&v| *to.entry(v).or_insert_with(|| { pos.push(m.pos[v as usize]); nrm.push(m.nrm[v as usize]); uv.push(laid_out(m.lies(v as usize), m.back[v as usize])); pos.len() as u32 - 1 })).collect();
            let linear = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
            Group { name: format!("garment_{c}"), material: Some(format!("garment_{c}")), rgba: [linear(rgb[0]), linear(rgb[1]), linear(rgb[2]), 1.0], pos, nrm, idx, uv: Some(uv), picture: None, tag: None }
        })
        .collect();
    if let Some(p) = at.parent() {
        std::fs::create_dir_all(p)?;
    }
    write_glb(at, &groups, "Vice City Studio (a garment)")
}

/// The garment cut in pieces, one for each geometry that takes a part of it, at no more than its (triangles, vertices):
/// made lighter as a whole first, then cut. The pieces go into the game as they are: one that is made lighter by itself
/// no longer meets the next, which left 6 to 34 m of open borders on five shirts and jackets (2026-12-25).
fn spread(m: &Made, weights: &[Vec<(u32, f32)>], caps: &[(usize, usize)]) -> Vec<(Made, Vec<Vec<(u32, f32)>>)> {
    let room = caps.iter().fold((0, 0), |a, c| (a.0 + c.0, a.1 + c.1));
    // a vertex on the edge of two pieces is in both, and one between front and back is there twice: how many are is seen by trying
    let mut share = 1.0f32;
    loop {
        let of = |n: usize| (n as f32 * share) as usize;
        let (keep, idx) = parts::lighten_mesh(&m.pos, &m.idx, of(room.0), of(room.1), room.0);
        let (from, back, idx) = sided(m, &keep, &idx);
        if let Some(pieces) = cut(m, weights, &from, &back, &idx, caps) {
            return pieces;
        }
        share *= 0.96;
    }
}

/// The triangles `idx` in patches of no more than `caps`; None when they don't all find room. Their corners are the vertices `from` of the
/// garment, each of its `back` and covered or not. Patches share fewer vertices than bands from the bottom up do, so a third more triangles can stay.
fn cut(m: &Made, weights: &[Vec<(u32, f32)>], from: &[usize], back: &[[bool; 2]], idx: &[u32], caps: &[(usize, usize)]) -> Option<Vec<(Made, Vec<Vec<(u32, f32)>>)>> {
    let mut tris: Vec<[u32; 3]> = idx.chunks_exact(3).map(|t| [t[0], t[1], t[2]]).collect();
    // along a curve that stays in one place as long as it can (Morton's), in steps of 2 mm
    tris.sort_by_key(|t| {
        let middle: [u64; 3] = std::array::from_fn(|k| ((t.iter().map(|&v| m.pos[from[v as usize]][k]).sum::<f32>() / 3.0 + 2.0) * 512.0) as u64);
        (0..33).map(|b| (middle[b % 3] >> (b / 3) & 1) << b).sum::<u64>()
    });
    let mut out = Vec::new();
    let mut next = 0;
    for &(most_triangles, most_vertices) in caps {
        let mut to: HashMap<u32, u32> = HashMap::new();
        let mut piece = Made { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), idx: Vec::new(), material: Vec::new(), limb: Vec::new(), colours: m.colours.clone(), posed: m.posed, back: Vec::new(), lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(), ends: Vec::new() };
        let mut piece_weights = Vec::new();
        while next < tris.len() && piece.idx.len() / 3 < most_triangles {
            let t = tris[next];
            let new = t.iter().filter(|v| !to.contains_key(v)).collect::<HashSet<_>>().len();
            if to.len() + new > most_vertices {
                break;
            }
            for i in t {
                let at = *to.entry(i).or_insert_with(|| {
                    let v = from[i as usize];
                    piece.pos.push(m.pos[v]);
                    piece.nrm.push(m.nrm[v]);
                    piece.uv.push(m.uv[v]);
                    piece.material.push(m.material[v]);
                    piece.limb.push(m.limb[v]);
                    let [behind, under] = back[i as usize];
                    piece.back.push(behind);
                    piece.lay.push(m.place(v, behind, under));
                    piece_weights.push(weights[v].clone());
                    piece.pos.len() as u32 - 1
                });
                piece.idx.push(at);
            }
            next += 1;
        }
        out.push((piece, piece_weights));
    }
    (next == tris.len()).then_some(out)
}

/// The `weights` with bones that this level of a file has. Many garments have bones of their own at the nearest level only, which the
/// skeleton doesn't know: a vertex on one follows what this level's own cloth follows there. Else it kept the bones of a vertex of the
/// geometry it was written into, which may have been anywhere on the garment: a jacket's were 0.30 m off, the game's are 0.17 (2026-12-25).
fn on_level(r: &Ready, source: &Made, o: &Open, lod: usize, weights: &[Vec<(u32, f32)>]) -> Result<Vec<Vec<(u32, f32)>>> {
    let listed: HashSet<u32> = o.l.models.iter().filter(|m| m.0 == lod).filter_map(|m| o.bones(m.1.at)).flatten().collect();
    let known = |w: &[(u32, f32)]| w.iter().all(|w| listed.contains(&w.0) || r.skel.by_hash.contains_key(&w.0));
    if weights.iter().all(|w| known(w)) {
        return Ok(weights.to_vec());
    }
    let mut near = Vec::new();
    gather(o, lod, &limbs(r.skel), false, &mut near)?;
    Ok(weigh(source, &near).into_iter().zip(weights).map(|(own, w)| if known(w) { w.clone() } else { own }).collect())
}

/// How much finer than the garment it replaces one may be. More than the stock's were drawn as huge planes and spikes (runs g5 to g12,
/// 2026-12-17) while the declaration kept the old count of vertices (`mesh_store::write`); with it, four times as many are fine (run n10).
const FINER: usize = 4;

#[cfg(test)]
fn fill(r: &Ready, game: &Path, path: &str, weights: &[Vec<(u32, f32)>]) -> Result<(Vec<u8>, Vec<usize>)> {
    fill_level(r, game, path, weights, "", None)
}

fn fill_level(r: &Ready, game: &Path, path: &str, weights: &[Vec<(u32, f32)>], end: &str, mut trial: Option<&mut accessory::Trial>) -> Result<(Vec<u8>, Vec<usize>)> {
    let mut o = Open::read(&r.reader, game, path)?;
    let entry = o.d.len();
    if let Some(atlas) = &r.watch {
        watch::bind(&mut o, atlas)?;
    } else {
        ensure!(o.flatten() > 0, "it has none of the textures of clothes");
    }
    let mut levels = Vec::new();
    for lod in 0..4 {
        // geometry, its shader, its model's bones
        let all: Vec<(usize, usize, usize)> = o.l.models.iter().filter(|m| m.0 == lod).flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders).map(|(g, s)| (*g, *s, m.at))).collect();
        if all.is_empty() {
            continue;
        }
        let mut sizes = Vec::new();
        for g in &all {
            sizes.push(ms::triangles(&o.d, o.virt, o.l.buffers[g.0].g)?);
        }
        // the geometries that can take it: materials told by the vertex, and bones; the largest first
        let mut takers: Vec<usize> = (0..all.len()).filter(|&k| {
            let (geometry, shader, model) = all[k];
            if r.watch.is_some() {
                watch::accepts(&o, shader)
            } else {
                o.by_vertex(shader) && o.numbered(geometry) && o.bones(model).is_some()
            }
        }).collect();
        ensure!(!takers.is_empty(), "its materials are told by a texture: choose another garment to replace");
        takers.sort_by_key(|&k| std::cmp::Reverse(sizes[k]));
        let mut olds = Vec::new();
        for &k in &takers {
            olds.push(ms::read(&o.d, o.virt, o.l.buffers[all[k].0].g)?);
        }
        // The garment is spread over all of them, from near by each with up to FINER times its own triangles and vertices.
        let key = format!("{}{}", end.strip_prefix('+').unwrap_or("base"), lod);
        let settings = trial.as_ref().and_then(|t| t.options.levels.get(&key)).cloned().unwrap_or_default();
        let times = settings.factor.unwrap_or(if lod == 0 { FINER } else { 1 });
        let caps: Vec<(usize, usize)> =
            takers.iter().zip(&olds).map(|(&k, old)| ((sizes[k] * times).min(ms::MAX_TRIANGLES), (old.pos.len() * times).min(ms::MAX_VERTICES))).collect();
        let manual = settings.source.as_deref().map(|f| if r.watch.is_some() { watch::source(Path::new(f)) } else { accessory::manual(r, f) }).transpose()?;
        let source = manual.as_ref().unwrap_or(&r.made);
        let own = manual.as_ref().map(|m| weigh(m, &r.near));
        let weights = &on_level(r, source, &o, lod, own.as_deref().unwrap_or(weights))?;
        let (pieces, stats) = if let Some(t) = trial.as_ref() {
            accessory::fit(source, weights, &caps, r.watch.is_some() || manual.is_some() || t.options.exact, &key, t.reference.as_ref())?
        } else {
            (spread(source, weights, &caps), Value::Null)
        };
        // Clothes know no bones of the head and few of the hands, so a whole person's would not turn or bend, and a vest none of the
        // forearms a long sleeve needs. The list of a model stands by itself and each of its geometries is written anew here: it gets
        // the bones this one needs, as many.
        if r.watch.is_none() {
            for model in takers.iter().map(|&k| all[k].2).collect::<HashSet<_>>() {
                let (Some(old), Some(at)) = (o.bones(model), o.ptr(model + 0x28)) else { continue };
                let mine: Vec<Vec<(u32, f32)>> = takers.iter().zip(&pieces).filter(|(k, _)| all[**k].2 == model).flat_map(|(_, p)| p.1.iter().cloned()).collect();
                let lacks = |b: u32| r.skel.by_hash.contains_key(&b) && old.binary_search(&b).is_err();
                if mine.is_empty() || !r.whole && !mine.iter().flatten().any(|w| w.1 > 0.02 && lacks(w.0)) {
                    continue;
                }
                let new = listed(&mine, &old, r.skel);
                ensure!(new.len() == old.len() && new.windows(2).all(|w| w[0] < w[1]), "its list of bones can't be written");
                for (k, b) in new.iter().enumerate() {
                    o.d[at + 4 * k..at + 4 * k + 4].copy_from_slice(&b.to_le_bytes());
                }
            }
        }
        let weave = r.watch.is_none().then(|| Weave::of(source, &olds));
        let mut done = HashSet::new();
        let mut made = 0;
        for ((&k, old), (piece, piece_weights)) in takers.iter().zip(&olds).zip(&pieces) {
            if piece.idx.is_empty() {
                continue;
            }
            let list = o.bones(all[k].2).unwrap();
            if r.watch.is_some() {
                ensure!(piece_weights.iter().flatten().all(|(b, _)| list.binary_search(b).is_ok()), "incompatible watch palette");
            }
            let new = formed(piece, weave.as_ref(), piece_weights, old, &list, r.skel)?;
            ms::write(&mut o.d, o.virt, o.l.buffers[all[k].0].g, &new)?;
            if r.watch.is_some() {
                watch::check_mesh(&ms::read(&o.d, o.virt, o.l.buffers[all[k].0].g)?, piece)?;
            }
            done.insert(all[k].0);
            made += new.idx.len() / 3;
        }
        // glasses are a few triangles from afar, and some of one's own none
        ensure!(made > 0 || lod > 0 || path.contains("+lo"), "nothing is left of the garment: choose another to replace");
        for (other, ..) in &all {
            if done.insert(*other) {
                ge::clear_geometry(&mut o.d, o.virt, &mut o.l, *other).map_err(|e| anyhow::anyhow!(e))?;
            }
        }
        if let Some(t) = trial.as_deref_mut() {
            let buffers: Vec<_> = takers.iter().zip(&pieces).filter(|(_, p)| !p.0.idx.is_empty()).map(|(&k, _)| all[k].0).collect();
            t.record(&o, &key, &buffers, made, times, stats, manual.is_some(), r.watch.as_ref())?;
        }
        levels.push(made);
    }
    if let Some(atlas) = &r.watch {
        watch::verify(&o, atlas)?;
    }
    ensure!(!levels.is_empty(), "it has no mesh");
    let l = ge::layout(&o.d, o.virt)?;
    ge::grow_bounds(&mut o.d, &l);
    Ok((ms::finish(o.d, o.virt, entry), levels))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a way to look meets is found in the boxes as by trying every triangle.
    #[test]
    fn a_look_meets_what_is_in_its_way() {
        let mut state = 7u32;
        let mut next = |size: f32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((state >> 8) as f32 / (1 << 24) as f32 - 0.5) * size
        };
        let all: Vec<[V3; 3]> = (0..700)
            .map(|i| {
                let a: V3 = std::array::from_fn(|_| next(2.0));
                let mut t = [a, std::array::from_fn(|k| a[k] + next(0.2)), std::array::from_fn(|k| a[k] + next(0.2))];
                // flat ones too, in the planes of the ways that go along an axis
                if i % 5 == 0 {
                    t.iter_mut().for_each(|p| p[i % 3] = 0.25);
                }
                t
            })
            .collect();
        let seen = Seen::new(all.clone());
        let mut met = 0;
        for i in 0..4000 {
            let from: V3 = std::array::from_fn(|_| next(3.0));
            let way = if i % 10 == 0 { std::array::from_fn(|k| (k == i / 10 % 3) as u8 as f32) } else { unit(std::array::from_fn(|_| next(2.0))) };
            let is = all.iter().any(|t| meets(from, way, t));
            assert_eq!(seen.meets(from, way), is, "{from:?} {way:?}");
            met += is as usize;
        }
        assert!((200..3600).contains(&met), "{met}");
        assert!(!Seen::new(Vec::new()).meets([0.0; 3], [0.0, 0.0, 1.0]));
    }

    #[test]
    fn garment_weights_do_not_cross_between_limbs() {
        assert!(same_limb(Some(1), Some(1)));
        assert!(!same_limb(Some(1), Some(2)));
        assert!(same_limb(Some(1), Some(0)));
        assert!(same_limb(Some(0), Some(2)));
        assert!(same_limb(Some(2), None));
    }

    #[test]
    fn fingers_are_told_by_their_names() {
        for (n, is) in [
            ("mixamorig:LeftHandIndex1", "SKEL_L_Finger11"), ("mixamorig:RightHandThumb3", "SKEL_R_Finger02"), ("f_index.01.L", "SKEL_L_Finger11"), ("thumb.02.R", "SKEL_R_Finger01"),
            ("J_Bip_L_Little3", "SKEL_L_Finger43"), ("leftMiddleProximal", "SKEL_L_Finger21"), ("leftThumbDistal", "SKEL_L_Finger02"), ("ring_metacarpal_r", "SKEL_R_Finger30"),
            ("pinky_03_l", "SKEL_L_Finger43"), ("Bip01 L Finger1", "SKEL_L_Finger11"), ("Bip01 R Finger02", "SKEL_R_Finger02"), ("Bip01 L Finger42", "SKEL_L_Finger43"),
        ] {
            assert_eq!(finger(n).as_deref(), Some(is), "{n}");
        }
        for n in ["Spring1_L", "LeftHand", "index", "LeftHandIndex_end", "head", "middle_01"] {
            assert_eq!(finger(n), None, "{n}");
        }
    }

    #[test]
    fn a_list_of_bones_keeps_its_length() {
        let bone = |name: &str, parent: Option<u16>| drawable::Bone {
            index: 0, name: name.into(), parent, next_sibling: None, flags: 0, hash16: 0, rotation: [0.0; 4], translation: [0.0; 3], scale: [1.0; 3], bind_matrix: None, pivot: None, parent_hash: None,
        };
        let bones = vec![bone("SKEL_Spine3", None), bone("SKEL_Neck0", Some(0)), bone("SKEL_Head", Some(1)), bone("BM_Chin", Some(2))];
        let h = |n: &str| joaat(&n.to_lowercase());
        let skel = PedSkeleton { source: String::new(), by_hash: bones.iter().enumerate().map(|(i, b)| (h(&b.name), i)).collect(), bones };
        let sorted = |mut v: Vec<u32>| { v.sort_unstable(); v };
        let weights = vec![vec![(h("SKEL_Head"), 1.0)], vec![(h("SKEL_Head"), 0.8), (h("BM_Chin"), 0.2)], vec![(h("SKEL_Spine3"), 1.0)]];
        // one too many: the chin goes with the head
        assert_eq!(listed(&weights, &sorted(vec![7, 9]), &skel), sorted(vec![h("SKEL_Head"), h("SKEL_Spine3")]));
        // room for more than it needs
        assert_eq!(listed(&weights, &sorted(vec![5, 7, 9, 11]), &skel).len(), 4);
    }

    #[test]
    fn a_hand_without_its_bone_follows_its_wrist() {
        let bone = |name: &str, parent: Option<u16>, x: f32| drawable::Bone {
            index: 0, name: name.into(), parent, next_sibling: None, flags: 0, hash16: 0, rotation: [0.0; 4], translation: [0.0; 3], scale: [1.0; 3],
            bind_matrix: Some([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, 0.0, 0.0, 1.0]), pivot: None, parent_hash: None,
        };
        let bones = vec![
            bone("SKEL_Spine3", None, 0.0), bone("SKEL_L_Clavicle", Some(0), 0.1), bone("SKEL_L_UpperArm", Some(1), 0.2), bone("SKEL_L_Forearm", Some(2), 0.5), bone("SKEL_L_Hand", Some(3), 0.8),
            bone("RB_L_Wrist01", Some(3), 0.75), bone("BM_L_Bicep", Some(2), 0.3), bone("SKEL_R_UpperArm", Some(0), 0.79),
        ];
        let h = |n: &str| joaat(&n.to_lowercase());
        let skel = PedSkeleton { source: String::new(), by_hash: bones.iter().enumerate().map(|(i, b)| (h(&b.name), i)).collect(), bones };
        let mut list = ["SKEL_L_Clavicle", "RB_L_Wrist01", "BM_L_Bicep", "SKEL_R_UpperArm"].map(h);
        list.sort_unstable();
        assert_eq!(instead(&[vec![(h("SKEL_L_Hand"), 1.0)]], &list, &skel), HashMap::from([(h("SKEL_L_Hand"), h("RB_L_Wrist01"))]));
    }

    #[test]
    fn bones_are_told_by_their_names() {
        let is = |n: &str, j, s| assert_eq!(joint(n), Some((j, s)), "{n}");
        is("mixamorig:LeftUpLeg", Thigh, 1);
        is("mixamorig:RightLeg", Calf, 2);
        is("mixamorig:LeftForeArm", Forearm, 1);
        is("mixamorig:Hips", Hips, 0);
        is("LeftArm", Arm, 1);
        is("RightShoulder", Clavicle, 2);
        is("Spine2", Spine, 0);
        is("J_Bip_L_UpperArm", Arm, 1);
        is("J_Bip_C_Hips", Hips, 0);
        is("upperarm_r", Arm, 2);
        is("lowerarm_l", Forearm, 1);
        is("calf_l", Calf, 1);
        is("ball_r", Toe, 2);
        is("SKEL_L_UpperArm", Arm, 1);
        is("thigh.L", Thigh, 1);
        is("CC_Base_R_Foot", Foot, 2);
        for n in ["LeftArm_TWIST0", "LeftHandThumb1", "Armature", "LeftKnee_Corrective", "Root", "HeadTop_End"] {
            assert_eq!(joint(n), None, "{n}");
        }
    }

    #[test]
    fn a_limb_lands_on_the_body() {
        let joints = |list: &[((Joint, Side), V3)]| list.iter().copied().collect::<Joints>();
        let from = joints(&[((Thigh, 1), [0.1, 90.0, 0.0]), ((Thigh, 2), [-0.1, 90.0, 0.0]), ((Neck, 0), [0.0, 150.0, 0.0]), ((Arm, 1), [20.0, 140.0, 0.0]), ((Arm, 2), [-20.0, 140.0, 0.0]), ((Forearm, 1), [50.0, 140.0, 0.0]), ((Hand, 1), [75.0, 140.0, 0.0])]);
        let to = joints(&[((Thigh, 1), [0.1, 0.0, 0.0]), ((Thigh, 2), [-0.1, 0.0, 0.0]), ((Neck, 0), [0.0, 0.55, 0.0]), ((Arm, 1), [0.18, 0.45, 0.0]), ((Arm, 2), [-0.18, 0.45, 0.0]), ((Forearm, 1), [0.4, 0.25, 0.0]), ((Hand, 1), [0.56, 0.1, 0.1])]);
        let w = ways(&from, &to).unwrap();
        for (j, s) in [(Arm, 1), (Forearm, 1), (Hand, 1)] {
            let p = w[&(j, s)].place(from[&(j, s)]);
            assert!(length(minus(p, to[&(j, s)])) < 1e-4, "{j:?} {p:?}");
        }
        // the end of the upper arm is the elbow
        assert!(length(minus(w[&(Arm, 1)].place(from[&(Forearm, 1)]), to[&(Forearm, 1)])) < 1e-4);
        assert!(length(minus(w[&(Spine, 0)].place(from[&(Neck, 0)]), to[&(Neck, 0)])) < 1e-4);
    }

    #[test]
    fn covered_cloth_has_a_place_of_its_own_and_sides_their_share() {
        // half a pipe that faces the front (-y), 20 cm across and 50 high, blue; a red patch hangs 3 cm behind its middle
        let empty = || Made { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), idx: Vec::new(), material: Vec::new(), limb: Vec::new(), colours: vec![[0; 3]], posed: false, back: Vec::new(), lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(), ends: Vec::new() };
        let pipe = |patch: bool| {
            let mut m = empty();
            let mut shade = Vec::new();
            for i in 0..=18 {
                for j in 0..=20 {
                    let a = (i as f32 * 10.0 - 90.0).to_radians();
                    m.pos.push([0.1 * a.sin(), -0.1 * a.cos(), j as f32 * 0.025]);
                    m.nrm.push([a.sin(), -a.cos(), 0.0]);
                }
            }
            for i in 0..18u32 {
                for j in 0..20u32 {
                    let a = i * 21 + j;
                    m.idx.extend([a, a + 21, a + 1, a + 1, a + 21, a + 22]);
                    shade.extend([[0, 0, 200]; 2]);
                }
            }
            if patch {
                let a = m.pos.len() as u32;
                m.pos.extend([[-0.04, -0.05, 0.2], [0.04, -0.05, 0.2], [0.04, -0.05, 0.3], [-0.04, -0.05, 0.3]]);
                m.nrm.extend([[0.0, -1.0, 0.0]; 4]);
                m.idx.extend([a, a + 1, a + 2, a, a + 2, a + 3]);
                shade.extend([[200, 0, 0]; 2]);
            }
            let n = m.pos.len();
            (m.uv, m.material, m.limb, m.back) = (vec![[0.0; 2]; n], vec![0; n], vec![None; n], vec![false; n]);
            lay_open(&mut m, &shade);
            m
        };
        let m = pipe(false);
        assert!(m.under.iter().all(|u| !u));
        // the last 10 degrees of the side: 1.5 mm across as seen from the front
        let wide = |a: usize, b: usize| (m.lay[a][0] - m.lay[b][0]).abs();
        assert!((m.pos[18 * 21][0] - m.pos[17 * 21][0]).abs() < 0.002);
        assert!(m.lay[18 * 21][0] > 0.115 && wide(18 * 21, 16 * 21) > 0.008, "{} {}", m.lay[18 * 21][0], wide(18 * 21, 16 * 21));
        // and nothing changes places
        assert!((1..19).all(|i| m.lay[i * 21 + 10][0] > m.lay[(i - 1) * 21 + 10][0]));

        let m = pipe(true);
        let (hid, seen): (Vec<usize>, Vec<usize>) = (0..m.pos.len()).partition(|&v| m.under[v]);
        assert_eq!(hid.len(), 4);
        let (top, low) = (hid.iter().map(|&v| m.lies(v)[2]).fold(f32::MIN, f32::max), seen.iter().map(|&v| m.lies(v)[2]).fold(f32::MAX, f32::min));
        assert!(top < low - 0.01, "{top} {low}");
        assert_eq!(m.cloth().idx.len(), m.idx.len() - 6);
        assert!(m.idx.chunks_exact(3).all(|t| t.iter().all(|&v| m.under[v as usize]) || t.iter().all(|&v| !m.under[v as usize])));
    }

    #[test]
    fn a_bump_map_turned_on_its_side_still_leans_the_same_way() {
        // on the surface itself: right is x, down is -z, facing -y. The first picture lies a quarter turn from the second.
        let at = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]];
        let on = [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0]];
        let same = leaning([[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]], at, on);
        assert!((same[0][0] - 1.0).abs() < 1e-5 && (same[1][1] - 1.0).abs() < 1e-5 && same[0][1].abs() < 1e-5);
        // its right is down in space, its down is left
        let turned = leaning([[0.0, 0.0], [0.0, -1.0], [1.0, 0.0]], at, on);
        assert!((turned[0][1] - 1.0).abs() < 1e-5 && (turned[1][0] + 1.0).abs() < 1e-5, "{turned:?}");
        // mirrored: its right is left
        let other = leaning([[0.0, 0.0], [-1.0, 0.0], [0.0, 1.0]], at, on);
        assert!((other[0][0] + 1.0).abs() < 1e-5 && (other[1][1] - 1.0).abs() < 1e-5, "{other:?}");
    }

    #[test]
    fn no_triangle_is_of_the_front_and_the_back() {
        // a tent: two triangles that share their ridge, one facing the front (-y), one the back
        let m = Made {
            pos: vec![[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [0.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
            nrm: vec![[0.0, 0.0, 1.0], [0.0, 0.1, 1.0], [0.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
            uv: vec![[0.0; 2]; 4], idx: vec![0, 1, 2, 0, 1, 3], material: vec![0; 4], limb: vec![None; 4], colours: vec![[0; 3]], posed: false, back: vec![false; 4], lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(), ends: Vec::new(),
        };
        let (keep, back, idx) = sided(&m, &[0, 1, 2, 3], &m.idx);
        assert_eq!((keep, back, idx), (vec![0, 1, 2, 0, 1, 3], vec![[false; 2], [false; 2], [false; 2], [true, false], [true, false], [true, false]], vec![0, 1, 2, 3, 4, 5]));
    }

    #[test]
    fn a_box_is_all_around_and_an_open_one_is_not() {
        let pos: Vec<V3> = (0..8).map(|i| [0, 1, 2].map(|k| if i >> k & 1 == 1 { 0.2 } else { -0.2 })).collect();
        let sides: [[u32; 4]; 6] = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
        let idx = |n: &[usize]| n.iter().flat_map(|&s| { let [a, b, c, d] = sides[s]; [a, b, c, a, c, d] }).collect::<Vec<u32>>();
        assert!(around([0.03, 0.0, 0.01], &pos, &idx(&[0, 1, 2, 3, 4, 5])));
        // no bottom to it: as good, for that is where the neck is
        assert!(around([0.03, 0.0, 0.01], &pos, &idx(&[0, 1, 3, 4, 5])));
        // a hood: open in front
        assert!(!around([0.03, 0.0, 0.01], &pos, &idx(&[0, 2, 3, 4, 5])));
        assert!(!around([0.5, 0.0, 0.0], &pos, &idx(&[0, 1, 2, 3, 4, 5])));
    }

    #[test]
    fn painted_points_keep_the_bones_they_follow() {
        // two triangles that share an edge, of two colours: the shared points are there twice then, and all in another order
        let pos = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0], [9.0, 9.0, 9.0]];
        let mut m = Made {
            nrm: vec![[0.0, 0.0, 1.0]; 5], uv: vec![[0.0; 2]; 5], idx: vec![3, 1, 2, 2, 1, 0], material: Vec::new(), limb: vec![None; 5], colours: Vec::new(), posed: true, back: Vec::new(), lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(),
            ends: pos.iter().enumerate().map(|(i, _)| vec![(i as u32, 1.0)]).collect(), pos: pos.clone(),
        };
        paint(&mut m, &[[250, 0, 0], [0, 0, 250]], 4);
        assert_eq!((m.pos.len(), m.ends.len(), m.limb.len()), (6, 6, 6));
        assert!(m.pos.iter().zip(&m.ends).all(|(p, e)| pos[e[0].0 as usize] == *p));
    }

    #[test]
    fn a_garment_is_spread_within_each_geometrys_room() {
        // a sheet of 40 x 40 squares standing up
        let n = 41;
        let mut m = Made { pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), idx: Vec::new(), material: Vec::new(), limb: Vec::new(), colours: vec![[0; 3]], posed: false, back: Vec::new(), lay: Vec::new(), under: Vec::new(), below: [0.0; 2], own: Vec::new(), ends: Vec::new() };
        for i in 0..n {
            for j in 0..n {
                m.pos.push([i as f32 * 0.01, 0.0, j as f32 * 0.01]);
                m.nrm.push([0.0, 1.0, 0.0]);
                m.uv.push([i as f32 / 40.0, j as f32 / 40.0]);
                m.material.push(0);
                m.limb.push(None);
                m.back.push(true);
            }
        }
        for i in 0..n - 1 {
            for j in 0..n - 1 {
                let v = (i * n + j) as u32;
                m.idx.extend([v, v + 1, v + n as u32, v + 1, v + n as u32 + 1, v + n as u32]);
            }
        }
        let weights = vec![vec![(7u32, 1.0f32)]; m.pos.len()];
        let caps = [(600, 400), (300, 200), (100, 80)];
        let pieces = spread(&m, &weights, &caps);
        assert_eq!(pieces.len(), 3);
        for ((piece, w), (t, v)) in pieces.iter().zip(caps) {
            assert!(piece.idx.len() / 3 <= t && piece.pos.len() <= v, "{} triangles, {} vertices", piece.idx.len() / 3, piece.pos.len());
            assert_eq!(w.len(), piece.pos.len());
            assert!(piece.idx.iter().all(|&i| (i as usize) < piece.pos.len()));
        }
        assert!(pieces.iter().filter(|p| !p.0.idx.is_empty()).count() >= 2, "it uses more than one geometry");
        // together they are the whole sheet, open around it and nowhere else
        let (mut pos, mut idx) = (Vec::new(), Vec::new());
        for (piece, _) in &pieces {
            idx.extend(piece.idx.iter().map(|i| i + pos.len() as u32));
            pos.extend(piece.pos.iter().copied());
        }
        let area: f32 = idx.chunks_exact(3).map(|t| length(cross(minus(pos[t[1] as usize], pos[t[0] as usize]), minus(pos[t[2] as usize], pos[t[0] as usize]))) / 2.0).sum();
        assert!((area - 0.16).abs() < 1e-3, "{area} m2 of 0.16");
        let outside = |p: V3| [p[0], p[2]].iter().any(|v| v.abs() < 1e-4 || (v - 0.4).abs() < 1e-4);
        for [a, b] in borders(&pos, &idx) {
            assert!(outside(a) && outside(b), "open from {a:?} to {b:?}");
        }
    }

    /// A square of 20 cm with a red disc on it and nothing round that, on a shirt's length of cloth.
    #[test]
    fn a_logo_keeps_its_outline() {
        let n = 256;
        let rgba: Vec<u8> = (0..n * n).flat_map(|i| {
            let (x, y) = ((i % n) as f32 / n as f32 - 0.5, (i / n) as f32 / n as f32 - 0.5);
            if x.hypot(y) < 0.4 { [200, 40, 40, 255] } else { [0, 0, 0, 0] }
        }).collect();
        let square = |size: f32, picture| gs::Part {
            pos: vec![[0.0; 3], [size, 0.0, 0.0], [size, size, 0.0], [0.0, size, 0.0]], nrm: vec![[0.0, 0.0, 1.0]; 4], uv: vec![[0.0, 0.0], [0.999, 0.0], [0.999, 0.999], [0.0, 0.999]],
            idx: vec![0, 1, 2, 0, 2, 3], colour: [255; 3], picture, ..gs::Part::default()
        };
        let logo = std::rc::Rc::new(gs::Picture::cut(n, n, &rgba, 128));
        for colours in [true, false] {
            let mut parts = [square(0.7, None), square(0.2, Some(logo.clone()))];
            refine(&mut parts, colours);
            parts.iter_mut().for_each(gs::leave_out_clear);
            let p = &parts[1];
            let area: f32 = p.idx.chunks_exact(3).map(|t| length(cross(minus(p.pos[t[1] as usize], p.pos[t[0] as usize]), minus(p.pos[t[2] as usize], p.pos[t[0] as usize]))) / 2.0).sum();
            // 201 cm2 of the square's 400
            assert!((0.0201..0.031).contains(&area), "{area} m2");
            assert!(p.idx.chunks_exact(3).all(|t| colour_of(p, t) == [200, 40, 40]));
            assert_eq!(parts[0].idx.len(), 6);
        }
    }

    #[test]
    fn cloth_lies_beside_the_stitches() {
        for x in [-0.9, 0.0, 0.9] {
            for (y, z) in [(-0.3, -1.1), (0.0, 0.0), (0.3, 0.9)] {
                let [u, v] = unstitched([x, y, z]);
                assert!((0.26..0.37).contains(&u) && (0.0..1.0).contains(&v), "{u} {v}");
            }
        }
    }

    #[test]
    fn identical_vertices_keep_the_same_packed_bone_weights() {
        // A one-byte influence can disappear when the f32 total is summed in a different order.
        let n = 128;
        let m = Made {
            pos: vec![[0.; 3]; n], nrm: vec![[0., 0., 1.]; n], limb: vec![None; n],
            uv: vec![], idx: vec![], material: vec![], colours: vec![], posed: false, back: vec![],
            lay: vec![], under: vec![], below: [0.; 2], own: vec![], ends: vec![],
        };
        for bytes in [&[100u8, 90, 64, 1][..], &[88, 14, 14, 6, 58, 56, 8, 11]] {
            let list: Vec<u32> = (0..bytes.len() as u32).collect();
            let bones = list.iter().zip(bytes).rev().map(|(&b, &w)| (b, w as f32 / 255.0)).collect();
            let near = [Near { pos: m.pos[0], nrm: m.nrm[0], bones, limb: None, body: false }];
            let weights = weigh(&m, &near);
            for vertex in &weights {
                assert_eq!(vertex, &weights[0]);
                let packed = numbered(vertex, &list, &HashMap::new(), bytes.len());
                let mut actual = vec![0u8; bytes.len()];
                for (i, w) in packed {
                    actual[i as usize] = w;
                }
                assert_eq!(actual, bytes);
            }
        }
    }

    #[test]
    fn weights_add_up() {
        let w = numbered(&[(10, 0.5), (20, 0.3), (30, 0.15), (40, 0.05), (99, 0.4)], &[10, 20, 30, 40], &HashMap::new(), 3);
        assert_eq!(w.iter().map(|w| w.1 as u32).sum::<u32>(), 255);
        assert_eq!(w.iter().map(|w| w.0).collect::<Vec<_>>(), [0, 1, 2]);
    }

    /// The garments with the most room of each slot, and which of the bones that matter their files list (VCS_GAME, VCS_WORK, VCS_NAMES,
    /// VCS_FIT). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn room_and_bones() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let names = std::env::var("VCS_NAMES").ok().map(PathBuf::from);
        let fit = std::env::var("VCS_FIT").unwrap();
        let _people = People::open(&game, &work).unwrap();
        let skel = pedskel::get(&game, fit.starts_with('f')).unwrap();
        let room = places_for(&game, &work, names.clone(), &fit, false).unwrap();
        let reader = toc::Reader::new(&game, names).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let mut by: BTreeMap<String, Vec<(u64, String)>> = BTreeMap::new();
        for (n, r) in room["room"].as_object().unwrap() {
            by.entry(sixng_core::pedlook::slot_of(n).to_string()).or_default().push((r.as_u64().unwrap(), n.clone()));
        }
        for (slot, mut list) in by {
            list.sort_by(|a, b| b.cmp(a));
            println!("== {slot}: {}", list.len());
            for (r, n) in list.iter().take(7) {
                let mut line = format!("  {r:5} {n}");
                for end in FILES {
                    let Some(path) = all.0.get(&format!("{n}{end}")) else { continue };
                    let o = Open::read(&reader, &game, path).unwrap();
                    for (lod, m) in &o.l.models {
                        let bones = o.bones(m.at).unwrap_or_default();
                        let has = |b: &str| bones.binary_search(&joaat(&b.to_lowercase())).is_ok();
                        let tris: usize = m.geoms.iter().map(|&g| ms::triangles(&o.d, o.virt, o.l.buffers[g].g).unwrap()).sum();
                        let marks: String = [("H", "SKEL_Head"), ("N", "SKEL_Neck0"), ("S", "SKEL_Spine3"), ("C", "SKEL_L_Clavicle"), ("U", "SKEL_L_UpperArm"), ("F", "SKEL_L_Forearm"), ("h", "SKEL_L_Hand"), ("f", "SKEL_L_Finger21"), ("P", "SKEL_Pelvis"), ("T", "SKEL_L_Thigh"), ("K", "SKEL_L_Calf"), ("o", "SKEL_L_Foot"), ("t", "SKEL_L_Toe0")].iter().map(|(c, b)| if has(b) { *c } else { "." }).collect();
                        line += &format!(" | {end}{lod} {tris}t {}b {marks}", bones.len());
                        if lod == &0 && end == "+hi" && std::env::var("VCS_SAY").is_ok() {
                            let names: Vec<String> = bones.iter().map(|h| skel.by_hash.get(h).map_or(format!("{h:08x}"), |&i| skel.bones[i].name.clone())).collect();
                            line += &format!(" {names:?}");
                        }
                    }
                }
                println!("{line}");
            }
        }
    }

    /// A model's record, in words, and what lies around its list of bones (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_MODEL). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn record_of() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for name in std::env::var("VCS_MODEL").unwrap().split(',') {
            let o = Open::read(&reader, &game, &all.0[name]).unwrap();
            for (lod, m) in &o.l.models {
                let n = o.bones(m.at).map_or(0, |b| b.len());
                println!("{name} lod {lod} at {:x} bones {n} geoms {}", m.at, m.geoms.len());
                let pos: Vec<V3> = m.geoms.iter().flat_map(|&g| ms::read(&o.d, o.virt, o.l.buffers[g].g).unwrap().pos).collect();
                println!("   {} points in {:?}", pos.len(), boxed(pos.iter()));
                for k in 0..16 {
                    let v = u64::from_le_bytes(o.d[m.at + 8 * k..m.at + 8 * k + 8].try_into().unwrap());
                    print!(" +{:02x}:{v:x}", 8 * k);
                }
                println!();
                let at = o.ptr(m.at + 0x28).unwrap();
                println!("   list at {at:x}..{:x}, after it {:x?}", at + 4 * n, (0..6).map(|k| o.u32(at + 4 * n + 4 * k).unwrap()).collect::<Vec<_>>());
                // who else points at the list, or into it
                let to = 0x5000_0000u64 + at as u64;
                let who: Vec<String> = (0..o.virt - 8).step_by(8).filter(|&p| (to..to + 4 * n as u64).contains(&u64::from_le_bytes(o.d[p..p + 8].try_into().unwrap()))).map(|p| format!("{p:x}")).collect();
                println!("   pointed at from {who:?}");
            }
        }
    }

    /// What converted files cover of the game's body, with where their ends are from its joints (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_PLANS). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn covered_by() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        for file in std::env::var("VCS_PLANS").unwrap().split(',') {
            let plan: Plan = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            let r = ready(&game, &work, std::env::var("VCS_NAMES").ok().map(PathBuf::from), &plan).unwrap();
            println!("{}: covers {:?}, whole {}, posed {}, ends {}", plan.source.display(), covers(&r.made.pos, &r.made.idx, r.skel), plan.whole, r.made.posed, r.made.ends.iter().filter(|e| !e.is_empty()).count());
            let to = body_joints(r.skel);
            let pos: Vec<V3> = r.made.pos.iter().map(|p| to_gltf(*p)).collect();
            for j in [(Head, 0), (Forearm, 1), (Hand, 1), (Foot, 1), (Toe, 1), (Toe, 2)] {
                let c = to[&j];
                let near = pos.iter().filter(|p| length(minus(**p, c)) < 0.3 && (j.1 == 0 || (p[0] > 0.0) == (c[0] > 0.0)));
                let b = boxed(near);
                println!("  {j:?} at {c:.3?}: {:.3?} to {:.3?}", minus(b.0, c), minus(b.1, c));
            }
        }
    }

    /// Whether the near (`+hi`) and far (`+lo`) files of clothes and heads name their pieces as the plain one does, so that one
    /// edited glTF can go into all three (VCS_GAME, VCS_WORK, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn three_files_have_the_same_pieces() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let some: Vec<&String> = all.0.keys().filter(|n| !n.contains('+') && all.0.contains_key(&format!("{n}+hi"))).step_by(7).collect();
        let pieces = |n: &str| {
            let o = Open::read(&reader, &game, all.0.get(n)?).ok()?;
            let used: std::collections::BTreeSet<usize> = o.l.models.iter().filter(|m| m.0 == 0).flat_map(|m| m.1.shaders.iter().copied()).collect();
            Some(used.into_iter().map(|s| (s, o.shaders.get(s).map(|s| s.textures.iter().map(|t| (t.param_hash.clone(), t.hash64.clone())).collect::<Vec<_>>()))).collect::<Vec<_>>())
        };
        for end in ["+hi", "+lo"] {
            let told: Vec<(bool, bool, &String)> = some.par_iter().filter_map(|n| {
                let (a, b) = (pieces(n)?, pieces(&format!("{n}{end}"))?);
                Some((a.iter().map(|p| p.0).eq(b.iter().map(|p| p.0)), a == b, *n))
            }).collect();
            println!("{end}: {} looked at, the same numbers in {}, the same textures too in {}", told.len(), told.iter().filter(|t| t.0).count(), told.iter().filter(|t| t.1).count());
            println!("   other numbers: {:?}", told.iter().filter(|t| !t.0).map(|t| t.2).take(12).collect::<Vec<_>>());
        }
    }

    /// How many of the game's models of people list each bone, by their kind: only those can be used in a list (VCS_GAME, VCS_WORK, VCS_NAMES,
    /// VCS_FIT). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn bones_in_use() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let fit = std::env::var("VCS_FIT").unwrap();
        let _people = People::open(&game, &work).unwrap();
        let skel = pedskel::get(&game, fit.starts_with('f')).unwrap();
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let some: Vec<&String> = all.0.keys().filter(|n| n.contains(&format!("_{fit}_"))).step_by(5).collect();
        let lists: Vec<(String, Vec<u32>)> = some.par_iter().flat_map_iter(|n| {
            let o = Open::read(&reader, &game, &all.0[*n]);
            let slot = sixng_core::pedlook::slot_of(n).to_string();
            o.ok().into_iter().flat_map(|o| o.l.models.iter().filter_map(|m| o.bones(m.1.at)).collect::<Vec<_>>()).map(move |b| (slot.clone(), b)).collect::<Vec<_>>()
        }).collect();
        println!("{} files, {} models with bones", some.len(), lists.len());
        for (i, b) in skel.bones.iter().enumerate() {
            let h = joaat(&b.name.to_lowercase());
            let mut by: BTreeMap<&str, usize> = BTreeMap::new();
            for (slot, _) in lists.iter().filter(|l| l.1.binary_search(&h).is_ok()) {
                *by.entry(slot).or_default() += 1;
            }
            let n: usize = by.values().sum();
            if n > 0 || b.name.starts_with("SKEL_") {
                let mut top: Vec<_> = by.into_iter().collect();
                top.sort_by_key(|t| std::cmp::Reverse(t.1));
                println!("{n:5} {i:4} {} < {} {:?}", b.name, b.parent.map_or("-", |p| skel.bones[p as usize].name.as_str()), top.iter().take(4).collect::<Vec<_>>());
            }
        }
        let known: HashSet<u32> = skel.by_hash.keys().copied().collect();
        let mut others: HashMap<u32, usize> = HashMap::new();
        lists.iter().flat_map(|l| l.1.iter().filter(|h| !known.contains(h))).for_each(|h| *others.entry(*h).or_default() += 1);
        let mut others: Vec<_> = others.into_iter().collect();
        others.sort_by_key(|o| std::cmp::Reverse(o.1));
        println!("others: {} in one list, {} in two to nine, {} in more; the commonest {:08x?}", others.iter().filter(|o| o.1 == 1).count(), others.iter().filter(|o| (2..10).contains(&o.1)).count(), others.iter().filter(|o| o.1 > 9).count(), &others[..others.len().min(60)]);
        println!("not in the skeleton: {}", lists.iter().flat_map(|l| &l.1).filter(|h| !known.contains(h)).collect::<HashSet<_>>().len());
    }

    /// Each part of a file (VCS_FILE): how its UVs run, and its bump map as VCS_OUT/<part>.png with the triangles' corners on it. Only looks.
    #[test]
    #[ignore = "needs a file"]
    fn folds_of_a_source() {
        for (i, p) in gs::read(&PathBuf::from(std::env::var("VCS_FILE").unwrap())).unwrap().parts.iter().enumerate() {
            let span = |k: usize| p.uv.iter().map(|u| u[k]).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
            println!("part {i} {}: {} vertices, u {:?} v {:?}", p.material, p.pos.len(), if p.uv.is_empty() { (0.0, 0.0) } else { span(0) }, if p.uv.is_empty() { (0.0, 0.0) } else { span(1) });
            let Some(b) = p.relief.as_ref().and_then(|r| r.bump.as_ref()) else { continue };
            let mut im = image::RgbaImage::from_fn(1024, 1024, |x, y| { let c = b.sharp([(x as f32 + 0.5) / 1024.0, (y as f32 + 0.5) / 1024.0]).unwrap_or([0.0; 3]); image::Rgba([c[0] as u8, c[1] as u8, c[2] as u8, 255]) });
            for u in &p.uv {
                let at = u.map(|v| (v.rem_euclid(1.0) * 1023.0) as u32);
                im.put_pixel(at[0], at[1], image::Rgba([0, 0, 255, 255]));
            }
            im.save(PathBuf::from(std::env::var("VCS_OUT").unwrap()).join(format!("{i}.png"))).unwrap();
        }
    }

    /// Of each part of a file (VCS_FILE): how many triangles face the way their vertices do. Only looks.
    #[test]
    #[ignore = "needs a file"]
    fn facing_of_a_source() {
        for p in &gs::read(&PathBuf::from(std::env::var("VCS_FILE").unwrap())).unwrap().parts {
            let (mut with, mut against, mut flat, mut twins) = (0, 0, 0, 0);
            let mut seen: HashSet<Vec<[i32; 3]>> = HashSet::new();
            for t in p.idx.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|v| p.pos[v as usize]);
                let n = cross(minus(b, a), minus(c, a));
                let side: f32 = t.iter().map(|v| dot(n, p.nrm[*v as usize])).sum();
                *if side.abs() < 1e-12 { &mut flat } else if side > 0.0 { &mut with } else { &mut against } += 1;
                let mut at: Vec<[i32; 3]> = [a, b, c].iter().map(|p| p.map(|v| (v * 20000.0).round() as i32)).collect();
                at.sort();
                twins += !seen.insert(at) as usize;
            }
            println!("part {} {}: {with} with, {against} against, {flat} flat, {twins} of the same place as another, {} vertices", p.name, p.material, p.pos.len());
        }
    }

    /// Which regions lie down the middle of the front of VCS_MODEL, by height: of the triangles there, the region of each corner. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn regions_down_the_front() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for name in std::env::var("VCS_MODEL").unwrap().split(',') {
            let o = Open::read(&reader, &game, &all.0[name]).unwrap();
            let g = o.l.models.iter().find(|m| m.0 == 0).unwrap().1.geoms[0];
            let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g).unwrap();
            let regions = mesh.stream(26).unwrap();
            let mut at: BTreeMap<i32, BTreeMap<[u8; 3], usize>> = BTreeMap::new();
            for t in mesh.idx.chunks_exact(3) {
                let c: V3 = std::array::from_fn(|k| t.iter().map(|v| mesh.pos[*v as usize][k]).sum::<f32>() / 3.0);
                if c[0].abs() < 0.04 && c[1] < -0.03 {
                    *at.entry(-(c[2] * 50.0).round() as i32).or_default().entry([t[0], t[1], t[2]].map(|v| regions.data[v as usize * regions.size])).or_default() += 1;
                }
            }
            println!("== {name}");
            at.iter().for_each(|(z, r)| println!("at {:.2}: {r:?}", -*z as f32 / 50.0));
        }
    }

    /// The shaders of the geometries of VCS_MODEL and their textures. Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn shaders_of() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for name in std::env::var("VCS_MODEL").unwrap().split(',') {
            let o = Open::read(&reader, &game, &all.0[name]).unwrap();
            for (lod, m) in &o.l.models {
                for (g, s) in m.geoms.iter().zip(&m.shaders) {
                    let mesh = ms::read(&o.d, o.virt, o.l.buffers[*g].g).unwrap();
                    println!("== {name} lod {lod} geometry {g} shader {s}: {} triangles, by vertex {}, streams {:?}", mesh.idx.len() / 3, o.by_vertex(*s), mesh.streams.iter().map(|s| (s.slot, s.size)).collect::<Vec<_>>());
                }
            }
            for (i, s) in o.shaders.iter().enumerate() {
                println!("  shader {i}: {:?}", s.textures.iter().map(|t| format!("{} {}", t.param_hash, t.hash64)).collect::<Vec<_>>());
            }
        }
    }

    /// Where the regions of the geometries of VCS_MODEL lie (stream 26). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn regions_of() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for name in std::env::var("VCS_MODEL").unwrap().split(',') {
            let o = Open::read(&reader, &game, &all.0[name]).unwrap();
            for (lod, m) in o.l.models.iter().take(1) {
                for &g in &m.geoms {
                    let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g).unwrap();
                    println!("== {name} lod {lod} geometry {g}: {} vertices", mesh.pos.len());
                    let Some(s) = mesh.stream(26) else { continue };
                    let mut of: BTreeMap<u8, (usize, V3, V3)> = BTreeMap::new();
                    for (v, p) in mesh.pos.iter().enumerate() {
                        let e = of.entry(s.data[v * s.size]).or_insert((0, *p, *p));
                        *e = (e.0 + 1, std::array::from_fn(|k| e.1[k].min(p[k])), std::array::from_fn(|k| e.2[k].max(p[k])));
                    }
                    of.iter().for_each(|(r, (n, a, b))| println!("region {r} {n} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}", a[0], b[0], a[1], b[1], a[2], b[2]));
                }
            }
        }
    }

    /// The bones that models with VCS_WORD in their name follow, with how much and where (VCS_GAME, VCS_WORK, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn bones_of_a_model() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let word = std::env::var("VCS_WORD").unwrap();
        let _people = People::open(&game, &work).unwrap();
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let mut names: Vec<&String> = all.0.keys().filter(|n| n.contains(&word)).collect();
        names.sort();
        println!("{} models: {:?}", names.len(), &names[..names.len().min(6)]);
        let skel = pedskel::get(&game, names[0].contains("_fr1_")).unwrap();
        let o = Open::read(&reader, &game, &all.0[names[0]]).unwrap();
        for (lod, m) in &o.l.models {
            println!("level {lod}: list of {:?} bones, {} geometries", o.bones(m.at).map(|b| b.len()), m.geoms.len());
        }
        let mut near = Vec::new();
        gather(&o, 0, &HashMap::new(), false, &mut near).unwrap();
        let mut of: BTreeMap<u32, (f32, V3)> = BTreeMap::new();
        for (b, w, p) in near.iter().flat_map(|v| v.bones.iter().map(|b| (b.0, b.1, v.pos))) {
            let e = of.entry(b).or_default();
            *e = (e.0 + w, std::array::from_fn(|k| e.1[k] + p[k] * w));
        }
        let mut of: Vec<_> = of.into_iter().collect();
        of.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
        for (b, (w, p)) in of {
            let known = skel.by_hash.get(&b).map(|&i| (&skel.bones[i].name, skel.bones[i].parent.map(|p| &skel.bones[p as usize].name)));
            println!("{w:8.1} {b:08x} {known:?} about {:.3?}", p.map(|x| x / w));
        }
    }

    /// The bones that a file from outside hangs on, with what they are taken for (VCS_FILE). Only looks.
    #[test]
    #[ignore = "needs a file"]
    fn bones_of_a_source() {
        let s = crate::garment_source::read(&PathBuf::from(std::env::var("VCS_FILE").unwrap())).unwrap();
        let mut of = vec![0.0f32; s.bones.len()];
        s.parts.iter().flat_map(|p| &p.skin).flatten().for_each(|w| of[w.0 as usize] += w.1);
        for p in &s.parts {
            let mut none = 0;
            for (v, at) in p.pos.iter().enumerate() {
                let Some(w) = p.skin.get(v) else { none += 1; continue };
                none += w.is_empty() as usize;
                if at[0].abs() > 0.4 && v % 200 == 0 { println!("{} v{v} at {at:.2?}: {:?}", p.material, w.iter().map(|w| (&s.bones[w.0 as usize].name, w.1)).collect::<Vec<_>>()); }
            }
            println!("{} {} vertices at [], {none} without bones", p.material, p.pos.len());
        }
        for (b, sum) in s.bones.iter().zip(of).filter(|b| b.1 > 0.0) {
            println!("{sum:9.1} {} < {} at {:.2?}: {:?}", b.name, b.parent.map_or("-", |p| &s.bones[p].name), b.at, joint(&b.name));
        }
    }

    /// Where files of clothes hold the number of vertices or triangles of a geometry, and which of those `mesh_store::write` leaves as they
    /// were when it writes a mesh of more (VCS_GAME, VCS_WORK, VCS_NAMES). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn where_vertices_are_counted() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let some: Vec<&String> = all.0.keys().filter(|n| n.contains("_mr1_") && n.contains("shirt")).step_by(9).take(60).collect();
        let mut tally: BTreeMap<String, usize> = BTreeMap::new();
        let mut geometries = 0;
        for n in some {
            let Ok(o) = Open::read(&reader, &game, &all.0[n]) else { continue };
            let geoms: Vec<usize> = o.l.models.iter().flat_map(|m| m.1.geoms.clone()).collect();
            for g in geoms {
                let at = o.l.buffers[g].g;
                let mesh = ms::read(&o.d, o.virt, at).unwrap();
                let (v, i) = (mesh.pos.len() as u32, mesh.idx.len() as u32);
                if v < 300 { continue; }
                geometries += 1;
                let mut seen = HashSet::new();
                for (what, c) in [("V", v), ("I", i), ("T", i / 3)] {
                    for x in (0..o.virt - 4).step_by(2) {
                        let four = x % 4 == 0 && o.u32(x) == Some(c);
                        let two = !four && u16::from_le_bytes([o.d[x], o.d[x + 1]]) as u32 == c;
                        if (four || two) && x.abs_diff(at) < 0x4000 {
                            let line = format!("{what}{} at geometry{:+#x}", if four { 32 } else { 16 }, x as i64 - at as i64);
                            if seen.insert(line.clone()) { *tally.entry(line).or_default() += 1; }
                        }
                    }
                }
            }
        }
        let mut t: Vec<_> = tally.into_iter().collect();
        t.sort_by_key(|x| std::cmp::Reverse(x.1));
        println!("{geometries} geometries");
        t.iter().take(24).for_each(|x| println!("{:4} {}", x.1, x.0));
    }

    /// Which garments of a build follow the body's own bones along a whole arm or leg (as VCS_FIT above). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn covers_a_limb() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let fit = std::env::var("VCS_FIT").unwrap();
        let _people = People::open(&game, &work).unwrap();
        let limbs = limbs(pedskel::get(&game, fit.starts_with('f')).unwrap());
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        let some: Vec<&String> = all.0.keys().filter(|n| n.contains(&format!("_{fit}_")) && !n.contains('+')).collect();
        let mut found: Vec<([usize; 4], &String)> = some.par_iter().filter_map(|n| Some((reach(&on_the_body(&reader, &game, &all.0[*n], &limbs)?), *n))).collect();
        for legs in [false, true] {
            let least = |c: &[usize; 4]| if legs { c[2].min(c[3]) } else { c[0].min(c[1]) };
            found.sort_by_key(|f| std::cmp::Reverse(least(&f.0)));
            found.iter().take(40).for_each(|f| println!("{fit} {} {:?} {}", if legs { "legs" } else { "arms" }, f.0, f.1));
        }
    }

    /// Reads what `fill` writes back: the bones that came into and went from each list, and how far vertices lie from the bones they follow
    /// (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_PLANS). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn filled_reads_back() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        for file in std::env::var("VCS_PLANS").unwrap().split(',') {
            let plan: Plan = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            let r = ready(&game, &work, std::env::var("VCS_NAMES").ok().map(PathBuf::from), &plan).unwrap();
            let weights = weigh(&r.made, &r.near);
            let name = |h: &u32| r.skel.by_hash.get(h).map_or(format!("{h:08x}"), |&i| r.skel.bones[i].name.clone());
            for end in FILES {
                let Some(path) = r.places.0.get(&format!("{}{end}", plan.replaces.to_lowercase())) else { continue };
                let old = Open::read(&r.reader, &game, path).unwrap();
                let (d, _) = fill(&r, &game, path, &weights).unwrap();
                let l = ge::layout(&d, old.virt).unwrap();
                let new = Open { d, virt: old.virt, l, shaders: Vec::new() };
                for ((lod, a), (_, b)) in old.l.models.iter().zip(&new.l.models) {
                    let (Some(was), Some(now)) = (old.bones(a.at), new.bones(b.at)) else { continue };
                    println!("== {} {end} lod {lod}: {} bones", plan.replaces, now.len());
                    println!("  came: {:?}", now.iter().filter(|h| !was.contains(h)).map(name).collect::<Vec<_>>());
                    println!("  went: {:?}", was.iter().filter(|h| !now.contains(h)).map(name).collect::<Vec<_>>());
                    let mut use_of: BTreeMap<String, (usize, f32)> = BTreeMap::new();
                    for &g in &b.geoms {
                        let m = ms::read(&new.d, new.virt, new.l.buffers[g].g).unwrap();
                        let was = ms::read(&old.d, old.virt, old.l.buffers[g].g).unwrap();
                        let sums: HashSet<u32> = (0..m.pos.len()).map(|v| m.bones(v).iter().map(|w| w.1 as u32).sum()).collect();
                        println!("  geometry {g}: {} vertices of {}, {} triangles of {}, weights add up to {sums:?}, highest {}", m.pos.len(), was.pos.len(), m.idx.len() / 3, was.idx.len() / 3, (0..m.pos.len()).flat_map(|v| m.bones(v)).map(|w| w.0).max().unwrap_or(0));
                        for v in 0..m.pos.len() {
                            let Some(b) = m.bones(v).into_iter().max_by_key(|b| b.1) else { continue };
                            let h = now[b.0 as usize];
                            let far = r.skel.by_hash.get(&h).and_then(|&i| r.skel.bones[i].bind_matrix).map_or(-1.0, |x| length(minus(m.pos[v], [x[12], x[13], x[14]])));
                            let e = use_of.entry(format!("{}{}", if was_has(&was_list(&old, a.at), h) { "" } else { "+" }, name(&h))).or_default();
                            e.0 += 1;
                            e.1 = e.1.max(far);
                        }
                    }
                    println!("  {:?}", use_of);
                }
            }
        }
    }

    fn was_list(o: &Open, at: usize) -> Vec<u32> { o.bones(at).unwrap_or_default() }
    fn was_has(l: &[u32], h: u32) -> bool { l.binary_search(&h).is_ok() }

    /// The vertex data of a model file, stream by stream, with some vertices in full (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_MODEL). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn streams_of() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for name in std::env::var("VCS_MODEL").unwrap().split(',') {
            let o = Open::read(&reader, &game, &all.0[name]).unwrap();
            for (lod, m) in &o.l.models {
                let bones = o.bones(m.at).map_or(0, |b| b.len());
                for &g in &m.geoms {
                    let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g).unwrap();
                    println!("== {name} lod {lod} geometry {g}: {} vertices, {bones} bones, follows {:?}, {:?}", mesh.pos.len(), mesh.follows, mesh.streams.iter().map(|s| (s.slot, s.size, s.format)).collect::<Vec<_>>());
                    let n = mesh.pos.len();
                    for v in (0..n).step_by((n / 7).max(1)) {
                        let raw = |slot: usize| mesh.stream(slot).map_or(String::new(), |s| s.data[s.size * v..s.size * (v + 1)].iter().map(|b| format!("{b:02x}")).collect::<String>());
                        println!("  {v:5} {:.3?} w {} {} b {} {} | 33 {} | 32 {} 34 {}", mesh.pos[v], raw(16), raw(17), raw(20), raw(21), raw(33), raw(32), raw(34));
                    }
                }
            }
        }
    }

    /// The edges of a mesh that only one triangle has. Points within 0.05 mm are one: each geometry of the game's has steps of its own.
    fn borders(pos: &[V3], idx: &[u32]) -> Vec<[V3; 2]> {
        const NEAR: f32 = 5e-5;
        let cell = |p: V3| p.map(|v| (v / NEAR).floor() as i32);
        let mut spots: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        let mut at: Vec<u32> = Vec::with_capacity(pos.len());
        for (i, p) in pos.iter().enumerate() {
            let c = cell(*p);
            let near = (0..27).map(|k| [c[0] + k % 3 - 1, c[1] + k / 3 % 3 - 1, c[2] + k / 9 - 1]).filter_map(|c| spots.get(&c)).flatten().find(|&&o| length(minus(pos[o as usize], *p)) < NEAR).copied();
            at.push(near.unwrap_or(i as u32));
            if near.is_none() {
                spots.entry(c).or_default().push(i as u32);
            }
        }
        let mut of: HashMap<(u32, u32), (usize, [V3; 2])> = HashMap::new();
        for t in idx.chunks_exact(3) {
            for (a, b) in [(0, 1), (1, 2), (2, 0)] {
                let (a, b) = (t[a] as usize, t[b] as usize);
                if at[a] != at[b] {
                    of.entry((at[a].min(at[b]), at[a].max(at[b]))).or_insert((0, [pos[a], pos[b]])).0 += 1;
                }
            }
        }
        of.into_values().filter(|e| e.0 == 1).map(|e| e.1).collect()
    }

    /// The open borders of what `fill` writes, all geometries of a level together, against those of the garment itself; how much of it lies on
    /// the strips of stitches; and how far the bones of two geometries' points in one place differ (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_PLANS).
    /// Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn borders_of_filled() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        for file in std::env::var("VCS_PLANS").unwrap().split(',') {
            let plan: Plan = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
            let r = ready(&game, &work, std::env::var("VCS_NAMES").ok().map(PathBuf::from), &plan).unwrap();
            let long = |b: &[[V3; 2]]| b.iter().map(|e| length(minus(e[0], e[1]))).sum::<f32>();
            let own = borders(&r.made.pos, &r.made.idx);
            println!("== {} on {}: {} triangles, {} open edges, {:.2} m", plan.source.display(), plan.replaces, r.made.idx.len() / 3, own.len(), long(&own));
            let weights = weigh(&r.made, &r.near);
            for end in FILES {
                let Some(path) = r.places.0.get(&format!("{}{end}", plan.replaces.to_lowercase())) else { continue };
                let old = Open::read(&r.reader, &game, path).unwrap();
                let (d, _) = fill(&r, &game, path, &weights).unwrap();
                let l = ge::layout(&d, old.virt).unwrap();
                for lod in 0..4 {
                    let (mut pos, mut idx, mut said, mut parts) = (Vec::new(), Vec::new(), String::new(), Vec::new());
                    let (mut area, mut most, mut reach, mut bones_of) = ([0.0f32; 2], 0.0f32, [0.0f32; 2], HashMap::<[i32; 3], (usize, BTreeMap<u32, f32>)>::new());
                    let now = Open { d: d.clone(), virt: old.virt, l: ge::layout(&d, old.virt).unwrap(), shaders: Vec::new() };
                    for (&g, model) in l.models.iter().filter(|m| m.0 == lod).flat_map(|m| m.1.geoms.iter().map(|g| (g, m.1.at))) {
                        let m = ms::read(&d, old.virt, l.buffers[g].g).unwrap();
                        let was = ms::read(&old.d, old.virt, old.l.buffers[g].g).unwrap();
                        if m.idx.len() < 6 {
                            continue;
                        }
                        said += &format!(" {}/{}t {}/{}v", m.idx.len() / 3, was.idx.len() / 3, m.pos.len(), was.pos.len());
                        let first = pos.len() as u32;
                        idx.extend(m.idx.iter().map(|i| i + first));
                        pos.extend(m.pos.iter().copied());
                        parts.push(borders(&m.pos, &m.idx));
                        if let Some(uv) = uv_set(&m, 30) {
                            for t in m.idx.chunks_exact(3) {
                                let [a, b, c] = [0, 1, 2].map(|k| m.pos[t[k] as usize]);
                                let u = t.iter().map(|&v| uv[v as usize][0]).sum::<f32>() / 3.0;
                                let on = [0.38..0.47, 0.56..0.64].iter().any(|s| s.contains(&(u - u.floor())));
                                area[on as usize] += length(cross(minus(b, a), minus(c, a)));
                            }
                        }
                        let list = now.bones(model).unwrap_or_default();
                        // how far the vertices are from the bones they follow, in the game's and here
                        let far = |m: &Mesh, list: &[u32]| {
                            let all: Vec<(f32, f32)> = (0..m.pos.len()).flat_map(|v| m.bones(v).into_iter().map(move |b| (v, b))).filter_map(|(v, (b, w))| {
                                let at = r.skel.bones[*r.skel.by_hash.get(list.get(b as usize)?)?].bind_matrix?;
                                Some((length(minus(m.pos[v], [at[12], at[13], at[14]])), w as f32))
                            }).collect();
                            all.iter().map(|a| a.0 * a.1).sum::<f32>() / all.iter().map(|a| a.1).sum::<f32>()
                        };
                        reach[0] = reach[0].max(far(&was, &old.bones(model).unwrap_or_default()));
                        reach[1] = reach[1].max(far(&m, &list));
                        for (v, p) in m.pos.iter().enumerate() {
                            let mine: BTreeMap<u32, f32> = m.bones(v).iter().map(|b| (list[b.0 as usize], b.1 as f32 / 255.0)).collect();
                            let (other, theirs) = bones_of.entry(p.map(|v| (v * 10_000.0).round() as i32)).or_insert_with(|| (g, mine.clone()));
                            if *other != g {
                                let all: HashSet<u32> = mine.keys().chain(theirs.keys()).copied().collect();
                                most = most.max(all.iter().map(|b| (mine.get(b).unwrap_or(&0.0) - theirs.get(b).unwrap_or(&0.0)).abs()).sum::<f32>() / 2.0);
                            }
                        }
                    }
                    if idx.is_empty() {
                        continue;
                    }
                    let all = borders(&pos, &idx);
                    // where the pieces were cut: an edge that is open in its piece; closed when the other piece has it too
                    let cut: usize = parts.iter().map(Vec::len).sum::<usize>() - all.len();
                    println!("  {end:3} lod {lod}: {} geometries,{said}; {} open edges, {:.2} m; {} edges of pieces close on each other; {:.1} % on strips of stitches; bones differ by {:.3} at most, and are {:.2} m away in the worst geometry ({:.2} in the game's)", parts.len(), all.len(), long(&all), cut, 100.0 * area[1] / (area[0] + area[1]), most, reach[1], reach[0]);
                }
            }
        }
    }

    /// Where the game's clothes lie in the UVs of their stitches: for each u, how much of the plain cloth and how much of the seams, along
    /// which v runs (VCS_GAME, VCS_WORK, VCS_NAMES, VCS_STEP). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn stitches_of_the_games() {
        let (game, work) = (PathBuf::from(std::env::var("VCS_GAME").unwrap()), PathBuf::from(std::env::var("VCS_WORK").unwrap()));
        let step = std::env::var("VCS_STEP").map_or(9, |v| v.parse().unwrap());
        let reader = toc::Reader::new(&game, std::env::var("VCS_NAMES").ok().map(PathBuf::from)).unwrap();
        let all = places(&reader, &game, &work).unwrap();
        for end in FILES {
            let some: Vec<&String> = all.0.keys().filter(|n| (n.contains("_mr1_") || n.contains("_fr1_")) && n.split_once('+').map_or("", |n| n.1) == end.trim_start_matches('+')).step_by(step).collect();
            // for a hundredth of u: the area of plain cloth, and of seams
            let sums: Vec<[[f64; 2]; 100]> = some.par_iter().filter_map(|n| {
                let o = Open::read(&reader, &game, &all.0[*n]).ok()?;
                let mut sum = [[0.0; 2]; 100];
                for (&g, _) in o.l.models.iter().flat_map(|(_, m)| m.geoms.iter().zip(&m.shaders)).filter(|(g, s)| o.by_vertex(**s) && o.numbered(**g)) {
                    let mesh = ms::read(&o.d, o.virt, o.l.buffers[g].g).ok()?;
                    let Some(uv) = uv_set(&mesh, STITCHES) else { continue };
                    for t in mesh.idx.chunks_exact(3) {
                        let [a, b, c] = [0, 1, 2].map(|k| mesh.pos[t[k] as usize]);
                        let (e, f) = (minus(b, a), minus(c, a));
                        let (ee, ff, ef) = (dot(e, e), dot(f, f), dot(e, f));
                        let det = ee * ff - ef * ef;
                        if det < 1e-14 {
                            continue;
                        }
                        // how fast a coordinate changes over the cloth, a metre
                        let runs = |k: usize| {
                            let (x, y) = (uv[t[1] as usize][k] - uv[t[0] as usize][k], uv[t[2] as usize][k] - uv[t[0] as usize][k]);
                            let (p, q) = ((x * ff - y * ef) / det, (y * ee - x * ef) / det);
                            (p * p * ee + 2.0 * p * q * ef + q * q * ff).max(0.0).sqrt()
                        };
                        let kind = if runs(1) > 12.0 { 1 } else if runs(1) <= 3.0 && runs(0) < 0.3 { 0 } else { continue };
                        let u = (0..3).map(|k| uv[t[k] as usize][0]).sum::<f32>() / 3.0;
                        sum[((u - u.floor()) * 100.0) as usize % 100][kind] += det.sqrt() as f64 / 2.0;
                    }
                }
                Some(sum)
            }).collect();
            let total: [f64; 2] = [0, 1].map(|k| sums.iter().flatten().map(|s| s[k]).sum());
            println!("== {} files{end}: plain {:.2} m2, seams {:.2} m2", sums.len(), total[0], total[1]);
            let of = |u: usize, k: usize| 100.0 * sums.iter().map(|s| s[u][k]).sum::<f64>() / total[k];
            (0..100).filter(|&u| of(u, 0) > 0.3 || of(u, 1) > 0.3).for_each(|u| println!("  u {:.2}: {:5.2} % of the plain cloth, {:5.2} % of the seams", u as f32 / 100.0, of(u, 0), of(u, 1)));
            let near = |k: usize| (26..37).map(|u| of(u, k)).sum::<f64>();
            println!("  0.26 to 0.37: {:.1} % of the plain cloth, {:.1} % of the seams", near(0), near(1));
        }
    }
}
