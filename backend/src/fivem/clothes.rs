//! GTA V clothes (the kind made for FiveM): a `.ydd` and its `.ytd`s, read for garment.rs.
//!
//! A model file is a dictionary (RSC7 version 165): its drawables at +0x30, as a car's (fivem.rs). The names say what is
//! what: `mp_m_freemode_01_x^jbib_003_u.ydd` is the fourth top of a pack for men, and `mp_m_freemode_01_x^jbib_diff_003_b_uni.ytd`
//! its second colour. What is worn on the head (`p_head`) stands in the head bone's axes, the rest z up.
//!
//! The files name no bones, only numbers of a skeleton that is the game's own. So the arms, which GTA V holds another way than
//! GTA VI, are found by what hangs on them: the bones whose cloth is off to the side.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

use super::{BASE, Res, geometry, is_a, picture, shaders, stem, textures};
use crate::garment_source::{Arm, FAINT, Part, Picture, Relief, Source, bump, leave_out_clear};

/// What the kinds are and where the Outfit Editor puts them; the rest of a character's isn't clothes.
const KINDS: [(&str, &str, &str); 13] = [
    ("jbib", "Top", "top"), ("accs", "Undershirt", "top"), ("task", "Vest", "outer"), ("lowr", "Legs", "bottom"), ("feet", "Shoes", "feet"),
    ("p_head", "Hat", "hat"), ("berd", "Mask", "mask"), ("teef", "Accessory", "neck"), ("hand", "Bag", ""), ("p_eyes", "Glasses", "shades"), ("uppr", "Arms and gloves", ""),
    ("p_lwrist", "Watch", "bracelet"), ("p_rwrist", "Bracelet", "bracelet"),
];

/// A file's name taken apart: what comes before, the kind, a texture's or a model's, the number, a colour's letter.
#[derive(Debug, PartialEq, Clone, PartialOrd, Eq, Ord)]
struct Name {
    before: String,
    kind: &'static str,
    number: u32,
    colour: Option<String>,
}

fn name_of(p: &Path) -> Option<Name> {
    let s = stem(p).to_lowercase();
    // the kind is a word of its own, the last there is of them
    let (at, kind) = KINDS.iter().filter_map(|k| Some((s.match_indices(k.0).filter(|m| m.0 == 0 || !s.as_bytes()[m.0 - 1].is_ascii_alphanumeric()).last()?.0, k.0))).max()?;
    let mut words = s[at + kind.len()..].strip_prefix('_')?.split('_');
    let first = words.next()?;
    let texture = first == "diff";
    let digits = if texture { words.next()? } else { first };
    let number = digits.parse().ok().filter(|_| digits.len() == 3)?;
    let colour = if texture { Some(words.collect::<Vec<_>>().join("_")).filter(|c| !c.is_empty()) } else { None };
    (texture == colour.is_some()).then(|| Name { before: s[..at].to_owned(), kind, number, colour })
}

fn files(folder: &Path, extension: &str, deep: usize, out: &mut Vec<PathBuf>) {
    let Ok(list) = std::fs::read_dir(folder) else { return };
    for p in list.filter_map(|f| Some(f.ok()?.path())) {
        if p.is_dir() && deep > 0 {
            files(&p, extension, deep - 1, out);
        } else if is_a(&p, extension) {
            out.push(p);
        }
    }
}

/// The clothes in a folder, each with its colours: `file` is what `read` takes.
pub fn list(folder: &Path) -> Result<Value> {
    let (mut models, mut colours) = (Vec::new(), Vec::new());
    files(folder, "ydd", 8, &mut models);
    files(folder, "ytd", 8, &mut colours);
    ensure!(!models.is_empty(), "there are no GTA V clothes (.ydd files) in it");
    models.sort();
    colours.sort();
    let mut of: BTreeMap<(PathBuf, Name), Vec<(String, PathBuf)>> = BTreeMap::new();
    for c in colours {
        if let Some(mut n) = name_of(&c)
            && let Some(colour) = n.colour.take()
        {
            of.entry((c.parent().unwrap_or(folder).to_owned(), n)).or_default().push((colour, c));
        }
    }
    let mut out = Vec::new();
    for m in models {
        let n = name_of(&m);
        let kind = n.as_ref().and_then(|n| KINDS.iter().find(|k| k.0 == n.kind));
        // what isn't worn as clothes in the Outfit Editor is left out; a file with a name of its own is the user's to place
        if kind.is_some_and(|k| k.2.is_empty()) {
            continue;
        }
        let whole = m.to_string_lossy().to_lowercase();
        let body = if whole.contains("mp_f_") || whole.contains("female") { "F" } else if whole.contains("mp_m_") || whole.contains("male") { "M" } else { "" };
        let colours: Vec<Value> = n
            .as_ref()
            .and_then(|n| of.get(&(m.parent().unwrap_or(folder).to_owned(), n.clone())))
            .into_iter()
            .flatten()
            .map(|(c, f)| json!({ "name": c.split('_').next().unwrap_or(c).to_uppercase(), "file": f }))
            .collect();
        let title = match (&n, kind) {
            (Some(n), Some(k)) => format!("{} {}", k.1, n.number + 1),
            _ => stem(&m),
        };
        out.push(json!({ "title": title, "slot": kind.map_or("", |k| k.2), "body": body, "file": m, "colours": colours, "detail": m.file_name().map(|f| f.to_string_lossy()) }));
    }
    Ok(json!({ "garments": out }))
}

/// The model a colour is of, beside it.
fn model_of(ytd: &Path) -> Result<PathBuf> {
    let mut n = name_of(ytd).with_context(|| format!("{} isn't named as the colour of a garment: pick its .ydd", ytd.display()))?;
    n.colour = None;
    let mut all = Vec::new();
    files(ytd.parent().unwrap_or(Path::new("")), "ydd", 0, &mut all);
    all.into_iter().find(|m| name_of(m).as_ref() == Some(&n)).with_context(|| format!("the model of {} isn't beside it", ytd.display()))
}

fn small(p: super::Pixels, blended: bool) -> Rc<Picture> {
    Rc::new(Picture::cut(p.0 as usize, p.1 as usize, &p.2, if blended { FAINT } else { 0 }))
}

/// A garment by its `.ydd`, in its first colour, or by the `.ytd` of a colour.
pub fn read(path: &Path) -> Result<Source> {
    let (ydd, ytd) = if is_a(path, "ytd") { (model_of(path)?, Some(path.to_owned())) } else {
        let first = name_of(path).and_then(|n| {
            let mut all = Vec::new();
            files(path.parent()?, "ytd", 0, &mut all);
            all.sort();
            all.into_iter().find(|c| name_of(c).is_some_and(|c| c.colour.is_some() && Name { colour: None, ..c } == n))
        });
        (path.to_owned(), first)
    };
    let r = Res::read(&ydd, 165, false)?;
    let dress = ytd.map(|t| Res::read(&t, 13, false)).transpose()?;
    let head = name_of(&ydd).is_some_and(|n| n.kind.starts_with("p_"));
    source(&r, dress.as_ref(), head, &stem(&ydd))
}

fn source(r: &Res, dress: Option<&Res>, head: bool, name: &str) -> Result<Source> {
    // the drawable with the most to it: a garment with physics has another of few triangles
    let mut best: Option<(u64, usize, Vec<(usize, super::Geometry)>)> = None;
    for d in r.list(BASE + 0x30)? {
        let mut all = Vec::new();
        let models = r.ptr(d + 0x50)?;
        for model in if models == 0 { Vec::new() } else { r.list(models)? } {
            let shader_of = r.ptr(model + 0x20)?;
            for (g, at) in r.list(model + 8)?.into_iter().enumerate() {
                all.push((if shader_of == 0 { 0 } else { r.u16(shader_of + 2 * g as u64)? as usize }, geometry(r, at)?));
            }
        }
        let n = all.iter().map(|g| g.1.idx.len()).sum::<usize>();
        ensure!(n / 3 <= super::MOST_TRIANGLES, "more than {} triangles", super::MOST_TRIANGLES);
        if best.as_ref().is_none_or(|b| n > b.1) {
            best = Some((d, n, all));
        }
    }
    let (d, _, all) = best.filter(|b| b.1 > 0).context("there is no model in it")?;
    let group = r.ptr(d + 0x10)?;
    let looks = if group == 0 { Vec::new() } else { shaders(r, group)? };
    let own = match if group == 0 { 0 } else { r.ptr(group + 8)? } {
        0 => Vec::new(),
        t => textures(r, t)?,
    };
    let theirs = dress.map(|t| textures(t, BASE)).transpose()?.unwrap_or_default();
    // GTA V puts the chosen colour's picture in the place of the model's, whatever that one is called
    let main = theirs.iter().find(|t| t.0.contains("_diff_")).or(theirs.first());
    let mut read: BTreeMap<(String, bool), Option<Rc<Picture>>> = BTreeMap::new();
    let mut look = |diffuse: &str, blended: bool| -> Option<Rc<Picture>> {
        let small = |p| small(p, blended);
        read.entry((diffuse.to_owned(), blended))
            .or_insert_with(|| {
                let from = |list: &[(String, u64)], r: &Res| list.iter().find(|t| t.0 == diffuse).and_then(|t| picture(r, t.1).ok()).map(small);
                dress.and_then(|t| from(&theirs, t)).or_else(|| from(&own, r)).or_else(|| main.zip(dress).and_then(|(m, t)| picture(t, m.1).ok()).map(small))
            })
            .clone()
    };
    let mut known: BTreeMap<String, Option<Rc<Relief>>> = BTreeMap::new();
    let mut folds = |name: &str| -> Option<Rc<Relief>> {
        known
            .entry(name.to_owned())
            .or_insert_with(|| {
                let from = |list: &[(String, u64)], r: &Res| list.iter().find(|t| t.0 == name).and_then(|t| picture(r, t.1).ok());
                let p = from(&own, r).or_else(|| dress.and_then(|t| from(&theirs, t)))?;
                bump(small(p, false), true, 1.0).map(Rc::new)
            })
            .clone()
    };
    let turn = |v: [f32; 3]| if head { [v[2], v[0], v[1]] } else { [v[0], v[2], -v[1]] };
    let mut parts = Vec::new();
    let mut skins = Vec::new();
    // the arms' weights go by the part's number: one without triangles is no part
    for (shader, g) in all.into_iter().filter(|(_, g)| !g.idx.is_empty()) {
        let shader = looks.get(shader).cloned().unwrap_or_default();
        let picture = if g.uv[0].len() == g.pos.len() { look(&shader.diffuse, shader.blended) } else { None };
        let mut part = Part {
            name: if shader.diffuse.is_empty() { name.to_owned() } else { shader.diffuse.clone() },
            material: shader.diffuse,
            pos: g.pos.iter().map(|v| turn(*v)).collect(),
            nrm: g.nrm.iter().map(|v| turn(*v)).collect(),
            uv: if g.uv[0].len() == g.pos.len() { g.uv[0].clone() } else { Vec::new() },
            idx: g.idx,
            skin: Vec::new(),
            colour: if picture.is_some() { [255; 3] } else { [160; 3] },
            relief: folds(&shader.bump).filter(|_| picture.is_some()),
            picture,
            behind: false,
        };
        leave_out_clear(&mut part);
        if !part.idx.is_empty() {
            parts.push(part);
            skins.push(g.skin);
        }
    }
    let arms = if head { Vec::new() } else { arms(&parts, &skins) };
    // shoes stand on the floor and hats sit on the head, whatever the body: those go by the ones they replace
    let placed = !head && !name.to_lowercase().contains("feet_");
    Ok(Source { parts, bones: Vec::new(), arms, placed })
}

/// The arms, by the cloth on them: `skins` has the bones of each part's vertices with their weights. An arm's bones are
/// those whose cloth is on the whole more than a shoulder's width off the middle (the files are in metres, for people of one
/// size). Its shoulder is where cloth hangs on it and on the rest alike, and it points to the end of the sleeve.
fn arms(parts: &[Part], skins: &[Vec<Vec<(u16, f32)>>]) -> Vec<Arm> {
    const OFF: f32 = 0.2;
    let mut of: BTreeMap<u16, ([f32; 3], f32)> = BTreeMap::new();
    let each = || parts.iter().zip(skins).enumerate().flat_map(|(k, (p, s))| p.pos.iter().zip(s).enumerate().map(move |(v, (p, w))| (k, v, *p, w)));
    for (_, _, p, w) in each() {
        for &(b, w) in w {
            let o = of.entry(b).or_default();
            (0..3).for_each(|k| o.0[k] += p[k] * w);
            o.1 += w;
        }
    }
    let mut out = Vec::new();
    for side in [1.0f32, -1.0] {
        let mine: Vec<u16> = of.iter().filter(|(_, (p, w))| *w > 0.0 && p[0] / w * side > OFF).map(|b| *b.0).collect();
        let share = |w: &[(u16, f32)]| w.iter().filter(|w| mine.contains(&w.0)).map(|w| w.1).sum::<f32>();
        let mean = |ps: &[[f32; 3]]| -> [f32; 3] { std::array::from_fn(|k| ps.iter().map(|p| p[k]).sum::<f32>() / ps.len() as f32) };
        let shoulder: Vec<[f32; 3]> = each().filter(|(_, _, _, w)| (0.3..0.7).contains(&share(w))).map(|x| x.2).collect();
        let mut sleeve: Vec<[f32; 3]> = each().filter(|(_, _, _, w)| share(w) > 0.9).map(|x| x.2).collect();
        if shoulder.len() < 4 || sleeve.len() < 12 {
            continue;
        }
        let shoulder = mean(&shoulder);
        let far = |p: &[f32; 3]| (0..3).map(|k| (p[k] - shoulder[k]).powi(2)).sum::<f32>();
        sleeve.sort_by(|a, b| far(b).total_cmp(&far(a)));
        let end = mean(&sleeve[..(sleeve.len() / 8).max(4)]);
        let along: [f32; 3] = std::array::from_fn(|k| end[k] - shoulder[k]);
        // a cap of a sleeve doesn't tell which way the arm goes
        if along.iter().map(|v| v * v).sum::<f32>().sqrt() < 0.08 {
            continue;
        }
        let shares = parts.iter().zip(skins).map(|(p, s)| if s.len() == p.pos.len() { s.iter().map(|w| share(w)).collect() } else { vec![0.0; p.pos.len()] }).collect();
        out.push(Arm { left: side > 0.0, shoulder, along, shares });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_taken_apart() {
        let n = |s: &str| name_of(Path::new(s)).map(|n| (n.before, n.kind, n.number, n.colour));
        assert_eq!(n("mp_m_freemode_01_shop^jbib_003_u.ydd"), Some(("mp_m_freemode_01_shop^".into(), "jbib", 3, None)));
        assert_eq!(n("mp_m_freemode_01_shop^jbib_diff_003_b_uni.ytd"), Some(("mp_m_freemode_01_shop^".into(), "jbib", 3, Some("b_uni".into()))));
        assert_eq!(n("mp_f_freemode_01_p_shop^p_head_012.ydd"), Some(("mp_f_freemode_01_p_shop^".into(), "p_head", 12, None)));
        assert_eq!(n("lowr_diff_000_a_whi.ytd"), Some((String::new(), "lowr", 0, Some("a_whi".into()))));
        assert_eq!((n("jbib_normal_000.ytd"), n("mytop.ydd"), n("xjbib_000_u.ydd")), (None, None, None));
    }

    /// A shirt with its arms held out and down at 45 degrees, on bones 1 (the trunk), 2 and 3 (its right upper arm and forearm), 4 (its left).
    #[test]
    fn arms_are_found_by_what_hangs_on_them() {
        let mut p = Part::default();
        let mut skin = Vec::new();
        let mut put = |at: [f32; 3], w: Vec<(u16, f32)>| {
            p.pos.push(at);
            skin.push(w);
        };
        let ring = |k: i32| (k as f32 * 0.785).sin_cos();
        for h in 0..12 {
            (0..8).for_each(|k| put([ring(k).0 * 0.17, h as f32 * 0.05, ring(k).1 * 0.1], vec![(1, 1.0)]));
        }
        for side in [1.0f32, -1.0] {
            for i in 0..11 {
                let (t, bones): (f32, Vec<(u16, f32)>) = (i as f32 * 0.05, match (i, side > 0.0) { (0, true) => vec![(1, 0.5), (4, 0.5)], (0, _) => vec![(1, 0.5), (2, 0.5)], (_, true) => vec![(4, 1.0)], (1..=5, _) => vec![(2, 1.0)], _ => vec![(3, 1.0)] });
                (0..8).for_each(|k| put([side * (0.19 + t * 0.7071 + ring(k).0 * 0.04), 0.55 - t * 0.7071 + ring(k).0 * 0.04, ring(k).1 * 0.05], bones.clone()));
            }
        }
        let n = p.pos.len();
        let a = arms(&[p], &[skin]);
        assert_eq!((a.len(), a[0].left, a[1].left), (2, true, false));
        for a in &a {
            assert!((a.along[1] / a.along[0].abs() + 1.0).abs() < 0.05 && a.along[2].abs() < 0.02, "{:?}", a.along);
            assert!((a.shoulder[0].abs() - 0.19).abs() < 0.02 && a.shares[0].len() == n && a.shares[0][0] == 0.0);
        }
    }

    /// A dictionary with one drawable of one triangle, written and read.
    #[test]
    fn a_garment_is_read() {
        let mut d = vec![0u8; 0x2000];
        let mut put = |at: usize, b: &[u8]| d[at..at + b.len()].copy_from_slice(b);
        let p = |at: u64| (BASE + at).to_le_bytes();
        put(0x30, &p(0x80));
        put(0x38, &1u16.to_le_bytes());
        put(0x80, &p(0x1000)); // its drawable
        put(0x1050, &p(0x100)); // its models
        put(0x100, &p(0x110));
        put(0x108, &1u16.to_le_bytes());
        put(0x110, &p(0x200));
        put(0x208, &p(0x240));
        put(0x210, &1u16.to_le_bytes());
        put(0x240, &p(0x300));
        put(0x318, &p(0x400));
        put(0x338, &p(0x480));
        put(0x408, &20u16.to_le_bytes());
        put(0x410, &p(0x600));
        put(0x418, &3u32.to_le_bytes());
        put(0x430, &p(0x440));
        put(0x440, &0b1000001u32.to_le_bytes()); // place, UVs
        put(0x448, &(6u64 | 5 << 24).to_le_bytes());
        put(0x488, &3u32.to_le_bytes());
        put(0x490, &p(0x4d0));
        put(0x4d0, &[0, 0, 1, 0, 2, 0]);
        for (i, v) in [[0f32, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, -2.0, 3.0]].iter().enumerate() {
            v.iter().enumerate().for_each(|(k, v)| put(0x600 + 20 * i + 4 * k, &v.to_le_bytes()));
        }
        let system = d.len();
        let s = source(&Res { system, data: d }, None, false, "top").unwrap();
        // up is y, it faces +z
        assert_eq!((s.parts.len(), s.parts[0].pos[2], s.parts[0].idx.len(), s.arms.len()), (1, [0.0, 3.0, 2.0], 3, 0));
    }
}
