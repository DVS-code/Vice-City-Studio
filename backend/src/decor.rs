//! Pictures on clothes, the way the game prints its own. An item of an outfit names a decoration preset (its tag
//! `d9f1087b`), `data/decoration_presets.zmt` says what that is, and its layer names a picture of the `decorations_*`
//! stores: the LEONIDA tank top is preset `5dfea7f7` with picture `b4d7055ed30a7e00`, full colour, 1024 by 1024. The
//! preset's matrix takes the garment's second set of UVs (vertex slot 29) to places in the picture. That set is laid
//! out alike on all clothes of a kind, about 0.17 of it a metre.
//!
//! So a picture of the user's needs no change to the garment's model: its place on the cloth, said in centimetres on
//! the front or the back, becomes a matrix; the pictures of a side become one sheet; a preset is added that is
//! LEONIDA's with that matrix and sheet; and the item gets the tag. The sheet is added to the
//! decorations' texture stores (`own_texture`).
//!
//! Checked offline only: the matrix of LEONIDA, worked out here, puts it where a screenshot of the game has it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::presets::{ARCHIVE, Blocks, u32_at, u64_at};
use crate::toc;

pub const FILE: &str = "data/decoration_presets.zmt";
/// The tag of an item that lists its decorations.
pub const TAG: u32 = 0xd9f1_087b;
/// The vertex slot of the UVs a decoration is laid by.
pub const SLOT: usize = 29;
/// Pixels of a sheet, as the pictures it takes the place of.
pub const SHEET: u32 = 1024;

type V2 = [f32; 2];
type V3 = [f32; 3];

// ---- what the user asked for ----

fn yes() -> bool {
    true
}
fn whole() -> f32 {
    1.0
}
fn ten() -> f32 {
    10.0
}
fn front() -> String {
    "Front".into()
}
fn logo() -> String {
    "Logo".into()
}

/// A picture on a garment (`GarmentPicture` of the app).
#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Print {
    pub file: PathBuf,
    /// Front, Back, LeftSleeve, RightSleeve or Nape
    #[serde(default = "front")]
    pub side: String,
    /// `Logo`: `size_cm` wide, about the middle of that side; `Cover`: over the whole side
    #[serde(default = "logo")]
    pub mode: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    #[serde(default)]
    pub mirror: bool,
    #[serde(default = "ten")]
    pub size_cm: f32,
    /// to the right as one looks at that side
    #[serde(default)]
    pub left_cm: f32,
    #[serde(default)]
    pub up_cm: f32,
    /// degrees, against the clock as one looks at it
    #[serde(default)]
    pub turn: f32,
    /// 0 to 1: how much of the cloth's colour it covers
    #[serde(default = "whole")]
    pub strength: f32,
    /// Optional calibrated UV29 transform for a separate sleeve or nape sheet.
    #[serde(default)]
    pub uv_matrix: Option<[f32; 6]>,
    /// Optional XY normal PNG, with green pointing down.
    #[serde(default)]
    pub uv_normal: Option<PathBuf>,
}

/// The pictures of one side of a garment as one picture, and where it lies: what the app keeps and hands back to
/// dress someone (`Wear.Prints`).
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Sheet {
    pub side: String,
    /// `x = a u + c v + e`, `y = b u + d v + f`: from the garment's UVs to the picture, (0, 0) its top left corner
    pub matrix: [f32; 6],
    pub picture: PathBuf,
    /// Its folds and where it shines, laid as the picture is: red and green how far it leans right and down (128: not at all), blue its metal,
    /// alpha its roughness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<PathBuf>,
    /// The set of UVs it is laid by: clothes have the second for it.
    #[serde(default = "second")]
    pub set: usize,
}

fn second() -> usize {
    1
}

/// Where a matrix puts a place of the UVs.
pub fn place(m: &[f32; 6], uv: V2) -> V2 {
    [m[0] * uv[0] + m[2] * uv[1] + m[4], m[1] * uv[0] + m[3] * uv[1] + m[5]]
}

// ---- a garment, and where pictures lie on it ----

/// A garment's surface in the game's axes: up is z, the body faces -y.
#[derive(Default)]
pub struct Cloth {
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    /// the UVs of [`SLOT`]
    pub uv: Vec<V2>,
    pub idx: Vec<u32>,
}

/// A picture as it lies on a side. Places are as one looks at that side: x to the right, y up, in metres.
pub struct Layer {
    picture: image::RgbaImage,
    centre: V2,
    size: V2,
    sin: f32,
    cos: f32,
    mirror: bool,
    strength: f32,
    /// as `Sheet::relief`, of the picture's size
    relief: Option<image::RgbaImage>,
}

/// What `Sheet::relief` has where there is nothing.
pub const LEVEL: [u8; 4] = [128, 128, 0, 214];

impl Layer {
    /// All of a picture, straight, about `centre`.
    pub fn flat(picture: image::RgbaImage, centre: V2, size: V2) -> Self {
        Layer { picture, centre, size, sin: 0.0, cos: 1.0, mirror: false, strength: 1.0, relief: None }
    }

    /// With its folds and shine.
    pub fn with(self, relief: Option<image::RgbaImage>) -> Self {
        Layer { relief, ..self }
    }

    /// Its folds and shine on a sheet at `corner` of `size`, `n` pixels a side.
    fn folds(&self, corner: V2, size: V2, n: u32) -> Option<image::RgbaImage> {
        let from = self.relief.as_ref()?;
        let (w, h) = (from.width() as f32, from.height() as f32);
        // the box of the source's pixels that lie on one of the sheet
        let span = |i: u32, k: usize| {
            let at = |i: f32| if k == 0 { ((corner[0] + i / n as f32 * size[0] - self.centre[0]) / self.size[0] + 0.5) * w } else { (0.5 - (corner[1] - i / n as f32 * size[1] - self.centre[1]) / self.size[1]) * h };
            let (a, b) = (at(i as f32), at(i as f32 + 1.0));
            (a.floor() as i64, (b.ceil() as i64).max(a.floor() as i64 + 1))
        };
        Some(image::RgbaImage::from_fn(n, n, |x, y| {
            let ((x0, x1), (y0, y1)) = (span(x, 0), span(y, 1));
            let (mut sum, mut all) = ([0u32; 4], 0);
            for (y, x) in (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y, x))) {
                let c = if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { LEVEL } else { from.get_pixel(x as u32, y as u32).0 };
                (0..4).for_each(|k| sum[k] += c[k] as u32);
                all += 1;
            }
            image::Rgba(sum.map(|s| ((s + all / 2) / all) as u8))
        }))
    }

    /// The picture's colour at a place, its alpha multiplied in.
    fn at(&self, p: V2) -> [f32; 4] {
        let d = [p[0] - self.centre[0], p[1] - self.centre[1]];
        let d = [d[0] * self.cos + d[1] * self.sin, -d[0] * self.sin + d[1] * self.cos];
        let (u, v) = (d[0] / self.size[0] + 0.5, 0.5 - d[1] / self.size[1]);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return [0.0; 4];
        }
        let u = if self.mirror { 1.0 - u } else { u };
        let (w, h) = self.picture.dimensions();
        let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
        let mut out = [0.0; 4];
        for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let part = (1.0 - (x - x.floor() - dx).abs()) * (1.0 - (y - y.floor() - dy).abs());
            let at = |v: f32, most: u32| (v as i64).clamp(0, most as i64 - 1) as u32;
            let c = self.picture.get_pixel(at(x.floor() + dx, w), at(y.floor() + dy, h)).0;
            let a = c[3] as f32 / 255.0 * self.strength * part;
            (0..3).for_each(|k| out[k] += c[k] as f32 * a);
            out[3] += a;
        }
        out
    }

    /// The box about it: turned, it is wider.
    fn reach(&self) -> V2 {
        [(self.size[0] * self.cos).abs() + (self.size[1] * self.sin).abs(), (self.size[0] * self.sin).abs() + (self.size[1] * self.cos).abs()].map(|v| v / 2.0)
    }
}

impl Cloth {
    /// As one looks at a side (`sign` 1: the front): to the right, up, and towards the eye.
    fn seen(&self, v: usize, sign: f32) -> V3 {
        let p = self.pos[v];
        [p[0] * sign, p[2], -p[1] * sign]
    }

    /// The places of a side that one sees: of vertices that face the eye, those no more than 2 cm behind the nearest.
    fn visible(&self, sign: f32) -> Vec<(V2, V2)> {
        let facing: Vec<(V3, V2)> = (0..self.pos.len()).filter(|&v| -self.nrm[v][1] * sign > 0.25).map(|v| (self.seen(v, sign), self.uv[v])).collect();
        let cell = |p: V3| ((p[0] / 0.03).floor() as i32, (p[1] / 0.03).floor() as i32);
        let mut nearest: BTreeMap<(i32, i32), f32> = BTreeMap::new();
        for (p, _) in &facing {
            let near = nearest.entry(cell(*p)).or_insert(f32::MIN);
            *near = near.max(p[2]);
        }
        facing.into_iter().filter(|(p, _)| p[2] > nearest[&cell(*p)] - 0.02).map(|(p, uv)| ([p[0], p[1]], uv)).collect()
    }
}

/// The pairs that one map fits, found from three at a time: a few far off would bend one made from all of them.
fn agreed(pairs: &[(V2, V2)]) -> Vec<&(V2, V2)> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut any = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % pairs.len().max(1) as u64) as usize
    };
    // enough of them to tell one map from another
    let some: Vec<&(V2, V2)> = pairs.iter().step_by(pairs.len() / 400 + 1).collect();
    let mut best: Option<(f32, [f32; 6])> = None;
    for _ in 0..if pairs.len() < 6 { 0 } else { 300 } {
        let (a, b, c) = (pairs[any()], pairs[any()], pairs[any()]);
        let (u, v) = ([b.1[0] - a.1[0], b.1[1] - a.1[1]], [c.1[0] - a.1[0], c.1[1] - a.1[1]]);
        let det = u[0] * v[1] - u[1] * v[0];
        if det.abs() < 1e-7 {
            continue;
        }
        let row = |k: usize| {
            let (p, q) = (b.0[k] - a.0[k], c.0[k] - a.0[k]);
            let (x, y) = ((p * v[1] - q * u[1]) / det, (q * u[0] - p * v[0]) / det);
            [x, y, a.0[k] - x * a.1[0] - y * a.1[1]]
        };
        let (x, y) = (row(0), row(1));
        let m = [x[0], y[0], x[1], y[1], x[2], y[2]];
        let mut offs: Vec<f32> = some.iter().map(|p| away(&m, p)).collect();
        offs.sort_by(f32::total_cmp);
        let middle = offs[offs.len() / 2];
        if best.is_none_or(|b| middle < b.0) {
            best = Some((middle, m));
        }
    }
    let Some((middle, m)) = best else { return pairs.iter().collect() };
    pairs.iter().filter(|p| away(&m, p) <= (middle * 3.0).max(0.01)).collect()
}

/// How far a map puts a pair's UVs from its place.
fn away(m: &[f32; 6], p: &(V2, V2)) -> f32 {
    let q = place(m, p.1);
    (q[0] - p.0[0]).hypot(q[1] - p.0[1])
}

/// The map from UVs to places that fits `pairs` best: `x = a u + c v + e`, `y = b u + d v + f`. Pairs far off it (the
/// edge of another piece of the cloth) are left out, a few times over.
fn fit(pairs: &[(V2, V2)]) -> Option<([f64; 6], f64)> {
    let mut used: Vec<&(V2, V2)> = agreed(pairs);
    let mut best = None;
    for _ in 0..6 {
        if used.len() < 6 {
            break;
        }
        let n = used.len() as f64;
        let mean = |f: &dyn Fn(&(V2, V2)) -> f32| used.iter().map(|p| f(p) as f64).sum::<f64>() / n;
        let (mu, mv, mx, my) = (mean(&|p| p.1[0]), mean(&|p| p.1[1]), mean(&|p| p.0[0]), mean(&|p| p.0[1]));
        let (mut uu, mut uv, mut vv, mut ux, mut vx, mut uy, mut vy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for (p, q) in &used {
            let (u, v, x, y) = (q[0] as f64 - mu, q[1] as f64 - mv, p[0] as f64 - mx, p[1] as f64 - my);
            (uu, uv, vv, ux, vx, uy, vy) = (uu + u * u, uv + u * v, vv + v * v, ux + u * x, vx + v * x, uy + u * y, vy + v * y);
        }
        let det = uu * vv - uv * uv;
        if det <= 1e-9 * uu * vv || !det.is_finite() {
            break;
        }
        let (a, c) = ((ux * vv - vx * uv) / det, (vx * uu - ux * uv) / det);
        let (b, d) = ((uy * vv - vy * uv) / det, (vy * uu - uy * uv) / det);
        let m = [a, b, c, d, mx - a * mu - c * mv, my - b * mu - d * mv];
        let off = |p: &(V2, V2)| {
            let (u, v) = (p.1[0] as f64, p.1[1] as f64);
            (m[0] * u + m[2] * v + m[4] - p.0[0] as f64).hypot(m[1] * u + m[3] * v + m[5] - p.0[1] as f64)
        };
        let mut offs: Vec<f64> = used.iter().map(|p| off(p)).collect();
        offs.sort_by(f64::total_cmp);
        let middle = offs[offs.len() / 2];
        best = Some((m, middle));
        let before = used.len();
        used.retain(|p| off(p) <= (middle * 3.0).max(0.004));
        if used.len() == before {
            break;
        }
    }
    best
}

/// The pictures on each side of `cloth` as sheets, written into `folder`. `own`: what it has there of its own, under them.
pub fn sheets(cloth: &Cloth, own: &[(&str, Layer)], prints: &[Print], folder: &Path) -> Result<Vec<Sheet>> {
    let mut out = Vec::new();
    for (side, sign) in [("Front", 1.0f32), ("Back", -1.0)] {
        let mine: Vec<&Print> = prints.iter().filter(|p| p.enabled && p.side.eq_ignore_ascii_case(side)).collect();
        let under = own.iter().find(|o| o.0 == side).map(|o| &o.1);
        if mine.is_empty() && under.is_none() {
            continue;
        }
        let places = cloth.visible(sign);
        ensure!(places.len() >= 6, "the garment has no {}", side.to_lowercase());
        let (lo, hi) = places.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), (p, _)| (std::array::from_fn(|k| lo[k].min(p[k])), std::array::from_fn(|k| hi[k].max(p[k]))));
        let made = mine.iter().map(|p| layer(p, lo, hi)).collect::<Result<Vec<_>>>()?;
        let layers: Vec<&Layer> = under.into_iter().chain(&made).collect();

        // the sheet: about all of them, with an edge that stays clear, for what lies past it repeats it
        let (mut from, mut to) = ([f32::MAX; 2], [f32::MIN; 2]);
        for l in &layers {
            let r = l.reach();
            (0..2).for_each(|k| (from[k], to[k]) = (from[k].min(l.centre[k] - r[k]), to[k].max(l.centre[k] + r[k])));
        }
        let size: V2 = std::array::from_fn(|k| (to[k] - from[k]) * 1.02);
        let corner = [(from[0] + to[0] - size[0]) / 2.0, (from[1] + to[1] + size[1]) / 2.0];

        // the cloth under it, and more about it when that is little
        let mut near = Vec::new();
        for more in [0.0, 0.03, 0.06, 0.12, 0.25, 9.0] {
            near = places.iter().filter(|(p, _)| (0..2).all(|k| p[k] >= from[k] - more && p[k] <= to[k] + more)).copied().collect();
            if near.len() >= 24 {
                break;
            }
        }
        let (m, off) = fit(&near).or_else(|| fit(&places)).with_context(|| format!("the garment's {} isn't laid out for pictures", side.to_lowercase()))?;
        ensure!(off < 0.05, "the garment's {} isn't laid out for pictures", side.to_lowercase());
        let (w, h) = (size[0] as f64, size[1] as f64);
        let matrix = [m[0] / w, -m[1] / h, m[2] / w, -m[3] / h, (m[4] - corner[0] as f64) / w, (corner[1] as f64 - m[5]) / h].map(|v| v as f32);

        let picture = draw(&layers, corner, size, if under.is_some() { 2 * SHEET } else { SHEET });
        std::fs::create_dir_all(folder)?;
        let at = folder.join(format!("{}.png", side.to_lowercase()));
        picture.save(&at).with_context(|| format!("writing {}", at.display()))?;
        let relief = match under.and_then(|u| u.folds(corner, size, SHEET)) {
            Some(folds) => {
                let at = folder.join(format!("{}-relief.png", side.to_lowercase()));
                folds.save(&at).with_context(|| format!("writing {}", at.display()))?;
                Some(at)
            }
            None => None,
        };
        out.push(Sheet { side: side.to_owned(), matrix, picture: at, relief, set: second() });
    }
    for p in prints.iter().filter(|p| p.enabled) {
        if ["Front", "Back"].iter().any(|s| p.side.eq_ignore_ascii_case(s)) {
            ensure!(p.uv_matrix.is_none() && p.uv_normal.is_none(), "UV sheets require a sleeve or nape side");
            continue;
        }
        let side = ["LeftSleeve", "RightSleeve", "Nape"].into_iter().find(|s| p.side.eq_ignore_ascii_case(s))
            .with_context(|| format!("unknown garment print side: {}", p.side))?;
        ensure!(!out.iter().any(|s| s.side == side), "provide one prepared sheet for {side}");
        out.push(placed_sheet(cloth, p, side, folder).with_context(|| format!("placing {side}"))?);
    }
    Ok(out)
}

/// An already laid-out print. Keep its native resolution and UV29 transform, including a
/// negative axis on a sleeve. The centre must hit the intended part of this exact garment.
fn placed_sheet(cloth: &Cloth, p: &Print, side: &str, folder: &Path) -> Result<Sheet> {
    let matrix = p.uv_matrix.with_context(|| format!("{side} needs a calibrated uvMatrix"))?;
    let [a, b, c, d, _, _] = matrix;
    let det = a * d - b * c;
    ensure!(matrix.iter().all(|v| v.is_finite()) && det.is_finite() && det.abs() > 1e-8, "invalid {side} UV matrix");
    ensure!(!p.mirror && p.turn == 0. && p.left_cm == 0. && p.up_cm == 0. && p.strength == 1. && p.mode.eq_ignore_ascii_case("Logo"),
        "{side} uses uvMatrix and a prepared picture, not additional transforms");
    let mut hits = 0;
    for t in cloth.idx.chunks_exact(3) {
        let [q, r, s] = [0, 1, 2].map(|j| place(&matrix, cloth.uv[t[j] as usize]));
        let cross = |u: V2, v: V2| (u[0] - q[0]) * (v[1] - q[1]) - (u[1] - q[1]) * (v[0] - q[0]);
        let area = cross(r, s);
        if area.abs() < 1e-10 { continue; }
        let u = cross([0.5; 2], s) / area;
        let v = cross(r, [0.5; 2]) / area;
        let weights = [1. - u - v, u, v];
        if !weights.iter().all(|w| *w >= -1e-5) { continue; }
        let interp = |values: &[V3], axis: usize| (0..3).map(|j| weights[j] * values[t[j] as usize][axis]).sum::<f32>();
        let outward = match side {
            "LeftSleeve" => interp(&cloth.pos, 0) > 0. && interp(&cloth.nrm, 0) > 0.,
            "RightSleeve" => interp(&cloth.pos, 0) < 0. && interp(&cloth.nrm, 0) < 0.,
            _ => interp(&cloth.nrm, 1) > 0.,
        };
        ensure!(outward, "{side} centre lands on the wrong side or on a shared island");
        hits += 1;
    }
    ensure!(hits > 0, "{side} centre misses this garment's decoration UVs");
    let read = |file: &Path| -> Result<image::RgbaImage> {
        let reader = image::ImageReader::open(file)?.with_guessed_format()?;
        ensure!(reader.format() == Some(image::ImageFormat::Png), "{side} needs a PNG");
        let (w, h) = reader.into_dimensions()?;
        ensure!(w == h && matches!(w, 128 | 256 | 512 | 1024 | 2048), "{side} needs a square 128–2048 power-of-two sheet");
        Ok(image::open(file)?.to_rgba8())
    };
    let image = read(&p.file)?;
    ensure!(image.pixels().any(|px| px[3] > 0), "{side} is empty");
    let n = image.width() - 1;
    ensure!((0..=n).all(|i| [(i, 0), (i, n), (0, i), (n, i)].iter().all(|&(x,y)| image.get_pixel(x,y)[3] == 0)),
        "{side} needs a transparent outer border");
    let normal = p.uv_normal.as_ref().map(|file| read(file)).transpose()?;
    std::fs::create_dir_all(folder)?;
    let stem = side.to_ascii_lowercase();
    let relief = if let Some(mut xy) = normal {
        ensure!(xy.dimensions() == image.dimensions(), "{side} normal size differs from its sheet");
        for pixel in xy.pixels_mut() {
            pixel[2] = LEVEL[2];
            pixel[3] = LEVEL[3];
        }
        let at = folder.join(format!("{stem}-relief.png"));
        xy.save(&at)?;
        Some(at)
    } else { None };
    let picture = folder.join(format!("{stem}.png"));
    image.save(&picture)?;
    Ok(Sheet { side: side.to_owned(), matrix, picture, relief, set: second() })
}

fn layer(p: &Print, lo: V2, hi: V2) -> Result<Layer> {
    let picture = image::open(&p.file).with_context(|| format!("reading the picture {}", p.file.display()))?.to_rgba8();
    let (w, h) = (picture.width() as f32, picture.height() as f32);
    let size = if p.mode.eq_ignore_ascii_case("cover") {
        let k = ((hi[0] - lo[0]) / w).max((hi[1] - lo[1]) / h);
        [w * k, h * k]
    } else {
        let wide = (p.size_cm / 100.0).max(0.005);
        [wide, wide * h / w]
    };
    let (sin, cos) = p.turn.to_radians().sin_cos();
    let centre = [(lo[0] + hi[0]) / 2.0 + p.left_cm / 100.0, (lo[1] + hi[1]) / 2.0 + p.up_cm / 100.0];
    Ok(Layer { picture, centre, size, sin, cos, mirror: p.mirror, strength: p.strength.clamp(0.0, 1.0), relief: None })
}

/// The layers over each other, the first underneath.
fn draw(layers: &[&Layer], corner: V2, size: V2, pixels: u32) -> image::RgbaImage {
    use rayon::prelude::*;
    let n = pixels as usize;
    // enough samples a pixel that a large picture made small isn't rough
    let finest = layers.iter().map(|l| l.picture.width() as f32 / l.size[0] * size[0] / n as f32).fold(1.0, f32::max);
    let side = (finest.ceil() as usize).clamp(2, 4);
    let mut px = vec![[0u8; 4]; n * n];
    px.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
        for (x, out) in row.iter_mut().enumerate() {
            let mut sum = [0.0f32; 4];
            for i in 0..side * side {
                let at = |v: usize, k: usize| (v as f32 + (k as f32 + 0.5) / side as f32) / n as f32;
                let p = [corner[0] + at(x, i % side) * size[0], corner[1] - at(y, i / side) * size[1]];
                let mut c = [0.0f32; 4];
                for l in layers {
                    let over = l.at(p);
                    c = std::array::from_fn(|k| over[k] + c[k] * (1.0 - over[3]));
                }
                (0..4).for_each(|k| sum[k] += c[k]);
            }
            if sum[3] > 0.0 {
                let c = |k: usize| (sum[k] / sum[3]).round().clamp(0.0, 255.0) as u8;
                *out = [c(0), c(1), c(2), (sum[3] / (side * side) as f32 * 255.0).round().clamp(0.0, 255.0) as u8];
            }
        }
    });
    spill(&mut px, n);
    image::RgbaImage::from_raw(n as u32, n as u32, px.into_iter().flatten().collect()).expect("as many as there are pixels")
}

/// Gives what is clear the colour of the picture's edge beside it, still clear: where the game takes a colour between
/// two pixels, or a smaller copy of the picture, black would show around it.
pub(crate) fn spill(px: &mut [[u8; 4]], n: usize) {
    let mut known: Vec<bool> = px.iter().map(|p| p[3] > 0).collect();
    let mut edge: Vec<usize> = (0..px.len()).filter(|&i| known[i]).collect();
    while !edge.is_empty() {
        let mut next = Vec::new();
        for i in edge {
            let (x, y) = (i % n, i / n);
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (a, b) = (x as i32 + dx, y as i32 + dy);
                if a < 0 || b < 0 || a >= n as i32 || b >= n as i32 {
                    continue;
                }
                let j = b as usize * n + a as usize;
                if !known[j] {
                    known[j] = true;
                    px[j] = [px[i][0], px[i][1], px[i][2], 0];
                    next.push(j);
                }
            }
        }
        edge = next;
    }
}

// ---- the game's presets ----

/// LEONIDA on a tank top: one picture in full colour.
const LIKE: u32 = 0x5dfe_a7f7;
/// A preset, and where its things are.
const PRESET: usize = 224;
const NAME: usize = 4;
const KIND: usize = 8;
const SET: usize = 12;
const MATRIX: usize = 32;
const ZONE: usize = 108;
/// Pixels a side for each of a layer's five pictures: 128 to 2048, and not those of its texture. Of the game's with one texture of 1024, about as many
/// say 512, 1024 and 2048, the more cloth it covers the more; of those with one of 2048, four in five say 2048.
const SIZES: usize = 150;
const LAYERS: usize = 160;
const NAMES: usize = 176;
/// A layer of one, the same.
const LAYER: usize = 320;
const PICTURES: usize = 8;
const INKS: usize = 68;
const FLAGS: usize = 208;
const OPACITY: usize = 212;
const LAYER_MATRIX: usize = 224;
const NAMED: usize = 32;
/// In the root: the list of presets.
const LIST: usize = 8;
const ROOT: u32 = 0x12a0_22aa;

pub struct Decorations {
    b: Blocks,
    /// where the root's list of presets is said
    list: usize,
}

impl Decorations {
    pub fn open(game: &Path, names: Option<PathBuf>) -> Result<Self> {
        let reader = toc::Reader::new(game, names)?;
        Self::read(toc::read(&reader, &game.join(ARCHIVE), FILE)?)
    }

    pub fn read(d: Vec<u8>) -> Result<Self> {
        let b = Blocks::read(d)?;
        let root = b.kinds.iter().position(|k| *k == ROOT).context("the decorations have no root")?;
        let new = Self { list: b.blocks[root].0 + LIST, b };
        let like = new.find(LIKE)?.context("the decorations don't have the one that new ones are made from")?;
        let layer = new.b.place(u64_at(&new.b.d, like + LAYERS + 8)?)?.1;
        ensure!(u32_at(&new.b.d, like + LAYERS)? >= 1 && u64_at(&new.b.d, layer + PICTURES)? != 0, "the decorations are laid out in another way");
        Ok(new)
    }

    fn count(&self) -> Result<usize> {
        Ok(u32_at(&self.b.d, self.list)? as usize)
    }

    fn preset(&self, i: usize) -> Result<usize> {
        Ok(self.b.place(u64_at(&self.b.d, self.list + 8)?)?.1 + i * PRESET)
    }

    fn find(&self, name: u32) -> Result<Option<usize>> {
        for i in 0..self.count()? {
            let p = self.preset(i)?;
            if u32_at(&self.b.d, p + NAME)? == name {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    /// Verify an emitted single-layer garment preset after the table was serialized.
    pub fn check_print(&self, name: u32, zone: u32, matrix: &[f32; 6], pictures: [u64; 3], size: u32) -> Result<()> {
        let p = self.find(name)?.context("missing print preset")?;
        let data = &self.b.d;
        ensure!(u32_at(data, p + ZONE)? == zone && u32_at(data, p + LAYERS)? == 1, "wrong zone or layer count");
        let layer = self.b.place(u64_at(data, p + LAYERS + 8)?)?.1;
        for (j, key) in pictures.iter().enumerate() {
            ensure!(u64_at(data, layer + PICTURES + j * 8)? == *key, "wrong print texture {j}");
        }
        for (offset, expected) in [0, 4, 16, 20, 32, 36].iter().zip(matrix) {
            ensure!(u32_at(data, p + MATRIX + offset)? == expected.to_bits(), "wrong print transform");
        }
        ensure!(u32_at(data, p + SIZES)? & 0xffff == size, "wrong print size");
        Ok(())
    }

    /// Adds preset `new`: `picture`, of `pixels` a side, on clothes of `zone`, laid by `matrix`; `more`: the pictures of its folds and its
    /// shine, 0 for none.
    pub fn add(&mut self, new: u32, zone: u32, matrix: &[f32; 6], picture: u64, more: [u64; 2], pixels: u32) -> Result<()> {
        ensure!(self.find(new)?.is_none(), "there is a decoration {new:08x} already");
        let like = self.find(LIKE)?.context("the decoration to copy is gone")?;
        let mut preset = self.b.d[like..like + PRESET].to_vec();
        let first = |b: &Blocks, list: usize, size: usize| -> Result<(usize, Vec<u8>)> {
            let (block, at) = b.place(u64_at(&b.d, like + list + 8)?)?;
            Ok((block, b.d.get(at..at + size).context("a decoration ends too late")?.to_vec()))
        };
        let (layers, mut layer) = first(&self.b, LAYERS, LAYER)?;
        let (named, name) = first(&self.b, NAMES, NAMED)?;
        // the last block of layers is the one with room
        let kind = self.b.kinds[layers];
        let layers = self.b.kinds.iter().rposition(|k| *k == kind).unwrap_or(layers);

        let three = |m: [f32; 6]| [m[0], m[1], 0.0, 0.0, m[2], m[3], 0.0, 0.0, m[4], m[5], 1.0, 0.0].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        // the second is a bump map with green pointing down, the third has metal in its red and roughness in its green [offline, 2026-12-26]
        for (k, p) in [picture, more[0], more[1]].into_iter().enumerate() {
            layer[PICTURES + 8 * k..PICTURES + 8 * k + 8].copy_from_slice(&p.to_le_bytes());
        }
        // both how much it covers
        for k in 0..2 {
            layer[OPACITY + 4 * k..OPACITY + 4 * k + 4].copy_from_slice(&1f32.to_le_bytes());
        }
        layer[LAYER_MATRIX..LAYER_MATRIX + 48].copy_from_slice(&three([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
        preset[NAME..NAME + 4].copy_from_slice(&new.to_le_bytes());
        preset[MATRIX..MATRIX + 48].copy_from_slice(&three(*matrix));
        preset[ZONE..ZONE + 4].copy_from_slice(&zone.to_le_bytes());
        preset[SIZES..SIZES + 2].copy_from_slice(&(pixels as u16).to_le_bytes());

        for (list, block, raw) in [(LAYERS, layers, layer), (NAMES, named, name)] {
            let at = self.b.end(block);
            preset[list..list + 4].copy_from_slice(&1u32.to_le_bytes());
            preset[list + 4..list + 8].copy_from_slice(&1u32.to_le_bytes());
            preset[list + 8..list + 16].copy_from_slice(&at.to_le_bytes());
            self.grow(block, &raw)?;
        }
        // the presets are one list: at the end of its block it grows where it is
        let n = self.count()?;
        let (block, at) = self.b.place(u64_at(&self.b.d, self.list + 8)?)?;
        let (start, size) = self.b.blocks[block];
        ensure!(at + n * PRESET == start + size, "the list of decorations can't grow");
        self.grow(block, &preset)?;
        self.b.d[self.list..self.list + 4].copy_from_slice(&(n as u32 + 1).to_le_bytes());
        self.b.d[self.list + 4..self.list + 8].copy_from_slice(&(n as u32 + 1).to_le_bytes());
        Ok(())
    }

    /// `Blocks::grow`, and where the root's list went when it lies behind.
    fn grow(&mut self, block: usize, raw: &[u8]) -> Result<()> {
        let root = self.b.blocks.iter().rposition(|b| b.0 <= self.list).context("no block holds the list")?;
        let before = self.b.blocks[root].0;
        self.b.grow(block, raw)?;
        self.list += self.b.blocks[root].0 - before;
        Ok(())
    }

    pub fn finish(self) -> Vec<u8> {
        self.b.finish()
    }
}

/// A preset as it is shown: where on the UVs its pictures lie, how much each covers, and what it is for.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Shown {
    pub zone: u32,
    /// which of the model's sets of UVs its matrices take
    set: usize,
    /// drawn into the skin, and not on it as make-up is
    ink: bool,
    pub layers: Vec<Laid>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Laid {
    matrix: [f32; 6],
    picture: u64,
    strength: f32,
    /// Three colours for a picture that is a mask, as opacity, value, saturation and hue; the picture has colours of its own where the first
    /// one's opacity is 0.
    inks: [u32; 3],
    /// Which of them are the garment's own colour in place of that.
    own: [bool; 3],
}

/// The colour of a mask's place, as the screen shows it: the first ink, and by its red and its blue the second and the third; its green is
/// the shade, with 128 for none. Its alpha says how much of it there is.
fn inked(px: [u8; 4], inks: &[[f32; 4]; 3]) -> [u8; 4] {
    let [r, g, b] = [px[0], px[1], px[2]].map(|v| f32::from(v) / 255.0);
    let mixed = |k: usize| {
        let c = inks[0][k] + (inks[1][k] - inks[0][k]) * r;
        c + (inks[2][k] - c) * b
    };
    let shade = |k: usize| (mixed(k) * g * 2.0 * 255.0).round().clamp(0.0, 255.0) as u8;
    [shade(0), shade(1), shade(2), (mixed(3) * f32::from(px[3])).round().clamp(0.0, 255.0) as u8]
}

/// A colour as the presets have it (0xAAVVSSHH).
fn ink(c: u32) -> [f32; 4] {
    let [a, v, s, h] = c.to_be_bytes().map(|b| f32::from(b) / 255.0);
    let part = |n: f32| {
        let k = (n + h * 6.0) % 6.0;
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [part(5.0), part(3.0), part(1.0), a]
}

/// The zones of a person's skin; those of clothes are kinds of them ("tshirts", "pants").
pub const UPPER_BODY: u32 = 0x3817_131d;
pub const LOWER_BODY: u32 = 0x4492_5bfd;
pub const HEADS: u32 = 0x378a_d10c;

impl Decorations {
    fn shown(&self) -> Result<BTreeMap<u32, Shown>> {
        let d = &self.b.d;
        let flat = |at: usize| -> Result<[f32; 6]> {
            let v = |k: usize| Ok::<f32, anyhow::Error>(f32::from_bits(u32_at(d, at + 4 * k)?));
            Ok([v(0)?, v(1)?, v(4)?, v(5)?, v(8)?, v(9)?])
        };
        let mut out = BTreeMap::new();
        for i in 0..self.count()? {
            let p = self.preset(i)?;
            let n = u32_at(d, p + LAYERS)? as usize;
            let mut layers = Vec::new();
            if n > 0 {
                let at = self.b.place(u64_at(d, p + LAYERS + 8)?)?.1;
                let all = flat(p + MATRIX)?;
                for l in (0..n).map(|k| at + k * LAYER) {
                    let picture = u64_at(d, l + PICTURES)?;
                    if picture != 0 {
                        let flags = u32_at(d, l + FLAGS)?;
                        let inks = [u32_at(d, l + INKS)?, u32_at(d, l + INKS + 4)?, u32_at(d, l + INKS + 8)?];
                        layers.push(Laid { matrix: after(&all, &flat(l + LAYER_MATRIX)?), picture, strength: f32::from_bits(u32_at(d, l + OPACITY)?), inks, own: [0, 1, 2].map(|k| flags & 4 << k != 0) });
                    }
                }
            }
            let zone = u32_at(d, p + ZONE)?;
            let skin = [UPPER_BODY, LOWER_BODY, HEADS].contains(&zone);
            out.insert(u32_at(d, p + NAME)?, Shown { zone, set: u32_at(d, p + SET)? as usize & 0xFF, ink: skin && u32_at(d, p + KIND)? & 0xFF == 1, layers });
        }
        Ok(out)
    }
}

/// First `a`, then `b`.
fn after(a: &[f32; 6], b: &[f32; 6]) -> [f32; 6] {
    let turn = |x: f32, y: f32| [b[0] * x + b[2] * y, b[1] * x + b[3] * y];
    let (u, v, e) = (turn(a[0], a[1]), turn(a[2], a[3]), place(b, [a[4], a[5]]));
    [u[0], u[1], v[0], v[1], e[0], e[1]]
}

/// The game's own decorations by name, kept in the work folder.
pub fn known(game: &Path, work: &Path) -> Option<&'static BTreeMap<u32, Shown>> {
    static ALL: std::sync::OnceLock<Option<BTreeMap<u32, Shown>>> = std::sync::OnceLock::new();
    let make = || crate::wear::kept(game, work, "decorations4_", || Decorations::open(game, None)?.shown());
    ALL.get_or_init(|| make().inspect_err(|e| eprintln!("the decorations: {e:#}")).ok()).as_ref()
}

impl Shown {
    /// Its pictures as files under the work folder, for `Glb::print`, the lowest first. `cloth`: the colours of the garment's materials.
    pub fn sheets(&self, game: &Path, work: &Path, cloth: &[Option<[u8; 3]>]) -> Vec<Sheet> {
        let folder = work.join("prints");
        let file = |l: &Laid| -> Option<PathBuf> {
            let (picture, strength) = (l.picture, l.strength.clamp(0.0, 1.0));
            let mask = l.own.contains(&true) || l.inks.iter().any(|c| c >> 24 != 0);
            // that the first ink is the first material's colour, and so on, is a guess
            let of_cloth = |k: usize| cloth.get(k).copied().flatten().or_else(|| cloth.iter().flatten().next().copied()).unwrap_or([170; 3]);
            let inks: [[f32; 4]; 3] = [0, 1, 2].map(|k| {
                if l.own[k] {
                    let [r, g, b] = of_cloth(k).map(|v| f32::from(v) / 255.0);
                    [r, g, b, 1.0]
                } else {
                    ink(l.inks[k])
                }
            });
            let mark = inks.iter().flatten().fold(0u32, |h, v| h.wrapping_mul(16_777_619) ^ (v * 255.0) as u32);
            let of = if mask { format!("_{mark:08x}{}", if self.ink { "_ink" } else { "" }) } else { String::new() };
            let at = folder.join(format!("{picture:016x}_{:02}{of}.png", (strength * 100.0).round()));
            if !at.is_file() {
                let (store, t) = sixng_core::ttpf::global(game).get(picture)?;
                // a finer one than is seen is only slow
                let level = (t.width.max(t.height) / SHEET).max(1).ilog2().min(3);
                let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t).ok()?, level).ok()?;
                let mut px = image::RgbaImage::from_raw(w, h, rgba)?;
                for p in px.pixels_mut() {
                    if mask {
                        // the skin's colour goes through ink
                        let there = if self.ink { 0.55 } else { 1.0 };
                        let [r, g, b, a] = inked(p.0, &inks);
                        p.0 = [(f32::from(r) * there) as u8, (f32::from(g) * there) as u8, (f32::from(b) * there) as u8, a];
                    }
                    p.0[3] = (f32::from(p.0[3]) * strength).round() as u8;
                }
                std::fs::create_dir_all(&folder).ok()?;
                let aside = at.with_extension(format!("{}.part.png", std::process::id()));
                px.save(&aside).ok()?;
                std::fs::rename(&aside, &at).ok()?;
            }
            Some(at)
        };
        self.layers.iter().filter_map(|l| Some(Sheet { side: String::new(), matrix: l.matrix, picture: file(l)?, relief: None, set: self.set })).collect()
    }
}

// ---- where the sheets go ----

/// The store and key of a picture of a mod's own among the decorations: the key starts with "VCS", which none of the
/// game's does, and goes on with the picture's own mark, so two mods only share one when it is the same picture. The
/// store is the one the key's last bits say, as the game looks for it there only.
pub fn own_texture(bytes: &[u8]) -> (String, u64) {
    let key = 0x56_4353 << 40 | mark(bytes) & 0xFF_FFFF_FFFF;
    (format!("data/ttdb/peds/decorations_{}_3.ttpf", key & 3), key)
}

/// The two textures of a sheet's `relief` as the game has them, its folds and its shine: each with its bytes as a `.dds` of two channels.
/// None for one that says nothing.
pub fn relief_textures(png: &[u8]) -> Result<[Option<(String, u64, Vec<u8>)>; 2]> {
    let all = image::load_from_memory(png).context("reading the folds of a garment")?.to_rgba8();
    let made = |a: usize, b: usize, least: u8| {
        let says = all.pixels().any(|p| p.0[a].abs_diff(LEVEL[a]) > least || p.0[b].abs_diff(LEVEL[b]) > least);
        says.then(|| {
            let dds = two_channels(&all, a, b);
            let (store, key) = own_texture(&dds);
            (store, key, dds)
        })
    };
    Ok([made(0, 1, 2), made(2, 3, 2)])
}

/// Two channels of a picture as a DDS in BC5, with its smaller levels.
fn two_channels(px: &image::RgbaImage, a: usize, b: usize) -> Vec<u8> {
    let (w, h) = px.dimensions();
    let levels = 32 - w.max(h).leading_zeros();
    let mut head = vec![0u8; 148];
    let mut put = |at: usize, v: u32| head[at..at + 4].copy_from_slice(&v.to_le_bytes());
    for (at, v) in [(4, 124), (8, 0xA1007), (12, h), (16, w), (20, w.div_ceil(4) * h.div_ceil(4) * 16), (28, levels), (76, 32), (80, 4), (84, u32::from_le_bytes(*b"DX10")), (108, 0x40_1008), (128, 83), (132, 3), (140, 1)] {
        put(at, v);
    }
    head[..4].copy_from_slice(b"DDS ");
    let mut level: Vec<[f32; 2]> = px.pixels().map(|p| [p.0[a] as f32, p.0[b] as f32]).collect();
    let (mut w, mut h) = (w as usize, h as usize);
    let mut out = head;
    for _ in 0..levels {
        for (y, x) in (0..h.div_ceil(4)).flat_map(|y| (0..w.div_ceil(4)).map(move |x| (y, x))) {
            for k in 0..2 {
                let v: [f32; 16] = std::array::from_fn(|i| level[(y * 4 + i / 4).min(h - 1) * w + (x * 4 + i % 4).min(w - 1)][k]);
                out.extend(one_block(&v));
            }
        }
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        level = (0..nw * nh)
            .map(|i| {
                let at = |dx: usize, dy: usize| level[(i / nw * 2 + dy).min(h - 1) * w + (i % nw * 2 + dx).min(w - 1)];
                std::array::from_fn(|k| (at(0, 0)[k] + at(1, 0)[k] + at(0, 1)[k] + at(1, 1)[k]) / 4.0)
            })
            .collect();
        (w, h) = (nw, nh);
    }
    out
}

/// A channel of 4 x 4 pixels: its largest and smallest value and each pixel's place among eight between them.
fn one_block(v: &[f32; 16]) -> [u8; 8] {
    let hi = v.iter().fold(0.0f32, |a, b| a.max(*b)).round() as u8;
    let lo = v.iter().fold(255.0f32, |a, b| a.min(*b)).round() as u8;
    let mut bits = 0u64;
    if hi > lo {
        for (i, v) in v.iter().enumerate() {
            let step = ((hi as f32 - v) / (hi - lo) as f32 * 7.0).round().clamp(0.0, 7.0) as u64;
            bits |= (match step { 0 => 0, 7 => 1, s => s + 1 }) << (3 * i);
        }
    }
    let b = bits.to_le_bytes();
    [hi, lo, b[0], b[1], b[2], b[3], b[4], b[5]]
}

/// Tells one picture from another.
pub fn mark(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A front of 40 by 60 cm and a back, with UVs as the game's: 0.17 of them a metre, the back beside the front.
    fn shirt() -> Cloth {
        let mut c = Cloth::default();
        for (sign, middle) in [(1.0f32, 0.487f32), (-1.0, 0.62)] {
            let first = c.pos.len() as u32;
            for i in 0..=20u32 {
                for k in 0..=30u32 {
                    let (x, y) = (i as f32 / 50.0 - 0.2, k as f32 / 50.0);
                    c.pos.push([x * sign, -0.1 * sign, y]);
                    c.nrm.push([0.0, -sign, 0.0]);
                    c.uv.push([middle + x * 0.17, 0.65 - y * 0.17]);
                }
            }
            for i in 0..20 {
                for k in 0..30 {
                    let v = first + i * 31 + k;
                    c.idx.extend([v, v + 31, v + 1, v + 1, v + 31, v + 32]);
                }
            }
        }
        c
    }

    fn picture(name: &str) -> PathBuf {
        // red on its left half, blue on its right, the lower half clear
        let at = std::env::temp_dir().join(format!("vcs-decor-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&at).unwrap();
        image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba(if y > 31 { [0; 4] } else if x < 32 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })).save(at.join("p.png")).unwrap();
        at
    }

    fn print(file: PathBuf, side: &str) -> Print {
        Print { file, side: side.into(), mode: "Logo".into(), enabled: true, mirror: false, size_cm: 20.0, left_cm: 0.0, up_cm: 5.0, turn: 0.0, strength: 1.0, uv_matrix: None, uv_normal: None }
    }

    #[test]
    fn calibrated_sheet_keeps_uvs_and_uses_only_the_normal_channels() {
        let at = picture("nape");
        let mut p = print(at.join("nape-input.png"), "Nape");
        p.up_cm = 0.;
        let matrix = [100., 0., 0., 200., -61.5, -122.7];
        p.uv_matrix = Some(matrix);
        let normal = at.join("xy.png");
        p.uv_normal = Some(normal.clone());
        image::RgbaImage::from_fn(128, 128, |x, y| image::Rgba([12, 34, 56, if (8..120).contains(&x) && (8..120).contains(&y) { 255 } else { 0 }])).save(&p.file).unwrap();
        image::RgbaImage::from_pixel(128, 128, image::Rgba([180, 127, 255, 255])).save(normal).unwrap();
        let cloth = shirt();
        let output = sheets(&cloth, &[], &[p.clone()], &at).unwrap();
        assert_eq!(output.len(), 1);
        let sheet = &output[0];
        assert_eq!((sheet.matrix, sheet.set), (matrix, 1));
        assert_eq!(image::open(&sheet.picture).unwrap().to_rgba8(), image::open(&p.file).unwrap().to_rgba8());
        let bytes = std::fs::read(sheet.relief.as_ref().unwrap()).unwrap();
        let maps = relief_textures(&bytes).unwrap();
        assert!(maps[0].is_some() && maps[1].is_none());
        assert!(sheets(&cloth, &[], &[p.clone(), p.clone()], &at).is_err());
        for bad in [
            Print { uv_matrix: None, ..p.clone() },
            Print { uv_matrix: Some([0.; 6]), ..p.clone() },
            Print { uv_matrix: Some([1., 0., 0., 1., 50., 50.]), ..p.clone() },
            Print { side: "Neck".into(), ..p.clone() },
            Print { side: "Front".into(), ..p.clone() },
            Print { side: "LeftSleeve".into(), ..p.clone() },
            Print { uv_normal: Some(at.join("p.png")), ..p.clone() },
            Print { file: at.join("p.png"), ..p.clone() },
            Print { mirror: true, ..p.clone() },
        ] {
            assert!(sheets(&cloth, &[], &[bad], &at).is_err());
        }
        p.enabled = false;
        assert!(sheets(&cloth, &[], &[p], &at).unwrap().is_empty());
    }

    #[test]
    fn sleeves_use_the_wearers_side() {
        let at = picture("sleeve");
        let mut p = print(at.join("stripe.png"), "LeftSleeve");
        p.up_cm = 0.;
        p.uv_matrix = Some([-10., 0., 0., -10., 5.5, 5.5]);
        image::RgbaImage::from_fn(128, 128, |x, y| image::Rgba([255, 0, 0, if x == y && x > 1 && x < 120 { 255 } else { 0 }])).save(&p.file).unwrap();
        for (side, sign) in [("LeftSleeve", 1.), ("RightSleeve", -1.)] {
            let sleeve = Cloth {
                uv: vec![[0., 0.], [1., 0.], [0.5, 1.]],
                pos: vec![[sign * 0.3, 0., 0.]; 3], nrm: vec![[sign, 0., 0.]; 3], idx: vec![0, 1, 2]
            };
            p.side = side.to_owned();
            assert_eq!(sheets(&sleeve, &[], &[p.clone()], &at).unwrap()[0].side, side);
            p.side = if sign > 0. { "RightSleeve" } else { "LeftSleeve" }.to_owned();
            assert!(sheets(&sleeve, &[], &[p.clone()], &at).is_err());
        }
    }

    #[test]
    fn a_mask_is_drawn_in_the_inks_of_its_preset() {
        let near = |a: [f32; 4], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01);
        // grey, as BLAQUEURS on a jumper, and the blue-green of a tattoo
        assert!(near(ink(0xffd0_0000), [0.816; 3]), "{:?}", ink(0xffd0_0000));
        let [r, g, b, _] = ink(0xff65_977d);
        assert!(r < 0.17 && g > 0.39 && b > 0.35, "{r} {g} {b}");
        // the third isn't there: nothing is drawn where it would be
        let inks = [[1.0, 0.0, 0.0, 1.0], [0.0, 1.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0]];
        assert_eq!((inked([0, 128, 0, 9], &inks), inked([255, 128, 0, 9], &inks), inked([0, 64, 255, 9], &inks)), ([255, 0, 0, 9], [0, 255, 0, 9], [0, 0, 128, 0]));
        assert_eq!(after(&[2.0, 0.0, 0.0, 2.0, 1.0, 0.0], &[1.0, 0.0, 0.0, 3.0, 0.0, 1.0]), [2.0, 0.0, 0.0, 6.0, 1.0, 1.0]);
    }

    #[test]
    fn a_picture_lies_where_it_is_put_and_the_right_way_round() {
        let at = picture("place");
        let c = shirt();
        let all = sheets(&c, &[], &[print(at.join("p.png"), "Front"), print(at.join("p.png"), "Back")], &at).unwrap();
        assert_eq!(all.len(), 2);
        for (s, sign, middle) in [(&all[0], 1.0, 0.487), (&all[1], -1.0, 0.62)] {
            let img = image::open(&s.picture).unwrap().to_rgba8();
            // a place as one looks at that side, in centimetres from its middle
            let colour = |x: f32, y: f32| {
                let p = place(&s.matrix, [middle + x / 100.0 * 0.17, 0.65 - (0.3 + y / 100.0) * 0.17]);
                let n = SHEET as f32;
                ((0.0..1.0).contains(&p[0]) && (0.0..1.0).contains(&p[1])).then(|| img.get_pixel((p[0] * n) as u32, (p[1] * n) as u32).0)
            };
            assert_eq!(colour(-5.0, 10.0), Some([255, 0, 0, 255]), "{sign}");
            assert_eq!(colour(5.0, 10.0), Some([0, 0, 255, 255]), "{sign}");
            assert_eq!(colour(5.0, 0.0).unwrap()[3], 0, "its lower half is clear");
            assert!(colour(12.0, 5.0).is_none(), "it is 20 cm wide");
        }
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn what_is_clear_has_the_colour_beside_it() {
        let at = picture("edge");
        let all = sheets(&shirt(), &[], &[print(at.join("p.png"), "Front")], &at).unwrap();
        let img = image::open(&all[0].picture).unwrap().to_rgba8();
        assert_eq!(img.get_pixel(200, 1000).0, [255, 0, 0, 0]);
        std::fs::remove_dir_all(&at).unwrap();
    }

    #[test]
    fn folds_and_shine_become_textures_of_two_channels() {
        let px = image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba([(x * 4) as u8, (y * 4) as u8, 0, 214]));
        let mut png = Vec::new();
        px.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let [folds, shine] = relief_textures(&png).unwrap();
        assert!(shine.is_none(), "all alike, as cloth is");
        let (store, key, dds) = folds.unwrap();
        assert!(store.ends_with(&format!("decorations_{}_3.ttpf", key & 3)));
        assert_eq!(dds.len(), 148 + 16 * (256 + 64 + 16 + 4 + 1 + 1 + 1), "all its levels");
        let back = sixng_core::texture::to_rgba(sixng_core::texture::Fmt::Bc5, &dds[148..148 + 4096], 64, 64).unwrap();
        for (i, p) in back.chunks_exact(4).enumerate() {
            let (x, y) = (i % 64 * 4, i / 64 * 4);
            assert!(p[0].abs_diff(x as u8) <= 2 && p[1].abs_diff(y as u8) <= 2, "{x} {y} {p:?}");
        }
    }

    #[test]
    fn another_piece_of_the_cloth_does_not_bend_the_fit() {
        let mut pairs: Vec<(V2, V2)> = (0..100).map(|i| ([(i % 10) as f32 / 50.0, (i / 10) as f32 / 50.0], [0.4 + (i % 10) as f32 / 300.0, 0.6 - (i / 10) as f32 / 300.0])).collect();
        pairs.extend((0..12).map(|i| ([i as f32 / 100.0, 0.1], [0.9, 0.1 + i as f32 / 100.0])));
        let (m, off) = fit(&pairs).unwrap();
        assert!(off < 1e-3 && (m[0] - 6.0).abs() < 0.05 && (m[3] + 6.0).abs() < 0.05, "{m:?} {off}");
    }

    /// Against the game's own file: what is added is there and reads back, and the rest is what it was.
    /// `VCS_GAME=<folder> VCS_INDEX=<work folder>/index cargo test --release decor -- --ignored`
    #[test]
    #[ignore]
    fn a_decoration_is_added_to_the_games() {
        let game = PathBuf::from(std::env::var("VCS_GAME").expect("VCS_GAME"));
        let names = Some(PathBuf::from("../data/names.txt"));
        let before = Decorations::open(&game, names).unwrap();
        let (n, old) = (before.count().unwrap(), before.b.d.clone());
        assert_eq!(Decorations::read(old.clone()).unwrap().finish(), old, "nothing added gives the same file");
        let mut d = Decorations::read(old.clone()).unwrap();
        let m = [17.0, 0.5, -0.5, 18.0, -7.0, -9.0];
        for (k, picture) in [0x1111_2222_3333_4444u64, 0x5555_6666_7777_8888].into_iter().enumerate() {
            d.add(0x1234_0000 + k as u32, 0x3f50_f104, &m, picture, [0; 2], SHEET << k).unwrap();
        }
        assert!(d.add(0x1234_0000, 1, &m, 1, [0; 2], SHEET).is_err(), "not twice");
        let d = Decorations::read(d.finish()).unwrap();
        assert_eq!(d.count().unwrap(), n + 2);
        for (k, picture) in [0x1111_2222_3333_4444u64, 0x5555_6666_7777_8888].into_iter().enumerate() {
            let p = d.find(0x1234_0000 + k as u32).unwrap().unwrap();
            let layer = d.b.place(u64_at(&d.b.d, p + LAYERS + 8).unwrap()).unwrap().1;
            assert_eq!((u32_at(&d.b.d, p + LAYERS).unwrap(), u64_at(&d.b.d, layer + PICTURES).unwrap()), (1, picture));
            assert_eq!(f32::from_bits(u32_at(&d.b.d, p + MATRIX + 16).unwrap()), -0.5);
            // as large as its sheet; the other four as they were
            assert_eq!((0..5).map(|i| u16::from_le_bytes([d.b.d[p + SIZES + 2 * i], d.b.d[p + SIZES + 2 * i + 1]])).collect::<Vec<_>>(), [1024 << k, 512, 512, 512, 512]);
        }
        for i in 0..n {
            let (a, b) = (before.preset(i).unwrap(), d.preset(i).unwrap());
            assert_eq!(old[a..a + PRESET], d.b.d[b..b + PRESET]);
            let (la, lb) = (u64_at(&old, a + LAYERS + 8).unwrap(), u64_at(&d.b.d, b + LAYERS + 8).unwrap());
            let layers = u32_at(&old, a + LAYERS).unwrap() as usize * LAYER;
            if layers > 0 {
                let (a, b) = (before.b.place(la).unwrap().1, d.b.place(lb).unwrap().1);
                assert_eq!(old[a..a + layers], d.b.d[b..b + layers]);
            }
        }
    }

    /// What the game's presets say at their sizes, against how large their pictures are (VCS_GAME). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn sizes_of_the_games() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let all = Decorations::open(&game, Some(PathBuf::from("../data/names.txt"))).unwrap();
        let d = &all.b.d;
        let store = sixng_core::ttpf::global(&game);
        let mut count: BTreeMap<String, usize> = BTreeMap::new();
        for i in 0..all.count().unwrap() {
            let p = all.preset(i).unwrap();
            let said: Vec<u16> = (SIZES - 6..SIZES + 10).step_by(2).map(|k| u16::from_le_bytes([d[p + k], d[p + k + 1]])).collect();
            let n = u32_at(d, p + LAYERS).unwrap() as usize;
            let mut real = Vec::new();
            if n > 0 {
                let at = all.b.place(u64_at(d, p + LAYERS + 8).unwrap()).unwrap().1;
                for l in (0..n).map(|k| at + k * LAYER) {
                    real.push((0..5).filter_map(|k| store.get(u64_at(d, l + PICTURES + 8 * k).ok()?)).map(|t| (t.1.width, t.1.height)).collect::<Vec<_>>());
                }
            }
            *count.entry(format!("{said:?} layers {n} pictures {real:?}")).or_default() += 1;
        }
        let mut list: Vec<_> = count.into_iter().collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.1));
        list.iter().for_each(|(k, n)| println!("{n:5} {k}"));
    }

    /// Which of the five pictures the game's layers use, of what format and size, with an example of each (VCS_GAME). Only looks.
    #[test]
    #[ignore = "needs the game"]
    fn pictures_of_the_games() {
        let game = PathBuf::from(std::env::var("VCS_GAME").unwrap());
        let all = Decorations::open(&game, Some(PathBuf::from("../data/names.txt"))).unwrap();
        let d = &all.b.d;
        let store = sixng_core::ttpf::global(&game);
        let mut count: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for i in 0..all.count().unwrap() {
            let p = all.preset(i).unwrap();
            let n = u32_at(d, p + LAYERS).unwrap() as usize;
            if n == 0 { continue }
            let at = all.b.place(u64_at(d, p + LAYERS + 8).unwrap()).unwrap().1;
            for l in (0..n).map(|k| at + k * LAYER) {
                let hash = |k: usize| u64_at(d, l + PICTURES + 8 * k).unwrap();
                let kinds: Vec<String> = (0..5).map(|k| match (hash(k), store.get(hash(k))) {
                    (0, _) => "-".into(),
                    (_, None) => "?".into(),
                    (_, Some(t)) => format!("{}", t.1.dxgi_format),
                }).collect();
                let e = count.entry(format!("{kinds:?} flags {:08x}", u32_at(d, l + FLAGS).unwrap())).or_default();
                e.0 += 1;
                if e.1.is_empty() {
                    e.1 = format!("{:08x}: {}", u32_at(d, p + NAME).unwrap(), (0..5).map(|k| format!("{:016x}", hash(k))).collect::<Vec<_>>().join(" "));
                }
            }
        }
        let mut list: Vec<_> = count.into_iter().collect();
        list.sort_by_key(|c| std::cmp::Reverse(c.1.0));
        list.iter().for_each(|(k, n)| println!("{:5} {k}  {}", n.0, n.1));
        let Some(out) = std::env::var_os("VCS_OUT").map(PathBuf::from) else { return };
        let mut left = 24;
        let mut sizes: BTreeMap<String, usize> = BTreeMap::new();
        for i in 0..all.count().unwrap() {
            let p = all.preset(i).unwrap();
            if u32_at(d, p + LAYERS).unwrap() == 0 { continue }
            let l = all.b.place(u64_at(d, p + LAYERS + 8).unwrap()).unwrap().1;
            let at: Vec<_> = (0..3).map(|k| store.get(u64_at(d, l + PICTURES + 8 * k).unwrap())).collect();
            let Some(bump) = at[1].filter(|t| t.1.dxgi_format == 83) else { continue };
            *sizes.entry(format!("{} bump {}x{} colour {:?} surface {:?} zone {:08x}", bump.0.label(), bump.1.width, bump.1.height, at[0].map(|t| t.1.width), at[2].map(|t| (t.1.width, t.1.dxgi_format)), u32_at(d, p + ZONE).unwrap())).or_default() += 1;
            if left > 0 && (at[2].is_some() || i % 40 == 0) {
                left -= 1;
                println!("{:08x} flags {:08x} words {:?}", u32_at(d, p + NAME).unwrap(), u32_at(d, l + FLAGS).unwrap(), (200..272).step_by(4).map(|o| f32::from_bits(u32_at(d, l + o).unwrap())).collect::<Vec<_>>());
                for (k, t) in at.iter().enumerate() {
                    if let Some((s, t)) = t {
                        let (px, w, h) = sixng_core::ttpf::decode_rgba(t, &s.data(t).unwrap(), 0).unwrap();
                        image::RgbaImage::from_raw(w, h, px).unwrap().save(out.join(format!("{:08x}-{k}.png", u32_at(d, p + NAME).unwrap()))).unwrap();
                    }
                }
            }
        }
        sizes.iter().for_each(|(k, n)| println!("{n:5} {k}"));
    }
}
