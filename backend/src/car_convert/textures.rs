//! The pictures a model is drawn with, carried over to the game car: they are packed into the one picture a car's livery
//! is, and what they are on is printed with it, over the plain finish it has. A car far away, whose model has no
//! stickers, shows the finish.
use super::*;
use std::sync::Arc;
use crate::forza::prints::{Cell, EDGE, Picture as Pixels, SIDE, rows};

/// The most of the car's picture one material's gets, where there are several.
const MOST: f32 = 1000.0;
/// How often a picture may repeat over what hangs together on it; more is a pattern, which there is no room for.
const TIMES: f32 = 2.0;
/// How far over the surface a print lies in the preview, in metres (the game's model has it a little further out).
const OVER: f32 = 0.001;
/// The part of the paint that has a colour of its own, from which on a picture is more than shade.
const COLOURED: f32 = 0.03;

/// One picture and what is printed with it.
struct Sheet {
    file: Picture,
    pixels: Pixels,
    low: [f32; 2],
    high: [f32; 2],
    parts: Vec<Part>,
}

/// The parts to print over the model's, all on one picture, and how many pictures are on it. The liveries among `parts`
/// are moved onto the same one.
pub(super) fn carry(parts: &mut Vec<Part>, opt: &Options, warnings: &mut Vec<String>) -> (Vec<Part>, usize) {
    let is_livery = |p: &Part| p.uv.is_some() && p.picture.is_some() && opt.finish_of(p) == "livery";
    let mut liveries: Vec<Picture> = Vec::new();
    for p in parts.iter().filter(|p| is_livery(p)) {
        let file = p.picture.as_ref().unwrap();
        if !liveries.contains(file) {
            liveries.push(file.clone());
        }
    }
    let mut sheets: Vec<Sheet> = Vec::new();
    let mut read: Vec<((Picture, bool), Option<usize>)> = Vec::new();
    let mut patterns: Vec<String> = Vec::new();
    for p in parts.iter().filter(|p| p.kind != Kind::Wheel) {
        let look = opt.finish_of(p);
        let asked = look == "livery" && p.picture.is_none();
        let (Some(drawn), Some(uv)) = (&p.drawn, &p.uv) else { continue };
        if (opt.plain && !asked) || matches!(look, "none" | "glass" | "gauges" | "cabin") || is_lamp(look) || is_livery(p) || uv.len() != p.pos.len() {
            continue;
        }
        let known = read.iter().find(|r| Arc::ptr_eq(&r.0.0, &drawn.0) && r.0.1 == drawn.1 || r.0 == *drawn).map(|r| r.1);
        let at = known.unwrap_or_else(|| {
            let at = pixels(&drawn.0, drawn.1).map(|pixels| {
                sheets.push(Sheet { file: drawn.0.clone(), pixels, low: [f32::MAX; 2], high: [f32::MIN; 2], parts: Vec::new() });
                sheets.len() - 1
            });
            read.push((drawn.clone(), at));
            at
        });
        let Some(at) = at else { continue };
        // the paint keeps its colour where the picture only shades it, or where the user chose paint
        if look == "paint" && (opt.finishes.contains_key(&p.material) || !coloured(p, uv, &sheets[at].pixels)) {
            continue;
        }
        let s = &mut sheets[at];
        let print = laid(p, uv, OVER);
        if print.idx.len() < p.idx.len() / 2 && !patterns.contains(&p.material) {
            patterns.push(p.material.clone());
        }
        if print.idx.is_empty() {
            continue;
        }
        for v in print.uv.as_ref().unwrap() {
            for k in 0..2 {
                s.low[k] = s.low[k].min(v[k]);
                s.high[k] = s.high[k].max(v[k]);
            }
        }
        s.parts.push(print);
    }
    sheets.retain(|s| !s.parts.is_empty());
    if !patterns.is_empty() {
        warnings.push(format!("The pictures of {} repeat too often to be kept, so they have a plain finish.", patterns.join(", ")));
    }
    // a livery on its own is the car's picture as it is
    if sheets.is_empty() && liveries.len() < 2 {
        return (Vec::new(), 0);
    }
    let of_livery = liveries.len();
    let mut all: Vec<Sheet> = liveries.iter().filter_map(|l| Some(Sheet { file: l.clone(), pixels: pixels(l, true)?, low: [0.0; 2], high: [1.0; 2], parts: Vec::new() })).collect();
    if all.len() < of_livery {
        warnings.push("A livery's picture can't be read, so the model's pictures are left out.".into());
        return (Vec::new(), 0);
    }
    // a livery that is laid over its own edges repeats too
    let mut repeated: Vec<String> = Vec::new();
    let mut left: Vec<Part> = Vec::new();
    for p in parts.iter_mut().filter(|p| is_livery(p)) {
        let s = all.iter_mut().find(|s| Some(&s.file) == p.picture.as_ref()).unwrap();
        // what the picture repeats too often on keeps its surface, without the picture
        let wide = too_wide(p);
        if !wide.is_empty() {
            let mut q = p.some_of(&wide);
            (q.picture, q.uv, q.drawn, q.kind) = (None, None, None, Kind::Paint);
            left.push(q);
            if !repeated.contains(&p.material) {
                repeated.push(p.material.clone());
            }
        }
        *p = laid(p, p.uv.as_ref().unwrap(), 0.0);
        for v in p.uv.as_ref().unwrap() {
            (0..2).for_each(|k| s.high[k] = s.high[k].max(v[k]));
        }
    }
    if !repeated.is_empty() {
        warnings.push(format!("Parts of {} repeat their picture too often, so they have a plain finish.", repeated.join(", ")));
    }
    all.extend(sheets);
    let Some((picture, cells)) = pack(&all) else {
        parts.append(&mut left);
        warnings.push("The model has more pictures than a car has room for, so it has plain finishes.".into());
        return (Vec::new(), 0);
    };
    let moved = |p: &mut Part, c: &Cell| {
        p.uv.iter_mut().flatten().for_each(|v| *v = c.uv(*v));
        p.picture = Some(picture.clone());
    };
    for p in parts.iter_mut().filter(|p| is_livery(p)) {
        let i = all.iter().position(|s| Some(&s.file) == p.picture.as_ref()).unwrap();
        moved(p, &cells[i]);
    }
    parts.append(&mut left);
    let mut out = Vec::new();
    let n = all.len();
    for (s, c) in all.into_iter().zip(&cells) {
        for mut p in s.parts {
            moved(&mut p, c);
            out.push(p);
        }
    }
    (out, n)
}

fn pixels(file: &Picture, clear: bool) -> Option<Pixels> {
    let mut im = image::load_from_memory(file).ok()?.to_rgba8();
    if !clear {
        im.pixels_mut().for_each(|p| p.0[3] = 255);
    }
    Some(Pixels { w: im.width() as usize, h: im.height() as usize, rgba: im.into_raw() })
}

/// Whether the picture gives this paint colours of its own.
fn coloured(p: &Part, uv: &[[f32; 2]], pixels: &Pixels) -> bool {
    let (mut all, mut own) = (0f32, 0f32);
    for t in p.idx.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|k| p.pos[t[k] as usize]);
        let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
        let size = (0..3).map(|k| (u[(k + 1) % 3] * v[(k + 2) % 3] - u[(k + 2) % 3] * v[(k + 1) % 3]).powi(2)).sum::<f32>().sqrt();
        let at: [f32; 2] = std::array::from_fn(|k| (t.iter().map(|&i| uv[i as usize][k]).sum::<f32>() / 3.0).rem_euclid(1.0));
        let c = pixels.at(at[0], at[1]);
        let (lo, hi) = (c[..3].iter().copied().fold(255.0, f32::min), c[..3].iter().copied().fold(0.0, f32::max));
        all += size;
        own += if hi - lo > 48.0 { size } else { 0.0 };
    }
    own > all * COLOURED
}

/// The triangles of a part that a picture goes over more than `TIMES` on.
fn too_wide(p: &Part) -> Vec<usize> {
    let uv = p.uv.as_ref().unwrap();
    let over = |t: &[u32], k: usize| {
        let (lo, hi) = t.iter().map(|&v| uv[v as usize][k]).fold((f32::MAX, f32::MIN), |(l, h), v| (l.min(v), h.max(v)));
        hi - (lo + 0.002).floor() > TIMES
    };
    p.idx.chunks_exact(3).enumerate().filter(|(_, t)| (0..2).any(|k| over(t, k))).map(|(i, _)| i).collect()
}

/// `p` for printing: what hangs together on the picture is moved to where that begins, or triangle by triangle where it
/// goes on past `TIMES`; triangles that are larger than that on it are left out. `over`: how far out it is moved.
fn laid(p: &Part, uv: &[[f32; 2]], over: f32) -> Part {
    let mut root: Vec<u32> = (0..p.pos.len() as u32).collect();
    fn top(root: &mut [u32], mut v: u32) -> u32 {
        while root[v as usize] != v {
            root[v as usize] = root[root[v as usize] as usize];
            v = root[v as usize];
        }
        v
    }
    for t in p.idx.chunks_exact(3) {
        let a = top(&mut root, t[0]);
        for &v in &t[1..] {
            let b = top(&mut root, v);
            root[b as usize] = a;
        }
    }
    let mut boxes: HashMap<u32, [[f32; 2]; 2]> = HashMap::new();
    let grown = |b: &mut [[f32; 2]; 2], v: [f32; 2]| (0..2).for_each(|k| (b[0][k], b[1][k]) = (b[0][k].min(v[k]), b[1][k].max(v[k])));
    for &v in &p.idx {
        grown(boxes.entry(top(&mut root, v)).or_insert([[f32::MAX; 2], [f32::MIN; 2]]), uv[v as usize]);
    }
    // the end of a picture is where it begins again: a hair past it is on it
    let begin = |b: &[[f32; 2]; 2]| -> [f32; 2] { std::array::from_fn(|k| (b[0][k] + 0.002).floor()) };
    let fits = |b: &[[f32; 2]; 2]| (0..2).all(|k| b[1][k] - begin(b)[k] <= TIMES);
    let mut out = p.some_of(&[]);
    let mut to: HashMap<(u32, [i32; 2]), u32> = HashMap::new();
    let mut at: Vec<[f32; 2]> = Vec::new();
    for t in p.idx.chunks_exact(3) {
        let whole = boxes[&top(&mut root, t[0])];
        let from = if fits(&whole) {
            begin(&whole)
        } else {
            let mut own = [[f32::MAX; 2], [f32::MIN; 2]];
            t.iter().for_each(|&v| grown(&mut own, uv[v as usize]));
            if !fits(&own) {
                continue;
            }
            begin(&own)
        };
        for &v in t {
            let i = *to.entry((v, from.map(|f| f as i32))).or_insert_with(|| {
                out.pos.push(std::array::from_fn(|k| p.pos[v as usize][k] + p.nrm[v as usize][k] * over));
                out.nrm.push(p.nrm[v as usize]);
                at.push(std::array::from_fn(|k| uv[v as usize][k] - from[k]));
                at.len() as u32 - 1
            });
            out.idx.push(i);
        }
    }
    out.uv = Some(at);
    out
}

/// The one picture (a PNG), and where each sheet's is on it.
fn pack(sheets: &[Sheet]) -> Option<(Picture, Vec<Cell>)> {
    let most = if sheets.len() == 1 { SIDE as f32 } else { MOST };
    let full: Vec<[f32; 2]> = sheets
        .iter()
        .map(|s| {
            let size = [(s.high[0] - s.low[0]) * s.pixels.w as f32, (s.high[1] - s.low[1]) * s.pixels.h as f32];
            let ease = (most / size[0].max(size[1]).max(1.0)).min(1.0);
            size.map(|v| v * ease)
        })
        .collect();
    let mut ease = 1.0f32;
    let (sizes, at) = loop {
        let sizes: Vec<[u32; 2]> = full.iter().map(|s| s.map(|v| (v * ease).round().clamp(4.0, SIDE as f32 - 200.0) as u32)).collect();
        if let Some(at) = rows(&sizes, 0, SIDE) {
            break (sizes, at);
        }
        ease *= 0.93;
        if ease < 0.06 {
            return None;
        }
    };
    let mut out = image::RgbaImage::new(SIDE, SIDE);
    let mut cells = Vec::new();
    for ((s, size), at) in sheets.iter().zip(sizes).zip(at) {
        // one spot of a picture is a place too
        let high: [f32; 2] = std::array::from_fn(|k| s.high[k].max(s.low[k] + 1e-4));
        let c = Cell { low: s.low, high, at, size };
        let step: [f32; 2] = std::array::from_fn(|k| (high[k] - s.low[k]) / size[k] as f32);
        for y in 0..size[1] + 2 * EDGE {
            for x in 0..size[0] + 2 * EDGE {
                let uv: [f32; 2] = std::array::from_fn(|k| (s.low[k] + ([x, y][k] as f32 - EDGE as f32 + 0.5) * step[k]).rem_euclid(1.0));
                let (Some(x), Some(y)) = ((at[0] + x).checked_sub(EDGE).filter(|v| *v < SIDE), (at[1] + y).checked_sub(EDGE).filter(|v| *v < SIDE)) else { continue };
                out.put_pixel(x, y, image::Rgba(s.pixels.over(uv, step).map(|v| v.round().clamp(0.0, 255.0) as u8)));
            }
        }
        cells.push(c);
    }
    let mut png = Vec::new();
    out.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some((Arc::new(png), cells))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(of: impl Fn(u32, u32) -> [u8; 4]) -> Picture {
        let im = image::RgbaImage::from_fn(64, 64, |x, y| image::Rgba(of(x, y)));
        let mut b = Vec::new();
        im.write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
        Arc::new(b)
    }

    /// A square a metre wide whose picture repeats `times`.
    fn square(material: &str, kind: Kind, picture: &Picture, times: f32) -> Part {
        let pos = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
        let uv = pos.iter().map(|p| [p[0] * times + 3.0, p[1] * times - 2.0]).collect();
        Part { name: material.into(), kind, material: material.into(), colour: None, nrm: vec![[0.0, 0.0, 1.0]; 4], pos, uv: Some(uv), idx: vec![0, 1, 2, 0, 2, 3], picture: None, drawn: Some((picture.clone(), false)), tag: None, opens: None }
    }

    fn seen(p: &Part, v: usize) -> [u8; 4] {
        let im = image::load_from_memory(p.picture.as_ref().unwrap()).unwrap().to_rgba8();
        let mid: [f32; 2] = std::array::from_fn(|k| p.idx.iter().map(|&i| p.uv.as_ref().unwrap()[i as usize][k]).sum::<f32>() / p.idx.len() as f32);
        let uv: [f32; 2] = std::array::from_fn(|k| p.uv.as_ref().unwrap()[v][k] * 0.8 + mid[k] * 0.2);
        im.get_pixel((uv[0] * SIDE as f32) as u32, (uv[1] * SIDE as f32) as u32).0
    }

    #[test]
    fn a_models_pictures_go_onto_one() {
        let red = png(|x, _| if x < 32 { [200, 20, 20, 0] } else { [20, 20, 200, 0] });
        let green = png(|_, _| [20, 200, 20, 255]);
        let mut parts = vec![square("seat plastic", Kind::Other, &red, 1.0), square("dash plastic", Kind::Other, &green, 1.0), square("window", Kind::Glass, &green, 1.0)];
        let (out, n) = carry(&mut parts, &Options::default(), &mut Vec::new());
        assert_eq!((out.len(), n), (2, 2));
        assert_eq!(out[0].picture, out[1].picture);
        // a material that isn't see-through is solid whatever its picture says there
        assert_eq!([seen(&out[0], 0), seen(&out[0], 1), seen(&out[1], 0)], [[200, 20, 20, 255], [20, 20, 200, 255], [20, 200, 20, 255]]);
        // the model's own parts stay for the finish under it
        assert_eq!(parts[0].idx.len(), 6);
        assert!(carry(&mut parts, &Options { plain: true, ..Default::default() }, &mut Vec::new()).0.is_empty());
    }

    #[test]
    fn paint_keeps_its_colour_under_shade_and_patterns_stay_out() {
        let shade = png(|x, _| [100 + x as u8, 100 + x as u8, 100 + x as u8, 255]);
        let rust = png(|x, _| if x < 20 { [120, 60, 20, 255] } else { [230, 230, 230, 255] });
        let of = |p: Part, o: &Options, w: &mut Vec<String>| carry(&mut vec![p], o, w).0.len();
        let plain = Options::default();
        assert_eq!(of(square("body", Kind::Paint, &shade, 1.0), &plain, &mut Vec::new()), 0);
        let mut worn = square("body", Kind::Paint, &rust, 0.3);
        assert_eq!(of(worn.some_of(&[0, 1]), &plain, &mut Vec::new()), 1);
        worn.material = "body".into();
        assert_eq!(of(worn, &Options { finishes: [("body".to_owned(), "paint".to_owned())].into(), ..Default::default() }, &mut Vec::new()), 0, "the user's own choice");
        let mut told = Vec::new();
        assert_eq!(of(square("mat plastic", Kind::Other, &rust, 9.0), &plain, &mut told), 0);
        assert!(told[0].contains("mat plastic"));
        assert_eq!(of(square("mat plastic", Kind::Other, &rust, 2.0), &plain, &mut Vec::new()), 1);
    }

    #[test]
    fn a_livery_makes_room_for_them() {
        let livery = png(|_, _| [200, 200, 20, 255]);
        let own = png(|_, _| [20, 200, 200, 255]);
        let mut car = square("Livery", Kind::Paint, &livery, 1.0);
        (car.picture, car.drawn) = (Some(livery.clone()), None);
        let mut alone = vec![car.some_of(&[0, 1])];
        assert_eq!(carry(&mut alone, &Options::default(), &mut Vec::new()).1, 0);
        assert_eq!(alone[0].picture, Some(livery.clone()), "a livery alone stays as it is");
        let mut parts = vec![car, square("dash plastic", Kind::Other, &own, 1.0)];
        let (out, n) = carry(&mut parts, &Options::default(), &mut Vec::new());
        assert_eq!((out.len(), n), (1, 2));
        assert_eq!(parts[0].picture, out[0].picture);
        assert_eq!([seen(&parts[0], 0), seen(&out[0], 0)], [[200, 200, 20, 255], [20, 200, 200, 255]]);
    }
}
