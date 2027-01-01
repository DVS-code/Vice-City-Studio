//! Movement from outside the game, for the Animation Editor: the skeleton and one animation of a glTF (.glb, .gltf)
//! or binary FBX file, and the same movement on the game's skeleton.
//!
//! An FBX file is a tree of records (`{end, property count, property bytes, name}`, 32-bit before version 7500 and
//! 64-bit since). Read here: `Objects/Model` (a bone and its rest), `AnimationStack`, `AnimationLayer`,
//! `AnimationCurveNode` and `AnimationCurve` (keys in 1/46186158000 s), tied together by `Connections`.
//!
//! Skeletons differ in their bones' axes, their rest pose and their size, so a movement is taken over as each bone's
//! turn away from the rest pose, in the world: `turn · A · rest of the game's bone`, where A is what takes the game's
//! rest pose to the file's (arms down against arms out). The hips' way goes on the game's root, in the measure of
//! the two's leg lengths.

use crate::anim::{about_z, qinv, qmul, qnorm, rotate, sample_keys, zup3, zupq, Keys, NodeAnim};
use anyhow::{bail, ensure, Context, Result};
use sixng_core::meta7a::joaat;
use sixng_core::pedskel::PedSkeleton;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;
use std::path::Path;

type V3 = [f32; 3];
type Q = [f32; 4];
const STILL: Q = [0.0, 0.0, 0.0, 1.0];

/// A node of the file, in the game's axes (Z up): its rest and what the animation does to it.
pub struct Node {
    pub name: String,
    pub parent: Option<usize>,
    pub t: V3,
    pub r: Q,
    pub s: V3,
    pub tk: Option<Keys>,
    pub rk: Option<Keys>,
}

pub struct Motion {
    pub nodes: Vec<Node>,
    /// The file's animations: name and seconds.
    pub animations: Vec<(String, f32)>,
    /// The one read.
    pub name: String,
    pub seconds: f32,
    pub fbx: bool,
}

/// An animation longer than this is a damaged file (a flipped bit in an FBX time makes years).
const LONGEST: f32 = 600.0;

fn short_enough(name: &str, seconds: f32) -> Result<()> {
    ensure!(seconds <= LONGEST, "{name:?} is {seconds:.0} s long; more than {LONGEST:.0} s isn't taken");
    Ok(())
}

/// The file's skeleton with its animation by name or number (the first when not given).
pub fn read(file: &Path, animation: Option<&str>) -> Result<Motion> {
    let ext = file.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let m = match ext.as_str() {
        "glb" | "gltf" => read_gltf(file, animation)?,
        "fbx" => read_fbx(&std::fs::read(file).with_context(|| format!("reading {}", file.display()))?, animation)?,
        _ => bail!("a .{ext} file isn't read: export the animation as .glb or .fbx"),
    };
    ensure!(m.seconds > 1e-3, "{:?} is one pose, not an animation", m.name);
    Ok(m)
}

fn chosen(names: &[(String, f32)], want: Option<&str>) -> Result<usize> {
    ensure!(!names.is_empty(), "the file has no animation");
    let Some(want) = want else { return Ok(0) };
    if let Some(i) = names.iter().position(|n| n.0.eq_ignore_ascii_case(want)) {
        return Ok(i);
    }
    want.parse::<usize>().ok().filter(|&i| i < names.len()).with_context(|| format!("it has no animation {want:?}"))
}

/// The times to take a movement at: its own keys when they are evenly spaced (15 to 60 a second), else 30 a second.
fn grid(mut times: Vec<f32>, seconds: f32) -> Vec<f32> {
    times.extend([0.0, seconds]);
    times.sort_by(f32::total_cmp);
    times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
    let gap = times.windows(2).map(|w| w[1] - w[0]).fold(f32::MAX, f32::min);
    let n = (seconds / gap).round();
    let on_a_step = |t: &f32| {
        let k = t / seconds * n;
        (k - k.round()).abs() < 0.02
    };
    let even = n >= seconds * 14.5 && n <= seconds * 60.5 && times.iter().all(on_a_step);
    let n = if even { n as usize } else { (seconds * 30.0).ceil().max(1.0) as usize };
    (0..=n).map(|i| seconds * i as f32 / n as f32).collect()
}

// ---- glTF --------------------------------------------------------------------------------------------------------

fn read_gltf(file: &Path, animation: Option<&str>) -> Result<Motion> {
    use gltf::animation::util::ReadOutputs;
    // the buffers only: pictures the file names aren't needed (and needn't be beside it)
    let g = crate::gltf_files::open(file).with_context(|| format!("reading {}", file.display()))?;
    let buffers = gltf::import_buffers(&g.document, file.parent(), g.blob.clone()).with_context(|| format!("reading the data of {}", file.display()))?;
    let doc = g.document;
    let anims: Vec<gltf::Animation> = doc.animations().collect();
    // first and last key
    let span = |a: &gltf::Animation| {
        let mut out = (f32::MAX, 0f32);
        for c in a.channels() {
            if let Some(times) = c.reader(|b| Some(&buffers[b.index()])).read_inputs() {
                for t in times {
                    out = (out.0.min(t), out.1.max(t));
                }
            }
        }
        out
    };
    let spans: Vec<(f32, f32)> = anims.iter().map(span).collect();
    let animations: Vec<(String, f32)> = anims.iter().zip(&spans).map(|(a, s)| (a.name().map_or_else(|| format!("Animation {}", a.index() + 1), str::to_string), (s.1 - s.0).max(0.0))).collect();
    let at = chosen(&animations, animation)?;
    let (start, seconds) = (spans[at].0, animations[at].1);
    short_enough(&animations[at].0, seconds)?;
    let mut nodes: Vec<Node> = doc
        .nodes()
        .map(|n| {
            let (t, r, s) = n.transform().decomposed();
            Node { name: n.name().unwrap_or("").to_string(), parent: None, t: zup3(t), r: zupq(r), s: [s[0], s[2], s[1]], tk: None, rk: None }
        })
        .collect();
    for n in doc.nodes() {
        for c in n.children() {
            nodes[c.index()].parent = Some(n.index());
        }
    }
    for ch in anims[at].channels() {
        let reader = ch.reader(|b| Some(&buffers[b.index()]));
        let Some(times) = reader.read_inputs().map(|i| i.map(|t| t - start).collect::<Vec<f32>>()) else { continue };
        let Some(out) = reader.read_outputs() else { continue };
        let how = ch.sampler().interpolation();
        let node = &mut nodes[ch.target().node().index()];
        match out {
            ReadOutputs::Translations(v) => {
                node.tk = straight(times, v.map(|x| [x[0], x[1], x[2], 0.0]).collect(), how, false).map(|(t, v)| (t, v.into_iter().map(|x| { let z = zup3([x[0], x[1], x[2]]); [z[0], z[1], z[2], 0.0] }).collect()));
            }
            ReadOutputs::Rotations(v) => node.rk = straight(times, v.into_f32().collect(), how, true).map(|(t, v)| (t, v.into_iter().map(zupq).collect())),
            _ => {}
        }
    }
    Ok(Motion { nodes, name: animations[at].0.clone(), animations, seconds, fbx: false })
}

/// glTF keys with straight lines between them: steps get a second key, curves are taken 60 times a second.
fn straight(times: Vec<f32>, v: Vec<Q>, how: gltf::animation::Interpolation, quat: bool) -> Option<Keys> {
    use gltf::animation::Interpolation;
    let n = times.len();
    if n == 0 || v.len() < if how == Interpolation::CubicSpline { 3 * n } else { n } {
        return None;
    }
    let (mut tt, mut vv) = (Vec::new(), Vec::new());
    match how {
        Interpolation::Linear => return Some((times, v)),
        Interpolation::Step => {
            for i in 0..n {
                if i > 0 {
                    tt.push((times[i] - 1e-4).max(times[i - 1]));
                    vv.push(v[i - 1]);
                }
                tt.push(times[i]);
                vv.push(v[i]);
            }
        }
        Interpolation::CubicSpline => {
            for i in 0..n {
                tt.push(times[i]);
                vv.push(v[3 * i + 1]);
                let Some(&next) = times.get(i + 1) else { break };
                let d = next - times[i];
                let steps = (d * 60.0).ceil() as usize;
                for k in 1..steps {
                    let x = k as f32 / steps as f32;
                    tt.push(times[i] + d * x);
                    vv.push(std::array::from_fn(|c| hermite(v[3 * i + 1][c], v[3 * i + 2][c] * d, v[3 * i + 4][c], v[3 * i + 3][c] * d, x)));
                }
            }
        }
    }
    Some((tt, vv.into_iter().map(|x| if quat { qnorm(x) } else { x }).collect()))
}

/// From `a` (leaving with `m`) to `b` (arriving with `n`).
fn hermite(a: f32, m: f32, b: f32, n: f32, x: f32) -> f32 {
    let (x2, x3) = (x * x, x * x * x);
    a * (2.0 * x3 - 3.0 * x2 + 1.0) + m * (x3 - 2.0 * x2 + x) + b * (3.0 * x2 - 2.0 * x3) + n * (x3 - x2)
}

// ---- FBX ---------------------------------------------------------------------------------------------------------

pub(crate) enum Prop {
    Int(i64),
    Num(f64),
    Text(String),
    Ints(Vec<i64>),
    Nums(Vec<f64>),
    Other,
}

impl Prop {
    pub(crate) fn int(&self) -> Option<i64> {
        match self {
            Prop::Int(v) => Some(*v),
            _ => None,
        }
    }
    fn num(&self) -> Option<f64> {
        match self {
            Prop::Int(v) => Some(*v as f64),
            Prop::Num(v) => Some(*v),
            _ => None,
        }
    }
    pub(crate) fn text(&self) -> &str {
        match self {
            Prop::Text(s) => s,
            _ => "",
        }
    }
}

pub(crate) struct Record {
    pub(crate) name: String,
    pub(crate) props: Vec<Prop>,
    pub(crate) children: Vec<Record>,
}

impl Record {
    pub(crate) fn id(&self) -> i64 {
        self.props.first().and_then(Prop::int).unwrap_or(0)
    }
    pub(crate) fn child(&self, name: &str) -> Option<&Record> {
        self.children.iter().find(|c| c.name == name)
    }
    /// A value of its `Properties70`.
    fn setting(&self, name: &str) -> Option<Vec<f64>> {
        let p = self.child("Properties70")?.children.iter().find(|p| p.props.first().is_some_and(|x| x.text() == name))?;
        Some(p.props.iter().skip(4).filter_map(Prop::num).collect())
    }
    fn number(&self, name: &str) -> Option<f64> {
        self.setting(name)?.first().copied()
    }
    fn vector(&self, name: &str, or: [f64; 3]) -> [f64; 3] {
        self.setting(name).filter(|v| v.len() >= 3).map_or(or, |v| [v[0], v[1], v[2]])
    }
    /// `Name\0\x01Class` without the class.
    pub(crate) fn label(&self) -> String {
        self.props.get(1).map_or("", Prop::text).split('\0').next().unwrap_or("").to_string()
    }
    /// Its first value as an array of numbers.
    pub(crate) fn numbers(&self) -> Option<&[f64]> {
        match self.props.first() {
            Some(Prop::Nums(v)) => Some(v),
            _ => None,
        }
    }
    /// Its first value as an array of whole numbers.
    pub(crate) fn whole(&self) -> Option<&[i64]> {
        match self.props.first() {
            Some(Prop::Ints(v)) => Some(v),
            _ => None,
        }
    }
}

struct Bytes<'a> {
    b: &'a [u8],
    at: usize,
    wide: bool,
    /// whether shapes are read too
    shapes: bool,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).context("the FBX file ends too early")?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u32(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
    fn size(&mut self) -> Result<usize> {
        if self.wide {
            Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()) as usize)
        } else {
            self.u32()
        }
    }
    fn array(&mut self, each: usize) -> Result<Vec<u8>> {
        let (n, packed, len) = (self.u32()?, self.u32()?, self.u32()?);
        let want = n.checked_mul(each).filter(|&w| w < 1 << 30).context("an FBX array is too long")?;
        if packed == 0 {
            return Ok(self.take(want)?.to_vec());
        }
        let mut out = Vec::new();
        flate2::read::ZlibDecoder::new(self.take(len)?).take(want as u64).read_to_end(&mut out).context("an FBX array doesn't unpack")?;
        ensure!(out.len() == want, "an FBX array is too short");
        Ok(out)
    }
    /// The record here, None at a list's end. Pictures are stepped over, and shapes or what isn't needed of them.
    fn record(&mut self, depth: usize) -> Result<Option<Record>> {
        ensure!(depth < 64, "the FBX file is nested too deep");
        let (end, count, _) = (self.size()?, self.size()?, self.size()?);
        let len = self.take(1)?[0] as usize;
        let name = String::from_utf8_lossy(self.take(len)?).into_owned();
        if end == 0 {
            return Ok(None);
        }
        ensure!(end >= self.at && end <= self.b.len(), "a record of the FBX file has a bad length");
        let mut r = Record { name, props: Vec::new(), children: Vec::new() };
        let skip = match r.name.as_str() {
            "Video" | "Texture" | "Material" => true,
            "Geometry" | "Deformer" => !self.shapes,
            "LayerElementBinormal" | "LayerElementTangent" | "LayerElementColor" | "LayerElementUV" | "Edges" | "Pose" => self.shapes,
            _ => false,
        };
        if !skip {
            for _ in 0..count {
                r.props.push(self.prop()?);
            }
            while self.at < end {
                match self.record(depth + 1)? {
                    Some(c) => r.children.push(c),
                    None => break,
                }
            }
        }
        self.at = end;
        Ok(Some(r))
    }
    fn prop(&mut self) -> Result<Prop> {
        fn each<const N: usize, T>(b: Vec<u8>, f: impl Fn([u8; N]) -> T) -> Vec<T> {
            b.chunks_exact(N).map(|c| f(c.try_into().unwrap())).collect()
        }
        Ok(match self.take(1)?[0] {
            b'Y' => Prop::Int(i16::from_le_bytes(self.take(2)?.try_into().unwrap()) as i64),
            b'C' | b'B' => Prop::Int(self.take(1)?[0] as i64),
            b'I' => Prop::Int(i32::from_le_bytes(self.take(4)?.try_into().unwrap()) as i64),
            b'L' => Prop::Int(i64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            b'F' => Prop::Num(f32::from_le_bytes(self.take(4)?.try_into().unwrap()) as f64),
            b'D' => Prop::Num(f64::from_le_bytes(self.take(8)?.try_into().unwrap())),
            b'S' => {
                let n = self.u32()?;
                Prop::Text(String::from_utf8_lossy(self.take(n)?).into_owned())
            }
            b'R' => {
                let n = self.u32()?;
                self.take(n)?;
                Prop::Other
            }
            b'i' => Prop::Ints(each(self.array(4)?, |b| i32::from_le_bytes(b) as i64)),
            b'l' => Prop::Ints(each(self.array(8)?, i64::from_le_bytes)),
            b'f' => Prop::Nums(each(self.array(4)?, |b| f32::from_le_bytes(b) as f64)),
            b'd' => Prop::Nums(each(self.array(8)?, f64::from_le_bytes)),
            b'b' | b'c' => {
                self.array(1)?;
                Prop::Other
            }
            c => bail!("the FBX file has a property of kind {c}, which isn't known"),
        })
    }
}

const TICKS: f64 = 46_186_158_000.0;

/// One number over time.
struct Curve {
    times: Vec<f64>,
    values: Vec<f64>,
    /// a key: what comes after it (2: it holds, 4: a line, 8: a curve) and the curve's slopes
    after: Vec<(i64, f64, f64)>,
}

impl Curve {
    fn of(r: &Record) -> Option<Curve> {
        let ints = |n: &str| match r.child(n)?.props.first()? {
            Prop::Ints(v) => Some(v.clone()),
            _ => None,
        };
        let nums = |n: &str| match r.child(n)?.props.first()? {
            Prop::Nums(v) => Some(v.clone()),
            _ => None,
        };
        let times: Vec<f64> = ints("KeyTime")?.into_iter().map(|t| t as f64 / TICKS).collect();
        let values = nums("KeyValueFloat")?;
        if times.is_empty() || times.len() != values.len() {
            return None;
        }
        let (flags, data, counts) = (ints("KeyAttrFlags").unwrap_or_default(), nums("KeyAttrDataFloat").unwrap_or_default(), ints("KeyAttrRefCount").unwrap_or_default());
        let mut after = Vec::with_capacity(times.len());
        for (i, (&f, &n)) in flags.iter().zip(&counts).enumerate() {
            let slope = |k: usize| data.get(4 * i + k).copied().filter(|v| v.is_finite()).unwrap_or(0.0);
            let room = times.len() - after.len();
            after.extend(vec![(f & 0xe, slope(0), slope(1)); (n.max(0) as usize).min(room)]);
        }
        after.resize(times.len(), (4, 0.0, 0.0));
        Some(Curve { times, values, after })
    }
    fn at(&self, t: f64) -> f64 {
        let i = self.times.partition_point(|&x| x <= t + 1e-9);
        if i == 0 {
            return self.values[0];
        }
        if i >= self.times.len() {
            return self.values[self.values.len() - 1];
        }
        let (a, b, d) = (self.values[i - 1], self.values[i], self.times[i] - self.times[i - 1]);
        let x = ((t - self.times[i - 1]) / d.max(1e-12)).clamp(0.0, 1.0);
        match self.after[i - 1] {
            (2, ..) => a,
            (8, leave, arrive) => hermite(a as f32, (leave * d) as f32, b as f32, (arrive * d) as f32, x as f32) as f64,
            _ => a + (b - a) * x,
        }
    }
}

/// Turns about X, Y and Z in degrees, one after another in FBX's `order`.
fn euler(v: [f64; 3], order: i64) -> Q {
    let q = |axis: usize| {
        let h = (v[axis].to_radians() / 2.0) as f32;
        let mut q = [0.0, 0.0, 0.0, h.cos()];
        q[axis] = h.sin();
        q
    };
    let [a, b, c] = match order {
        1 => [0, 2, 1],
        2 => [1, 2, 0],
        3 => [1, 0, 2],
        4 => [2, 0, 1],
        5 => [2, 1, 0],
        _ => [0, 1, 2],
    };
    qnorm(qmul(q(c), qmul(q(b), q(a))))
}

const AXES: [&str; 3] = ["d|X", "d|Y", "d|Z"];

/// The records of a binary `.fbx`; with its shapes and what they hang on, if asked.
pub(crate) fn records(b: &[u8], shapes: bool) -> Result<Vec<Record>> {
    if !b.starts_with(b"Kaydara FBX Binary  \0") {
        bail!("this .fbx is the text kind (or isn't one): save it as binary FBX, or as .glb");
    }
    ensure!(b.len() > 27, "the FBX file ends too early");
    let version = u32::from_le_bytes(b[23..27].try_into().unwrap());
    let mut from = Bytes { b, at: 27, wide: version >= 7500, shapes };
    let mut top = Vec::new();
    while from.at < b.len() {
        match from.record(0)? {
            Some(r) => top.push(r),
            None => break,
        }
    }
    Ok(top)
}

fn read_fbx(b: &[u8], animation: Option<&str>) -> Result<Motion> {
    let top = records(b, false)?;
    let part = |n: &str| top.iter().find(|r| r.name == n);
    let objects = part("Objects").context("the FBX file has no objects")?;
    let kind = |n: &'static str| objects.children.iter().filter(move |r| r.name == n);
    let z_up = part("GlobalSettings").and_then(|g| g.number("UpAxis")) == Some(2.0);

    // who hangs on whom: child -> (parent, the parent's property)
    let mut above: HashMap<i64, Vec<(i64, &str)>> = HashMap::new();
    for c in part("Connections").into_iter().flat_map(|c| &c.children) {
        if let (Some(a), Some(b)) = (c.props.get(1).and_then(Prop::int), c.props.get(2).and_then(Prop::int)) {
            above.entry(a).or_default().push((b, c.props.get(3).map_or("", Prop::text)));
        }
    }
    let parents = |of: i64| above.get(&of).into_iter().flatten().copied();

    let models: Vec<&Record> = kind("Model").collect();
    let index: HashMap<i64, usize> = models.iter().enumerate().map(|(i, m)| (m.id(), i)).collect();
    let stacks: Vec<&Record> = kind("AnimationStack").collect();
    let layers: HashMap<i64, i64> = kind("AnimationLayer").filter_map(|l| Some((l.id(), parents(l.id()).find(|t| stacks.iter().any(|s| s.id() == t.0))?.0))).collect();
    let curves: HashMap<i64, Curve> = kind("AnimationCurve").filter_map(|r| Some((r.id(), Curve::of(r)?))).collect();
    // curve node -> its curves by axis
    let mut axes: HashMap<i64, [Option<&Curve>; 3]> = HashMap::new();
    for (&c, curve) in &curves {
        for (node, what) in parents(c) {
            if let Some(k) = AXES.iter().position(|n| *n == what) {
                axes.entry(node).or_default()[k] = Some(curve);
            }
        }
    }
    // stack -> (model, property) -> curve node; the first layer's where several move the same
    let mut moved: HashMap<i64, BTreeMap<(usize, &str), &Record>> = HashMap::new();
    for n in kind("AnimationCurveNode") {
        let Some(stack) = parents(n.id()).find_map(|t| layers.get(&t.0)) else { continue };
        for (model, what) in parents(n.id()) {
            if let (Some(&m), true) = (index.get(&model), what == "Lcl Translation" || what == "Lcl Rotation") {
                moved.entry(*stack).or_default().entry((m, what)).or_insert(n);
            }
        }
    }
    let keyed = |stack: i64| moved.get(&stack).into_iter().flat_map(|m| m.values()).filter_map(|n| axes.get(&n.id())).flatten().flatten();
    let span = |stack: i64| keyed(stack).fold((f64::MAX, f64::MIN), |(lo, hi), c| (lo.min(c.times[0]), hi.max(c.times[c.times.len() - 1])));
    let stacks: Vec<(&Record, f64, f64)> = stacks.into_iter().map(|s| (s, span(s.id()))).filter(|(_, (a, b))| b >= a).map(|(s, (a, b))| (s, a, b)).collect();
    let animations: Vec<(String, f32)> = stacks.iter().map(|(s, a, b)| (s.label(), (b - a) as f32)).collect();
    let at = chosen(&animations, animation)?;
    let (stack, start, seconds) = (stacks[at].0.id(), stacks[at].1, animations[at].1);
    if seconds <= 1e-3 {
        return Ok(Motion { nodes: Vec::new(), name: animations[at].0.clone(), animations, seconds, fbx: true });
    }
    short_enough(&animations[at].0, seconds)?;
    let times = grid(keyed(stack).flat_map(|c| c.times.iter().map(|t| (t - start) as f32)).collect(), seconds);
    let moved = &moved[&stack];

    let turn3 = |v: V3| if z_up { v } else { zup3(v) };
    let turnq = |q: Q| if z_up { q } else { zupq(q) };
    let mut nodes = Vec::new();
    for (i, m) in models.iter().enumerate() {
        let order = m.number("RotationOrder").unwrap_or(0.0) as i64;
        let (before, after) = (euler(m.vector("PreRotation", [0.0; 3]), 0), qinv(euler(m.vector("PostRotation", [0.0; 3]), 0)));
        let (offset, pivot) = (m.vector("RotationOffset", [0.0; 3]), m.vector("RotationPivot", [0.0; 3]).map(|v| v as f32));
        let local = |t: [f64; 3], r: [f64; 3]| -> (V3, Q) {
            let q = qnorm(qmul(before, qmul(euler(r, order), after)));
            let p = rotate(q, pivot);
            (turn3(std::array::from_fn(|k| (t[k] + offset[k]) as f32 + pivot[k] - p[k])), turnq(q))
        };
        let (rest_t, rest_r) = (m.vector("Lcl Translation", [0.0; 3]), m.vector("Lcl Rotation", [0.0; 3]));
        let s = m.vector("Lcl Scaling", [1.0; 3]).map(|v| v as f32);
        let (t, r) = local(rest_t, rest_r);
        let mut node = Node { name: m.label(), parent: parents(m.id()).find_map(|t| index.get(&t.0).copied()), t, r, s: if z_up { s } else { [s[0], s[2], s[1]] }, tk: None, rk: None };
        let (mt, mr) = (moved.get(&(i, "Lcl Translation")), moved.get(&(i, "Lcl Rotation")));
        if mt.is_some() || mr.is_some() {
            let value = |n: Option<&&Record>, rest: [f64; 3], t: f64| -> [f64; 3] {
                let Some(n) = n else { return rest };
                let c = axes.get(&n.id());
                std::array::from_fn(|k| match c.and_then(|c| c[k]) {
                    Some(c) => c.at(t),
                    None => n.number(AXES[k]).unwrap_or(rest[k]),
                })
            };
            let (mut tv, mut rv) = (Vec::new(), Vec::new());
            for &x in &times {
                let u = start + x as f64;
                let (t, r) = local(value(mt, rest_t, u), value(mr, rest_r, u));
                tv.push([t[0], t[1], t[2], 0.0]);
                rv.push(r);
            }
            node.tk = Some((times.clone(), tv));
            node.rk = Some((times.clone(), rv));
        }
        nodes.push(node);
    }
    Ok(Motion { nodes, name: animations[at].0.clone(), animations, seconds, fbx: true })
}

// ---- on the game's skeleton --------------------------------------------------------------------------------------

/// Where every bone is and how it is turned, parents first.
fn world(n: usize, parent: impl Fn(usize) -> Option<usize>, order: &[usize], local: impl Fn(usize) -> (V3, Q, V3)) -> (Vec<V3>, Vec<Q>) {
    let (mut p, mut q, mut s) = (vec![[0.0; 3]; n], vec![STILL; n], vec![[1.0f32; 3]; n]);
    for &i in order {
        let (lt, lr, ls) = local(i);
        match parent(i) {
            Some(a) => {
                let m = rotate(q[a], std::array::from_fn(|k| lt[k] * s[a][k]));
                p[i] = std::array::from_fn(|k| p[a][k] + m[k]);
                q[i] = qnorm(qmul(q[a], lr));
                s[i] = std::array::from_fn(|k| s[a][k] * ls[k]);
            }
            None => (p[i], q[i], s[i]) = (lt, lr, ls),
        }
    }
    (p, q)
}

fn parents_first(n: usize, parent: impl Fn(usize) -> Option<usize>) -> Result<Vec<usize>> {
    let mut depth = vec![0usize; n];
    for (i, d) in depth.iter_mut().enumerate() {
        let mut at = i;
        while let Some(a) = parent(at) {
            *d += 1;
            ensure!(*d <= n && a < n, "the skeleton's bones hang on each other in a ring");
            at = a;
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| depth[i]);
    Ok(order)
}

fn minus(a: V3, b: V3) -> V3 {
    std::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: V3, b: V3) -> f32 {
    (0..3).map(|k| a[k] * b[k]).sum()
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn length(a: V3) -> f32 {
    dot(a, a).sqrt()
}
fn unit(a: V3) -> Option<V3> {
    let l = length(a);
    (l > 1e-6).then(|| a.map(|v| v / l))
}

/// The shortest turn from direction `a` to `b`.
fn turn_to(a: V3, b: V3) -> Q {
    let (Some(a), Some(b)) = (unit(a), unit(b)) else { return STILL };
    let d = dot(a, b);
    if d < -0.9999 {
        let side = unit(cross(a, if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] })).unwrap();
        return [side[0], side[1], side[2], 0.0];
    }
    let c = cross(a, b);
    qnorm([c[0], c[1], c[2], 1.0 + d])
}

/// The turn that takes `a` to `b` and, about that, `a2` as near to `b2` as it goes.
fn turn_both(a: V3, a2: V3, b: V3, b2: V3) -> Q {
    let first = turn_to(a, b);
    let Some(axis) = unit(b) else { return first };
    let flat = |v: V3| {
        let d = dot(v, axis);
        unit(minus(v, axis.map(|x| x * d)))
    };
    let (Some(x), Some(y)) = (flat(rotate(first, a2)), flat(b2)) else { return first };
    let h = dot(cross(x, y), axis).atan2(dot(x, y)) / 2.0;
    qnorm(qmul([axis[0] * h.sin(), axis[1] * h.sin(), axis[2] * h.sin(), h.cos()], first))
}

/// Whether the file's bones are the game's, axes and all: its movement can be taken as it is.
pub fn is_the_games(m: &Motion, skel: &PedSkeleton) -> bool {
    let (mut same, mut other) = (0, 0);
    for n in &m.nodes {
        let Some(&i) = skel.by_hash.get(&joaat(&n.name)).filter(|_| n.name.starts_with("SKEL_")) else { continue };
        let d = qnorm(skel.bones[i].rotation).iter().zip(&qnorm(n.r)).map(|(a, b)| a * b).sum::<f32>().abs();
        // within 10 degrees: bodies differ a little
        if d > 0.9962 {
            same += 1;
        } else {
            other += 1;
        }
    }
    !m.fbx && same >= 10 && same > 4 * other
}

const NEEDED: [&str; 13] = [
    "SKEL_Pelvis", "SKEL_L_Thigh", "SKEL_L_Calf", "SKEL_L_Foot", "SKEL_R_Thigh", "SKEL_R_Calf", "SKEL_R_Foot", "SKEL_L_UpperArm", "SKEL_L_Forearm", "SKEL_L_Hand", "SKEL_R_UpperArm", "SKEL_R_Forearm", "SKEL_R_Hand",
];

/// The file's movement on the game's skeleton, by joaat(bone). `names` says which of the game's bones each of the
/// file's is (bones that already have the game's names need not be in it).
pub fn retarget(m: &Motion, names: &HashMap<String, String>, skel: &PedSkeleton) -> Result<HashMap<u32, NodeAnim>> {
    let count = skel.bones.len();
    let up = |i: usize| skel.bones[i].parent.map(usize::from);
    let order = parents_first(count, up)?;
    let (gp, gq) = world(count, up, &order, |i| (skel.bones[i].translation, qnorm(skel.bones[i].rotation), [1.0; 3]));
    let sup = |i: usize| m.nodes[i].parent;
    let sorder = parents_first(m.nodes.len(), sup)?;

    // the game's bone -> the file's, the one nearest the root when two say the same
    let mut source: HashMap<usize, usize> = HashMap::new();
    for &n in &sorder {
        let name = &m.nodes[n].name;
        let bone = names.get(name).map_or(name.as_str(), String::as_str);
        if let Some(&g) = skel.by_hash.get(&joaat(bone)).filter(|_| bone.starts_with("SKEL_")) {
            source.entry(g).or_insert(n);
        }
    }
    let bone = |n: &str| skel.by_hash.get(&joaat(n)).copied();
    let of = |n: &str| {
        let g = bone(n)?;
        Some((g, *source.get(&g)?))
    };
    let missing: Vec<&str> = NEEDED.into_iter().filter(|n| of(n).is_none()).collect();
    ensure!(missing.is_empty(), "no bone of the file was recognised for {}", missing.join(", "));
    let (hips, ships) = of("SKEL_Pelvis").unwrap();
    let root = bone("SKEL_ROOT").context("the game's skeleton has no root")?;

    // the file's rest pose, turned to face the way the game's people do
    let (sp, sq) = world(m.nodes.len(), sup, &sorder, |i| (m.nodes[i].t, m.nodes[i].r, m.nodes[i].s));
    let side = |l: V3, r: V3| {
        let d = minus(l, r);
        d[1].atan2(d[0])
    };
    let ((gl, sl), (gr, sr)) = (of("SKEL_L_Thigh").unwrap(), of("SKEL_R_Thigh").unwrap());
    let facing = about_z(side(gp[gl], gp[gr]) - side(sp[sl], sp[sr]));
    let sp: Vec<V3> = sp.into_iter().map(|p| rotate(facing, p)).collect();
    let sq: Vec<Q> = sq.into_iter().map(|q| qmul(facing, q)).collect();

    // the game's rest pose taken to the file's, down the arms, legs and fingers
    let mut pose = vec![STILL; count];
    for s in ["L", "R"] {
        let name = |n: &str| format!("SKEL_{s}_{n}");
        // bone `b`, which points at `to`, after its parent was turned
        let turned = |pose: &[Q], b: &str, to: &str, parent: &str| -> Option<(usize, Q)> {
            let (g, f) = of(&name(b))?;
            let before = of(&name(parent)).map_or(STILL, |p| pose[p.0]);
            Some((g, of(&name(to)).map_or(before, |(g2, f2)| qnorm(qmul(turn_to(rotate(before, minus(gp[g2], gp[g])), minus(sp[f2], sp[f])), before)))))
        };
        for (b, to, parent) in [("UpperArm", "Forearm", "-"), ("Forearm", "Hand", "UpperArm"), ("Thigh", "Calf", "-"), ("Calf", "Foot", "Thigh")] {
            if let Some((g, q)) = turned(&pose, b, to, parent) {
                pose[g] = q;
            }
        }
        if let Some((g, f)) = of(&name("Hand")) {
            let before = of(&name("Forearm")).map_or(STILL, |p| pose[p.0]);
            // by its first finger joints: along the middle one, across from the index to the little one
            let joint = |n: usize| of(&name(&format!("Finger{n}1"))).or_else(|| of(&name(&format!("Finger{n}0"))));
            pose[g] = match (joint(2), joint(1), joint(4).or_else(|| joint(3))) {
                (Some(a), Some(b), Some(c)) => turn_both(minus(gp[a.0], gp[g]), minus(gp[c.0], gp[b.0]), minus(sp[a.1], sp[f]), minus(sp[c.1], sp[b.1])),
                (Some(a), ..) => qnorm(qmul(turn_to(rotate(before, minus(gp[a.0], gp[g])), minus(sp[a.1], sp[f])), before)),
                _ => before,
            };
        }
        for finger in 0..5 {
            for k in 0..4 {
                let above = (0..k).rev().map(|j| format!("Finger{finger}{j}")).find(|n| of(&name(n)).is_some()).unwrap_or("Hand".into());
                if let Some((g, q)) = turned(&pose, &format!("Finger{finger}{k}"), &format!("Finger{finger}{}", k + 1), &above) {
                    pose[g] = q;
                }
            }
        }
    }

    // how long its legs are against the game's
    let legs = |p: &[V3], pick: fn((usize, usize)) -> usize| -> f32 {
        let at = |n: String| p[pick(of(&n).unwrap())];
        ["L", "R"].iter().map(|s| { let knee = at(format!("SKEL_{s}_Calf")); length(minus(at(format!("SKEL_{s}_Thigh")), knee)) + length(minus(knee, at(format!("SKEL_{s}_Foot")))) }).sum()
    };
    let size = legs(&gp, |x| x.0) / legs(&sp, |x| x.1).max(1e-9);

    let used: HashSet<usize> = source.values().copied().collect();
    let times = grid(m.nodes.iter().enumerate().filter(|(i, _)| used.contains(i)).flat_map(|(_, n)| n.tk.iter().chain(&n.rk).flat_map(|k| k.0.iter().copied())).collect(), m.seconds);
    let mut way = Vec::with_capacity(times.len());
    let mut turns: HashMap<usize, Vec<Q>> = source.keys().chain([&root]).map(|&g| (g, Vec::with_capacity(times.len()))).collect();
    let above_root = up(root).map(|a| (gp[a], gq[a]));
    for &t in &times {
        let (p, q) = world(m.nodes.len(), sup, &sorder, |i| {
            let n = &m.nodes[i];
            let at = n.tk.as_ref().map_or(n.t, |k| {
                let v = sample_keys(k, t, false);
                [v[0], v[1], v[2]]
            });
            (at, n.rk.as_ref().map_or(n.r, |k| sample_keys(k, t, true)), n.s)
        });
        // each bone's turn from its rest, in the world
        let turn = |n: usize| qmul(qmul(facing, q[n]), qinv(sq[n]));
        let mut now = vec![STILL; count];
        for &g in &order {
            let parent = up(g).map_or(STILL, |a| now[a]);
            let driver = if g == root { Some(ships) } else { source.get(&g).copied() };
            let local = match driver {
                Some(n) => qnorm(qmul(qinv(parent), qmul(turn(n), qmul(pose[g], gq[g])))),
                None => qnorm(skel.bones[g].rotation),
            };
            now[g] = qnorm(qmul(parent, local));
            if driver.is_some() {
                turns.get_mut(&g).unwrap().push(local);
            }
        }
        // the hips in the game's measure; the root carries them
        let at = rotate(facing, p[ships]);
        let arm = rotate(qmul(now[root], qinv(gq[root])), minus(gp[hips], gp[root]));
        let mut r: V3 = std::array::from_fn(|k| gp[hips][k] + size * (at[k] - sp[ships][k]) - arm[k]);
        if let Some((p, q)) = above_root {
            r = rotate(qinv(q), minus(r, p));
        }
        way.push([r[0], r[1], r[2], 0.0]);
    }
    let mut out = HashMap::new();
    for (i, b) in skel.bones.iter().enumerate().filter(|(_, b)| b.name.starts_with("SKEL_")) {
        let r = turns.remove(&i).map(|v| (times.clone(), v));
        let t = (i == root).then(|| (times.clone(), std::mem::take(&mut way)));
        out.insert(joaat(&b.name), NodeAnim { rest_t: b.translation, rest_r: qnorm(b.rotation), t, r });
    }
    Ok(out)
}

/// A turn seen in a mirror that stands between left and right (RAGE's X).
pub fn flip(q: Q) -> Q {
    [q[0], -q[1], -q[2], q[3]]
}

/// The bone on the other side: `SKEL_L_Hand` and `SKEL_R_Hand`; a bone of the middle has none.
fn other_side(name: &str) -> Option<String> {
    let swap = |a: &str, b: &str| name.contains(a).then(|| name.replacen(a, b, 1));
    swap("_L_", "_R_").or_else(|| swap("_R_", "_L_")).or_else(|| Some(format!("{}_R", name.strip_suffix("_L")?))).or_else(|| Some(format!("{}_L", name.strip_suffix("_R")?)))
}

/// A movement on the game's skeleton with left and right changed: every bone turns from its rest pose, in the world, as the
/// one on the other side does in a mirror. The rest pose is the same on both sides.
pub fn mirror(nodes: &HashMap<u32, NodeAnim>, skel: &PedSkeleton, seconds: f32) -> Result<HashMap<u32, NodeAnim>> {
    let count = skel.bones.len();
    let up = |i: usize| skel.bones[i].parent.map(usize::from);
    let order = parents_first(count, up)?;
    let rest = |i: usize| (skel.bones[i].translation, qnorm(skel.bones[i].rotation), [1.0; 3]);
    let (gp, gq) = world(count, up, &order, rest);
    let hash: Vec<u32> = skel.bones.iter().map(|b| joaat(&b.name)).collect();
    let pair: Vec<usize> = (0..count).map(|i| other_side(&skel.bones[i].name).and_then(|n| skel.by_hash.get(&joaat(&n)).copied()).unwrap_or(i)).collect();
    let times = grid(nodes.values().flat_map(|n| n.t.iter().chain(&n.r).flat_map(|k| k.0.iter().copied())).filter(|&t| t <= seconds).collect(), seconds);
    let mut out: HashMap<u32, NodeAnim> = HashMap::new();
    let mut turned: Vec<Option<Vec<[f32; 4]>>> = vec![None; count];
    let mut moved: Vec<Option<Vec<[f32; 4]>>> = vec![None; count];
    for i in 0..count {
        let of = [nodes.get(&hash[i]), nodes.get(&hash[pair[i]])];
        turned[i] = of.iter().flatten().any(|n| n.r.is_some()).then(Vec::new);
        moved[i] = of.iter().flatten().any(|n| n.t.is_some()).then(Vec::new);
    }
    for &t in &times {
        let (p, q) = world(count, up, &order, |i| nodes.get(&hash[i]).map_or(rest(i), |n| { let (t, r) = n.at(t); (t, qnorm(r), [1.0; 3]) }));
        let mut nq = vec![STILL; count];
        // how far each bone is from its place at rest, in the mirror
        let place = |i: usize| -> V3 {
            let j = pair[i];
            let off = minus(p[j], gp[j]);
            [gp[i][0] - off[0], gp[i][1] + off[1], gp[i][2] + off[2]]
        };
        for &i in &order {
            let j = pair[i];
            nq[i] = qnorm(qmul(flip(qmul(q[j], qinv(gq[j]))), gq[i]));
            let parent = up(i).map_or(STILL, |a| nq[a]);
            if let Some(v) = &mut turned[i] {
                v.push(qnorm(qmul(qinv(parent), nq[i])));
            }
            if let Some(v) = &mut moved[i] {
                let at = up(i).map_or(place(i), |a| rotate(qinv(parent), minus(place(i), place(a))));
                v.push([at[0], at[1], at[2], 0.0]);
            }
        }
    }
    for i in 0..count {
        if turned[i].is_some() || moved[i].is_some() {
            let (rest_t, rest_r, _) = rest(i);
            out.insert(hash[i], NodeAnim { rest_t, rest_r, t: moved[i].take().map(|v| (times.clone(), v)), r: turned[i].take().map(|v| (times.clone(), v)) });
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use sixng_core::drawable::Bone;

    fn near(a: &[f32], b: &[f32], by: f32) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < by)
    }
    fn same_turn(a: Q, b: Q) -> bool {
        a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs() > 0.99999
    }

    #[test]
    fn keys_are_taken_as_they_are_spaced() {
        // 24 a second stays 24, uneven keys become 30, and a few far apart too
        assert_eq!(grid((0..=48).map(|i| i as f32 / 24.0).collect(), 2.0).len(), 49);
        assert_eq!(grid(vec![0.0, 0.31, 0.77, 1.0], 1.0).len(), 31);
        assert_eq!(grid(vec![0.0, 2.0], 2.0).len(), 61);
        let g = grid(vec![], 0.5);
        assert!(g[0] == 0.0 && (g[g.len() - 1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn steps_hold_and_curves_bend() {
        use gltf::animation::Interpolation;
        let q = |x: f32| [x, 0.0, 0.0, 0.0];
        let step = straight(vec![0.0, 1.0], vec![q(0.0), q(5.0)], Interpolation::Step, false).unwrap();
        assert!(sample_keys(&step, 0.9, false)[0].abs() < 1e-3 && sample_keys(&step, 1.0, false)[0] == 5.0);
        // in-tangent, value, out-tangent a key; flat tangents ease in and out
        let v = vec![q(0.0), q(0.0), q(0.0), q(0.0), q(1.0), q(0.0)];
        let curve = straight(vec![0.0, 1.0], v, Interpolation::CubicSpline, false).unwrap();
        assert!((sample_keys(&curve, 0.5, false)[0] - 0.5).abs() < 1e-3);
        assert!((sample_keys(&curve, 0.25, false)[0] - 0.15625).abs() < 1e-2);
        // too few values for a curve
        assert!(straight(vec![0.0, 1.0], vec![q(0.0); 2], Interpolation::CubicSpline, false).is_none());
    }

    #[test]
    fn turns_follow_the_order() {
        // XYZ: about X first, then Z: up goes to -Y, then to +X
        assert!(near(&rotate(euler([90.0, 0.0, 90.0], 0), [0.0, 0.0, 1.0]), &[1.0, 0.0, 0.0], 1e-5));
        // ZYX: about Z first, which leaves up alone, then X
        assert!(near(&rotate(euler([90.0, 0.0, 90.0], 5), [0.0, 0.0, 1.0]), &[0.0, -1.0, 0.0], 1e-5));
    }

    // ---- a small FBX file ----

    pub(crate) struct Rec(pub(crate) &'static str, pub(crate) Vec<Vec<u8>>, pub(crate) Vec<Rec>);

    pub(crate) fn int(v: i64) -> Vec<u8> {
        [b"L".as_slice(), &v.to_le_bytes()].concat()
    }
    fn num(v: f64) -> Vec<u8> {
        [b"D".as_slice(), &v.to_le_bytes()].concat()
    }
    pub(crate) fn text(v: &str) -> Vec<u8> {
        [b"S".as_slice(), &(v.len() as u32).to_le_bytes(), v.as_bytes()].concat()
    }
    pub(crate) fn array(kind: u8, n: usize, raw: Vec<u8>, pack: bool) -> Vec<u8> {
        let data = if pack {
            use std::io::Write;
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            z.write_all(&raw).unwrap();
            z.finish().unwrap()
        } else {
            raw
        };
        [&[kind][..], &(n as u32).to_le_bytes(), &(pack as u32).to_le_bytes(), &(data.len() as u32).to_le_bytes(), &data].concat()
    }
    fn setting(name: &'static str, v: &[f64]) -> Rec {
        Rec("P", [text(name), text(""), text(""), text("A")].into_iter().chain(v.iter().map(|&v| num(v))).collect(), vec![])
    }

    fn write(r: &Rec, at: usize, wide: bool, out: &mut Vec<u8>) {
        let size = |v: usize, out: &mut Vec<u8>| if wide { out.extend((v as u64).to_le_bytes()) } else { out.extend((v as u32).to_le_bytes()) };
        let head = if wide { 25 } else { 13 };
        let props = r.1.concat();
        let mut inner = Vec::new();
        let from = at + head + r.0.len() + props.len();
        for c in &r.2 {
            let here = from + inner.len();
            write(c, here, wide, &mut inner);
        }
        if !r.2.is_empty() {
            inner.extend(vec![0; head]);
        }
        size(from + inner.len(), out);
        size(r.1.len(), out);
        size(props.len(), out);
        out.push(r.0.len() as u8);
        out.extend(r.0.as_bytes());
        out.extend(props);
        out.extend(inner);
    }

    /// Two bones, one under the other; the first goes from 0 to 10 along X in a second, the second turns 90 degrees
    /// about Z after a turn of its own (PreRotation).
    fn sample(version: u32, pack: bool) -> Vec<u8> {
        let frames = 31i64;
        let curve = |id: i64, to: f32| {
            let times: Vec<u8> = (0..frames).flat_map(|i| (i * TICKS as i64 / 30 + 1000 * TICKS as i64).to_le_bytes()).collect();
            let values: Vec<u8> = (0..frames).flat_map(|i| (to * i as f32 / 30.0).to_le_bytes()).collect();
            let n = frames as usize;
            Rec("AnimationCurve", vec![int(id), text("\0\x01AnimCurve"), text("")], vec![
                Rec("KeyTime", vec![array(b'l', n, times, pack)], vec![]),
                Rec("KeyValueFloat", vec![array(b'f', n, values, pack)], vec![]),
                Rec("KeyAttrFlags", vec![array(b'i', 1, 4i32.to_le_bytes().to_vec(), false)], vec![]),
                Rec("KeyAttrRefCount", vec![array(b'i', 1, (frames as i32).to_le_bytes().to_vec(), false)], vec![]),
            ])
        };
        let model = |id: i64, name: &str, props: Vec<Rec>| Rec("Model", vec![int(id), text(&format!("{name}\0\x01Model")), text("LimbNode")], vec![Rec("Properties70", vec![], props)]);
        let node = |id: i64| Rec("AnimationCurveNode", vec![int(id), text("T\0\x01AnimCurveNode"), text("")], vec![Rec("Properties70", vec![], vec![setting("d|Y", &[0.0]), setting("d|Z", &[0.0]), setting("d|X", &[0.0])])]);
        let tie = |a: i64, b: i64, what: Option<&str>| Rec("C", [text(if what.is_some() { "OP" } else { "OO" }), int(a), int(b)].into_iter().chain(what.map(text)).collect(), vec![]);
        let top = [
            Rec("GlobalSettings", vec![], vec![Rec("Properties70", vec![], vec![setting("UpAxis", &[2.0])])]),
            Rec("Objects", vec![], vec![
                // its own content is never looked at
                Rec("Geometry", vec![vec![b'?'; 5]], vec![]),
                model(1, "rig:Hips", vec![setting("Lcl Translation", &[0.0, 0.0, 100.0])]),
                model(2, "rig:Spine", vec![setting("Lcl Translation", &[0.0, 0.0, 10.0]), setting("PreRotation", &[90.0, 0.0, 0.0])]),
                Rec("AnimationStack", vec![int(10), text("Take\0\x01AnimStack"), text("")], vec![]),
                Rec("AnimationLayer", vec![int(11), text("Base\0\x01AnimLayer"), text("")], vec![]),
                node(20),
                node(30),
                curve(21, 10.0),
                curve(31, 90.0),
            ]),
            Rec("Connections", vec![], vec![tie(1, 0, None), tie(2, 1, None), tie(11, 10, None), tie(20, 11, None), tie(30, 11, None), tie(20, 1, Some("Lcl Translation")), tie(30, 2, Some("Lcl Rotation")), tie(21, 20, Some("d|X")), tie(31, 30, Some("d|Z"))]),
        ];
        file(version, &top)
    }

    pub(crate) fn file(version: u32, top: &[Rec]) -> Vec<u8> {
        let mut out = b"Kaydara FBX Binary  \0\x1a\0".to_vec();
        out.extend(version.to_le_bytes());
        for r in top {
            let at = out.len();
            write(r, at, version >= 7500, &mut out);
        }
        out.extend([0; 25]);
        out
    }

    #[test]
    fn fbx_is_read_in_both_widths() {
        for (version, pack) in [(7400, true), (7700, false)] {
            let m = read_fbx(&sample(version, pack), None).unwrap();
            assert_eq!(m.animations.len(), 1);
            assert!(m.name == "Take" && (m.seconds - 1.0).abs() < 1e-4, "{} {}", m.name, m.seconds);
            assert!(m.nodes[0].name == "rig:Hips" && m.nodes[0].parent.is_none() && m.nodes[1].parent == Some(0));
            // the keys start at 1000 s in the file and at 0 here
            let t = m.nodes[0].tk.as_ref().unwrap();
            assert_eq!(t.0.len(), 31);
            assert!(near(&sample_keys(t, 0.5, false), &[5.0, 0.0, 0.0], 1e-3));
            // its own turn first in the chain: 90 about Z inside 90 about X
            let r = sample_keys(m.nodes[1].rk.as_ref().unwrap(), 1.0, true);
            assert!(near(&rotate(r, [1.0, 0.0, 0.0]), &[0.0, 0.0, 1.0], 1e-3));
            assert!(read_fbx(&sample(version, pack), Some("take")).is_ok() && read_fbx(&sample(version, pack), Some("other")).is_err());
        }
    }

    #[test]
    fn broken_fbx_files_are_refused() {
        assert!(read_fbx(b"; FBX 7.4.0 project file", None).err().unwrap().to_string().contains("text kind"));
        let whole = sample(7400, true);
        // cut anywhere it says so, and never panics
        for n in (0..whole.len()).step_by(7) {
            let _ = read_fbx(&whole[..n], None);
        }
        for i in (27..whole.len()).step_by(3) {
            let mut b = whole.clone();
            b[i] ^= 0xff;
            let _ = read_fbx(&b, None);
        }
        assert!(read_fbx(&whole[..whole.len() / 2], None).is_err());
    }

    // ---- another skeleton ----

    /// The game's way: Z up, facing -Y, left at +X, arms 45 degrees down.
    const BODY: [(&str, Option<usize>, V3); 15] = [
        ("SKEL_ROOT", None, [0.0, 0.0, 0.0]),
        ("SKEL_Pelvis", Some(0), [0.0, 0.0, 0.0]),
        ("SKEL_Spine1", Some(1), [0.0, 0.0, 0.2]),
        ("SKEL_L_UpperArm", Some(2), [0.2, 0.0, 0.3]),
        ("SKEL_L_Forearm", Some(3), [0.2, 0.0, -0.2]),
        ("SKEL_L_Hand", Some(4), [0.2, 0.0, -0.2]),
        ("SKEL_R_UpperArm", Some(2), [-0.2, 0.0, 0.3]),
        ("SKEL_R_Forearm", Some(6), [-0.2, 0.0, -0.2]),
        ("SKEL_R_Hand", Some(7), [-0.2, 0.0, -0.2]),
        ("SKEL_L_Thigh", Some(1), [0.1, 0.0, -0.1]),
        ("SKEL_L_Calf", Some(9), [0.0, 0.0, -0.4]),
        ("SKEL_L_Foot", Some(10), [0.0, 0.0, -0.4]),
        ("SKEL_R_Thigh", Some(1), [-0.1, 0.0, -0.1]),
        ("SKEL_R_Calf", Some(12), [0.0, 0.0, -0.4]),
        ("SKEL_R_Foot", Some(13), [0.0, 0.0, -0.4]),
    ];

    /// Some axes for bone `i`, unlike its neighbours'.
    fn axes(i: usize) -> Q {
        qnorm([(i as f32).sin(), (i as f32 * 2.0).cos(), 0.3, 0.7])
    }

    fn game() -> PedSkeleton {
        let bones: Vec<Bone> = BODY
            .iter()
            .enumerate()
            .map(|(i, (name, parent, at))| {
                let up = parent.map_or(STILL, axes);
                Bone { index: i as u16, name: name.to_string(), parent: parent.map(|p| p as u16), rotation: qmul(qinv(up), axes(i)), translation: rotate(qinv(up), *at), scale: [1.0; 3], next_sibling: None, flags: 0, hash16: 0, bind_matrix: None, pivot: None, parent_hash: None }
            })
            .collect();
        let by_hash = bones.iter().enumerate().map(|(i, b)| (joaat(&b.name), i)).collect();
        PedSkeleton { source: String::new(), bones, by_hash }
    }

    /// A rig in centimetres, twice the size, facing the other way, arms straight out. It walks 100 cm ahead and bends
    /// its left elbow 90 degrees forward.
    fn other() -> (Motion, HashMap<String, String>) {
        let back = about_z(std::f32::consts::PI);
        let mut nodes = Vec::new();
        let mut names = HashMap::new();
        for (i, (name, parent, at)) in BODY.iter().enumerate().skip(1) {
            let out = matches!(*name, "SKEL_L_Forearm" | "SKEL_L_Hand" | "SKEL_R_Forearm" | "SKEL_R_Hand");
            let at = if out { [at[0] * 2f32.sqrt(), 0.0, 0.0] } else { *at };
            let up = parent.filter(|&p| p > 0).map_or(STILL, |p| axes(p + 40));
            let place = rotate(qinv(up), rotate(back, at.map(|v| v * 200.0)));
            let file = format!("b{i}");
            names.insert(file.clone(), name.to_string());
            let mut n = Node { name: file, parent: parent.and_then(|p| p.checked_sub(1)), t: place, r: qmul(qinv(up), axes(i + 40)), s: [1.0; 3], tk: None, rk: None };
            if *name == "SKEL_Pelvis" {
                // ahead is +Y for it, as it faces backwards
                n.tk = Some((vec![0.0, 1.0], vec![[0.0, 0.0, 0.0, 0.0], [0.0, 100.0, 0.0, 0.0]]));
            }
            if *name == "SKEL_L_Forearm" {
                // in the world about Z: from pointing -X to pointing +Y
                let turned = qmul(about_z(-std::f32::consts::FRAC_PI_2), axes(i + 40));
                n.rk = Some((vec![0.0, 1.0], vec![n.r, qmul(qinv(up), turned)]));
            }
            nodes.push(n);
        }
        (Motion { nodes, animations: vec![("a".into(), 1.0)], name: "a".into(), seconds: 1.0, fbx: false }, names)
    }

    #[test]
    fn another_rig_moves_the_games_bones() {
        let (skel, (m, names)) = (game(), other());
        assert!(!is_the_games(&m, &skel));
        let out = retarget(&m, &names, &skel).unwrap();
        let at = |t: f32| {
            let up = |i: usize| skel.bones[i].parent.map(usize::from);
            let order = parents_first(skel.bones.len(), up).unwrap();
            world(skel.bones.len(), up, &order, |i| { let (p, q) = out[&joaat(&skel.bones[i].name)].at(t); (p, q, [1.0; 3]) })
        };
        let (p, q) = at(0.0);
        // arms out as in the file, its own size, legs down, root where it stands at rest
        assert!(near(&minus(p[4], p[3]), &[0.2 * 2f32.sqrt(), 0.0, 0.0], 1e-3), "{:?}", minus(p[4], p[3]));
        assert!(near(&minus(p[8], p[7]), &[-0.2 * 2f32.sqrt(), 0.0, 0.0], 1e-3));
        assert!(near(&minus(p[11], p[9]), &[0.0, 0.0, -0.8], 1e-3) && near(&p[0], &[0.0; 3], 1e-3));
        assert!(same_turn(q[2], axes(2)));
        let (p, _) = at(1.0);
        // a metre for something twice the size in centimetres is half a metre, ahead (-Y); the forearm points ahead
        assert!(near(&p[0], &[0.0, -0.5, 0.0], 1e-3), "{:?}", p[0]);
        assert!(near(&minus(p[5], p[4]), &[0.0, -0.2 * 2f32.sqrt(), 0.0], 1e-3), "{:?}", minus(p[5], p[4]));
        assert!(near(&minus(p[4], p[3]), &[0.2 * 2f32.sqrt(), 0.0, 0.0], 1e-3));
    }

    #[test]
    fn what_is_missing_is_named() {
        let (skel, (m, mut names)) = (game(), other());
        names.retain(|_, v| v != "SKEL_L_Calf");
        assert!(retarget(&m, &names, &skel).err().unwrap().to_string().contains("SKEL_L_Calf"));
    }

    #[test]
    fn the_games_own_bones_are_known() {
        let skel = game();
        let nodes = skel.bones.iter().map(|b| Node { name: b.name.clone(), parent: b.parent.map(usize::from), t: b.translation, r: b.rotation, s: [1.0; 3], tk: None, rk: None }).collect();
        let mut m = Motion { nodes, animations: vec![], name: String::new(), seconds: 1.0, fbx: false };
        assert!(is_the_games(&m, &skel));
        // the same names with other axes, as some exporters write them
        for n in &mut m.nodes {
            n.r = qmul(n.r, about_z(1.0));
        }
        assert!(!is_the_games(&m, &skel));
    }

    /// GTA V's bones have some of this game's names for others: its first finger joint is called what the bone in the palm is here.
    #[test]
    fn a_bone_that_has_anothers_name_is_what_it_is_said_to_be() {
        let (skel, (mut m, mut names)) = (game(), other());
        let want = retarget(&m, &names, &skel).unwrap();
        for (is, called) in [("SKEL_L_UpperArm", "SKEL_L_Forearm"), ("SKEL_L_Forearm", "SKEL_L_Hand"), ("SKEL_L_Hand", "SKEL_L_Finger10")] {
            let n = m.nodes.iter_mut().find(|n| names.get(&n.name).is_some_and(|b| b == is)).unwrap();
            names.remove(&n.name);
            n.name = called.into();
            names.insert(called.into(), is.into());
        }
        let out = retarget(&m, &names, &skel).unwrap();
        for b in &skel.bones {
            for t in [0.0, 0.5, 1.0] {
                let ((p, q), (p2, q2)) = (want[&joaat(&b.name)].at(t), out[&joaat(&b.name)].at(t));
                assert!(near(&p, &p2, 1e-5) && same_turn(q, q2), "{} at {t}", b.name);
            }
        }
    }
}
