//! What a garment is made of, drawn into its own picture: the weave of each material's fabric under its colour, and the up
//! to four masks of other colours over it (a camouflage, a wash, a trim, a print). A garment preset names all of it
//! (sixng's `matlib`); without this a pair of camouflage shorts is plain khaki, and black canvas shoes are black and not grey.
//!
//! After SixNG's viewer (`sixng-gui/src/fabric.rs`, GPL-3.0-only): the texture with its mips, the order of the layers and
//! the way they are laid over each other are its. What is said there holds here: the second UV set carries the fabric,
//! moved by scale, turn and shift in that order; the weave is as fine as the garment's own picture allows. Not applied:
//! the second colours, the flags of a mask other than turning it around, the weave's bumps, stitches, dirt and sheen.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

use serde::{Deserialize, Serialize};
use sixng_core::export::Workspace;
use sixng_core::matlib::{self, Library};

/// One channel of a repeating texture, with its mips.
struct Tex {
    mips: Vec<(usize, usize, Vec<u8>)>,
}

impl Tex {
    fn new(w: usize, h: usize, px: Vec<u8>) -> Self {
        let mut mips = vec![(w, h, px)];
        while let Some((pw, ph, p)) = mips.last().filter(|m| m.0 > 1 || m.1 > 1) {
            let (nw, nh) = ((pw / 2).max(1), (ph / 2).max(1));
            let at = |x: usize, y: usize| u32::from(p[y.min(ph - 1) * pw + x.min(pw - 1)]);
            let next = (0..nw * nh).map(|i| (i % nw * 2, i / nw * 2)).map(|(x, y)| ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8).collect();
            mips.push((nw, nh, next));
        }
        Self { mips }
    }

    fn level(&self, l: usize, u: f32, v: f32) -> f32 {
        let (w, h, p) = &self.mips[l];
        let (x, y) = (u * *w as f32 - 0.5, v * *h as f32 - 0.5);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |dx: i64, dy: i64| f32::from(p[(y0 as i64 + dy).rem_euclid(*h as i64) as usize * w + (x0 as i64 + dx).rem_euclid(*w as i64) as usize]);
        ((at(0, 0) * (1.0 - fx) + at(1, 0) * fx) * (1.0 - fy) + (at(0, 1) * (1.0 - fx) + at(1, 1) * fx) * fy) / 255.0
    }

    /// Its value (0 to 1) at a place; `foot`: how much of it one texel of the garment's picture covers.
    fn sample(&self, u: f32, v: f32, foot: f32) -> f32 {
        let lod = (foot * self.mips[0].0 as f32).max(1.0).log2().min((self.mips.len() - 1) as f32);
        let l = lod.floor() as usize;
        let a = self.level(l, u, v);
        if l + 1 >= self.mips.len() { a } else { a + (self.level(l + 1, u, v) - a) * (lod - l as f32) }
    }
}

/// A mask of another colour, as it is kept in the work folder.
#[derive(Serialize, Deserialize, Clone)]
struct Mask {
    map: String,
    tint: [u8; 4],
    opacity: f32,
    invert: bool,
    scale: [f32; 2],
    turn: f32,
    shift: [f32; 2],
}

/// A material of a preset, as it is kept.
#[derive(Serialize, Deserialize, Clone)]
struct Cloth {
    colour: [u8; 4],
    weave: String,
    scale: f32,
    turn: f32,
    masks: Vec<Mask>,
}

const FILE: &str = "fabrics1.jsonl";

/// Keeps what the material library says of every preset, a line each: reading the library takes about ten seconds.
pub fn prepare(game: &Path, work: &Path) -> anyhow::Result<()> {
    let kept = work.join("index").join(FILE);
    let made = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    if made(&kept).is_some() && made(&kept) >= made(&work.join("index").join("data.json")) {
        return Ok(());
    }
    let lib = Library::load(&Workspace::new(game, work)).map_err(|e| anyhow::anyhow!(e))?;
    let aside = kept.with_extension(format!("{}.part", std::process::id()));
    let mut out = std::io::BufWriter::new(std::fs::File::create(&aside)?);
    let mut ids: Vec<u32> = lib.presets.keys().copied().collect();
    ids.sort_unstable();
    for id in ids {
        let subs: Vec<Option<Cloth>> = (0..8)
            .map(|s| {
                let colour = lib.colour(id, s, 0)?;
                let tile = lib.tile(id, s).unwrap_or_default();
                let scale = tile.scale.unwrap_or(1.0);
                let masks = lib.layers(id, s).into_iter().filter_map(|l| {
                    Some(Mask {
                        map: l.mask_map,
                        tint: l.tint?,
                        opacity: l.opacity,
                        invert: l.invert,
                        scale: [l.scale[0].unwrap_or(scale), l.scale[1].or(l.scale[0]).unwrap_or(scale)],
                        turn: l.rotation.unwrap_or(0.0),
                        shift: l.translation.map(|t| t.unwrap_or(0.0)),
                    })
                });
                Some(Cloth { colour, weave: tile.material_map, scale, turn: tile.rotation.unwrap_or(0.0), masks: masks.collect() })
            })
            .collect();
        writeln!(out, "{id:08x} {}", serde_json::to_string(&subs)?)?;
    }
    out.into_inner().map_err(|e| anyhow::anyhow!("{e}"))?.sync_all()?;
    std::fs::rename(&aside, &kept)?;
    Ok(())
}

struct Layer {
    mask: Arc<Tex>,
    stops: [[f32; 3]; 3],
    weight: f32,
    invert: bool,
    scale: [f32; 2],
    turn: (f32, f32),
    shift: [f32; 2],
}

struct Sub {
    stops: [[f32; 3]; 3],
    alpha: f32,
    weave: Option<Arc<Tex>>,
    scale: f32,
    turn: (f32, f32),
    layers: Vec<Layer>,
}

/// The materials of a preset, ready to be drawn.
pub struct Fabric(Vec<Option<Sub>>);

/// One channel (0 red, 1 green) of a texture of the stores.
fn texture(game: &Path, hash: &str, channel: usize) -> Option<Arc<Tex>> {
    type Known = Mutex<HashMap<(u64, usize), Option<Arc<Tex>>>>;
    static KNOWN: OnceLock<Known> = OnceLock::new();
    let hash = u64::from_str_radix(hash, 16).ok().filter(|h| *h != 0)?;
    let known = KNOWN.get_or_init(Default::default);
    if let Some(t) = known.lock().unwrap().get(&(hash, channel)) {
        return t.clone();
    }
    let read = || {
        let (store, t) = sixng_core::ttpf::global(game).get(hash)?;
        let (rgba, w, h) = sixng_core::ttpf::decode_rgba(t, &store.data(t).ok()?, 0).ok()?;
        Some(Arc::new(Tex::new(w as usize, h as usize, rgba.chunks_exact(4).map(|p| p[channel]).collect())))
    };
    let t = read();
    known.lock().unwrap().insert((hash, channel), t.clone());
    t
}

fn gradient(stops: &[[f32; 3]; 3], g: f32) -> [f32; 3] {
    let (a, b, t) = if g < 0.5 { (&stops[0], &stops[1], 2.0 * g) } else { (&stops[1], &stops[2], 2.0 * (g - 0.5)) };
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
}

impl Fabric {
    /// The preset `id` (hex); `own`: other base colours for its materials, where they are not the preset's.
    pub fn open(game: &Path, work: &Path, id: &str, own: &[Option<[u8; 3]>]) -> Option<Self> {
        if let Err(e) = prepare(game, work) {
            eprintln!("the fabrics: {e:#}");
            return None;
        }
        let file = std::io::BufReader::new(std::fs::File::open(work.join("index").join(FILE)).ok()?);
        let line = file.lines().map_while(Result::ok).find(|l| l.starts_with(id) && l.as_bytes().get(id.len()) == Some(&b' '))?;
        let subs: Vec<Option<Cloth>> = serde_json::from_str(&line[id.len() + 1..]).ok()?;
        let made = subs.into_iter().enumerate().map(|(s, c)| {
            let c = c?;
            let [r, g, b, a] = c.colour;
            let base = own.get(s).copied().flatten().unwrap_or([r, g, b]);
            let layers = c.masks.iter().filter_map(|m| {
                Some(Layer {
                    mask: texture(game, &m.map, 0)?,
                    stops: matlib::stops([m.tint[0], m.tint[1], m.tint[2]]),
                    weight: m.opacity * f32::from(m.tint[3]) / 255.0,
                    invert: m.invert,
                    scale: m.scale,
                    turn: m.turn.sin_cos(),
                    shift: m.shift,
                })
            });
            Some(Sub { stops: matlib::stops(base), alpha: f32::from(a) / 255.0, weave: texture(game, &c.weave, 1), scale: c.scale, turn: c.turn.sin_cos(), layers: layers.collect() })
        });
        let made: Vec<Option<Sub>> = made.collect();
        made.iter().any(Option::is_some).then_some(Self(made))
    }

    /// The colour (linear) of material `s` at a place of the second UV set, of which one texel covers `foot`.
    pub fn colour(&self, s: usize, uv: [f32; 2], foot: f32) -> [f32; 3] {
        let Some(sub) = self.0.get(s).and_then(Option::as_ref).or_else(|| self.0.iter().flatten().next()) else { return [0.5; 3] };
        let turned = |p: [f32; 2], (sn, cs): (f32, f32)| [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs];
        let g = sub.weave.as_ref().map_or(0.5, |t| {
            let p = turned(uv.map(|v| v * sub.scale), sub.turn);
            t.sample(p[0], p[1], foot * sub.scale.abs())
        });
        let mut c = gradient(&sub.stops, g).map(|x| x * sub.alpha + (1.0 - sub.alpha) * g);
        for l in &sub.layers {
            let p = turned([uv[0] * l.scale[0], uv[1] * l.scale[1]], l.turn);
            let m = l.mask.sample(p[0] + l.shift[0], p[1] + l.shift[1], foot * l.scale[0].abs().max(l.scale[1].abs()));
            let t = (if l.invert { 1.0 - m } else { m }) * l.weight;
            let k = gradient(&l.stops, g);
            c = std::array::from_fn(|i| c[i] + (k[i] - c[i]) * t);
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mask_lays_its_colour_over_the_cloth() {
        let half = Arc::new(Tex::new(2, 1, vec![0, 255]));
        let flat = |c| matlib::stops(c);
        let layer = |invert| Layer { mask: half.clone(), stops: flat([255, 0, 0]), weight: 1.0, invert, scale: [1.0; 2], turn: (0.0, 1.0), shift: [0.0; 2] };
        let of = |invert| Fabric(vec![Some(Sub { stops: flat([0, 0, 255]), alpha: 1.0, weave: None, scale: 1.0, turn: (0.0, 1.0), layers: vec![layer(invert)] })]);
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 3e-3);
        assert!(near(of(false).colour(0, [0.25, 0.5], 0.0), [0.0, 0.0, 1.0]));
        assert!(near(of(false).colour(0, [0.75, 0.5], 0.0), [1.0, 0.0, 0.0]));
        assert!(near(of(true).colour(0, [0.25, 0.5], 0.0), [1.0, 0.0, 0.0]));
        // from far away it is the mean of the two, and a material that isn't there is the first one
        assert!(near(of(false).colour(5, [0.25, 0.5], 1.0), [0.5, 0.0, 0.5]));
    }
}
