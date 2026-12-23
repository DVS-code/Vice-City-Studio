//! The game's hair colours: `hair_color_database.zmt` and `hair_color_presets_database.zmt` (packs.rpf), two RBF0 files with plain names.
//!
//! A preset ("CS_Billy_Hair_000") names four colours of the database, and a colour is a ramp from a strand's root to its tip: four stops, as
//! the screen shows them, and a curve of cubic Bezier pieces that says how far along the stops each place of the strand is. Every strand takes
//! one of the four (`Coat::variants`), which is where highlights come from. Hair items name a preset by its joaat (tag `f7b14eb8`), and an
//! outfit may name others for the hair, the brows, the beard, the lashes and the body (tag `b28c2b3f`), which go before it.

use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

use anyhow::{Context, Result, bail, ensure};
use sixng_core::meta7a::joaat;

use crate::toc;

const FOLDER: &str = "packs/base/secondary_motion/material_databases";

/// One colour from root to tip.
#[derive(Debug, Clone, PartialEq)]
pub struct Ramp {
    /// as the screen shows them, 0 to 1
    stops: [[f32; 3]; 4],
    curve: Vec<[f32; 2]>,
}

/// The four ramps the strands of a head choose from.
pub type Dye = [Ramp; 4];

impl Ramp {
    /// The colour at `along` (0: root, 1: tip), as the screen shows it.
    pub fn at(&self, along: f32) -> [f32; 3] {
        let p = self.eased(along.clamp(0.0, 1.0)).clamp(0.0, 1.0) * 3.0;
        let i = (p as usize).min(2);
        let f = p - i as f32;
        std::array::from_fn(|k| self.stops[i][k] + (self.stops[i + 1][k] - self.stops[i][k]) * f)
    }

    fn eased(&self, x: f32) -> f32 {
        let cubic = |a: f32, b: f32, c: f32, d: f32, t: f32| {
            let u = 1.0 - t;
            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
        };
        let mut piece = 0;
        while piece + 3 < self.curve.len() {
            let [a, b, c, d] = [0, 1, 2, 3].map(|k| self.curve[piece + k]);
            if x <= d[0] && d[0] > a[0] {
                let (mut lo, mut hi) = (0.0f32, 1.0f32);
                for _ in 0..20 {
                    let t = (lo + hi) / 2.0;
                    if cubic(a[0], b[0], c[0], d[0], t) < x { lo = t } else { hi = t }
                }
                return cubic(a[1], b[1], c[1], d[1], (lo + hi) / 2.0);
            }
            piece += 3;
        }
        if self.curve.is_empty() { x } else { 1.0 }
    }
}

/// Every preset by its joaat.
pub fn get(game: &Path) -> Option<&'static HashMap<u32, Dye>> {
    static ALL: OnceLock<Option<HashMap<u32, Dye>>> = OnceLock::new();
    ALL.get_or_init(|| load(game).inspect_err(|e| eprintln!("the hair colours: {e:#}")).ok()).as_ref()
}

fn load(game: &Path) -> Result<HashMap<u32, Dye>> {
    let reader = toc::Reader::new(game, None)?;
    let read = |name: &str| toc::read(&reader, &game.join("packs.rpf"), &format!("{FOLDER}/{name}.zmt"));
    presets(&read("hair_color_database")?, &read("hair_color_presets_database")?)
}

fn presets(colours: &[u8], presets: &[u8]) -> Result<HashMap<u32, Dye>> {
    let mut ramps: HashMap<String, Ramp> = HashMap::new();
    for item in Node::parse(colours)?.child("Colors").context("no colours")?.kids.iter() {
        let stop = |k: usize| item.child(&format!("Color{k}")).and_then(|c| c.vector);
        let (Some(a), Some(b), Some(c), Some(d)) = (stop(0), stop(1), stop(2), stop(3)) else { continue };
        let numbers: Vec<f32> = item.child("ColorBezierPoints").map(|c| c.text.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()).unwrap_or_default();
        let curve = numbers.as_chunks::<2>().0.to_vec();
        ramps.insert(item.key.to_ascii_lowercase(), Ramp { stops: [a, b, c, d], curve });
    }
    let mut out = HashMap::new();
    for item in Node::parse(presets)?.child("Presets").context("no presets")?.kids.iter() {
        let of: Vec<Ramp> = item.child("Colors").into_iter().flat_map(|c| &c.kids).filter_map(|c| ramps.get(&c.words().to_ascii_lowercase()).cloned()).collect();
        // one that names fewer than four has them again
        if !of.is_empty() {
            out.insert(joaat(&item.key.to_ascii_lowercase()), std::array::from_fn(|k| of[k % of.len()].clone()));
        }
    }
    ensure!(!out.is_empty(), "no presets in them");
    Ok(out)
}

/// An element of an RBF0 file, with what these two files have in one.
#[derive(Default)]
struct Node {
    name: String,
    key: String,
    vector: Option<[f32; 3]>,
    text: Vec<u8>,
    kids: Vec<Node>,
}

impl Node {
    fn child(&self, name: &str) -> Option<&Node> {
        self.kids.iter().find(|k| k.name == name)
    }

    fn words(&self) -> String {
        String::from_utf8_lossy(&self.text).trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_owned()
    }

    fn parse(d: &[u8]) -> Result<Node> {
        ensure!(d.starts_with(b"RBF0"), "not an RBF0 file");
        let mut r = Bytes { d, p: 4, names: Vec::new(), wide: false };
        if d.get(4..6) == Some(&[0xFB, 0xFF]) {
            r.p = 6;
            r.wide = r.u16()? == 1;
        }
        let (_, _, id) = r.token()?;
        let name = r.name(id)?;
        r.element(name, 0)
    }
}

struct Bytes<'a> {
    d: &'a [u8],
    p: usize,
    names: Vec<String>,
    wide: bool,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let b = self.d.get(self.p..self.p.saturating_add(n)).context("the file ends too early")?;
        self.p += n;
        Ok(b)
    }

    fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into()?))
    }

    fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }

    /// The word as it is, the kind of node and the number of its name.
    fn token(&mut self) -> Result<(u16, u16, usize)> {
        let t = self.u16()?;
        if t == 0xFFFE {
            let x = self.u32()?;
            return Ok((t, (x >> 28) as u16, (x & 0xFFF_FFFF) as usize));
        }
        Ok((t, t >> 12, (t & 0xFFF) as usize))
    }

    /// A name is written where it is first used.
    fn name(&mut self, id: usize) -> Result<String> {
        if id == self.names.len() {
            let n = self.u16()? as usize;
            let name = String::from_utf8_lossy(self.take(n)?).into_owned();
            self.names.push(name);
        }
        self.names.get(id).cloned().context("a name that isn't there")
    }

    fn element(&mut self, name: String, depth: usize) -> Result<Node> {
        ensure!(depth < 64, "too deep");
        let mut node = Node { name, ..Default::default() };
        self.take(4)?;
        let number = if self.wide { 8 } else { 4 };
        for _ in 0..self.u16()? {
            let (_, kind, id) = self.token()?;
            let name = self.name(id)?;
            match kind {
                1 | 4 => drop(self.take(number)?),
                2 | 3 => {}
                6 => {
                    let n = self.u16()? as usize;
                    let value = self.take(n)?;
                    if name == "key" {
                        node.key = String::from_utf8_lossy(value).into_owned();
                    }
                }
                _ => bail!("an attribute of kind {kind}"),
            }
        }
        loop {
            let (t, kind, id) = self.token()?;
            match t {
                0xFFFF => return Ok(node),
                0xFFFD => {
                    let n = self.u32()? as usize;
                    node.text.extend_from_slice(self.take(n)?);
                }
                0xFFFB | 0xFFFC => bail!("a word {t:#x} inside an element"),
                _ => {
                    let name = self.name(id)?;
                    let kid = match kind {
                        0 => self.element(name, depth + 1)?,
                        1 | 4 => {
                            self.take(number)?;
                            Node { name, ..Default::default() }
                        }
                        2 | 3 => Node { name, ..Default::default() },
                        5 => {
                            let b = self.take(12)?;
                            Node { name, vector: Some([0, 4, 8].map(|k| f32::from_le_bytes(b[k..k + 4].try_into().unwrap()))), ..Default::default() }
                        }
                        _ => bail!("a node of kind {kind}"),
                    };
                    node.kids.push(kid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strand_goes_from_its_root_colour_to_its_tip() {
        let even = Ramp { stops: [[0.0; 3], [0.3; 3], [0.6; 3], [0.9; 3]], curve: vec![] };
        assert!((even.at(0.5)[0] - 0.45).abs() < 1e-4 && even.at(1.0)[0] > 0.899);
        // all of the change in the last quarter, as a dyed tip has it
        let tip = Ramp { curve: vec![[0.0, 0.0], [0.7918, 0.0102], [0.99, 0.278], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 1.0]], ..even };
        assert!(tip.at(0.5)[0] < 0.08 && tip.at(1.0)[0] > 0.89, "{:?} {:?}", tip.at(0.5), tip.at(1.0));
    }
}
