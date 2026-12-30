//! What is printed on a Forza car: its livery's pictures and its badges, packed into the one picture a game car's livery
//! is. A badge is a small flat patch whose material names a colour picture (a real one, or a plain metal's), a mask of
//! its outline and a normal map, all on its first UV set; most are in the game's shared `_library/Textures.zip`.
use super::*;

/// The pictures a printed material names.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(super) struct Print {
    pub colour: String,
    pub mask: Option<String>,
    pub relief: Option<String>,
    pub livery: bool,
}

/// How wide and high the car's picture is.
pub(crate) const SIDE: u32 = 2048;
/// The most of it a badge gets, and a livery beside the first.
const BADGE: f32 = 512.0;
const SECOND: f32 = 1024.0;
/// Clear pixels between two pictures, and how much further each is printed than it is used.
const GAP: u32 = 10;
pub(crate) const EDGE: u32 = 3;

/// The pictures of a badge's or a label's material; None: it has none to print (a mark only embossed in the paint), or it
/// is small print nobody sees outside (the symbols of buttons, the stickers in the door frames).
pub(super) fn of_badge(b: &Blob) -> Option<Print> {
    sort(names_in(b))
}

fn sort(names: Vec<String>) -> Option<Print> {
    let file = |n: &str| n.rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    let is = |n: &str, words: &[&str]| words.iter().any(|w| file(n).contains(w));
    let find = |words: &[&str]| names.iter().find(|n| is(n, words)).cloned();
    if names.iter().any(|n| is(n, &["symbols", "doortags"])) {
        return None;
    }
    let other = |n: &&String| !is(n, &["_nrml", "_normal", "_rmao", "_alpha_", "_opac", "_emissive", "_lite"]);
    let plain = |n: &&String| !is(n, &["blankwhite", "flat_texture", "flatcolor"]);
    let mask = find(&["_alpha_", "_opac"]);
    let colour = names.iter().filter(other).find(plain).or_else(|| names.iter().find(other).filter(|_| mask.is_some()))?.clone();
    Some(Print { colour, mask, relief: find(&["_nrml", "_normal"]), livery: false })
}

pub(crate) struct Picture {
    pub(crate) w: usize,
    pub(crate) h: usize,
    pub(crate) rgba: Vec<u8>,
}

impl Picture {
    /// The colour at a UV, between its pixels, and past its edge as at it.
    pub(crate) fn at(&self, u: f32, v: f32) -> [f32; 4] {
        let (x, y) = ((u * self.w as f32 - 0.5).clamp(0.0, self.w as f32 - 1.0), (v * self.h as f32 - 0.5).clamp(0.0, self.h as f32 - 1.0));
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let p = |x: usize, y: usize, k: usize| self.rgba[(y * self.w + x) * 4 + k] as f32;
        let (fx, fy) = (x.fract(), y.fract());
        std::array::from_fn(|k| (p(x0, y0, k) * (1.0 - fx) + p(x1, y0, k) * fx) * (1.0 - fy) + (p(x0, y1, k) * (1.0 - fx) + p(x1, y1, k) * fx) * fy)
    }

    /// The mean of the pixels around a UV: `step` is how far apart two printed pixels are on it.
    pub(crate) fn over(&self, uv: [f32; 2], step: [f32; 2]) -> [f32; 4] {
        let n = |k: usize, size: usize| ((step[k] * size as f32).ceil() as usize).clamp(1, 8);
        let (nx, ny) = (n(0, self.w), n(1, self.h));
        let mut sum = [0.0; 4];
        for j in 0..ny {
            for i in 0..nx {
                let c = self.at(uv[0] + ((i as f32 + 0.5) / nx as f32 - 0.5) * step[0], uv[1] + ((j as f32 + 0.5) / ny as f32 - 0.5) * step[1]);
                (0..4).for_each(|k| sum[k] += c[k]);
            }
        }
        sum.map(|v| v / (nx * ny) as f32)
    }
}

/// Where the pictures are: the car's own zip, the game's own of the same car, and what all cars share.
pub(super) struct Shelf<'a> {
    pub car: &'a mut Car,
    pub original: Option<&'a mut Car>,
    library: Option<(forza_parts::Zip, HashMap<String, String>)>,
    read: HashMap<String, Option<std::rc::Rc<Picture>>>,
}

impl<'a> Shelf<'a> {
    /// `cars`: folders that may have the shared `_library` in them.
    pub(super) fn new(car: &'a mut Car, original: Option<&'a mut Car>, cars: &[PathBuf]) -> Shelf<'a> {
        let library = cars.iter().map(|c| c.join("_library").join("Textures.zip")).find(|f| f.is_file()).and_then(|f| forza_parts::open(&f).ok());
        let library = library.map(|z| {
            let names = z.file_names().map(|n| (forza_parts::plain(n), n.to_owned())).collect();
            (z, names)
        });
        Shelf { car, original, library, read: HashMap::new() }
    }

    fn bytes(&mut self, name: &str) -> Option<Vec<u8>> {
        let file = forza_parts::plain(name);
        if let Some(shared) = file.find("/_library/textures/").map(|i| &file[i + 19..])
            && let Some((zip, names)) = &mut self.library
            && let Some(full) = names.get(shared)
        {
            let mut b = Vec::new();
            zip.by_name(full).ok()?.read_to_end(&mut b).ok()?;
            return Some(b);
        }
        for car in std::iter::once(&mut *self.car).chain(self.original.as_deref_mut()) {
            let own = car.names().find(|n| n.starts_with("textures/") && file.ends_with(n.as_str())).cloned();
            if let Some(b) = own.and_then(|n| car.read(&n).ok()) {
                return Some(b);
            }
        }
        None
    }

    fn picture(&mut self, name: &str) -> Option<std::rc::Rc<Picture>> {
        if !self.read.contains_key(name) {
            let p = self.bytes(name).and_then(|b| swatch(&b).ok()).map(|(w, h, rgba)| std::rc::Rc::new(Picture { w, h, rgba }));
            self.read.insert(name.to_owned(), p);
        }
        self.read[name].clone()
    }
}

/// A picture's place on the car's: which UVs of it are shown, and where.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Cell {
    pub(crate) low: [f32; 2],
    pub(crate) high: [f32; 2],
    pub(crate) at: [u32; 2],
    pub(crate) size: [u32; 2],
}

impl Cell {
    pub(crate) fn uv(&self, uv: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|k| (self.at[k] as f32 + (uv[k] - self.low[k]) / (self.high[k] - self.low[k]) * self.size[k] as f32) / SIDE as f32)
    }
}

/// Puts rectangles in rows, the highest first, in a strip of the car's picture from `top` to `bottom`; None: no room. The
/// last corner stays clear, for the stock stickers (parts.rs `clear_spot`).
pub(crate) fn rows(sizes: &[[u32; 2]], top: u32, bottom: u32) -> Option<Vec<[u32; 2]>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse((sizes[i][1], sizes[i][0])));
    let (mut x, mut y, mut high) = (GAP, top + GAP, 0);
    let mut out = vec![[0; 2]; sizes.len()];
    for i in order {
        let [w, h] = sizes[i];
        let right = |y: u32| if y + h + GAP > SIDE - 2 * SIDE / 32 { SIDE - 2 * SIDE / 32 } else { SIDE };
        if x + w + GAP > right(y) {
            (x, y, high) = (GAP, y + high + GAP, 0);
        }
        if x + w + GAP > right(y) || y + h + GAP > bottom {
            return None;
        }
        out[i] = [x, y];
        x += w + GAP;
        high = high.max(h);
    }
    Some(out)
}

/// The car's printed picture (a PNG) out of `prints`, whose numbers the shapes have by vertex, and the shapes' UVs moved
/// onto it. What has no picture or no place is taken off. `worn`: whether a shape is on the car as it is sold.
pub(super) fn pack<'s>(prints: &[Print], shapes: impl Iterator<Item = (bool, &'s mut Shape)>, shelf: &mut Shelf, notes: &mut Vec<String>) -> Option<Vec<u8>> {
    let mut shapes: Vec<(bool, &mut Shape)> = shapes.filter(|s| s.1.uv.len() == s.1.pos.len() && s.1.pic.len() == s.1.pos.len()).collect();
    // how much each is used, and which UVs of it
    let mut used = vec![(0usize, 0usize, [f32::MAX; 2], [f32::MIN; 2]); prints.len()];
    for (worn, s) in &shapes {
        for t in s.idx.chunks_exact(3) {
            let u = &mut used[s.pic[t[0] as usize] as usize];
            u.0 += usize::from(*worn);
            u.1 += 1;
            for &v in t {
                for k in 0..2 {
                    u.2[k] = u.2[k].min(s.uv[v as usize][k]);
                    u.3[k] = u.3[k].max(s.uv[v as usize][k]);
                }
            }
        }
    }
    let short = |n: &str| n.rsplit(['\\', '/']).next().unwrap_or("").to_owned();
    let mut cells: Vec<Option<Cell>> = vec![None; prints.len()];
    // the livery most of the car has comes first, in its own size
    let first = (0..prints.len()).filter(|&i| prints[i].livery && used[i].1 > 0 && shelf.picture(&prints[i].colour).is_some()).max_by_key(|&i| (used[i].0, used[i].1));
    let mut small: Vec<(usize, [f32; 2])> = Vec::new();
    for i in (0..prints.len()).filter(|&i| Some(i) != first && used[i].1 > 0) {
        let (p, (_, n, low, high)) = (&prints[i], used[i]);
        let Some(colour) = shelf.picture(&p.colour) else {
            notes.push(format!("{}: {n} triangles without their picture", short(&p.colour)));
            continue;
        };
        let across: [f32; 2] = std::array::from_fn(|k| high[k] - low[k]);
        if !across.iter().all(|a| (1e-4..1.7).contains(a)) {
            notes.push(format!("{}: {n} triangles of a pattern, not a badge", short(&p.colour)));
            continue;
        }
        // a plain metal's picture is small: the mask says how fine the badge is
        let mask = p.mask.as_ref().and_then(|m| shelf.picture(m));
        let (w, h) = mask.as_ref().map_or((colour.w, colour.h), |m| (m.w.max(colour.w), m.h.max(colour.h)));
        let size = [across[0] * w as f32, across[1] * h as f32];
        let ease = ((if p.livery { SECOND } else { BADGE }) / size[0].max(size[1])).min(1.0);
        small.push((i, size.map(|s| s * ease)));
    }
    // the strip they need under the livery, all of them smaller if they can't be placed
    let mut top = 0;
    let mut ease = 1.0f32;
    while !small.is_empty() {
        let sizes: Vec<[u32; 2]> = small.iter().map(|s| s.1.map(|v| (v * ease).round().clamp(4.0, SIDE as f32 - 200.0) as u32)).collect();
        let strips: &[u32] = if first.is_some() { &[SIDE - 256, SIDE - 512] } else { &[0] };
        if let Some((t, at)) = strips.iter().find_map(|&t| rows(&sizes, t, SIDE).map(|r| (t, r))) {
            top = t;
            for (((i, _), size), at) in small.iter().zip(sizes).zip(at) {
                cells[*i] = Some(Cell { low: used[*i].2, high: used[*i].3, at, size });
            }
            break;
        }
        ease *= 0.85;
        if ease < 0.15 {
            notes.push(format!("no room for {} badges", small.len()));
            break;
        }
    }
    if let Some(i) = first {
        let whole = top == 0;
        cells[i] = Some(Cell { low: [0.0; 2], high: [1.0; 2], at: [0; 2], size: [SIDE, if whole { SIDE } else { top }] });
    }

    let mut out = image::RgbaImage::new(SIDE, SIDE);
    for (i, cell) in cells.iter().enumerate() {
        let Some(c) = cell else { continue };
        let p = &prints[i];
        let colour = shelf.picture(&p.colour)?;
        let mask = p.mask.as_ref().and_then(|m| shelf.picture(m));
        let relief = p.relief.as_ref().and_then(|m| shelf.picture(m));
        let step: [f32; 2] = std::array::from_fn(|k| (c.high[k] - c.low[k]) / c.size[k] as f32);
        let edge = if Some(i) == first { 0 } else { EDGE };
        for y in 0..c.size[1] + 2 * edge {
            for x in 0..c.size[0] + 2 * edge {
                let uv: [f32; 2] = std::array::from_fn(|k| c.low[k] + ([x, y][k] as f32 - edge as f32 + 0.5) * step[k]);
                let mut rgba = colour.over(uv, step);
                if let Some(m) = &mask {
                    rgba[3] = m.over(uv, step)[0];
                }
                if let Some(r) = &relief {
                    // its shape, lit from above
                    let n = r.over(uv, step).map(|v| v / 127.5 - 1.0);
                    let light = (1.0 + 0.55 * n[1] - 0.12 * n[0].abs()).clamp(0.45, 1.3);
                    (0..3).for_each(|k| rgba[k] *= light);
                }
                let at = [c.at[0] + x, c.at[1] + y].map(|v| v.checked_sub(edge).filter(|v| *v < SIDE));
                if let [Some(x), Some(y)] = at {
                    out.put_pixel(x, y, image::Rgba(rgba.map(|v| v.round().clamp(0.0, 255.0) as u8)));
                }
            }
        }
    }
    // the shapes on it
    let mut any = false;
    for (_, s) in &mut shapes {
        let Shape { idx, uv, pic, .. } = &mut **s;
        *idx = idx.chunks_exact(3).filter(|t| cells[pic[t[0] as usize] as usize].is_some()).flatten().copied().collect();
        any |= !idx.is_empty();
        for (uv, pic) in uv.iter_mut().zip(pic.iter()) {
            if let Some(c) = cells[*pic as usize] {
                *uv = c.uv(*uv);
            }
        }
    }
    if !any {
        return None;
    }
    let mut png = Vec::new();
    out.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_badge_names_its_pictures() {
        let names = |n: &[&str]| n.iter().map(|n| format!("Game:\\media\\cars\\_library\\textures\\badges\\{n}.swatchbin")).collect::<Vec<_>>();
        let p = sort(names(&["gtr_007_nrml_t6", "gtr_007_basecoloralpha_mj", "gtr_007_rmao_dc", "gtr_007_alpha_ao"])).unwrap();
        assert!(p.colour.contains("basecoloralpha_mj") && p.mask.unwrap().contains("alpha_ao") && p.relief.unwrap().contains("nrml_t6"));
        // a plain metal in the badge's outline
        let p = sort(names(&["disegno_001_nrml_h", "plainmetals_001_chrome_0", "disegno_001_rmao_2", "disegno_001_alpha_k"])).unwrap();
        assert!(p.colour.contains("chrome") && p.mask.is_some());
        // the blank one beside the real one isn't it, and a mark that is only embossed has nothing to print
        assert!(sort(names(&["blankwhite_diff_0", "forza_003_basecoloralpha_5"])).unwrap().colour.contains("forza_003"));
        assert_eq!(sort(names(&["x_embossed_nrml_m"])), None);
        assert_eq!(sort(names(&["nis_symbols_basecoloralpha_4"])), None);
    }

    #[test]
    fn rows_keep_apart_and_leave_the_corner() {
        let sizes = vec![[500, 256], [500, 300], [900, 100], [512, 512], [64, 64]];
        let at = rows(&sizes, 0, SIDE).unwrap();
        for i in 0..sizes.len() {
            for j in 0..i {
                let apart = (0..2).any(|k| at[i][k] + sizes[i][k] + GAP <= at[j][k] || at[j][k] + sizes[j][k] + GAP <= at[i][k]);
                assert!(apart, "{i} on {j}");
            }
        }
        assert_eq!(rows(&[[1950, 1000], [1950, 1000]], 0, SIDE), None);
        let last = rows(&[[1980, 300]], SIDE - 256, SIDE);
        assert_eq!(last, None);
        // the UVs land in the cell
        let c = Cell { low: [0.25, 0.0], high: [0.75, 1.0], at: [100, 200], size: [512, 64] };
        assert_eq!(c.uv([0.5, 0.5]), [(100.0 + 256.0) / 2048.0, (200.0 + 32.0) / 2048.0]);
    }
}
