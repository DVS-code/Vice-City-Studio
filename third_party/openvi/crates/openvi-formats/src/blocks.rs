//! Compressing pictures into the blocks graphics cards read: 4 × 4 pixels, two colours and how far each pixel is
//! between them (BC1), with the alpha beside (BC3). Fast rather than perfect: each block takes the ends of its colours
//! along the line they spread the most.

/// The forms of blocks baked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Block {
    /// 8 bytes a block, opaque.
    Bc1 = 0,
    /// 16 bytes, with alpha.
    Bc3 = 1,
    /// 16 bytes, with alpha: only as the game stores it.
    Bc7 = 2,
}

impl Block {
    /// Bytes of a square picture of `side` pixels.
    pub fn bytes(self, side: u32) -> usize {
        let blocks = side.div_ceil(4).max(1) as usize;
        blocks * blocks * if self == Self::Bc1 { 8 } else { 16 }
    }
}

type Pixel = [u8; 4];

fn to_565([r, g, b]: [f32; 3]) -> u16 {
    let part = |value: f32, most: f32| (value.clamp(0.0, 255.0) / 255.0 * most).round() as u16;
    (part(r, 31.0) << 11) | (part(g, 63.0) << 5) | part(b, 31.0)
}

fn from_565(value: u16) -> [f32; 3] {
    [
        f32::from(value >> 11) / 31.0 * 255.0,
        f32::from((value >> 5) & 63) / 63.0 * 255.0,
        f32::from(value & 31) / 31.0 * 255.0,
    ]
}

/// The colours of a block, 8 bytes.
fn colours(block: &[Pixel; 16]) -> [u8; 8] {
    let points: [[f32; 3]; 16] = block.map(|[r, g, b, _]| [f32::from(r), f32::from(g), f32::from(b)]);
    let mean: [f32; 3] = std::array::from_fn(|axis| points.iter().map(|point| point[axis]).sum::<f32>() / 16.0);
    // The line the colours spread the most along: a few steps towards it are enough.
    let mut spread = [[0.0_f32; 3]; 3];
    for point in &points {
        for a in 0..3 {
            for b in 0..3 {
                spread[a][b] += (point[a] - mean[a]) * (point[b] - mean[b]);
            }
        }
    }
    let mut line = [1.0_f32, 1.0, 1.0];
    for _ in 0..4 {
        let next: [f32; 3] = std::array::from_fn(|a| (0..3).map(|b| spread[a][b] * line[b]).sum());
        let most = next.iter().fold(0.0_f32, |most, value| most.max(value.abs()));
        if most < 1e-6 {
            break;
        }
        line = next.map(|value| value / most);
    }
    let along = |point: &[f32; 3]| -> f32 { (0..3).map(|axis| (point[axis] - mean[axis]) * line[axis]).sum() };
    let length: f32 = line.iter().map(|value| value * value).sum::<f32>().max(1e-6);
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for point in &points {
        let at = along(point) / length;
        low = low.min(at);
        high = high.max(at);
    }
    let end = |at: f32| -> [f32; 3] { std::array::from_fn(|axis| mean[axis] + line[axis] * at) };
    let (mut first, mut second) = (to_565(end(high)), to_565(end(low)));
    // The first above the second: four colours, none of them see-through.
    if first < second {
        std::mem::swap(&mut first, &mut second);
    }
    let mut indices = 0_u32;
    if first != second {
        let (a, b) = (from_565(first), from_565(second));
        let mix = |t: f32| -> [f32; 3] { std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t) };
        let palette = [a, b, mix(1.0 / 3.0), mix(2.0 / 3.0)];
        for (at, point) in points.iter().enumerate() {
            let away = |colour: &[f32; 3]| -> f32 { (0..3).map(|axis| (colour[axis] - point[axis]).powi(2)).sum() };
            let best = (0..4)
                .min_by(|x, y| away(&palette[*x]).total_cmp(&away(&palette[*y])))
                .unwrap_or(0);
            indices |= (best as u32) << (at * 2);
        }
    }
    let mut bytes = [0; 8];
    bytes[..2].copy_from_slice(&first.to_le_bytes());
    bytes[2..4].copy_from_slice(&second.to_le_bytes());
    bytes[4..].copy_from_slice(&indices.to_le_bytes());
    bytes
}

/// The alpha of a block, 8 bytes.
fn alphas(block: &[Pixel; 16]) -> [u8; 8] {
    let values = block.map(|pixel| pixel[3]);
    let high = values.iter().copied().max().unwrap_or(255);
    let low = values.iter().copied().min().unwrap_or(0);
    let mut bytes = [0; 8];
    bytes[0] = high;
    bytes[1] = low;
    if high == low {
        return bytes;
    }
    // Eight steps from the highest to the lowest, the ends first.
    let palette: [f32; 8] = std::array::from_fn(|at| match at {
        0 => f32::from(high),
        1 => f32::from(low),
        at => {
            let step = (at - 1) as f32 / 7.0;
            f32::from(high) + (f32::from(low) - f32::from(high)) * step
        }
    });
    let mut bits = 0_u64;
    for (at, value) in values.iter().enumerate() {
        let away = |of: &f32| (of - f32::from(*value)).abs();
        let best = (0..8)
            .min_by(|x, y| away(&palette[*x]).total_cmp(&away(&palette[*y])))
            .unwrap_or(0);
        bits |= (best as u64) << (at * 3);
    }
    bytes[2..].copy_from_slice(&bits.to_le_bytes()[..6]);
    bytes
}

/// A square RGBA picture of `side` pixels as blocks (BC1 or BC3: BC7 is never made here).
pub fn compress(rgba: &[u8], side: u32, form: Block) -> Vec<u8> {
    compress_oblong(rgba, side, side, form)
}

/// [`compress`] for a picture that need not be square (VCS change).
pub fn compress_oblong(rgba: &[u8], width: u32, height: u32, form: Block) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let (across, down) = (width.div_ceil(4).max(1), height.div_ceil(4).max(1));
    let mut bytes = Vec::with_capacity(across * down * if form == Block::Bc1 { 8 } else { 16 });
    for row in 0..down {
        for column in 0..across {
            let block: [Pixel; 16] = std::array::from_fn(|at| {
                let x = (column * 4 + at % 4).min(width - 1);
                let y = (row * 4 + at / 4).min(height - 1);
                let start = (y * width + x) * 4;
                std::array::from_fn(|channel| rgba[start + channel])
            });
            if form != Block::Bc1 {
                bytes.extend_from_slice(&alphas(&block));
            }
            bytes.extend_from_slice(&colours(&block));
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(block: &[u8]) -> [[f32; 3]; 16] {
        let first = u16::from_le_bytes([block[0], block[1]]);
        let second = u16::from_le_bytes([block[2], block[3]]);
        let (a, b) = (from_565(first), from_565(second));
        let indices = u32::from_le_bytes([block[4], block[5], block[6], block[7]]);
        std::array::from_fn(|at| {
            let t = [0.0, 1.0, 1.0 / 3.0, 2.0 / 3.0][(indices >> (at * 2) & 3) as usize];
            std::array::from_fn(|axis| a[axis] + (b[axis] - a[axis]) * t)
        })
    }

    #[test]
    fn colours_come_back_close() {
        // From red to blue, in four columns.
        let block: [Pixel; 16] = std::array::from_fn(|at| {
            let t = (at % 4) as f32 / 3.0;
            [(255.0 * (1.0 - t)) as u8, 0, (255.0 * t) as u8, 255]
        });
        let back = decode(&colours(&block));
        for (pixel, [r, _, b]) in block.iter().zip(back) {
            assert!((f32::from(pixel[0]) - r).abs() < 12.0, "{r} for {}", pixel[0]);
            assert!((f32::from(pixel[2]) - b).abs() < 12.0);
        }
        // One colour alone.
        let plain = decode(&colours(&[[100, 150, 200, 255]; 16]));
        assert!((plain[5][1] - 150.0).abs() < 5.0);
    }

    #[test]
    fn alpha_keeps_its_ends() {
        let block: [Pixel; 16] = std::array::from_fn(|at| [0, 0, 0, if at < 8 { 0 } else { 255 }]);
        let bytes = alphas(&block);
        assert_eq!(bytes[..2], [255, 0]);
        let mut bits = [0; 8];
        bits[..6].copy_from_slice(&bytes[2..]);
        let bits = u64::from_le_bytes(bits);
        assert_eq!((bits & 7, bits >> (15 * 3) & 7), (1, 0));
    }

    #[test]
    fn sizes() {
        assert_eq!(Block::Bc1.bytes(16), 128);
        assert_eq!(Block::Bc7.bytes(16), 256);
        assert_eq!(compress(&[0; 16 * 16 * 4], 16, Block::Bc3).len(), 256);
    }
}
