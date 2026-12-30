//! Whether the picture a GTA V car's paint is drawn with is a design: most cars have a plain one there, or one of shade
//! or flakes, which this game's paint has no use for.

use super::Chunk;

/// The part of the paint that a design's colours, or both its black and its white, are at least on.
const COLOURED: f32 = 0.03;
const BOTH: f32 = 0.15;

/// How large the paint is that is drawn with a picture (its sides and RGBA), and whether that is a design: it has colours
/// on some of the car and not on nearly all of it, or black and white both. A picture that repeats over the car is a pattern.
pub fn is_one<'a>(chunks: impl Iterator<Item = &'a Chunk>, (w, h, rgba): &(u32, u32, Vec<u8>)) -> (f32, bool) {
    let (mut area, mut inside, mut coloured, mut black, mut white) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for c in chunks.filter(|c| c.uv[0].len() == c.pos.len()) {
        for t in c.idx.chunks_exact(3) {
            let [a, b, d] = [0, 1, 2].map(|k| c.pos[t[k] as usize]);
            let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| d[k] - a[k]));
            let size = (0..3).map(|k| (u[(k + 1) % 3] * v[(k + 2) % 3] - u[(k + 2) % 3] * v[(k + 1) % 3]).powi(2)).sum::<f32>().sqrt() / 2.0;
            let at: [f32; 2] = std::array::from_fn(|k| t.iter().map(|&i| c.uv[0][i as usize][k]).sum::<f32>() / 3.0);
            area += size;
            if !at.iter().all(|v| (0.0..1.0).contains(v)) {
                continue;
            }
            inside += size;
            let (x, y) = ((at[0] * *w as f32) as usize, (at[1] * *h as f32) as usize);
            let Some(p) = rgba.get((y * *w as usize + x) * 4..).and_then(|p| p.first_chunk::<3>()) else { continue };
            let (lo, hi) = (p.iter().min().copied().unwrap_or(0), p.iter().max().copied().unwrap_or(0));
            if hi - lo > 48 {
                coloured += size;
            } else if hi < 48 {
                black += size;
            } else if lo > 200 {
                white += size;
            }
        }
    }
    let of = |v: f32| v / area.max(1e-9);
    (area, area > 0.0 && of(inside) > 0.95 && ((COLOURED..1.0 - COLOURED).contains(&of(coloured)) || of(black) > BOTH && of(white) > BOTH))
}

/// Whether the second picture of a car's paint is wear on it: clear on most of it, and brown or dark where it isn't.
pub fn is_wear((_, _, rgba): &(u32, u32, Vec<u8>)) -> bool {
    let (mut all, mut clear, mut solid) = (0usize, 0usize, 0usize);
    for p in rgba.chunks_exact(4) {
        all += 1;
        clear += usize::from(p[3] < 32);
        solid += usize::from(p[3] > 128);
    }
    clear * 2 > all && solid * 200 > all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ten squares in a row, each on its own tenth of the picture.
    fn row(times: f32) -> Chunk {
        let mut c = Chunk::default();
        for i in 0..10 {
            let (at, n) = (i as f32, c.pos.len() as u32);
            for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                c.pos.push([at + x, y, 0.0]);
                c.uv[0].push([(at + x) / 10.0 * times, y]);
            }
            c.idx.extend([0, 1, 2, 0, 2, 3].map(|k| n + k));
        }
        c
    }

    fn picture(of: impl Fn(usize) -> [u8; 3]) -> (u32, u32, Vec<u8>) {
        (10, 1, (0..10).flat_map(|i| { let c = of(i); [c[0], c[1], c[2], 255] }).collect())
    }

    #[test]
    fn a_design_is_told_from_shade_and_patterns() {
        let one = |of: &dyn Fn(usize) -> [u8; 3], times| is_one([row(times)].iter(), &picture(of)).1;
        let stripe = |i: usize| if i == 4 { [220, 20, 20] } else { [250; 3] };
        assert!(one(&stripe, 1.0));
        assert!(one(&|i| if i < 5 { [10; 3] } else { [250; 3] }, 1.0));
        assert!(!one(&|i| [100 + 10 * i as u8; 3], 1.0), "shade");
        assert!(!one(&|_| [220, 20, 20], 1.0), "one colour");
        assert!(!one(&stripe, 6.0), "a pattern");
        let layer = |solid: usize| (100, 1, (0..100).flat_map(|i| [90, 60, 40, if i < solid { 255 } else { 0 }]).collect::<Vec<u8>>());
        assert!(is_wear(&layer(5)) && !is_wear(&layer(100)) && !is_wear(&layer(0)));
    }
}
