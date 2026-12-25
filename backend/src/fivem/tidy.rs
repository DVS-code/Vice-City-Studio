//! What a GTA V car's meshes need before they are parts of a car of this game: badges cut out of their pictures,
//! siren lamps at their real size, the cabin of a right-hand-drive car on the other side, and the second skin that
//! only carries liveries left out.

use std::collections::HashMap;
use std::path::Path;

use super::{Chunk, Pixels, joaat};
use crate::car_convert::{bbox, islands, normalize};
use crate::parts::closest;

impl Chunk {
    /// Its triangles `tris` as a chunk of their own.
    pub(super) fn only(&self, tris: &[usize]) -> Chunk {
        let mut to = Chunk { shader: self.shader, bone: self.bone, ..Chunk::default() };
        let mut at: HashMap<u32, u32> = HashMap::new();
        for &i in tris.iter().flat_map(|t| &self.idx[3 * t..3 * t + 3]) {
            let v = *at.entry(i).or_insert_with(|| {
                let i = i as usize;
                to.pos.push(self.pos[i]);
                to.nrm.push(self.nrm[i]);
                for k in 0..2 {
                    to.uv[k].extend(self.uv[k].get(i));
                }
                to.pos.len() as u32 - 1
            });
            to.idx.push(v);
        }
        to
    }

    pub(super) fn pieces(&self) -> Vec<Chunk> {
        islands(&self.pos, &self.idx).iter().map(|t| self.only(t)).collect()
    }
}

/// Siren lamps are stored a tenth or a hundredth of their size, and GTA V grows them when it draws them.
pub(super) fn grow(c: &mut Chunk) -> bool {
    let Some(b) = bbox(c.pos.iter()) else { return false };
    let size = (0..3).map(|k| b.1[k] - b.0[k]).fold(0.0, f32::max);
    let Some(by) = [10.0, 100.0].into_iter().find(|by| size < 0.015 && (0.03..0.8).contains(&(size * by))) else { return false };
    let mid: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
    c.pos.iter_mut().for_each(|p| *p = std::array::from_fn(|k| mid[k] + (p[k] - mid[k]) * by));
    true
}

/// Triangles by the cells they go through, to ask what lies near a place.
pub(super) struct Near {
    tris: Vec<[[f32; 3]; 3]>,
    cells: HashMap<[i32; 3], Vec<u32>>,
}

const CELL: f32 = 0.06;

impl Near {
    pub(super) fn new<'a>(of: impl Iterator<Item = &'a Chunk>) -> Near {
        let mut n = Near { tris: Vec::new(), cells: HashMap::new() };
        for c in of {
            for t in c.idx.chunks_exact(3) {
                let q = [0, 1, 2].map(|k| c.pos[t[k] as usize]);
                let (lo, hi) = bbox(q.iter()).unwrap_or_default();
                let (lo, hi) = (lo.map(|v| (v / CELL).floor() as i32), hi.map(|v| (v / CELL).floor() as i32));
                for x in lo[0]..=hi[0] {
                    for y in lo[1]..=hi[1] {
                        for z in lo[2]..=hi[2] {
                            n.cells.entry([x, y, z]).or_default().push(n.tris.len() as u32);
                        }
                    }
                }
                n.tris.push(q);
            }
        }
        n
    }

    /// Whether a triangle is within `most` (up to a cell) of `p`.
    fn within(&self, p: [f32; 3], most: f32) -> bool {
        let (lo, hi) = (p.map(|v| ((v - most) / CELL).floor() as i32), p.map(|v| ((v + most) / CELL).floor() as i32));
        (lo[0]..=hi[0]).any(|x| {
            (lo[1]..=hi[1]).any(|y| (lo[2]..=hi[2]).any(|z| self.cells.get(&[x, y, z]).is_some_and(|c| c.iter().any(|&t| closest(p, self.tris[t as usize]).0 <= most))))
        })
    }

    /// Whether nearly all of `c` lies on these triangles.
    pub(super) fn under(&self, c: &Chunk) -> bool {
        let on = c.pos.iter().filter(|p| self.within(**p, 0.005)).count();
        !c.pos.is_empty() && on * 20 >= c.pos.len() * 19
    }
}

/// Puts a cabin piece on the other side of the car. `written`: it has pictures that are read, which must not come out
/// back to front.
pub(super) fn mirror(c: &mut Chunk, written: bool) {
    c.pos.iter_mut().chain(&mut c.nrm).for_each(|v| v[0] = -v[0]);
    c.idx.chunks_exact_mut(3).for_each(|t| t.swap(1, 2));
    if written {
        let (lo, hi) = c.uv[0].iter().fold((f32::MAX, f32::MIN), |a, u| (a.0.min(u[0]), a.1.max(u[0])));
        c.uv[0].iter_mut().for_each(|u| u[0] = lo + hi - u[0]);
    }
}

#[derive(Clone, Copy)]
struct Point {
    pos: [f32; 3],
    nrm: [f32; 3],
    uv: [f32; 2],
    alpha: f32,
}

/// How much of a badge's picture has to be there.
const SOLID: f32 = 0.55;
/// The triangles one badge gets at most.
const MOST: usize = 1500;

struct Cutter<'a> {
    picture: &'a Pixels,
    /// light and dark
    out: [Chunk; 2],
}

impl Cutter<'_> {
    fn sample(&self, uv: [f32; 2]) -> [f32; 4] {
        let (w, h, rgba) = self.picture;
        let (x, y) = (uv[0].rem_euclid(1.0) * *w as f32 - 0.5, uv[1].rem_euclid(1.0) * *h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let mut out = [0.0; 4];
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let by = (if dx == 1 { x - x0 } else { 1.0 - x + x0 }) * (if dy == 1 { y - y0 } else { 1.0 - y + y0 });
            let at = 4 * ((y0 as i32 + dy).rem_euclid(*h as i32) as usize * *w as usize + (x0 as i32 + dx).rem_euclid(*w as i32) as usize);
            for k in 0..4 {
                out[k] += by * rgba[at + k] as f32 / 255.0;
            }
        }
        out
    }

    fn point(&self, a: &Point, b: &Point, c: &Point, u: f32, v: f32) -> Point {
        let mix = |x: f32, y: f32, z: f32| x + (y - x) * u + (z - x) * v;
        let uv = std::array::from_fn(|k| mix(a.uv[k], b.uv[k], c.uv[k]));
        Point {
            pos: std::array::from_fn(|k| mix(a.pos[k], b.pos[k], c.pos[k])),
            nrm: normalize(std::array::from_fn(|k| mix(a.nrm[k], b.nrm[k], c.nrm[k]))),
            uv,
            alpha: self.sample(uv)[3],
        }
    }

    /// Puts down what of a triangle is solid, `light` or dark.
    fn put(&mut self, t: [Point; 3], light: bool) {
        let mut shape: Vec<Point> = Vec::new();
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if a.alpha >= SOLID {
                shape.push(a);
            }
            if (a.alpha >= SOLID) != (b.alpha >= SOLID) {
                let s = (SOLID - a.alpha) / (b.alpha - a.alpha);
                let mix = |x: f32, y: f32| x + (y - x) * s;
                shape.push(Point {
                    pos: std::array::from_fn(|k| mix(a.pos[k], b.pos[k])),
                    nrm: normalize(std::array::from_fn(|k| mix(a.nrm[k], b.nrm[k]))),
                    uv: a.uv,
                    alpha: SOLID,
                });
            }
        }
        if shape.len() < 3 {
            return;
        }
        let to = &mut self.out[usize::from(!light)];
        let base = to.pos.len() as u32;
        to.pos.extend(shape.iter().map(|p| p.pos));
        to.nrm.extend(shape.iter().map(|p| p.nrm));
        to.idx.extend((1..shape.len() as u32 - 1).flat_map(|k| [base, base + k, base + k + 1]));
    }

    fn cut(&mut self, t: [Point; 3], deep: u32) {
        let (w, h) = (self.picture.0 as f32, self.picture.1 as f32);
        // how long its longest side is, in the picture's dots and in metres
        let side = |a: &Point, b: &Point| (((a.uv[0] - b.uv[0]) * w).hypot((a.uv[1] - b.uv[1]) * h), (0..3).map(|k| (a.pos[k] - b.pos[k]).powi(2)).sum::<f32>().sqrt());
        let sides = [side(&t[0], &t[1]), side(&t[1], &t[2]), side(&t[2], &t[0])];
        let (dots, long) = sides.iter().fold((0f32, 0f32), |a, s| (a.0.max(s.0), a.1.max(s.1)));
        let n = ((dots / 1.5).ceil() as usize).clamp(3, 48);
        let (mut solid, mut light, mut all) = (0, 0, 0);
        for i in 0..=n {
            for j in 0..=n - i {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                let c = self.sample(std::array::from_fn(|k| t[0].uv[k] + (t[1].uv[k] - t[0].uv[k]) * u + (t[2].uv[k] - t[0].uv[k]) * v));
                all += 1;
                if c[3] >= SOLID {
                    solid += 1;
                    light += usize::from(0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] > 0.42);
                }
            }
        }
        if solid == 0 {
            return;
        }
        let one = light * 10 <= solid || light * 10 >= solid * 9;
        if solid == all && one || deep == 0 || dots <= 3.0 || long <= 0.002 {
            return self.put(if solid == all { t.map(|p| Point { alpha: 1.0, ..p }) } else { t }, light * 2 >= solid);
        }
        let m = |a: usize, b: usize| self.point(&t[a], &t[b], &t[a], 0.5, 0.0);
        let (ab, bc, ca) = (m(0, 1), m(1, 2), m(2, 0));
        for s in [[t[0], ab, ca], [ab, t[1], bc], [ca, bc, t[2]], [ab, bc, ca]] {
            self.cut(s, deep - 1);
        }
    }
}

/// Whether a piece with a badge's picture is an emblem or writing: not a screw or a rivet, and not a pattern that goes on
/// and on, as stitches and a window's heating wires do.
pub(super) fn worth_it(c: &Chunk) -> bool {
    let Some(b) = bbox(c.pos.iter()) else { return false };
    let long = (0..3).map(|k| b.1[k] - b.0[k]).fold(0.0, f32::max);
    let once = |k: usize| {
        let (lo, hi) = c.uv[0].iter().fold((f32::MAX, f32::MIN), |a, u| (a.0.min(u[k]), a.1.max(u[k])));
        hi - lo < 1.3
    };
    long > 0.015 && c.uv[0].len() == c.pos.len() && once(0) && once(1)
}

/// A badge made of its shape: GTA V draws it as a picture on a see-through piece. Its light and its dark part.
pub(super) fn badge(c: &Chunk, picture: &Pixels) -> [Chunk; 2] {
    // as fine as it can be for what one is worth
    (2..=5).rev().map(|deep| cut(c, picture, deep)).find(|b| b.iter().map(|c| c.idx.len() / 3).sum::<usize>() <= MOST).unwrap_or_default()
}

fn cut(c: &Chunk, picture: &Pixels, deep: u32) -> [Chunk; 2] {
    let mut to = Cutter { picture, out: Default::default() };
    if c.uv[0].len() == c.pos.len() {
        for t in c.idx.chunks_exact(3) {
            let of = |i: u32| {
                let i = i as usize;
                Point { pos: c.pos[i], nrm: c.nrm[i], uv: c.uv[0][i], alpha: to.sample(c.uv[0][i])[3] }
            };
            let t = [of(t[0]), of(t[1]), of(t[2])];
            to.cut(t, deep);
        }
    }
    to.out
}

/// GTA V's paints by their number, as its shops show them.
const PAINTS: [u32; 160] = [
    0x0d1116, 0x1c1d21, 0x32383d, 0x454b4f, 0x999da0, 0xc2c4c6, 0x979a97, 0x637380, 0x63625c, 0x3c3f47, 0x444e54, 0x1d2129, 0x13181f, 0x26282a, 0x515554, 0x151921, 0x1e2429, 0x333a3c,
    0x8c9095, 0x39434d, 0x506272, 0x1e232f, 0x363a3f, 0xa0a199, 0xd3d3d3, 0xb7bfca, 0x778794, 0xc00e1a, 0xda1918, 0xb6111b, 0xa51e23, 0x7b1a22, 0x8e1b1f, 0x6f1818, 0x49111d, 0xb60f25,
    0xd44a17, 0xc2944f, 0xf78616, 0xcf1f21, 0x732021, 0xf27d20, 0xffc91f, 0x9c1016, 0xde0f18, 0x8f1e17, 0xa94744, 0xb16c51, 0x371c25, 0x132428, 0x122e2b, 0x12383c, 0x31423f, 0x155c2d,
    0x1b6770, 0x66b81f, 0x22383e, 0x1d5a3f, 0x2d423f, 0x45594b, 0x65867f, 0x222e46, 0x233155, 0x304c7e, 0x47578f, 0x637ba7, 0x394762, 0xd6e7f1, 0x76afbe, 0x345e72, 0x0b9cf1, 0x2f2d52,
    0x282c4d, 0x2354a1, 0x6ea3c6, 0x112552, 0x1b203e, 0x275190, 0x608592, 0x2446a8, 0x4271e1, 0x3b39e0, 0x1f2852, 0x253aa7, 0x1c3551, 0x4c5f81, 0x58688e, 0x74b5d8, 0xffcf20, 0xfbe212,
    0x916532, 0xe0e13d, 0x98d223, 0x9b8c78, 0x503218, 0x473f2b, 0x221b19, 0x653f23, 0x775c3e, 0xac9975, 0x6c6b4b, 0x402e2b, 0xa4965f, 0x46231a, 0x752b19, 0xbfae7b, 0xdfd5b2, 0xf7edd5,
    0x3a2a1b, 0x785f33, 0xb5a079, 0xfffff6, 0xeaeaea, 0xb0ab94, 0x453831, 0x2a282b, 0x726c57, 0x6a747c, 0x354158, 0x9ba0a8, 0x5870a1, 0xeae6de, 0xdfddd0, 0xf2ad2e, 0xf9a458, 0x83c566,
    0xf1cc40, 0x4cc3da, 0x4e6443, 0xbcac8f, 0xf8b658, 0xfcf9f1, 0xfffffb, 0x81844c, 0xffffff, 0xf21f99, 0xfdd6cd, 0xdf5891, 0xf6ae20, 0xb0ee6e, 0x08e9fa, 0x0a0c17, 0x0c0d18, 0x0e0d14,
    0x9f9e8a, 0x621276, 0x0b1421, 0x11141a, 0x6b1f7b, 0x1e1d22, 0xbc1917, 0x2d362a, 0x696748, 0x7a6c55, 0xc3b492, 0x5a6352, 0x81827f, 0xafd6e4, 0x7a6440, 0x7f6a48,
];

fn rgb(number: u32) -> Option<[u8; 3]> {
    PAINTS.get(number as usize).map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8])
}

/// The first two colours a pack paints the car `name` in: `carvariations.meta`, somewhere near its model.
pub(super) fn colours(folder: &Path, name: &str) -> Option<[[u8; 3]; 2]> {
    let mut left = 400;
    // the metas are often in a folder beside the models': up to the pack's own
    for up in folder.ancestors().take(3) {
        let mut folders = vec![(up.to_owned(), 0)];
        while let Some((f, deep)) = folders.pop() {
            for e in std::fs::read_dir(&f).into_iter().flatten().flatten() {
                left -= 1;
                if left < 0 {
                    return None;
                }
                let (p, n) = (e.path(), e.file_name().to_string_lossy().to_lowercase());
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    if deep < 2 {
                        folders.push((p, deep + 1));
                    }
                } else if n.starts_with("carvariations") && n.ends_with(".meta") && e.metadata().is_ok_and(|m| m.len() < 8 << 20) {
                    if let Some(c) = std::fs::read(&p).ok().and_then(|t| painted(&String::from_utf8_lossy(&t), name)) {
                        return Some(c);
                    }
                }
            }
        }
        // a pack has its manifest at the top: other cars' files are above it
        if ["fxmanifest.lua", "__resource.lua"].iter().any(|m| up.join(m).is_file()) {
            break;
        }
    }
    None
}

fn painted(meta: &str, name: &str) -> Option<[[u8; 3]; 2]> {
    let car = meta.split("<modelName>").skip(1).find(|c| c.split('<').next().is_some_and(|n| n.trim().eq_ignore_ascii_case(name)))?;
    let list = car.split_once("<indices")?.1.split_once('>')?.1.split('<').next()?;
    let mut n = list.split_whitespace().map_while(|v| v.parse().ok());
    Some([rgb(n.next()?)?, rgb(n.next()?)?])
}

/// The shaders whose pictures are read: writing, dials.
pub(super) fn written(shader: u32) -> bool {
    ["badges", "decal", "decal2", "dash_emissive", "dash_emissive_opaque", "lightsemissive"].iter().any(|n| joaat(&format!("vehicle_{n}.sps")) == shader)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(size: f32) -> Chunk {
        Chunk {
            pos: vec![[0.0, 0.0, 0.0], [size, 0.0, 0.0], [size, size, 0.0], [0.0, size, 0.0]],
            nrm: vec![[0.0, 0.0, 1.0]; 4],
            uv: [vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], vec![]],
            idx: vec![0, 1, 2, 0, 2, 3],
            ..Chunk::default()
        }
    }

    fn area(c: &Chunk) -> f32 {
        c.idx.chunks_exact(3).map(|t| {
            let [a, b, d] = [0, 1, 2].map(|k| c.pos[t[k] as usize]);
            ((b[0] - a[0]) * (d[1] - a[1]) - (b[1] - a[1]) * (d[0] - a[0])) / 2.0
        }).sum()
    }

    /// A disc on a see-through picture, its left half white and its right half black.
    #[test]
    fn a_badge_is_cut_out() {
        let n = 128u32;
        let dots = (0..n * n).flat_map(|i| {
            let (x, y) = ((i % n) as f32 - 63.5, (i / n) as f32 - 63.5);
            let c = if x < 0.0 { 255 } else { 0 };
            [c, c, c, if x.hypot(y) < 48.0 { 255 } else { 0 }]
        }).collect();
        let [light, dark] = badge(&sheet(0.128), &(n, n, dots));
        let half = std::f32::consts::PI * 0.048 * 0.048 / 2.0;
        assert!((area(&light) / half - 1.0).abs() < 0.04 && (area(&dark) / half - 1.0).abs() < 0.04, "{} {} {half}", area(&light), area(&dark));
        assert!(light.idx.len() / 3 < 900, "{}", light.idx.len() / 3);
        // nothing of a picture that is hardly there
        let faint = badge(&sheet(0.1), &(1, 1, vec![255, 255, 255, 90]));
        assert!(faint.iter().all(|c| c.idx.is_empty()));
    }

    #[test]
    fn pieces_go_where_they_belong() {
        let paint = sheet(0.5);
        let mut skin = sheet(0.4);
        skin.pos.iter_mut().for_each(|p| p[2] = 0.003);
        let near = Near::new([&paint].into_iter());
        assert!(near.under(&skin));
        skin.pos.iter_mut().for_each(|p| p[2] = 0.02);
        assert!(!near.under(&skin));

        let mut lamp = sheet(0.002);
        assert!(grow(&mut lamp));
        let b = bbox(lamp.pos.iter()).unwrap();
        assert!((b.1[0] - b.0[0] - 0.2).abs() < 1e-4 && !grow(&mut lamp));

        let mut dial = sheet(0.1);
        mirror(&mut dial, true);
        assert_eq!((dial.pos[1][0], dial.uv[0][1][0], &dial.idx[..3]), (-0.1, 0.0, &[0u32, 2, 1][..]));
    }

    #[test]
    fn a_pack_says_its_colours() {
        let m = "<Item><modelName>Other</modelName><colors><Item><indices content=\"char_array\"> 1 2 </indices></Item></colors></Item>\
                 <Item><modelName>car</modelName><colors><Item><indices content=\"char_array\">\n 112 \n 0\n 134</indices></Item></colors></Item>";
        assert_eq!(painted(m, "CAR"), Some([[0xea; 3], [0x0d, 0x11, 0x16]]));
        assert_eq!(painted(m, "ca"), None);
    }
}
