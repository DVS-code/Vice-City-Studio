//! The Animation Editor's: the clip dictionaries of anim.rpf, a clip on a character to look at (a GLB with the clip
//! as its glTF animation), and a clip trimmed, sped up or slowed down, made to loop, kept in place, or replaced from
//! a glTF file, written back in the game's own format as a mod file (`<mod>/anim.rpf/.../<dictionary>.zcd`).
//!
//! What a clip dictionary holds (SixNG's `anim.rs` reads it; what is written here was measured over the game's own,
//! KNOWLEDGE.md "Animations"):
//! - a clip map (+0x48 buckets, +0x50 count) of clips; a clip (+0x10 = 1) has its name at +0x28, its length at
//!   +0x78 and its sections at +0x68 (+0x70 count), 0x18 bytes each `{ptr windows, u16 count, .., f32 length}`;
//!   a window (0x38 bytes) is `{ptr animation, u32 key, .., +0x28 start, +0x2C end, +0x30 rate}`;
//! - animation dictionaries (+0x70, +0x78 count), each with a map (+0x48 buckets, +0x50 count, +0x58 nodes) of
//!   animations by joaat(short name), in bucket key % buckets; an animation has a use count at +0x10 (the windows
//!   that bind it, plus one), its dictionary at +0x18, flags at +0x20 (0x10: it has the mover tracks), frames
//!   (+0x24), frames a block less one (+0x26), length (+0x28), a signature of its track list (+0x2C), its name
//!   (+0x30), its largest block (+0x48), blocks (+0x50, +0x58 and +0x5A count), tracks (+0x60, 12 bytes each
//!   `{bone, kind, value type}`, +0x68 and +0x6A count);
//! - a block: a 32-byte header `{u32 hash, u32 size, 0, u32 data offset, u32 end of the index, u16 2, u16 frames,
//!   u16 stride, u16, u16 bits a frame, u8 11, u8}` and channels by class; the hash is joaat of the bytes after the
//!   header read as signed chars ([`block_hash`]; it matched every block read).
//!
//! What is written keeps every animation's own track list (so its signature and flags stay true) and writes its
//! values again with classes the game's own blocks use (2: a constant, 4: quantised a frame, 7: a quaternion with
//! one part rebuilt, 8: normalised), in the layout of the game's blocks that have no constant quaternions or
//! vectors: no bytes after the index, +0x1A and +0x1F zero.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sixng_core::anim::{self as sa, ClipDictionary, ValueType, track};
use sixng_core::meta7a::joaat;

use crate::motion;
use crate::toc;

pub const ARCHIVE: &str = "anim.rpf";

// ---- bytes -----------------------------------------------------------------------------------------------------

fn r16(b: &[u8], o: usize) -> Result<u16> {
    b.get(o..o + 2).map(|x| u16::from_le_bytes(x.try_into().unwrap())).ok_or_else(|| anyhow!("read past the end at {o:#x}"))
}
fn r32(b: &[u8], o: usize) -> Result<u32> {
    b.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap())).ok_or_else(|| anyhow!("read past the end at {o:#x}"))
}
fn rf(b: &[u8], o: usize) -> Result<f32> {
    r32(b, o).map(f32::from_bits)
}
fn w16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes());
}
fn w32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes());
}
fn wf(b: &mut [u8], o: usize, v: f32) {
    w32(b, o, v.to_bits());
}
fn w64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes());
}
/// A pointer of the virtual block at `o`, as an offset into `b`.
fn ptr(b: &[u8], o: usize) -> Option<usize> {
    let v = u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?);
    let off = (v & 0x0fff_ffff) as usize;
    (v >> 28 == 5 && off < b.len()).then_some(off)
}
/// The pointer to offset `o` of the virtual block.
fn vaddr(o: usize) -> u64 {
    0x5000_0000 + o as u64
}
/// A 16-byte name field: a pointer to the text, or up to 15 bytes in place with byte 15 = 0x80 | length.
fn str_field(b: &[u8], o: usize) -> Option<String> {
    let tag = *b.get(o + 15)?;
    if tag & 0x80 != 0 {
        let n = (tag & 0x7f) as usize;
        return (n <= 15).then(|| String::from_utf8_lossy(&b[o..o + n]).into_owned());
    }
    let p = ptr(b, o)?;
    let end = b[p..].iter().position(|&c| c == 0)? + p;
    Some(String::from_utf8_lossy(&b[p..end]).into_owned())
}
fn pad16(b: &mut Vec<u8>) {
    while b.len() % 16 != 0 {
        b.push(0);
    }
}

/// joaat of `d` read as signed chars: the hash at the start of every block, over its bytes after the header.
pub fn block_hash(d: &[u8]) -> u32 {
    let mut h: u32 = 0;
    for &c in d {
        h = h.wrapping_add(c as i8 as i32 as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

// ---- where things are ------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct Window {
    at: usize,
    anim: Option<usize>,
    start: f32,
    end: f32,
    rate: f32,
}

#[derive(Clone, Debug)]
struct Section {
    at: usize,
    windows: Vec<Window>,
}

#[derive(Clone, Debug)]
struct RawClip {
    at: usize,
    name: String,
    sections: Vec<Section>,
}

impl RawClip {
    fn short(&self) -> &str {
        short(&self.name)
    }
}

/// `pack:/a@b@walk/move.clip` -> `move`.
fn short(stored: &str) -> &str {
    let n = stored.rsplit(['/', ':']).next().unwrap_or(stored);
    n.strip_suffix(".clip").unwrap_or(n)
}
/// `pack:/a@b@walk/move.clip` -> `a@b@walk/move`.
fn full(stored: &str) -> &str {
    let n = stored.strip_prefix("pack:/").unwrap_or(stored);
    n.strip_suffix(".clip").unwrap_or(n)
}

/// What each clip is called here, and what it is shown as. The game packs groups of clips into one dictionary (`mega_...`),
/// where many have the same short name (Jason's walk has four `move`): those go by the whole name, and are shown with
/// what sets their group apart (`move (walk_slow)`).
fn called(stored: &[&str]) -> Vec<(String, String)> {
    let mut times: HashMap<String, usize> = HashMap::new();
    for n in stored {
        *times.entry(short(n).to_ascii_lowercase()).or_default() += 1;
    }
    let group = |n: &str| -> Vec<String> { full(n).rsplit_once('/').map_or(Vec::new(), |x| x.0.split('@').map(str::to_string).collect()) };
    let groups: Vec<Vec<String>> = stored.iter().map(|n| group(n)).filter(|g| !g.is_empty()).collect();
    stored
        .iter()
        .map(|n| {
            if times[&short(n).to_ascii_lowercase()] < 2 {
                return (short(n).to_string(), short(n).to_string());
            }
            let own = group(n).into_iter().filter(|p| !groups.iter().all(|g| g.contains(p))).collect::<Vec<_>>().join(" ");
            (full(n).to_string(), if own.is_empty() { short(n).to_string() } else { format!("{} ({own})", short(n)) })
        })
        .collect()
}

#[derive(Clone, Debug)]
struct RawAnim {
    key: u32,
    at: usize,
    /// The animation dictionary whose map holds it.
    dict: usize,
}

struct Raw {
    clips: Vec<RawClip>,
    /// In SixNG's order (`ClipDictionary::animations` begins with these).
    anims: Vec<RawAnim>,
}

/// (key, node, value) of every node of a map.
fn walk(b: &[u8], buckets: usize, count: usize) -> Vec<(u32, usize, usize)> {
    let mut out = Vec::new();
    for i in 0..count {
        let mut node = ptr(b, buckets + 8 * i);
        let mut guard = 0;
        while let Some(n) = node {
            if n + 24 > b.len() || guard > 4096 {
                break;
            }
            if let (Ok(h), Some(v)) = (r32(b, n), ptr(b, n + 8)) {
                out.push((h, n, v));
            }
            node = ptr(b, n + 16);
            guard += 1;
        }
    }
    out
}

fn raw(b: &[u8]) -> Result<Raw> {
    ensure!(sa::is_clip_dictionary(b), "not a clip dictionary");
    let mut anims = Vec::new();
    if let Some(arr) = ptr(b, 0x70) {
        for i in 0..r16(b, 0x78)? as usize {
            let Some(ad) = ptr(b, arr + 16 * i) else { continue };
            let Some(buckets) = ptr(b, ad + 0x48) else { continue };
            for (key, _, at) in walk(b, buckets, r16(b, ad + 0x50)? as usize) {
                anims.push(RawAnim { key, at, dict: ad });
            }
        }
    }
    let buckets = ptr(b, 0x48).context("the clip map is missing")?;
    let mut clips = Vec::new();
    for (_, _, co) in walk(b, buckets, r16(b, 0x50)? as usize) {
        if r32(b, co + 0x10)? != 1 || str_field(b, co + 0x30).is_some_and(|n| n.ends_with(".anim")) {
            continue;
        }
        let name = str_field(b, co + 0x28).unwrap_or_default();
        let mut sections = Vec::new();
        if let Some(holder) = ptr(b, co + 0x68) {
            for s in 0..r16(b, co + 0x70)? as usize {
                let sec = holder + 0x18 * s;
                let mut windows = Vec::new();
                if let Some(arr) = ptr(b, sec) {
                    for i in 0..r16(b, sec + 8)? as usize {
                        let e = arr + 0x38 * i;
                        windows.push(Window { at: e, anim: ptr(b, e), start: rf(b, e + 0x28)?, end: rf(b, e + 0x2c)?, rate: rf(b, e + 0x30)? });
                    }
                }
                sections.push(Section { at: sec, windows });
            }
        }
        clips.push(RawClip { at: co, name, sections });
    }
    Ok(Raw { clips, anims })
}

/// The clip of `d` that `name` names: its whole name (`group/walk`), its stored name (`pack:/walk.clip`) or its short one.
fn find_clip<'a>(r: &'a Raw, name: &str) -> Result<&'a RawClip> {
    let want = name.trim().to_ascii_lowercase();
    r.clips
        .iter()
        .find(|c| full(&c.name).eq_ignore_ascii_case(&want) || c.name.eq_ignore_ascii_case(&want))
        .or_else(|| r.clips.iter().find(|c| c.short().eq_ignore_ascii_case(&want)))
        .with_context(|| format!("the dictionary has no clip {name:?}"))
}

/// Why a clip can't be changed here, if it can't.
fn refusal(c: &RawClip, r: &Raw) -> Option<String> {
    if c.sections.len() != 1 {
        return Some(format!("it plays {} sections one after another (a cutscene's)", c.sections.len()));
    }
    let w = &c.sections[0].windows;
    if w.is_empty() {
        return Some("it binds no animation".into());
    }
    if w.iter().any(|w| w.anim.is_none_or(|a| !r.anims.iter().any(|x| x.at == a))) {
        return Some("an animation of it is kept in another dictionary".into());
    }
    None
}

// ---- reading -----------------------------------------------------------------------------------------------------

/// A dictionary of anim.rpf: its index entry, its bytes, what SixNG reads of it, and where things are.
pub struct Dict {
    pub id: String,
    pub name: String,
    pub bytes: Vec<u8>,
    pub parsed: ClipDictionary,
    raw: Raw,
}

impl Dict {
    pub fn from_bytes(id: &str, bytes: Vec<u8>) -> Result<Self> {
        let parsed = ClipDictionary::parse(&bytes)?;
        let raw = raw(&bytes)?;
        ensure!(parsed.animations.len() >= raw.anims.len(), "the reader found fewer animations than the dictionary has");
        for (a, r) in parsed.animations.iter().zip(&raw.anims) {
            ensure!(a.hash == r.key, "the reader's animations are not in the dictionary's order");
        }
        Ok(Self { id: id.to_string(), name: parsed.name.clone(), bytes, parsed, raw })
    }

    pub fn load(game: &Path, work: &Path, q: &str) -> Result<Self> {
        // two dictionaries can have one name: a list without the blends finds the one with clips
        let known = if q.contains(".rpf@") { None } else { listed(game, work)?.into_iter().find(|d| d.name.eq_ignore_ascii_case(q)).map(|d| d.id) };
        let (entry, _) = sa::load_dictionary(game, work, known.as_deref().unwrap_or(q))?;
        let ix = sixng_core::scan::load_index(&sixng_core::scan::index_path(&work.join("index"), ARCHIVE))?;
        let e = ix.entries.iter().find(|e| e.id == entry.id).with_context(|| format!("{} is not in the anim.rpf index", entry.id))?;
        let r = sixng_core::resource::Resource::load(&game.join(ARCHIVE), e)?;
        ensure!(r.gfx.is_empty(), "{} keeps part of itself in a second block, which isn't written here", entry.name);
        Self::from_bytes(&entry.id, r.sys)
    }

    fn anim_index(&self, at: usize) -> Option<usize> {
        self.raw.anims.iter().position(|a| a.at == at)
    }
}

/// A clip dictionary that has clips of its own, with their short names.
#[derive(Clone, Debug, serde::Serialize, Deserialize)]
pub struct Listed {
    pub name: String,
    pub id: String,
    pub clips: Vec<String>,
}

/// The list of [`listed`], in `<work>/index`.
const LIST: &str = "anim.clips.json";

/// Every clip dictionary of anim.rpf that has clips. Some hold only blends of other dictionaries' clips, without a name;
/// 700 or so of those have the same name as the one with the clips. The first call reads all of them (a minute or two).
pub fn listed(game: &Path, work: &Path) -> Result<Vec<Listed>> {
    use rayon::prelude::*;
    use sixng_core::{classify::Kind, resource::Resource, scan};
    let index = scan::index_path(&work.join("index"), ARCHIVE);
    let kept = work.join("index").join(LIST);
    let made = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if made(&kept) >= made(&index) {
        if let Some(v) = std::fs::read(&kept).ok().and_then(|b| serde_json::from_slice::<Vec<Listed>>(&b).ok()) {
            return Ok(v);
        }
    }
    let ix = scan::load_index(&index)?;
    let archive = game.join(ARCHIVE);
    let mut v: Vec<Listed> = ix
        .entries
        .par_iter()
        .filter(|e| e.kind == Kind::RageObj && !e.streams.is_empty())
        .filter_map(|e| {
            let b = Resource::load_sys(&archive, e).ok()?.sys;
            let name = sa::dictionary_name(&b)?;
            let mut clips: Vec<String> = clip_names(&b).iter().map(|n| short(n).to_string()).collect();
            clips.sort();
            clips.dedup();
            (!clips.is_empty()).then(|| Listed { name, id: e.id.clone(), clips })
        })
        .collect();
    v.sort_by(|a, b| a.name.cmp(&b.name).then(a.id.cmp(&b.id)));
    v.dedup_by(|a, b| a.name == b.name);
    // aside, then in place: another run may be reading it
    let aside = kept.with_extension(format!("{}.part", std::process::id()));
    if std::fs::write(&aside, serde_json::to_vec(&v)?).and_then(|_| std::fs::rename(&aside, &kept)).is_err() {
        let _ = std::fs::remove_file(&aside);
    }
    Ok(v)
}

/// The stored names of the clips in a dictionary's first page.
fn clip_names(b: &[u8]) -> Vec<String> {
    let (Some(buckets), Ok(n)) = (ptr(b, 0x48), r16(b, 0x50)) else { return Vec::new() };
    walk(b, buckets, n as usize)
        .into_iter()
        .filter(|&(_, _, at)| r32(b, at + 0x10).is_ok_and(|k| k == 1) && b.len() > at + 0x40 && !str_field(b, at + 0x30).is_some_and(|n| n.ends_with(".anim")))
        .filter_map(|(_, _, at)| str_field(b, at + 0x28).filter(|n| !n.is_empty()))
        .collect()
}

/// The clip dictionaries whose names or clips hold all words of `find` (all of them when it is empty), at most `limit`.
pub fn dictionaries(game: &Path, work: &Path, find: &str, limit: usize) -> Result<Value> {
    let all = listed(game, work)?;
    let words: Vec<String> = find.split_whitespace().map(str::to_ascii_lowercase).collect();
    let has = |d: &Listed, w: &str| d.name.to_ascii_lowercase().contains(w) || d.clips.iter().any(|c| c.to_ascii_lowercase().contains(w));
    let hits: Vec<&Listed> = all.iter().filter(|d| words.iter().all(|w| has(d, w))).collect();
    let shown: Vec<Value> = hits.iter().take(limit).map(|d| json!({ "name": d.name, "clips": d.clips.join(" ") })).collect();
    Ok(json!({ "total": all.len(), "found": hits.len(), "dictionaries": shown }))
}

/// The clips of a dictionary: length, windows, what moves, and whether each can be changed here.
pub fn clips(d: &Dict) -> Value {
    let uses: HashMap<usize, usize> = d.raw.clips.iter().flat_map(|c| c.sections.iter().flat_map(|s| s.windows.iter().filter_map(|w| w.anim))).fold(HashMap::new(), |mut m, a| {
        *m.entry(a).or_default() += 1;
        m
    });
    // a clip without a name is a blend of others: nothing to play or change
    let own: Vec<&RawClip> = d.raw.clips.iter().filter(|c| !c.name.is_empty()).collect();
    let names = called(&own.iter().map(|c| c.name.as_str()).collect::<Vec<_>>());
    let mut out: Vec<Value> = own
        .iter()
        .zip(names)
        .map(|(&c, (name, label))| {
            let parsed = d.parsed.clips.iter().find(|p| p.name == c.name);
            let windows: Vec<Value> = c
                .sections
                .iter()
                .flat_map(|s| &s.windows)
                .map(|w| {
                    let a = w.anim.and_then(|at| d.anim_index(at)).map(|i| &d.parsed.animations[i]);
                    json!({
                        "animation": a.map(|a| a.name.clone()),
                        "start": w.start, "end": w.end, "rate": w.rate,
                        "frames": a.map(|a| a.frames), "seconds": a.map(|a| a.duration),
                        "fps": a.filter(|a| a.frames > 1 && a.duration > 0.0).map(|a| ((a.frames - 1) as f32 / a.duration * 100.0).round() / 100.0),
                        "tracks": a.map(|a| a.tracks.len()),
                        "sharedWith": w.anim.and_then(|a| uses.get(&a)).map(|n| n.saturating_sub(1)),
                    })
                })
                .collect();
            let mover = parsed.is_some_and(|p| !sa::clip_mover(&d.parsed, p).is_empty());
            json!({
                "name": name,
                "label": label,
                // the dictionary the game knows it by: that of its own name, or the one a mega dictionary has it from
                "group": full(&c.name).rsplit_once('/').map_or(d.name.as_str(), |x| x.0),
                "stored": c.name,
                "seconds": parsed.map(|p| p.duration),
                "sections": c.sections.len(),
                "windows": windows,
                "rootMotion": mover,
                "cannotChange": refusal(c, &d.raw),
            })
        })
        .collect();
    out.sort_by(|a, b| a["label"].as_str().cmp(&b["label"].as_str()));
    json!({ "dictionary": d.name, "id": d.id, "clips": out })
}

// ---- values ------------------------------------------------------------------------------------------------------

pub fn qmul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}
pub fn qinv(q: [f32; 4]) -> [f32; 4] {
    [-q[0], -q[1], -q[2], q[3]]
}
pub fn qnorm(q: [f32; 4]) -> [f32; 4] {
    let l = q.iter().map(|x| x * x).sum::<f32>().sqrt();
    if l > 1e-9 { q.map(|x| x / l) } else { [0.0, 0.0, 0.0, 1.0] }
}
pub fn rotate(q: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let r = qmul(qmul(q, [v[0], v[1], v[2], 0.0]), qinv(q));
    [r[0], r[1], r[2]]
}
/// `a` towards `b` by `k`: linear, the shorter way round for a quaternion, normalised.
fn mix(a: [f32; 4], b: [f32; 4], k: f32, quat: bool) -> [f32; 4] {
    let b = if quat && a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>() < 0.0 { b.map(|x| -x) } else { b };
    let m = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k);
    if quat { qnorm(m) } else { m }
}
/// The turn about the vertical (RAGE Z) of a rotation.
fn yaw(q: [f32; 4]) -> f32 {
    (2.0 * (q[3] * q[2] + q[0] * q[1])).atan2(1.0 - 2.0 * (q[1] * q[1] + q[2] * q[2]))
}
pub fn about_z(a: f32) -> [f32; 4] {
    [0.0, 0.0, (a / 2.0).sin(), (a / 2.0).cos()]
}
/// RAGE (Z up) to glTF (Y up), and back.
fn yup3(v: [f32; 3]) -> [f32; 3] {
    [v[0], v[2], -v[1]]
}
pub fn zup3(v: [f32; 3]) -> [f32; 3] {
    [v[0], -v[2], v[1]]
}
fn yupq(q: [f32; 4]) -> [f32; 4] {
    [q[0], q[2], -q[1], q[3]]
}
pub fn zupq(q: [f32; 4]) -> [f32; 4] {
    [q[0], -q[2], q[1], q[3]]
}

fn is_quat(vtype: u32) -> bool {
    vtype == 0
}

/// One track of an animation as written: its entry of the track list, and a value a frame.
#[derive(Clone, Debug)]
pub struct Lane {
    pub bone: u32,
    pub kind: u32,
    pub vtype: u32,
    pub frames: Vec<[f32; 4]>,
}

/// The track list of the animation at `at`, with no frames.
fn track_list(b: &[u8], at: usize) -> Result<Vec<Lane>> {
    let Some(t) = ptr(b, at + 0x60) else { return Ok(Vec::new()) };
    (0..r16(b, at + 0x68)? as usize).map(|k| Ok(Lane { bone: r32(b, t + 12 * k)?, kind: r32(b, t + 12 * k + 4)?, vtype: r32(b, t + 12 * k + 8)?, frames: Vec::new() })).collect()
}

/// A track's value at animation time `t` (seconds), linear between frames.
fn sample_track(a: &sa::Animation, tr: &sa::Track, t: f32) -> [f32; 4] {
    let n = tr.frames.len();
    if n == 0 {
        return [0.0, 0.0, 0.0, if tr.value == ValueType::Quaternion { 1.0 } else { 0.0 }];
    }
    if n == 1 || a.duration <= 0.0 {
        return tr.frames[0];
    }
    let f = (t / a.duration * (a.frames - 1) as f32).clamp(0.0, (n - 1) as f32);
    let i = (f.floor() as usize).min(n - 2);
    mix(tr.frames[i], tr.frames[i + 1], f - i as f32, tr.value == ValueType::Quaternion)
}

// ---- writing blocks ----------------------------------------------------------------------------------------------

/// How close a quantised value stays to the one given: quaternion parts, metres, anything else.
fn tolerance(vtype: u32, kind: u32) -> f32 {
    if is_quat(vtype) {
        2e-4
    } else if kind == track::TRANSLATION || kind == track::MOVER_TRANSLATION {
        2e-4
    } else {
        5e-4
    }
}

enum Chan {
    Static(f32),
    Quant { bits: u32, q: f32, off: f32, codes: Vec<u32> },
}

fn channel(v: &[f32], tol: f32) -> Chan {
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(a, b), &x| (a.min(x), b.max(x)));
    if hi - lo <= tol {
        return Chan::Static((lo + hi) / 2.0);
    }
    let levels = ((hi - lo) / (2.0 * tol)).ceil() as u64;
    let bits = (64 - levels.leading_zeros()).clamp(1, 24);
    let q = (hi - lo) / ((1u64 << bits) - 1) as f32;
    let codes = v.iter().map(|&x| (((x - lo) / q).round().max(0.0) as u64).min((1u64 << bits) - 1) as u32).collect();
    Chan::Quant { bits, q, off: lo, codes }
}

/// One block of `lanes` (frames `from..=to`), with its header and hash.
fn encode_block(lanes: &[Lane], from: usize, to: usize) -> Vec<u8> {
    let nf = to - from + 1;
    let nslots = 4 * lanes.len();
    // (slot, channel) by class
    let mut c2: Vec<(u16, f32)> = Vec::new();
    let mut c4: Vec<(u16, u32, f32, f32, Vec<u32>)> = Vec::new();
    let mut c7: Vec<u16> = Vec::new();
    let mut c8: Vec<u16> = Vec::new();
    let mut put = |slot: usize, v: Vec<f32>, tol: f32| match channel(&v, tol) {
        Chan::Static(x) => c2.push((slot as u16, x)),
        Chan::Quant { bits, q, off, codes } => c4.push((slot as u16, bits, q, off, codes)),
    };
    for (t, lane) in lanes.iter().enumerate() {
        let base = 4 * t;
        let fr = &lane.frames[from..=to];
        let tol = tolerance(lane.vtype, lane.kind);
        if is_quat(lane.vtype) {
            // one sign along the track; then a part that keeps its sign and stays well away from 0 can be left out
            // and rebuilt (class 7), else all four are kept and normalised (class 8)
            let mut q: Vec<[f32; 4]> = Vec::with_capacity(nf);
            for &x in fr {
                let x = qnorm(x);
                let x = match q.last() {
                    Some(p) if p.iter().zip(&x).map(|(a, b)| a * b).sum::<f32>() < 0.0 => x.map(|c| -c),
                    _ => x,
                };
                q.push(x);
            }
            let one_sign = |k: usize| q.iter().all(|x| x[k] > 0.0) || q.iter().all(|x| x[k] < 0.0);
            let least = |k: usize| if one_sign(k) { q.iter().map(|x| x[k].abs()).fold(f32::MAX, f32::min) } else { 0.0 };
            let k = (0..4).max_by(|&a, &b| least(a).total_cmp(&least(b))).unwrap();
            if least(k) >= 0.3 {
                let sign = if q[0][k] < 0.0 { -1.0 } else { 1.0 };
                for (j, c) in (0..4).filter(|&c| c != k).enumerate() {
                    put(base + j, q.iter().map(|x| x[c] * sign).collect(), tol);
                }
                c7.push((base + k) as u16);
            } else {
                for c in 0..4 {
                    put(base + c, q.iter().map(|x| x[c]).collect(), tol);
                }
                c8.push(base as u16);
            }
        } else {
            let dims = if lane.vtype == 2 { 3 } else { 1 };
            for c in 0..4 {
                let v: Vec<f32> = fr.iter().map(|x| x[c]).collect();
                if c < dims || v.iter().any(|&x| x != 0.0) {
                    put(base + c, v, tol);
                }
            }
        }
    }
    c2.sort_by_key(|x| x.0);
    c4.sort_by_key(|x| x.0);
    let mut desc = Vec::new();
    for (_, v) in &c2 {
        desc.extend_from_slice(&v.to_le_bytes());
    }
    for (_, bits, q, off, _) in &c4 {
        desc.extend_from_slice(&bits.to_le_bytes());
        desc.extend_from_slice(&q.to_le_bytes());
        desc.extend_from_slice(&off.to_le_bytes());
    }
    let bpf: u32 = c4.iter().map(|x| x.1).sum();
    let stride = (bpf as usize).div_ceil(8).div_ceil(4) * 4;
    let mut frames = vec![0u8; nf * stride + 8];
    for f in 0..nf {
        let mut bit = f * stride * 8;
        for (_, bits, _, _, codes) in &c4 {
            let mut v = codes[f] as u64;
            for _ in 0..*bits {
                if v & 1 != 0 {
                    frames[bit >> 3] |= 1 << (bit & 7);
                }
                v >>= 1;
                bit += 1;
            }
        }
    }
    frames.truncate(nf * stride);
    let lists: [Vec<u16>; 11] = std::array::from_fn(|c| match c {
        2 => c2.iter().map(|x| x.0).collect(),
        4 => c4.iter().map(|x| x.0).collect(),
        7 => c7.clone(),
        8 => c8.clone(),
        _ => Vec::new(),
    });
    let mut index = Vec::new();
    for l in &lists {
        index.extend_from_slice(&(l.len() as u16).to_le_bytes());
    }
    for l in &lists {
        if l.is_empty() {
            continue;
        }
        let mut l = l.clone();
        l.sort();
        let n = (l.len() + 3) & !3;
        l.resize(n, nslots as u16);
        for x in l {
            index.extend_from_slice(&x.to_le_bytes());
        }
    }
    let mut body = desc;
    let data_off = body.len();
    body.extend_from_slice(&frames);
    body.extend_from_slice(&index);
    let mut blk = vec![0u8; 0x20];
    w32(&mut blk, 0, block_hash(&body));
    w32(&mut blk, 4, body.len() as u32);
    w32(&mut blk, 0x0c, data_off as u32);
    w32(&mut blk, 0x10, (0x20 + body.len()) as u32);
    w16(&mut blk, 0x14, 2);
    w16(&mut blk, 0x16, nf as u16);
    w16(&mut blk, 0x18, stride as u16);
    w16(&mut blk, 0x1c, bpf as u16);
    blk[0x1e] = 11;
    blk.extend_from_slice(&body);
    blk
}

/// The game's own animations keep up to 2,031 frames in one block; longer ones here go in blocks of 1,024.
const ONE_BLOCK: usize = 2031;
const SPAN: usize = 1024;

/// The blocks of `lanes` (`frames` frames each), and the frames a block less one (+0x26).
pub fn encode_blocks(lanes: &[Lane], frames: usize) -> Result<(Vec<Vec<u8>>, u16)> {
    ensure!(frames >= 1, "an animation needs a frame");
    ensure!(lanes.iter().all(|l| l.frames.len() == frames), "every track needs a value a frame");
    if frames <= ONE_BLOCK {
        return Ok((vec![encode_block(lanes, 0, frames - 1)], (frames.div_ceil(16) * 16 - 1) as u16));
    }
    let mut out = Vec::new();
    let mut from = 0;
    while from < frames - 1 {
        let to = (from + SPAN - 1).min(frames - 1);
        out.push(encode_block(lanes, from, to));
        from = to;
    }
    Ok((out, (SPAN - 1) as u16))
}

// ---- changing a dictionary ---------------------------------------------------------------------------------------

/// What is asked of one clip.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipEdit {
    pub clip: String,
    /// The clip is a new one, made from this one of the dictionary.
    #[serde(default)]
    pub from: Option<String>,
    /// Seconds of the clip (or of the imported animation) it starts and ends at.
    #[serde(default)]
    pub start: Option<f32>,
    #[serde(default)]
    pub end: Option<f32>,
    /// 1 as it is, 2 twice as fast.
    #[serde(default)]
    pub speed: Option<f32>,
    /// Seconds over which its end turns into its start, so it loops without a jump.
    #[serde(default)]
    pub loop_blend: Option<f32>,
    /// It plays where it stands: the mover is kept still.
    #[serde(default)]
    pub in_place: bool,
    /// Left and right change places.
    #[serde(default)]
    pub mirror: bool,
    /// It plays from its end to its start.
    #[serde(default)]
    pub reverse: bool,
    /// What is added to the movement by hand.
    #[serde(default)]
    pub pose: Vec<PoseKey>,
    /// The character it is mirrored for.
    #[serde(default)]
    pub female: bool,
    #[serde(default)]
    pub import: Option<Import>,
    /// Its animations written again as they are (a check of the writer).
    #[serde(default)]
    pub rewrite: bool,
}

/// How far a bone is turned (and the root moved) from where the movement has it, at one time. Between two keys of a bone it
/// goes from one to the other, easing in and out; before the first and after the last it stays. In glTF's axes, as the app
/// shows the skeleton: the turn in the bone's own axes, the way in its parent's.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoseKey {
    pub bone: String,
    /// Seconds of the clip (or of the imported animation), as `start` and `end`.
    pub at: f32,
    pub turn: [f32; 4],
    #[serde(default, rename = "move")]
    pub way: [f32; 3],
}

/// The pose keys by joaat(bone), in RAGE axes and in order of time.
struct Pose(HashMap<u32, (Keys, Keys)>);

impl Pose {
    fn new(keys: &[PoseKey]) -> Result<Self> {
        let mut sorted: Vec<&PoseKey> = keys.iter().collect();
        sorted.sort_by(|a, b| a.at.total_cmp(&b.at));
        let mut out: HashMap<u32, (Keys, Keys)> = HashMap::new();
        for k in sorted {
            ensure!(k.at.is_finite() && k.turn.iter().chain(&k.way).all(|x| x.is_finite()), "a pose of {} has a value that is no number", k.bone);
            let (turns, ways) = out.entry(joaat(&k.bone)).or_default();
            let w = zup3(k.way);
            turns.0.push(k.at);
            turns.1.push(qnorm(zupq(k.turn)));
            ways.0.push(k.at);
            ways.1.push([w[0], w[1], w[2], 0.0]);
        }
        Ok(Self(out))
    }

    /// What is added to a track at source time `u`; None when nothing is.
    fn at(&self, lane: &Lane, u: f32) -> Option<[f32; 4]> {
        let (turns, ways) = self.0.get(&lane.bone)?;
        match lane.kind {
            track::ROTATION => Some(sample_eased(turns, u, true)),
            track::TRANSLATION if ways.1.iter().any(|w| *w != [0.0; 4]) => Some(sample_eased(ways, u, false)),
            _ => None,
        }
    }
}

fn sample_eased(keys: &Keys, t: f32, quat: bool) -> [f32; 4] {
    let (times, values) = keys;
    let i = times.partition_point(|&x| x <= t);
    if i == 0 || i >= times.len() {
        return values[i.min(times.len() - 1)];
    }
    let k = ((t - times[i - 1]) / (times[i] - times[i - 1]).max(1e-6)).clamp(0.0, 1.0);
    mix(values[i - 1], values[i], k * k * (3.0 - 2.0 * k), quat)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Import {
    /// A .glb, .gltf or .fbx with a person's skeleton (motion.rs).
    pub file: PathBuf,
    /// Its animation by name or number; the first when not given.
    #[serde(default)]
    pub animation: Option<String>,
    /// Which of the game's bones each of the file's is, for a file with other bones.
    #[serde(default)]
    pub bones: HashMap<String, String>,
    /// The body it is put on.
    #[serde(default)]
    pub female: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Plan {
    pub dictionary: String,
    pub clips: Vec<ClipEdit>,
}

impl ClipEdit {
    fn changes_values(&self) -> bool {
        self.rewrite || self.mirror || self.reverse || !self.pose.is_empty() || self.import.is_some() || self.in_place || self.loop_blend.is_some_and(|s| s > 0.0)
    }
}

/// A glTF file's animation on the clip's track lists.
struct Imported {
    /// node by joaat(name): its pose at rest and the animation's keys, in RAGE space
    nodes: HashMap<u32, NodeAnim>,
    root: Option<u32>,
    /// The clip has mover tracks: the root's way over the ground goes on them, and the root keeps the rest.
    split: bool,
    /// The root's way over the ground, smoothed: (file seconds, RAGE X/Y since the start, turn since the start).
    path: Vec<(f32, [f32; 2], f32)>,
    /// The clip's own movement mirrored: its mover's way and turn, instead of `path`.
    mover: Option<(Keys, Keys)>,
}

/// Key times and the values at them.
pub type Keys = (Vec<f32>, Vec<[f32; 4]>);

#[derive(Default)]
pub struct NodeAnim {
    pub rest_t: [f32; 3],
    pub rest_r: [f32; 4],
    pub t: Option<Keys>,
    pub r: Option<Keys>,
}

pub fn sample_keys(keys: &Keys, t: f32, quat: bool) -> [f32; 4] {
    let (times, values) = keys;
    let n = times.len().min(values.len());
    let i = times[..n].partition_point(|&x| x <= t);
    if i == 0 {
        return values[0];
    }
    if i >= n {
        return values[n - 1];
    }
    let k = ((t - times[i - 1]) / (times[i] - times[i - 1]).max(1e-9)).clamp(0.0, 1.0);
    mix(values[i - 1], values[i], k, quat)
}

impl NodeAnim {
    /// Its translation and rotation at file time `t`, in RAGE space.
    pub fn at(&self, t: f32) -> ([f32; 3], [f32; 4]) {
        let tr = self.t.as_ref().map_or(self.rest_t, |k| {
            let v = sample_keys(k, t, false);
            [v[0], v[1], v[2]]
        });
        let ro = self.r.as_ref().map_or(self.rest_r, |k| sample_keys(k, t, true));
        (tr, ro)
    }
}

/// Seconds the root's way over the ground is averaged over for the mover: the hips' sway stays on the root.
const MOVER_SMOOTHING: f32 = 1.0;

impl Imported {
    /// The root's way over the ground between file seconds `from` and `to`, 30 times a second, averaged over
    /// [`MOVER_SMOOTHING`] and measured from the start.
    fn ground_path(nodes: &HashMap<u32, NodeAnim>, root: Option<u32>, from: f32, to: f32) -> Vec<(f32, [f32; 2], f32)> {
        let Some(root) = root.and_then(|r| nodes.get(&r)) else { return Vec::new() };
        let n = (((to - from) * 30.0).ceil() as usize).max(1) + 1;
        let times: Vec<f32> = (0..n).map(|i| from + (to - from) * i as f32 / (n - 1) as f32).collect();
        let mut raw: Vec<([f32; 2], f32)> = Vec::with_capacity(n);
        for &t in &times {
            let (p, r) = root.at(t);
            let mut y = yaw(r);
            // one turn after another, not back to -180 at 180
            if let Some(&(_, prev)) = raw.last() {
                while y - prev > std::f32::consts::PI {
                    y -= 2.0 * std::f32::consts::PI;
                }
                while y - prev < -std::f32::consts::PI {
                    y += 2.0 * std::f32::consts::PI;
                }
            }
            raw.push(([p[0], p[1]], y));
        }
        let half = ((MOVER_SMOOTHING * 30.0 / 2.0).round() as usize).max(1);
        let smooth: Vec<([f32; 2], f32)> = (0..n)
            .map(|i| {
                // a window that shrinks at the ends, so the first and last keep their place
                let h = half.min(i).min(n - 1 - i);
                let w = &raw[i - h..=i + h];
                let k = w.len() as f32;
                ([w.iter().map(|x| x.0[0]).sum::<f32>() / k, w.iter().map(|x| x.0[1]).sum::<f32>() / k], w.iter().map(|x| x.1).sum::<f32>() / k)
            })
            .collect();
        let (p0, y0) = smooth[0];
        times.into_iter().zip(smooth).map(|(t, (p, y))| (t, [p[0] - p0[0], p[1] - p0[1]], y - y0)).collect()
    }

    /// The mover's movement since the start at file time `t`: (metres in RAGE X/Y, turn about Z).
    fn ground(&self, t: f32) -> ([f32; 3], [f32; 4]) {
        let n = self.path.len();
        if n == 0 {
            return ([0.0; 3], [0.0, 0.0, 0.0, 1.0]);
        }
        let i = self.path.partition_point(|x| x.0 <= t);
        let (p, y) = if i == 0 {
            (self.path[0].1, self.path[0].2)
        } else if i >= n {
            (self.path[n - 1].1, self.path[n - 1].2)
        } else {
            let (a, b) = (&self.path[i - 1], &self.path[i]);
            let k = ((t - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0);
            ([a.1[0] + (b.1[0] - a.1[0]) * k, a.1[1] + (b.1[1] - a.1[1]) * k], a.2 + (b.2 - a.2) * k)
        };
        ([p[0], p[1], 0.0], about_z(y))
    }

    /// Into how many even steps `from`..`to` goes so that every key of these bones falls on one: at least `fps` a
    /// second, at most 60. None when the keys aren't evenly spaced.
    fn even_keys(&self, lanes: &[Lane], from: f32, to: f32, fps: f32) -> Option<usize> {
        let mut times: Vec<f32> = lanes
            .iter()
            .filter_map(|l| self.nodes.get(&l.bone))
            .flat_map(|n| n.t.iter().chain(&n.r).flat_map(|k| k.0.iter().copied()))
            .filter(|&t| t > from - 1e-4 && t < to + 1e-4)
            .chain([from, to])
            .collect();
        times.sort_by(f32::total_cmp);
        times.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        let gap = times.windows(2).map(|w| w[1] - w[0]).fold(f32::MAX, f32::min);
        let n = ((to - from) / gap).round();
        if n < 1.0 || n > (to - from) * 60.5 || times.iter().any(|t| { let k = (t - from) / (to - from) * n; (k - k.round()).abs() > 0.02 }) {
            return None;
        }
        let per_second = n / (to - from);
        Some(n as usize * (fps * 0.98 / per_second).ceil().max(1.0) as usize)
    }

    /// A track's value at file time `t`; None when the file doesn't move it.
    fn value(&self, lane: &Lane, t: f32) -> Option<[f32; 4]> {
        if lane.bone == 0 && (lane.kind == track::MOVER_TRANSLATION || lane.kind == track::MOVER_ROTATION) {
            if let Some((way, turn)) = &self.mover {
                return Some(if lane.kind == track::MOVER_TRANSLATION { sample_keys(way, t, false) } else { sample_keys(turn, t, true) });
            }
            let (p, q) = self.ground(t);
            return Some(if lane.kind == track::MOVER_TRANSLATION { [p[0], p[1], p[2], 0.0] } else { q });
        }
        let node = self.nodes.get(&lane.bone)?;
        let (mut p, mut q) = node.at(t);
        // the root goes on the mover's way: what is left is relative to it
        if self.split && Some(lane.bone) == self.root {
            let (mp, mq) = self.ground(t);
            let inv = qinv(mq);
            p = rotate(inv, [p[0] - mp[0], p[1] - mp[1], p[2] - mp[2]]);
            q = qnorm(qmul(inv, q));
        }
        match lane.kind {
            track::ROTATION => Some(q),
            track::TRANSLATION => Some([p[0], p[1], p[2], 0.0]),
            _ => None,
        }
    }
}

/// The file's animation on the game's bones: the nodes by joaat(name), the root, its seconds, its name, and whether
/// it came from another skeleton.
fn read_import(imp: &Import, game: &Path) -> Result<(HashMap<u32, NodeAnim>, Option<u32>, f32, String, bool)> {
    let m = motion::read(&imp.file, imp.animation.as_deref())?;
    let root = joaat("SKEL_ROOT");
    let skel = sixng_core::pedskel::get(game, imp.female);
    let own = match skel {
        Some(s) => motion::is_the_games(&m, s),
        None => !m.fbx && imp.bones.is_empty(),
    };
    let (seconds, name) = (m.seconds, m.name.clone());
    if !own {
        let nodes = motion::retarget(&m, &imp.bones, skel.context("the game's skeleton wasn't found")?)?;
        return Ok((nodes, Some(root), seconds, name, true));
    }
    let mut nodes: HashMap<u32, NodeAnim> = HashMap::new();
    for n in m.nodes.into_iter().filter(|n| !n.name.is_empty()) {
        nodes.entry(joaat(&n.name)).or_insert(NodeAnim { rest_t: n.t, rest_r: n.r, t: n.tk, r: n.rk });
    }
    let root = nodes.contains_key(&root).then_some(root);
    Ok((nodes, root, seconds, name, false))
}

/// The bytes of `d` with `edits` made: windows moved for a trim or a new speed, or new animations for what changes
/// the values. Returns the bytes and a report a clip.
pub fn apply(game: &Path, d: &Dict, edits: &[ClipEdit]) -> Result<(Vec<u8>, Vec<Value>)> {
    let mut b = d.bytes.clone();
    let mut report = Vec::new();
    // windows that bind each animation, over the whole dictionary
    let mut uses: HashMap<usize, usize> = HashMap::new();
    for c in &d.raw.clips {
        for w in c.sections.iter().flat_map(|s| &s.windows) {
            if let Some(a) = w.anim {
                *uses.entry(a).or_default() += 1;
            }
        }
    }
    let mut taken: Vec<u32> = d.raw.anims.iter().map(|a| a.key).collect();
    for e in edits {
        let c = find_clip(&d.raw, &e.clip)?;
        if let Some(why) = refusal(c, &d.raw) {
            bail!("{} can't be changed here: {why}", c.short());
        }
        let parsed = d.parsed.clips.iter().find(|p| p.name == c.name).context("the reader has no such clip")?;
        let speed = e.speed.unwrap_or(1.0);
        ensure!(speed.is_finite() && (0.05..=20.0).contains(&speed), "speed {speed} is out of range (0.05 to 20)");
        let windows = &c.sections[0].windows;
        let mut line = json!({ "clip": c.short() });

        if !e.changes_values() {
            // a trim or a new speed: the windows say which part of each animation plays and how fast
            let length = parsed.duration;
            let from = e.start.unwrap_or(0.0).clamp(0.0, length);
            let to = e.end.unwrap_or(length).clamp(from, length);
            ensure!(to - from > 1e-3, "{}: nothing is left between {from} and {to} s", c.short());
            for w in windows {
                let (s, r) = (w.start, if w.rate.abs() > 1e-6 { w.rate } else { 1.0 });
                wf(&mut b, w.at + 0x28, s + from * r);
                wf(&mut b, w.at + 0x2c, s + to * r);
                wf(&mut b, w.at + 0x30, r * speed);
            }
            let seconds = (to - from) / speed;
            wf(&mut b, c.at + 0x78, seconds);
            wf(&mut b, c.sections[0].at + 0x10, seconds);
            line["seconds"] = json!(seconds);
            line["how"] = json!("windows");
            report.push(line);
            continue;
        }

        // new animations. Each keeps its own frame rate; the clip's own keep their frames where they were, and a
        // trim or a speed is the window's, as in the game's own clips.
        let own_len = parsed.duration;
        let pose = Pose::new(&e.pose)?;
        let skeleton = |female: bool| sixng_core::pedskel::get(game, female).context("the game's skeleton wasn't found");
        let (from, to, imported) = match &e.import {
            None => {
                let from = e.start.unwrap_or(0.0).clamp(0.0, own_len);
                let mirrored = if e.mirror { Some(mirrored(&d.parsed, parsed, skeleton(e.female)?)?) } else { None };
                (from, e.end.unwrap_or(own_len).clamp(from, own_len), mirrored)
            }
            Some(imp) => {
                let (mut nodes, root, file_len, name, other) = read_import(imp, game)?;
                if e.mirror {
                    nodes = motion::mirror(&nodes, skeleton(imp.female)?, file_len)?;
                }
                let from = e.start.unwrap_or(0.0).clamp(0.0, file_len);
                let to = e.end.unwrap_or(file_len).clamp(from, file_len);
                // how many of the clip's bone tracks the file moves
                let mut wanted = 0;
                let mut moved = 0;
                for w in windows {
                    for l in track_list(&d.bytes, w.anim.unwrap())? {
                        if l.bone != 0 && (l.kind == track::ROTATION || l.kind == track::TRANSLATION) {
                            wanted += 1;
                            if nodes.get(&l.bone).is_some_and(|n| if l.kind == track::ROTATION { n.r.is_some() } else { n.t.is_some() }) {
                                moved += 1;
                            }
                        }
                    }
                }
                ensure!(moved > 0, "the file's animation moves none of the clip's bones");
                line["import"] = json!({ "animation": name, "seconds": file_len, "boneTracks": wanted, "moved": moved, "otherSkeleton": other });
                let split = windows.iter().any(|w| track_list(&d.bytes, w.anim.unwrap()).is_ok_and(|l| l.iter().any(|l| l.bone == 0 && l.kind == track::MOVER_TRANSLATION)));
                let path = Imported::ground_path(&nodes, root, from, to);
                (from, to, Some(Imported { nodes, root, split, path, mover: None }))
            }
        };
        ensure!(to - from > 1e-3, "{}: nothing is left between {from} and {to} s", c.short());
        let seconds = (to - from) / speed;
        let blend = e.loop_blend.unwrap_or(0.0).clamp(0.0, seconds / 2.0);
        let mut made = Vec::new();
        for w in windows {
            let at = w.anim.unwrap();
            let a = &d.parsed.animations[d.anim_index(at).unwrap()];
            let rb = if w.rate.abs() > 1e-6 { w.rate } else { 1.0 };
            let fps = if a.frames > 1 && a.duration > 0.0 { (a.frames - 1) as f32 / a.duration } else { 30.0 };
            let mut lanes = track_list(&d.bytes, at)?;
            // a file whose keys are evenly spaced gives its own frames; any other is taken 30 times a second at
            // least (the clip's less seen bones are kept at 15 and 10, too few for someone else's movement)
            let keyed = imported.as_ref().and_then(|im| im.even_keys(&lanes, from, to, fps));
            let fps = if imported.is_some() && keyed.is_none() { fps.max(30.0) } else { fps };
            // the part of the source the clip plays (its own animation's seconds, or the file's)
            let (u0, u1) = match imported {
                None => (w.start + from * rb, w.start + to * rb),
                Some(_) => (from, to),
            };
            // the frames written: the animation's own from the one at or before u0, or a new grid from u0
            let (origin, first_frame, frames) = match (&imported, a.frames) {
                (None, n) if n >= 2 && !e.reverse => {
                    let i0 = ((u0 * fps + 1e-3).floor().max(0.0) as usize).min(n - 2);
                    let i1 = (((u1 * fps) - 1e-3).ceil().max(0.0) as usize).clamp(i0 + 1, n - 1);
                    (i0 as f32 / fps, Some(i0), i1 - i0 + 1)
                }
                _ if keyed.is_some() => (u0, None, keyed.unwrap() + 1),
                _ => (u0, None, ((((u1 - u0) * fps) - 1e-3).ceil().max(1.0) as usize + 1).max(2)),
            };
            let length = (frames - 1) as f32 / fps;
            // source seconds from a frame to the next: a new grid ends on u1 exactly, and the window's rate makes up
            // for it, as in the game's own clips
            let step = if first_frame.is_some() { 1.0 / fps } else { (u1 - u0) / (frames - 1) as f32 };
            let stretch = 1.0 / (step * fps);
            let rate = (u1 - u0) / seconds;
            for l in lanes.iter_mut() {
                let mover = l.bone == 0 && (l.kind == track::MOVER_TRANSLATION || l.kind == track::MOVER_ROTATION);
                let quat = is_quat(l.vtype);
                let own = a.tracks.iter().find(|t| t.bone == l.bone && t.kind == l.kind);
                let rest = [0.0, 0.0, 0.0, if quat { 1.0 } else { 0.0 }];
                let own_at = |u: f32| own.map_or(rest, |tr| sample_track(a, tr, u));
                // its value at source time u (frame k of the grid when it is on one)
                let back = |u: f32| if e.reverse { u0 + u1 - u } else { u };
                // the clip seconds (or the file's) of a source time
                let clip_time = |u: f32| if imported.is_some() { u } else { (u - w.start) / rb };
                // what an import doesn't move keeps the clip's first value; a mirrored clip's other tracks go on
                let left = |u: f32| own_at(if e.import.is_some() { w.start } else { w.start + u * rb });
                let value = |k: usize, u: f32| -> [f32; 4] {
                    let u = back(u);
                    match &imported {
                        None => match (first_frame, own) {
                            (Some(i0), Some(tr)) => tr.frames.get(i0 + k).copied().unwrap_or_else(|| own_at(u)),
                            _ => own_at(u),
                        },
                        Some(im) => im.value(l, u).unwrap_or_else(|| left(u)),
                    }
                };
                let first = match &imported {
                    None => own_at(back(u0)),
                    Some(im) => im.value(l, back(u0)).unwrap_or_else(|| left(back(u0))),
                };
                let posed_first = pose.at(l, clip_time(back(u0)));
                l.frames = (0..frames)
                    .map(|k| {
                        let u = origin + k as f32 * step;
                        if mover && e.in_place {
                            return first;
                        }
                        let mut v = value(k, u);
                        let mut added = pose.at(l, clip_time(back(u)));
                        // clip seconds of this frame
                        let tau = (u - u0) / rate;
                        if !mover && blend > 0.0 && tau > seconds - blend {
                            let t = ((tau - (seconds - blend)) / blend).clamp(0.0, 1.0);
                            let t = t * t * (3.0 - 2.0 * t);
                            v = mix(v, first, t, quat);
                            added = added.zip(posed_first).map(|(a, b)| mix(a, b, t, quat));
                        }
                        // the pose on top of the movement, as the app's view does it (ClipPlayer.Pose)
                        match added {
                            Some(a) if quat => qnorm(qmul(v, a)),
                            Some(a) => std::array::from_fn(|i| v[i] + a[i]),
                            None => v,
                        }
                    })
                    .collect();
            }
            let (blocks, span) = encode_blocks(&lanes, frames)?;
            // a copy of the animation when other clips play it too; else it is written over
            let target = if uses.get(&at).copied().unwrap_or(0) > c.sections[0].windows.iter().filter(|x| x.anim == Some(at)).count() {
                let copy = copy_animation(&mut b, d, at, c.short(), &mut taken)?;
                // this window no longer uses the old one
                let n = r32(&b, at + 0x10)?;
                w32(&mut b, at + 0x10, n.saturating_sub(1));
                w64(&mut b, w.at, vaddr(copy.0));
                w32(&mut b, w.at + 8, copy.1);
                made.push(json!({ "animation": a.name, "copy": copy.2, "frames": frames, "blocks": blocks.len() }));
                copy.0
            } else {
                made.push(json!({ "animation": a.name, "frames": frames, "blocks": blocks.len() }));
                at
            };
            // the blocks, then their pointers, at the end
            pad16(&mut b);
            let mut at_block = Vec::new();
            for blk in &blocks {
                pad16(&mut b);
                at_block.push(b.len());
                b.extend_from_slice(blk);
            }
            pad16(&mut b);
            let list = b.len();
            for &o in &at_block {
                b.extend_from_slice(&vaddr(o).to_le_bytes());
            }
            pad16(&mut b);
            w16(&mut b, target + 0x24, frames as u16);
            w16(&mut b, target + 0x26, span);
            wf(&mut b, target + 0x28, length);
            w32(&mut b, target + 0x48, blocks.iter().map(|x| x.len()).max().unwrap_or(0) as u32);
            w64(&mut b, target + 0x50, vaddr(list));
            w16(&mut b, target + 0x58, blocks.len() as u16);
            w16(&mut b, target + 0x5a, blocks.len() as u16);
            wf(&mut b, w.at + 0x28, (u0 - origin) * stretch);
            wf(&mut b, w.at + 0x2c, (u1 - origin) * stretch);
            wf(&mut b, w.at + 0x30, rate * stretch);
        }
        wf(&mut b, c.at + 0x78, seconds);
        wf(&mut b, c.sections[0].at + 0x10, seconds);
        line["seconds"] = json!(seconds);
        line["how"] = json!("animations");
        line["animations"] = json!(made);
        if e.in_place {
            line["inPlace"] = json!(true);
        }
        // the bones posed that the clip has no track for: they stay as they are
        let has: Vec<u32> = windows.iter().filter_map(|w| track_list(&d.bytes, w.anim?).ok()).flatten().filter(|l| l.kind == track::ROTATION).map(|l| l.bone).collect();
        let still: std::collections::BTreeSet<&str> = e.pose.iter().map(|k| k.bone.as_str()).filter(|b| !has.contains(&joaat(b))).collect();
        if !still.is_empty() {
            line["notPosed"] = json!(still);
        }
        if blend > 0.0 {
            line["loopBlend"] = json!(blend);
        }
        report.push(line);
    }
    if b.len() != d.bytes.len() {
        // whole 64 KiB: the game has what is past the last of them in another piece of memory, which need not be beside
        // it, and where that line is moves with the size (vicerpf's `one_block`)
        b.resize(b.len().next_multiple_of(0x1_0000), 0);
    }
    Ok((b, report))
}

/// The bytes of `d` with a copy of one of its clips under a new name: the clip, its section, its windows and its events
/// (footsteps, sounds); the animations are the first one's. Everything but those belongs to one clip: with the events shared,
/// the game stopped while it loaded the dictionary.
fn add_clip(d: &Dict, of: &str, name: &str) -> Result<Vec<u8>> {
    let c = find_clip(&d.raw, of)?;
    if let Some(why) = refusal(c, &d.raw) {
        bail!("{} can't be copied: {why}", c.short());
    }
    ensure!(!name.is_empty() && name.len() <= 60 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'), "a clip's name has letters, digits and _ only, not {name:?}");
    let key = joaat(name);
    let mut b = d.bytes.clone();
    let buckets = ptr(&b, 0x48).context("the clip map is missing")?;
    let count = r16(&b, 0x50)? as usize;
    // the map's key is two hashes, the clip's and its group's (the dictionary's own name, or in a mega dictionary the one it came
    // from), in bucket (group << 32 | clip) % buckets: so in all 63 entries of the 7 dictionaries looked at
    let group = r32(&b, c.at + 0x5c)?;
    let taken = walk(&b, buckets, count).iter().any(|&(k, node, _)| k == key && r32(&b, node + 4).is_ok_and(|g| g == group));
    ensure!(!taken, "{} has a clip {name} already", d.name);
    let put = |b: &mut Vec<u8>, bytes: &[u8]| {
        pad16(b);
        let at = b.len();
        b.extend_from_slice(bytes);
        at
    };
    let sec = &c.sections[0];
    let first = sec.windows[0].at;
    let windows = put(&mut b, &d.bytes[first..first + 0x38 * sec.windows.len()]);
    let section = put(&mut b, &d.bytes[sec.at..sec.at + 0x18]);
    let stored = format!("pack:/{name}.clip");
    let text = put(&mut b, stored.as_bytes());
    b.push(0);
    let clip = put(&mut b, &d.bytes[c.at..c.at + 0x90]);
    // the properties (+0x48) and the tags (+0x40) lie in one piece, up to the next thing anything points to. Inside, places are
    // given from where they are said; the only pointers are back to the clip, the properties and the tags
    let (props, tags) = (ptr(&b, c.at + 0x48).context("the clip has no properties")?, ptr(&b, c.at + 0x40).context("the clip has no tags")?);
    ensure!(tags > props && tags - props < 0x1000, "the clip's events lie elsewhere than in the game's other clips");
    let end = (0..d.bytes.len() / 8).filter_map(|i| ptr(&d.bytes, 8 * i)).filter(|&p| p > tags).min().context("the clip's events have no end")?;
    let mut events = d.bytes[props..end].to_vec();
    b.resize(b.len().next_multiple_of(16), 0);
    let at = b.len() + props % 16;
    for word in events.chunks_exact_mut(8) {
        let v = u64::from_le_bytes((&*word).try_into().unwrap());
        for (old, new) in [(props, at), (tags, at + tags - props), (c.at, clip)] {
            if v == vaddr(old) {
                word.copy_from_slice(&vaddr(new).to_le_bytes());
            }
        }
    }
    b.resize(at, 0);
    b.extend_from_slice(&events);
    let slot = buckets + 8 * ((((group as u64) << 32) | key as u64) % count as u64) as usize;
    let mut node = vec![0u8; 0x18];
    node[0..4].copy_from_slice(&key.to_le_bytes());
    node[4..8].copy_from_slice(&group.to_le_bytes());
    node[8..16].copy_from_slice(&vaddr(clip).to_le_bytes());
    node[16..24].copy_from_slice(&d.bytes[slot..slot + 8]);
    let node = put(&mut b, &node);
    pad16(&mut b);
    w64(&mut b, section, vaddr(windows));
    b[clip + 0x28..clip + 0x38].fill(0);
    w64(&mut b, clip + 0x28, vaddr(text));
    w16(&mut b, clip + 0x30, stored.len() as u16);
    w16(&mut b, clip + 0x32, (stored.len() + 1) as u16);
    w32(&mut b, clip + 0x34, 1);
    w32(&mut b, clip + 0x58, key);
    w64(&mut b, clip + 0x48, vaddr(at));
    w64(&mut b, clip + 0x40, vaddr(at + tags - props));
    w64(&mut b, clip + 0x68, vaddr(section));
    w64(&mut b, slot, vaddr(node));
    let n = r32(&b, 0x58)?;
    w32(&mut b, 0x58, n + 1);
    // one more window binds each of its animations
    for w in &sec.windows {
        let at = w.anim.unwrap();
        let n = r32(&b, at + 0x10)?;
        w32(&mut b, at + 0x10, n + 1);
    }
    Ok(b)
}

/// `d` with the clips the edits make new in it.
pub fn with_new_clips(mut d: Dict, edits: &[ClipEdit]) -> Result<Dict> {
    for e in edits {
        if let Some(of) = &e.from {
            let bytes = add_clip(&d, of, &e.clip)?;
            d = Dict::from_bytes(&d.id, bytes)?;
        }
    }
    Ok(d)
}

/// The clip's own movement with left and right changed, by clip seconds.
fn mirrored(d: &ClipDictionary, c: &sa::Clip, skel: &sixng_core::pedskel::PedSkeleton) -> Result<Imported> {
    let mut nodes: HashMap<u32, NodeAnim> = HashMap::new();
    for t in sa::clip_tracks(d, c) {
        let Some(&i) = skel.by_hash.get(&t.bone) else { continue };
        let b = &skel.bones[i];
        let n = nodes.entry(t.bone).or_insert_with(|| NodeAnim { rest_t: b.translation, rest_r: qnorm(b.rotation), t: None, r: None });
        match t.kind {
            track::ROTATION => n.r = Some((t.times, t.values)),
            track::TRANSLATION => n.t = Some((t.times, t.values)),
            _ => {}
        }
    }
    let nodes = motion::mirror(&nodes, skel, c.duration)?;
    let mover = sa::clip_mover(d, c);
    let of = |kind: u32, none: [f32; 4], flip: fn([f32; 4]) -> [f32; 4]| -> Keys {
        mover.iter().find(|t| t.kind == kind && !t.times.is_empty()).map_or((vec![0.0], vec![none]), |t| (t.times.clone(), t.values.iter().map(|&v| flip(v)).collect()))
    };
    let mover = (of(track::MOVER_TRANSLATION, [0.0; 4], |v| [-v[0], v[1], v[2], v[3]]), of(track::MOVER_ROTATION, [0.0, 0.0, 0.0, 1.0], motion::flip));
    Ok(Imported { nodes, root: None, split: false, path: Vec::new(), mover: Some(mover) })
}

/// A copy of the animation at `at` at the end of `b`, in its dictionary's map under a new name: (where, key, name).
fn copy_animation(b: &mut Vec<u8>, d: &Dict, at: usize, clip: &str, taken: &mut Vec<u32>) -> Result<(usize, u32, String)> {
    let ra = d.raw.anims.iter().find(|a| a.at == at).context("the animation is in no map")?;
    let old = str_field(&d.bytes, at + 0x30).unwrap_or_else(|| format!("anim_{:08x}", ra.key));
    let short = old.rsplit(['/', ':']).next().unwrap_or(&old).trim_end_matches(".anim").to_string();
    let prefix = old.strip_suffix(&format!("{short}.anim")).unwrap_or("");
    let (mut name, mut n) = (format!("{short}_{clip}"), 1);
    while taken.contains(&joaat(&name)) {
        n += 1;
        name = format!("{short}_{clip}_{n}");
    }
    let key = joaat(&name);
    taken.push(key);
    // the struct: from +0x00 up to its name's text, or 0x70 bytes when the text is elsewhere
    pad16(b);
    let size = 0x70;
    let copy = b.len();
    b.extend_from_slice(&d.bytes[at..at + size]);
    pad16(b);
    let text = b.len();
    let full = format!("{prefix}{name}.anim");
    b.extend_from_slice(full.as_bytes());
    b.push(0);
    pad16(b);
    // the name field: a pointer, its length and room
    b[copy + 0x30..copy + 0x40].fill(0);
    w64(b, copy + 0x30, vaddr(text));
    w16(b, copy + 0x38, full.len() as u16);
    w16(b, copy + 0x3a, (full.len() + 1) as u16);
    // one window uses it
    w32(b, copy + 0x10, 2);
    // a node of its dictionary's map, first in its bucket
    let ad = ra.dict;
    let buckets = ptr(&d.bytes, ad + 0x48).context("the animation map has no buckets")?;
    let nb = r16(&d.bytes, ad + 0x50)? as usize;
    let slot = buckets + 8 * (key as usize % nb);
    let head = u64::from_le_bytes(b[slot..slot + 8].try_into().unwrap());
    let node = b.len();
    b.extend_from_slice(&[0u8; 32]);
    w32(b, node, key);
    w64(b, node + 8, vaddr(copy));
    w64(b, node + 16, head);
    w64(b, slot, vaddr(node));
    let count = r32(b, ad + 0x58)?;
    w32(b, ad + 0x58, count + 1);
    Ok((copy, key, full))
}

// ---- a clip on a character ---------------------------------------------------------------------------------------

/// `glb` with the clip `clip` of `d` as its one glTF animation (nodes matched by joaat of their names), written to
/// `out`. With `root_motion` the mover's way goes on the skeleton's root, as SixNG's export puts it.
pub fn add_animation(glb: &Path, d: &ClipDictionary, clip: &str, root_motion: bool, out: &Path) -> Result<Value> {
    let c = d
        .clips
        .iter()
        .find(|c| full(&c.name).eq_ignore_ascii_case(clip) || c.name.eq_ignore_ascii_case(clip))
        .or_else(|| d.clips.iter().find(|c| c.short_name().eq_ignore_ascii_case(clip)))
        .with_context(|| format!("{} has no clip {clip:?}", d.name))?;
    ensure!(c.kind == 1 && !c.bindings.is_empty(), "{} binds no animation that can be read", c.short_name());
    let bytes = std::fs::read(glb).with_context(|| format!("reading {}", glb.display()))?;
    ensure!(bytes.len() > 20 && &bytes[0..4] == b"glTF", "{} is not a GLB", glb.display());
    let jlen = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut doc: Value = serde_json::from_slice(&bytes[20..20 + jlen])?;
    let mut bin: Vec<u8> = if bytes.len() > 20 + jlen + 8 { bytes[20 + jlen + 8..].to_vec() } else { Vec::new() };
    let nodes = doc["nodes"].as_array().cloned().unwrap_or_default();
    let mut by_hash: HashMap<u32, usize> = HashMap::new();
    for (i, n) in nodes.iter().enumerate() {
        if let Some(name) = n["name"].as_str() {
            by_hash.entry(joaat(name)).or_insert(i);
        }
    }
    let root = by_hash.get(&joaat("SKEL_ROOT")).copied();
    // (node, path) -> (times, values in glTF space)
    let mut channels: BTreeMap<(usize, &'static str), (Vec<f32>, Vec<[f32; 4]>)> = BTreeMap::new();
    let mut unmatched = 0;
    for t in sa::clip_tracks(d, c) {
        let Some(&node) = by_hash.get(&t.bone) else {
            unmatched += 1;
            continue;
        };
        let (path, values): (&str, Vec<[f32; 4]>) = match t.kind {
            track::ROTATION => ("rotation", t.values.iter().map(|q| yupq(qnorm(*q))).collect()),
            track::TRANSLATION => ("translation", t.values.iter().map(|v| { let y = yup3([v[0], v[1], v[2]]); [y[0], y[1], y[2], 0.0] }).collect()),
            _ => continue,
        };
        channels.insert((node, path), (t.times, values));
    }
    let mut moved = None;
    if let (true, Some(root)) = (root_motion, root) {
        let mover = sa::clip_mover(d, c);
        if !mover.is_empty() {
            // the root's own pose at rest (glTF space; a node given by a matrix is taken as at the origin)
            let rest = |k: &str, d: [f32; 4]| -> [f32; 4] {
                nodes[root][k].as_array().map_or(d, |a| std::array::from_fn(|i| a.get(i).and_then(|x| x.as_f64()).map_or(d[i], |x| x as f32)))
            };
            let rest_t = rest("translation", [0.0; 4]);
            let rest_r = rest("rotation", [0.0, 0.0, 0.0, 1.0]);
            let own_t = channels.remove(&(root, "translation"));
            let own_r = channels.remove(&(root, "rotation"));
            let mut times: Vec<f32> = mover.iter().flat_map(|m| m.times.iter().copied()).chain(own_t.iter().chain(own_r.iter()).flat_map(|k| k.0.iter().copied())).collect();
            times.sort_by(f32::total_cmp);
            times.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
            let (mut tv, mut rv) = (Vec::new(), Vec::new());
            for &t in &times {
                let (p, q) = sa::mover_at(&mover, t);
                let (p, q) = (yup3(p), yupq(q));
                let t0 = own_t.as_ref().map_or(rest_t, |k| sample_keys(k, t, false));
                let r0 = own_r.as_ref().map_or(rest_r, |k| sample_keys(k, t, true));
                let m = rotate(q, [t0[0], t0[1], t0[2]]);
                tv.push([p[0] + m[0], p[1] + m[1], p[2] + m[2], 0.0]);
                rv.push(qnorm(qmul(q, qnorm(r0))));
            }
            let (p, q) = sa::mover_at(&mover, c.duration);
            moved = Some(json!({ "metres": (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt(), "turnDegrees": (2.0 * q[2].atan2(q[3])).to_degrees() }));
            channels.insert((root, "translation"), (times.clone(), tv));
            channels.insert((root, "rotation"), (times, rv));
        }
    }
    ensure!(!channels.is_empty(), "none of the clip's bones is in the model");
    // append the keys to the binary chunk
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let mut views = doc["bufferViews"].as_array().cloned().unwrap_or_default();
    let mut accessors = doc["accessors"].as_array().cloned().unwrap_or_default();
    let mut samplers = Vec::new();
    let mut chans = Vec::new();
    let mut time_acc: HashMap<Vec<u32>, usize> = HashMap::new();
    let mut push = |bin: &mut Vec<u8>, data: Vec<u8>| -> usize {
        let at = bin.len();
        bin.extend_from_slice(&data);
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        views.push(json!({ "buffer": 0, "byteOffset": at, "byteLength": data.len() }));
        views.len() - 1
    };
    for ((node, path), (times, values)) in &channels {
        if times.is_empty() || times.len() != values.len() {
            continue;
        }
        let key: Vec<u32> = times.iter().map(|t| t.to_bits()).collect();
        let input = match time_acc.get(&key) {
            Some(&i) => i,
            None => {
                let v = push(&mut bin, times.iter().flat_map(|t| t.to_le_bytes()).collect());
                accessors.push(json!({ "bufferView": v, "componentType": 5126, "count": times.len(), "type": "SCALAR", "min": [times[0]], "max": [times[times.len() - 1]] }));
                time_acc.insert(key, accessors.len() - 1);
                accessors.len() - 1
            }
        };
        let n = if *path == "rotation" { 4 } else { 3 };
        let v = push(&mut bin, values.iter().flat_map(|x| x[..n].iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>()).collect());
        accessors.push(json!({ "bufferView": v, "componentType": 5126, "count": values.len(), "type": if n == 4 { "VEC4" } else { "VEC3" } }));
        samplers.push(json!({ "input": input, "output": accessors.len() - 1, "interpolation": "LINEAR" }));
        chans.push(json!({ "sampler": samplers.len() - 1, "target": { "node": node, "path": path } }));
    }
    // the pictures lie beside the character's own file: they go into this one
    for image in doc["images"].as_array_mut().into_iter().flatten() {
        let Some(uri) = image["uri"].as_str().filter(|u| !u.starts_with("data:")) else { continue };
        let at = glb.parent().unwrap_or(Path::new("")).join(uri);
        let data = std::fs::read(&at).with_context(|| format!("reading {}", at.display()))?;
        let kind = if data.starts_with(&[0x89, b'P', b'N', b'G']) { "image/png" } else { "image/jpeg" };
        let v = push(&mut bin, data);
        *image = json!({ "bufferView": v, "mimeType": kind });
    }
    doc["bufferViews"] = json!(views);
    doc["accessors"] = json!(accessors);
    doc["animations"] = json!([{ "name": format!("{}/{}", d.name, c.short_name()), "samplers": samplers, "channels": chans }]);
    if doc["buffers"].as_array().is_none_or(|a| a.is_empty()) {
        doc["buffers"] = json!([{}]);
    }
    doc["buffers"][0]["byteLength"] = json!(bin.len());
    write_glb(out, &doc, &bin)?;
    Ok(json!({ "glb": out, "clip": c.short_name(), "seconds": c.duration, "channels": chans.len(), "unmatchedTracks": unmatched, "rootMotion": moved }))
}

fn write_glb(out: &Path, doc: &Value, bin: &[u8]) -> Result<()> {
    let mut j = serde_json::to_vec(doc)?;
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    let mut f = Vec::with_capacity(28 + j.len() + bin.len());
    f.extend_from_slice(b"glTF");
    f.extend_from_slice(&2u32.to_le_bytes());
    f.extend_from_slice(&((12 + 8 + j.len() + 8 + bin.len()) as u32).to_le_bytes());
    f.extend_from_slice(&(j.len() as u32).to_le_bytes());
    f.extend_from_slice(b"JSON");
    f.extend_from_slice(&j);
    f.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    f.extend_from_slice(b"BIN\0");
    f.extend_from_slice(bin);
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p)?;
    }
    // aside, then in place: a viewer never reads half a file
    let tmp = out.with_extension("glb.part");
    std::fs::write(&tmp, &f).with_context(|| format!("writing {}", tmp.display()))?;
    std::fs::rename(&tmp, out).with_context(|| format!("writing {}", out.display()))?;
    Ok(())
}

// ---- the mod file ------------------------------------------------------------------------------------------------

/// Where a dictionary of anim.rpf goes in a mod folder: its entry path from the real table of contents.
pub fn entry_path(reader: &toc::Reader, game: &Path, id: &str) -> Result<String> {
    let offset = id.strip_prefix("anim.rpf@").and_then(|h| u64::from_str_radix(h, 16).ok()).with_context(|| format!("{id} is not a dictionary of anim.rpf"))?;
    let rows = toc::list(reader, &game.join(ARCHIVE), ARCHIVE)?;
    rows.into_iter().find(|(_, s)| *s == Some(offset)).map(|(t, _)| t.path).with_context(|| format!("no entry of anim.rpf starts at {offset:#x}"))
}

/// The plan's clips changed, written as `<out>/<entry path>`, and read back.
pub fn build(game: &Path, work: &Path, names: Option<PathBuf>, plan: &Plan, out: &Path) -> Result<Value> {
    let d = Dict::load(game, work, &plan.dictionary)?;
    let stock_bytes = d.bytes.clone();
    let d = with_new_clips(d, &plan.clips)?;
    let (mut bytes, report) = apply(game, &d, &plan.clips)?;
    if bytes.len() != stock_bytes.len() {
        bytes.resize(bytes.len().next_multiple_of(0x1_0000), 0);
    }
    let again = Dict::from_bytes(&d.id, bytes.clone()).context("the changed dictionary doesn't read back")?;
    ensure!(again.parsed.clips.len() == d.parsed.clips.len(), "the changed dictionary lost a clip");
    let reader = toc::Reader::new(game, names)?;
    let entry = entry_path(&reader, game, &d.id)?;
    // what the game has there must be what was changed
    let stock = toc::read(&reader, &game.join(ARCHIVE), entry.strip_prefix("anim.rpf/").unwrap_or(&entry))?;
    ensure!(stock == stock_bytes, "the entry at {entry} is not the dictionary that was read");
    let at = out.join(entry.split('/').collect::<PathBuf>());
    std::fs::create_dir_all(at.parent().unwrap())?;
    let mut file = bytes.clone();
    file.extend_from_slice(b"VCSVIRT\0");
    file.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
    std::fs::write(&at, &file).with_context(|| format!("writing {}", at.display()))?;
    Ok(json!({ "entry": entry, "file": at, "bytes": bytes.len(), "was": stock_bytes.len(), "clips": report }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(vtype: u32, kind: u32, frames: Vec<[f32; 4]>) -> Lane {
        Lane { bone: 0x1234, kind, vtype, frames }
    }

    /// A dictionary-less check: blocks written here read back (SixNG's reader, through a one-animation dictionary
    /// is in the examples) and every block hash is over the bytes after the header.
    #[test]
    fn a_block_has_its_hash_and_layout() {
        let n = 40;
        let rot: Vec<[f32; 4]> = (0..n).map(|f| qnorm([0.1 * (f as f32 * 0.2).sin(), 0.2, 0.05 * f as f32 / n as f32, 0.95])).collect();
        let pos: Vec<[f32; 4]> = (0..n).map(|f| [f as f32 * 0.01, 0.0, 1.0, 0.0]).collect();
        let still: Vec<[f32; 4]> = vec![[0.5, 0.0, 0.0, 0.0]; n];
        let lanes = vec![lane(0, track::ROTATION, rot), lane(2, track::TRANSLATION, pos), lane(4, 0x2deefadd, still)];
        let (blocks, span) = encode_blocks(&lanes, n).unwrap();
        assert_eq!(blocks.len(), 1);
        assert_eq!(span, 47);
        let b = &blocks[0];
        let size = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        assert_eq!(b.len(), 0x20 + size);
        assert_eq!(u32::from_le_bytes(b[0..4].try_into().unwrap()), block_hash(&b[0x20..]));
        assert_eq!(u32::from_le_bytes(b[0x10..0x14].try_into().unwrap()) as usize, b.len());
        assert_eq!((b[0x1e], b[0x1f]), (11, 0));
    }

    #[test]
    fn long_animations_take_blocks_that_overlap_by_a_frame() {
        let n = 2500;
        let lanes = vec![lane(4, 0x2deefadd, (0..n).map(|f| [f as f32, 0.0, 0.0, 0.0]).collect())];
        let (blocks, span) = encode_blocks(&lanes, n).unwrap();
        assert_eq!(span, 1023);
        let frames: usize = blocks.iter().map(|b| u16::from_le_bytes(b[0x16..0x18].try_into().unwrap()) as usize).sum();
        assert_eq!(frames - (blocks.len() - 1), n);
    }

    #[test]
    fn clips_of_one_name_are_told_apart() {
        let n = called(&["pack:/a@jason@walk@neutral/move.clip", "pack:/a@jason@walk_slow@neutral/move.clip", "pack:/a@jason@walk@neutral/stop.clip"]);
        assert_eq!(n[0], ("a@jason@walk@neutral/move".into(), "move (walk)".into()));
        assert_eq!(n[1], ("a@jason@walk_slow@neutral/move".into(), "move (walk_slow)".into()));
        assert_eq!(n[2], ("stop".into(), "stop".into()));
        assert_eq!(called(&["pack:/idle.clip"]), [("idle".to_string(), "idle".to_string())]);
        assert!(called(&[]).is_empty());
    }

    #[test]
    fn a_pose_goes_from_key_to_key_and_stays() {
        let turn = |a: f32| [0.0, (a / 2.0).sin(), 0.0, (a / 2.0).cos()];
        let key = |at: f32, a: f32| PoseKey { bone: "SKEL_Head".into(), at, turn: turn(a), way: [0.0, at, 0.0] };
        let p = Pose::new(&[key(2.0, 1.0), key(1.0, 0.0)]).unwrap();
        let l = |kind| Lane { bone: joaat("SKEL_Head"), kind, vtype: 0, frames: vec![] };
        // a turn about glTF's up is one about RAGE's
        let angle = |t: f32| yaw(p.at(&l(track::ROTATION), t).unwrap());
        assert!(angle(0.0).abs() < 1e-5 && (angle(1.5) - 0.5).abs() < 1e-3 && (angle(9.0) - 1.0).abs() < 1e-5);
        assert!(angle(1.1) < 0.05);
        assert!((p.at(&l(track::TRANSLATION), 1.5).unwrap()[2] - 1.5).abs() < 1e-5);
        assert!(p.at(&Lane { bone: 1, kind: track::ROTATION, vtype: 0, frames: vec![] }, 0.0).is_none());
    }

    /// Real data, read only: `VCS_GAME=<game> VCS_WORK=<work with anim.rpf indexed> VCS_STEP=<every n-th dictionary>
    /// cargo test --release real_dictionaries -- --ignored --nocapture`. Checks every block hash of the game's own
    /// animations, writes every clip that can be changed again as it is and reads it back with SixNG's reader
    /// (the largest difference by kind), and checks that a trim and a speed land where the windows say.
    #[test]
    #[ignore]
    fn real_dictionaries() {
        let (Ok(game), Ok(work)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK")) else { return };
        let step: usize = std::env::var("VCS_STEP").ok().and_then(|s| s.parse().ok()).unwrap_or(50);
        let (game, work) = (Path::new(&game), Path::new(&work));
        let all = sa::dictionaries(game, work).unwrap();
        let (mut hashes, mut bad_hashes, mut clips, mut refused, mut failed) = (0usize, 0usize, 0usize, 0usize, Vec::new());
        // largest error: quaternion (degrees), metres, other; and the worst clip for each
        let mut worst = [(0f32, String::new()), (0f32, String::new()), (0f32, String::new())];
        let mut trims = 0;
        let mut jumps = 0;
        for de in all.iter().step_by(step) {
            let Ok(d) = Dict::load(game, work, &de.id) else { continue };
            for a in &d.raw.anims {
                let Some(bl) = ptr(&d.bytes, a.at + 0x50) else { continue };
                for k in 0..r16(&d.bytes, a.at + 0x58).unwrap() as usize {
                    let Some(o) = ptr(&d.bytes, bl + 8 * k) else { continue };
                    let size = r32(&d.bytes, o + 4).unwrap() as usize;
                    hashes += 1;
                    if block_hash(&d.bytes[o + 0x20..o + 0x20 + size]) != r32(&d.bytes, o).unwrap() {
                        bad_hashes += 1;
                    }
                }
            }
            for c in &d.raw.clips {
                if refusal(c, &d.raw).is_some() {
                    refused += 1;
                    continue;
                }
                let Some(before) = d.parsed.clips.iter().find(|p| p.name == c.name) else { continue };
                if before.duration <= 0.0 {
                    continue;
                }
                clips += 1;
                let edit = ClipEdit { clip: full(&c.name).to_string(), rewrite: true, ..Default::default() };
                let after = match apply(Path::new(&game), &d, &[edit]).and_then(|(b, _)| Dict::from_bytes(&d.id, b)) {
                    Ok(x) => x,
                    Err(e) => {
                        failed.push(format!("{}/{}: {e:#}", d.name, c.short()));
                        continue;
                    }
                };
                let now = after.parsed.clips.iter().find(|p| p.name == c.name).unwrap();
                assert!((now.duration - before.duration).abs() < 1e-4, "{}: length {} -> {}", c.short(), before.duration, now.duration);
                // both on the clip's time line, through the windows
                for (bw, aw) in before.bindings.iter().zip(&now.bindings) {
                    let (ba, aa) = (&d.parsed.animations[bw.animation], &after.parsed.animations[aw.animation]);
                    for tr in &ba.tracks {
                        let Some(tn) = aa.tracks.iter().find(|t| t.bone == tr.bone && t.kind == tr.kind) else {
                            failed.push(format!("{}/{}: a track went missing", d.name, c.short()));
                            continue;
                        };
                        if tr.frames.len() < ba.frames {
                            continue;
                        }
                        // the same frames as before, so anywhere on the clip, between frames too
                        for i in 0..=40 {
                            let ct = before.duration * i as f32 / 40.0;
                            let rb = if bw.rate.abs() > 1e-6 { bw.rate } else { 1.0 };
                            let x = sample_track(ba, tr, bw.start + ct * rb);
                            let y = sample_track(aa, tn, aw.start + ct * aw.rate);
                            // a quaternion track that jumps more than 60 degrees in a frame has no one way between the two
                            let u = bw.start + ct * rb;
                            let fi = ((u / ba.duration.max(1e-6)) * (ba.frames - 1) as f32).floor().max(0.0) as usize;
                            if tr.value == ValueType::Quaternion && fi + 1 < tr.frames.len() {
                                let (p, q) = (tr.frames[fi], tr.frames[fi + 1]);
                                let dot = p.iter().zip(&q).map(|(a, b)| a * b).sum::<f32>().abs().min(1.0);
                                if 2.0 * dot.acos().to_degrees() > 60.0 && (u * (ba.frames - 1) as f32 / ba.duration - fi as f32) > 1e-3 {
                                    jumps += 1;
                                    continue;
                                }
                            }
                            let (slot, err) = if tr.value == ValueType::Quaternion {
                                let dot = x.iter().zip(&y).map(|(p, q)| p * q).sum::<f32>().abs().min(1.0);
                                (0, 2.0 * dot.acos().to_degrees())
                            } else if tr.kind == track::TRANSLATION || tr.kind == track::MOVER_TRANSLATION {
                                (1, (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max))
                            } else {
                                (2, (0..4).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max))
                            };
                            if err > worst[slot].0 {
                                worst[slot] = (err, format!("{}/{} {:08x}/{:08x} at {ct:.3}s", d.name, c.short(), tr.bone, tr.kind));
                            }
                        }
                    }
                }
                // a trim and a speed: the windows only
                if trims < 200 && before.duration > 0.5 {
                    let edit = ClipEdit { clip: full(&c.name).to_string(), start: Some(0.1), end: Some(before.duration - 0.1), speed: Some(2.0), ..Default::default() };
                    let (b, _) = apply(Path::new(&game), &d, &[edit]).unwrap();
                    let t = Dict::from_bytes(&d.id, b).unwrap();
                    let now = t.parsed.clips.iter().find(|p| p.name == c.name).unwrap();
                    assert!((now.duration - (before.duration - 0.2) / 2.0).abs() < 1e-4);
                    for (bw, tw) in before.bindings.iter().zip(&now.bindings) {
                        let rb = if bw.rate.abs() > 1e-6 { bw.rate } else { 1.0 };
                        assert!((tw.start - (bw.start + 0.1 * rb)).abs() < 1e-4 && (tw.rate - 2.0 * rb).abs() < 1e-5);
                    }
                    trims += 1;
                }
            }
        }
        println!("block hashes: {hashes} read, {bad_hashes} not matching");
        println!("clips written again: {clips} ({refused} not changeable, {} failed)", failed.len());
        for f in failed.iter().take(10) {
            println!("  failed: {f}");
        }
        println!("largest difference: rotation {:.4} deg ({}), translation {:.5} m ({}), other {:.5} ({})", worst[0].0, worst[0].1, worst[1].0, worst[1].1, worst[2].0, worst[2].1);
        println!("trims and speeds checked: {trims}; samples between frames 60+ degrees apart left out: {jumps}");
        assert_eq!(bad_hashes, 0);
        assert!(failed.is_empty());
    }

    /// What the dictionaries with `VCS_WORD` in their name move: how many clips each track is in, and how far it goes at most. Only looks.
    #[test]
    #[ignore]
    fn what_clips_move() {
        let (Ok(game), Ok(work), Ok(word)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK"), std::env::var("VCS_WORD")) else { return };
        let (game, work) = (Path::new(&game), Path::new(&work));
        let _people = crate::people::People::open(game, work).unwrap();
        let skel = sixng_core::pedskel::get(game, false).unwrap();
        let all = sa::dictionaries(game, work).unwrap();
        let mut of: BTreeMap<(u32, u32), (usize, f32)> = BTreeMap::new();
        let (mut n, mut clips) = (0, 0);
        for de in all.iter().filter(|d| d.name.contains(&word)) {
            let Ok(d) = Dict::load(game, work, &de.id) else { continue };
            n += 1;
            clips += d.parsed.clips.len();
            for a in &d.parsed.animations {
                for t in &a.tracks {
                    let far = t.frames.iter().map(|f| {
                        let g = t.frames[0];
                        if t.kind == track::ROTATION { f.iter().zip(&g).map(|(a, b)| a * b).sum::<f32>().abs().min(1.0).acos().to_degrees() * 2.0 } else { f.iter().zip(&g).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max) }
                    }).fold(0.0, f32::max);
                    let e = of.entry((t.bone, t.kind)).or_default();
                    *e = (e.0 + 1, e.1.max(far));
                }
            }
        }
        println!("{n} dictionaries, {clips} clips");
        let mut of: Vec<_> = of.into_iter().collect();
        of.sort_by_key(|x| std::cmp::Reverse(x.1.0));
        for ((b, k), (c, far)) in of {
            println!("{c:6} {b:08x} {} kind {k} up to {far:.3}", skel.by_hash.get(&b).map_or("?", |&i| skel.bones[i].name.as_str()));
        }
    }

    /// `VCS_DICT=<name> VCS_CLIP=<clip>`: one clip's windows and its values before and after a rewrite.
    #[test]
    #[ignore]
    fn one_clip() {
        let (Ok(game), Ok(work), Ok(dn), Ok(cn)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK"), std::env::var("VCS_DICT"), std::env::var("VCS_CLIP")) else { return };
        let d = Dict::load(Path::new(&game), Path::new(&work), &dn).unwrap();
        let c = find_clip(&d.raw, &cn).unwrap();
        let before = d.parsed.clips.iter().find(|p| p.name == c.name).unwrap();
        println!("clip {} {}s", c.short(), before.duration);
        for (w, bd) in c.sections[0].windows.iter().zip(&before.bindings) {
            let a = &d.parsed.animations[bd.animation];
            println!("window start {} end {} rate {} | anim {} frames {} dur {} tracks {} | binding start {} end {} rate {}", w.start, w.end, w.rate, a.name, a.frames, a.duration, a.tracks.len(), bd.start, bd.end, bd.rate);
        }
        let (b, rep) = apply(Path::new(&game), &d, &[ClipEdit { clip: cn.clone(), rewrite: true, ..Default::default() }]).unwrap();
        println!("{}", serde_json::to_string(&rep).unwrap());
        let after = Dict::from_bytes(&d.id, b).unwrap();
        let now = after.parsed.clips.iter().find(|p| p.name == c.name).unwrap();
        let bone: u32 = std::env::var("VCS_BONE").ok().and_then(|x| u32::from_str_radix(&x, 16).ok()).unwrap_or(0);
        for (bw, aw) in before.bindings.iter().zip(&now.bindings) {
            let (ba, aa) = (&d.parsed.animations[bw.animation], &after.parsed.animations[aw.animation]);
            println!("after: anim {} frames {} dur {} | start {} end {} rate {}", aa.name, aa.frames, aa.duration, aw.start, aw.end, aw.rate);
            for tr in ba.tracks.iter().filter(|t| t.bone == bone) {
                let tn = aa.tracks.iter().find(|t| t.bone == tr.bone && t.kind == tr.kind).unwrap();
                let tail: Vec<String> = (tr.frames.len().saturating_sub(0)..tr.frames.len()).map(|f| format!("{:?}", tr.frames[f])).collect();
                let _ = tail;
                let f0 = ((bw.end) / ba.duration * (ba.frames - 1) as f32) as usize;
                for f in f0.saturating_sub(4)..(f0 + 3).min(tr.frames.len()) { println!("    src frame {f}: {:?}", tr.frames[f]); }
                for f in tn.frames.len().saturating_sub(5)..tn.frames.len() { println!("    new frame {f}: {:?}", tn.frames[f]); }
                for i in 0..=10 {
                    let ct = before.duration * i as f32 / 10.0;
                    let rb = if bw.rate.abs() > 1e-6 { bw.rate } else { 1.0 };
                    let fi = ((bw.start + ct * rb) / ba.duration * (ba.frames - 1) as f32) as usize;
                    println!("  {:08x} {:.3}s src frame {fi}: {:?} -> {:?}", tr.kind, ct, sample_track(ba, tr, bw.start + ct * rb), sample_track(aa, tn, aw.start + ct * aw.rate));
                }
            }
        }
    }

    /// `VCS_GLB=<a character GLB from this app> VCS_DICT=<dictionary> VCS_CLIP=<clip with root motion>`: in place,
    /// loop, and a clip put on the character as glTF and imported back onto itself.
    #[test]
    #[ignore]
    fn edits_real() {
        let (Ok(game), Ok(work), Ok(glb), Ok(dn), Ok(cn)) = (std::env::var("VCS_GAME"), std::env::var("VCS_WORK"), std::env::var("VCS_GLB"), std::env::var("VCS_DICT"), std::env::var("VCS_CLIP")) else { return };
        let d = Dict::load(Path::new(&game), Path::new(&work), &dn).unwrap();
        let before = d.parsed.clip(&cn).unwrap().clone();
        let len = before.duration;
        let clip_of = |b: Vec<u8>| { let x = Dict::from_bytes(&d.id, b).unwrap(); let c = x.parsed.clip(&cn).unwrap().clone(); (x, c) };

        // in place: the mover stays where it starts
        let (x, c) = clip_of(apply(Path::new(&game), &d, &[ClipEdit { clip: cn.clone(), in_place: true, ..Default::default() }]).unwrap().0);
        let mover = sa::clip_mover(&x.parsed, &c);
        assert!(!mover.is_empty());
        let still = (0..=20).map(|i| { let (p, q) = sa::mover_at(&mover, len * i as f32 / 20.0); p.iter().map(|v| v.abs()).fold(0.0f32, f32::max).max((1.0 - q[3].abs()) * 10.0) }).fold(0.0f32, f32::max);
        let (p, _) = sa::mover_at(&sa::clip_mover(&d.parsed, &before), len);
        println!("in place: the mover moves {still:.6} (it moved {:.3} m before)", (p[0] * p[0] + p[1] * p[1]).sqrt());
        assert!(still < 1e-3);

        // loop: the last frame is the first
        let (x, c) = clip_of(apply(Path::new(&game), &d, &[ClipEdit { clip: cn.clone(), loop_blend: Some(0.3), ..Default::default() }]).unwrap().0);
        let tracks = sa::clip_tracks(&x.parsed, &c);
        let mut worst = 0f32;
        for t in &tracks {
            let (a, b) = (t.values[0], t.values[t.values.len() - 1]);
            let e = if t.kind == track::ROTATION { 2.0 * a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs().min(1.0).acos().to_degrees() } else { (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) * 100.0 };
            worst = worst.max(e);
        }
        println!("loop: last frame against the first, worst {worst:.4} (degrees, or cm)");
        assert!(worst < 0.2);

        // export to glTF on the character, import back
        let out = std::env::temp_dir().join("vcs_anim_round_trip.glb");
        let r = add_animation(Path::new(&glb), &d.parsed, &cn, true, &out).unwrap();
        println!("export: {r}");
        let (bytes, rep) = apply(Path::new(&game), &d, &[ClipEdit { clip: cn.clone(), import: Some(Import { file: out.clone(), animation: None, bones: HashMap::new(), female: false }), ..Default::default() }]).unwrap();
        println!("import: {}", serde_json::to_string(&rep).unwrap());
        let (x, c) = clip_of(bytes);
        assert!((c.duration - len).abs() < 0.05, "{} vs {len}", c.duration);
        let doc = gltf::Gltf::open(&out).unwrap();
        let named: std::collections::HashSet<u32> = doc.nodes().filter_map(|n| n.name().map(joaat)).collect();
        let (old, new) = (sa::clip_tracks(&d.parsed, &before), sa::clip_tracks(&x.parsed, &c));
        let at = |t: &sa::ClipTrack, s: f32, q: bool| sample_keys(&(t.times.clone(), t.values.clone()), s, q);
        let (mut rot, mut pos, mut n) = ((0f32, 0u32), (0f32, 0u32), 0);
        let root = joaat("SKEL_ROOT");
        let (mo, mn) = (sa::clip_mover(&d.parsed, &before), sa::clip_mover(&x.parsed, &c));
        for o in old.iter().filter(|t| t.bone != root && named.contains(&t.bone) && (t.kind == track::ROTATION || t.kind == track::TRANSLATION)) {
            let Some(m) = new.iter().find(|t| t.bone == o.bone && t.kind == o.kind) else { continue };
            n += 1;
            for i in 0..=30 {
                let s = len * i as f32 / 30.0;
                let (a, b) = (at(o, s, o.kind == track::ROTATION), at(m, s, o.kind == track::ROTATION));
                if o.kind == track::ROTATION {
                    let e = 2.0 * a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs().min(1.0).acos().to_degrees();
                    if e > rot.0 { rot = (e, o.bone); }
                } else {
                    let e = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
                    if e > pos.0 { pos = (e, o.bone); }
                }
            }
        }
        // the root where it ends up in the world: the mover, then the root's own track
        let world = |tr: &[sa::ClipTrack], mv: &[sa::ClipTrack], s: f32| -> ([f32; 3], [f32; 4]) {
            let (mp, mq) = sa::mover_at(mv, s);
            let p = tr.iter().find(|t| t.bone == root && t.kind == track::TRANSLATION).map_or([0.0; 4], |t| at(t, s, false));
            let q = tr.iter().find(|t| t.bone == root && t.kind == track::ROTATION).map_or([0.0, 0.0, 0.0, 1.0], |t| at(t, s, true));
            let m = rotate(mq, [p[0], p[1], p[2]]);
            ([mp[0] + m[0], mp[1] + m[1], mp[2] + m[2]], qnorm(qmul(mq, q)))
        };
        let (mut root_pos, mut root_rot) = (0f32, 0f32);
        for i in 0..=30 {
            let s = len * i as f32 / 30.0;
            let ((p, q), (p2, q2)) = (world(&old, &mo, s), world(&new, &mn, s));
            root_pos = root_pos.max((0..3).map(|k| (p[k] - p2[k]).abs()).fold(0.0, f32::max));
            root_rot = root_rot.max(2.0 * q.iter().zip(&q2).map(|(a, b)| a * b).sum::<f32>().abs().min(1.0).acos().to_degrees());
        }
        let ((pe, _), (pe2, _)) = (sa::mover_at(&mo, len), sa::mover_at(&mn, len));
        let way = ((pe[0] - pe2[0]).powi(2) + (pe[1] - pe2[1]).powi(2)).sqrt();
        let sway = (0..=30).map(|i| { let s = len * i as f32 / 30.0; let (_, q) = sa::mover_at(&mn, s); yaw(q).abs().to_degrees() }).fold(0.0f32, f32::max);
        let sway_before = (0..=30).map(|i| { let s = len * i as f32 / 30.0; let (_, q) = sa::mover_at(&mo, s); yaw(q).abs().to_degrees() }).fold(0.0f32, f32::max);
        let root_yaw = (0..=30).map(|i| { let s = len * i as f32 / 30.0; let (_, q) = world(&old, &mo, s); let (_, q0) = world(&old, &mo, 0.0); (yaw(q) - yaw(q0)).abs().to_degrees() }).fold(0.0f32, f32::max);
        println!("  the game's mover turns at most {sway_before:.3} deg; the root's facing in the world swings {root_yaw:.3} deg");
        for bd in &before.bindings {
            let a = &d.parsed.animations[bd.animation];
            let fps = (a.frames - 1) as f32 / a.duration;
            let has = a.tracks.iter().any(|t| t.bone == rot.1);
            println!("  window start {:.4} = frame {:.3} at {fps:.1} fps, rate {}, has the worst bone: {has}", bd.start, bd.start * fps, bd.rate);
        }
        if let Some(o) = old.iter().find(|t| t.bone == rot.1 && t.kind == track::ROTATION) {
            let fast = o.values.windows(2).zip(o.times.windows(2)).map(|(v, t)| 2.0 * v[0].iter().zip(&v[1]).map(|(a, b)| a * b).sum::<f32>().abs().min(1.0).acos().to_degrees() / (t[1] - t[0])).fold(0.0f32, f32::max);
            println!("  the worst bone turns up to {fast:.0} deg/s");
            let m = new.iter().find(|t| t.bone == rot.1 && t.kind == track::ROTATION).unwrap();
            println!("  old keys {} from {:.4}, new keys {} from {:.4}", o.times.len(), o.times[0], m.times.len(), m.times[0]);
            for i in 0..=30 { let s = len * i as f32 / 30.0; let (a, b) = (at(o, s, true), at(m, s, true)); println!("    {s:.3}: {:?} {:?} {:.3}", a, b, 2.0 * a.iter().zip(&b).map(|(x, y)| x * y).sum::<f32>().abs().min(1.0).acos().to_degrees()); }
        }
        println!("round trip over {n} bone tracks: rotation {:.4} deg (bone {:08x}), translation {:.5} m (bone {:08x})", rot.0, rot.1, pos.0, pos.1);
        println!("  root in the world: {root_pos:.5} m, {root_rot:.4} deg; the mover's whole way differs by {way:.4} m; the new mover turns at most {sway:.3} deg");
        assert!(rot.0 < 0.5 && pos.0 < 0.005 && root_pos < 0.005 && root_rot < 0.5 && way < 0.05);
    }
}
