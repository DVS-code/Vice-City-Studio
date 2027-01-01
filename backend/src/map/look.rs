//! How a material of an own model looks in the game beyond its colours: its bumps, how it shines, glass and light. Each kind is
//! a copy of a small model of the game's drawn with one shader of that kind, since a drawable's shader can't be made
//! here, only borrowed.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use serde_json::Value;
use sixng_core::drawable::find_shaders;
use sixng_core::resource::Resource;
use sixng_core::ttpf;

use super::{CUTOUT_CARRIER, DIFFUSE, rgba, set_texture};

/// The parameter of the bumps (DirectX: green down), and that of metal (red), roughness (green) and a middling blue.
const BUMPS: &str = "1e77bf4c";
const SHINE: &str = "c6f46e79";
/// How strongly a material shines, in which colour (linear), and by day (-1: always).
const LIGHT: &str = "5eebed48";
const LIGHT_COLOUR: &str = "7ab0fd74";
const BY_DAY: &str = "823d5749";
/// What glass takes of the light that goes through it, a metre, and how milky it is.
const EATS: &str = "1c250a16";
const MILKY: &str = "2054b735";
/// The game's strength of what shines with strength 1 in glTF (as studio.rs shows it): a lamp made in Blender with 6 looked right in the
/// game by day and by night with 2880 (seen by the owner's Iron Man mod, after 120 and 240 for 1). Shaded lamps of the game have 40 to 160.
pub(super) const STRENGTH: f32 = 480.0;
/// Pixels a side of the pictures of bumps and shine: a size every store of the props has in BC1.
const SIDE: u32 = 1024;
const BC1: u32 = 71;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Colour alone, or with a shine: the sign's shader, as own models always had.
    Plain,
    Bumpy,
    Glass,
    Glow,
}

impl Kind {
    pub fn named(name: Option<&str>) -> Result<Kind> {
        Ok(match name {
            None | Some("plain") => Kind::Plain,
            Some("bumpy") => Kind::Bumpy,
            Some("glass") => Kind::Glass,
            Some("glow") => Kind::Glow,
            Some(other) => anyhow::bail!("a material is plain, bumpy, glass or glow, not {other}"),
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Plain => "plain",
            Kind::Bumpy => "bumpy",
            Kind::Glass => "glass",
            Kind::Glow => "glow",
        }
    }

    /// The model it is a copy of: one geometry, one shader, without collision.
    pub fn lender(self) -> &'static str {
        match self {
            Kind::Plain => CUTOUT_CARRIER,
            // shader 7d49797c, opaque, with tangents
            Kind::Bumpy => "levels.rpf/levels/americas/interiors/unique/bk_interiors.rpf/bk04_apt1b_cold_room_metal_panels.zdr",
            // e3ba3129
            Kind::Glass => "levels.rpf/levels/americas/interiors/unique/bk_interiors.rpf/bk04_sky1b_garage_glass.zdr",
            // f119f925: its colour picture is what shines
            Kind::Glow => "levels.rpf/levels/americas/interiors/unique/bk_interiors.rpf/column_emissive_top.zdr",
        }
    }
}

/// A picture of bumps or of shine: its hash in a store, and the file it is written to.
pub struct Sheet {
    pub hash: u64,
    pub out: PathBuf,
}

/// The pictures of a piece besides its colours.
pub struct Look {
    pub kind: Kind,
    pub bumps: Option<Sheet>,
    pub shine: Option<Sheet>,
}

/// What the .glb says of a material beyond its colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub kind: Kind,
    pub bumps: bool,
    pub shine: bool,
    colour: [f32; 3],
    metal: f32,
    rough: f32,
    bumpiness: f32,
    glow: [f32; 3],
    strength: f32,
}

fn number(v: &Value, rest: f32) -> f32 {
    v.as_f64().map_or(rest, |v| v as f32)
}

fn three(v: &Value, rest: f32) -> [f32; 3] {
    std::array::from_fn(|k| number(&v[k], rest))
}

/// `material`: as the .glb's json has it.
pub fn told(material: &Value) -> Told {
    let look = &material["pbrMetallicRoughness"];
    let has = |slot: &Value| slot["index"].is_u64();
    let glow = three(&material["emissiveFactor"], 0.0);
    let strength = number(&material["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"], 1.0);
    let shines = glow.iter().any(|v| *v > 0.0) && strength > 0.0;
    let through = number(&material["extensions"]["KHR_materials_transmission"]["transmissionFactor"], 0.0) > 0.3;
    let alpha = number(&look["baseColorFactor"][3], 1.0);
    // see-through all over: glass; a picture with holes stays a cut-out
    let glass = through || material["alphaMode"] == "BLEND" && !has(&look["baseColorTexture"]) && alpha < 0.95;
    let bumps = has(&material["normalTexture"]);
    let kind = if glass { Kind::Glass } else if shines { Kind::Glow } else if bumps { Kind::Bumpy } else { Kind::Plain };
    // a material that says nothing of it keeps the look own models had
    let shine = has(&look["metallicRoughnessTexture"]) || look["metallicFactor"].is_number() || look["roughnessFactor"].is_number() || kind != Kind::Plain;
    Told {
        kind,
        bumps: bumps && kind != Kind::Glass,
        shine,
        colour: three(&look["baseColorFactor"], 1.0),
        metal: number(&look["metallicFactor"], 1.0),
        rough: number(&look["roughnessFactor"], 1.0),
        bumpiness: number(&material["normalTexture"]["scale"], 1.0),
        glow,
        strength,
    }
}

/// The json of a .glb.
pub fn json(glb: &[u8]) -> Result<Value> {
    let n = glb.get(12..16).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).context("a .glb cut short")?;
    Ok(serde_json::from_slice(glb.get(20..20 + n).context("a .glb cut short")?)?)
}

/// A picture as a DDS in BC1 (linear) with its smaller levels.
fn dds(img: &image::RgbaImage) -> Vec<u8> {
    use openvi_formats::studio::bc1;
    let (w, h) = img.dimensions();
    let levels = 32 - w.leading_zeros();
    let mut out = vec![0_u8; 148];
    let mut put = |at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    for (at, v) in [(4, 124), (8, 0xA1007), (12, h), (16, w), (20, w.div_ceil(4) * h.div_ceil(4) * 8), (28, levels), (76, 32), (80, 4), (84, u32::from_le_bytes(*b"DX10")), (108, 0x40_1008), (128, BC1), (132, 3), (140, 1)] {
        put(at, v);
    }
    out[..4].copy_from_slice(b"DDS ");
    let mut level = img.clone();
    loop {
        out.extend_from_slice(&bc1(level.as_raw(), level.width()));
        if level.width() == 1 {
            return out;
        }
        level = image::imageops::resize(&level, level.width() / 2, level.height() / 2, image::imageops::FilterType::Triangle);
    }
}

/// The picture a texture slot of the .glb shows.
fn shown(json: &Value, images: &[gltf::image::Data], slot: &Value) -> Option<image::RgbaImage> {
    let source = json["textures"][slot["index"].as_u64()? as usize]["source"].as_u64()?;
    let i = images.get(source as usize)?;
    image::RgbaImage::from_raw(i.width, i.height, rgba(i)?)
}

fn sized(img: image::RgbaImage) -> image::RgbaImage {
    if img.dimensions() == (SIDE, SIDE) { img } else { image::imageops::resize(&img, SIDE, SIDE, image::imageops::FilterType::Triangle) }
}

fn byte(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The colour picture of glass or of what shines, `side` pixels wide.
fn colours(told: &Told, material: &Value, json: &Value, images: &[gltf::image::Data], w: u32, h: u32) -> image::RgbaImage {
    let fit = |img: image::RgbaImage| image::imageops::resize(&img, w, h, image::imageops::FilterType::Lanczos3);
    let look = &material["pbrMetallicRoughness"];
    let mut img = if told.kind == Kind::Glow { shown(json, images, &material["emissiveTexture"]) } else { shown(json, images, &look["baseColorTexture"]) }
        .map_or_else(|| image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4])), fit);
    if told.kind == Kind::Glow {
        img.pixels_mut().for_each(|p| p[3] = 255);
        return img;
    }
    // darker and rougher glass is less clear
    let light = told.colour.iter().sum::<f32>() / 3.0;
    let clear = 40.0 + 110.0 * (1.0 - light).clamp(0.0, 1.0);
    let alpha = (clear + (170.0 - clear) * frost(told)).round() as u8;
    let table = told.colour.map(|c| std::array::from_fn::<u8, 256, _>(|v| super::srgb(super::linear(v as f32 / 255.0) * c)));
    img.pixels_mut().for_each(|p| *p = image::Rgba([table[0][p[0] as usize], table[1][p[1] as usize], table[2][p[2] as usize], alpha]));
    img
}

/// How frosted glass is, by its roughness: 0 clear, 1 milky.
fn frost(told: &Told) -> f32 {
    ((told.rough - 0.06) / 0.37).clamp(0.0, 1.0)
}

/// Makes the drawable `d` (a copy of `look.kind`'s lender) show the material: writes its pictures, points it at them and sets its values.
/// Returns the textures its entry has to list. `picture`: where its colours go, when this writes them (glass, glow).
pub fn put_on(game: &Path, glb: &Path, material: Option<usize>, look: &Look, picture: Option<&super::Picture>, d: &mut [u8], virt: usize) -> Result<Vec<u64>> {
    let bytes = std::fs::read(glb)?;
    let json = json(&bytes)?;
    let null = Value::Null;
    let material = material.map_or(&null, |m| &json["materials"][m]);
    let told = told(material);
    let (_, _, images) = crate::gltf_files::import(glb).map_err(|e| anyhow::anyhow!("reading {}: {e}", glb.display()))?;
    let mut lists = Vec::new();
    if look.kind != Kind::Plain {
        // the lender's other textures stay, where they are ones that are streamed
        let r = Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
        let set = ttpf::global(game);
        for t in find_shaders(&r).into_iter().flat_map(|s| s.textures) {
            let hash = u64::from_str_radix(&t.hash64, 16)?;
            if ![DIFFUSE, SHINE].contains(&t.param_hash.as_str()) && !(t.param_hash == BUMPS && look.bumps.is_some()) && set.get(hash).is_some() {
                lists.push(hash);
            }
        }
    }
    let save = |sheet: &Sheet, img: &image::RgbaImage| -> Result<()> {
        std::fs::create_dir_all(sheet.out.parent().context("no folder for the picture")?)?;
        std::fs::write(&sheet.out, dds(img)).with_context(|| format!("writing {}", sheet.out.display()))
    };
    if let Some(sheet) = &look.bumps {
        let img = shown(&json, &images, &material["normalTexture"]).context("the material has no bumps")?;
        let mut img = sized(img);
        // flatter or stronger, and the green the game's way up; the third direction is found again
        img.pixels_mut().for_each(|p| {
            let (x, y) = ((f32::from(p[0]) / 127.5 - 1.0) * told.bumpiness, (1.0 - f32::from(p[1]) / 127.5) * told.bumpiness);
            let long = (x * x + y * y).sqrt().max(1.0);
            let (x, y) = (x / long, y / long);
            let z = (1.0 - x * x - y * y).max(0.0).sqrt();
            *p = image::Rgba([byte(x / 2.0 + 0.5), byte(y / 2.0 + 0.5), byte(z / 2.0 + 0.5), 255]);
        });
        save(sheet, &img)?;
        set_texture(d, virt, BUMPS, sheet.hash)?;
        lists.push(sheet.hash);
    }
    if let Some(sheet) = &look.shine {
        let img = match shown(&json, &images, &material["pbrMetallicRoughness"]["metallicRoughnessTexture"]) {
            Some(img) => {
                let mut img = sized(img);
                img.pixels_mut().for_each(|p| *p = image::Rgba([byte(f32::from(p[2]) / 255.0 * told.metal), byte(f32::from(p[1]) / 255.0 * told.rough), 128, 255]));
                img
            }
            None => image::RgbaImage::from_pixel(SIDE, SIDE, image::Rgba([byte(told.metal), byte(told.rough), 128, 255])),
        };
        save(sheet, &img)?;
        set_texture(d, virt, SHINE, sheet.hash)?;
        lists.push(sheet.hash);
    }
    match look.kind {
        Kind::Glow => {
            set_value(d, virt, LIGHT, &[told.strength * STRENGTH])?;
            set_value(d, virt, LIGHT_COLOUR, &told.glow)?;
            // not every one has it
            let _ = set_value(d, virt, BY_DAY, &[-1.0]);
        }
        Kind::Glass => {
            set_value(d, virt, EATS, &told.colour.map(|c| 1.2 - 6.0 * c.clamp(0.01, 1.0).ln()))?;
            set_value(d, virt, MILKY, &[0.04 + 0.26 * frost(&told); 3])?;
        }
        Kind::Plain | Kind::Bumpy => {}
    }
    if let (Kind::Glow | Kind::Glass, Some(t)) = (look.kind, picture) {
        std::fs::create_dir_all(t.out.parent().context("no folder for the picture")?)?;
        colours(&told, material, &json, &images, t.width, t.height).save(&t.out).with_context(|| format!("writing {}", t.out.display()))?;
        set_texture(d, virt, DIFFUSE, t.hash)?;
    }
    Ok(lists)
}

/// Sets the value `param` of the drawable's shaders (see sixng `ShaderConst` for where they lie).
fn set_value(d: &mut [u8], virt: usize, param: &str, to: &[f32]) -> Result<()> {
    let r = Resource { sys: d[..virt].to_vec(), gfx: Vec::new(), gfx_base: 0 };
    let mut at = Vec::new();
    for s in find_shaders(&r) {
        let mut buffers: Vec<u8> = s.constants.iter().map(|c| c.buffer).collect();
        buffers.sort_unstable();
        buffers.dedup();
        let Some(c) = s.constants.iter().find(|c| c.hash == param) else { continue };
        let k = buffers.iter().position(|b| *b == c.buffer).unwrap_or(0);
        let base = r.sys_off(r.u64(s.record_off as usize + 8)).and_then(|block| r.sys_off(r.u64(block + 8 * k)));
        let (Some(base), Some(was)) = (base, c.values) else { continue };
        ensure!(c.count as usize >= to.len(), "the value {param} has {} parts", c.count);
        let place = base + c.offset;
        // found the way sixng finds it: what is there is what it read
        ensure!(r.f32(place).to_bits() == was[0].to_bits(), "the value {param} isn't where it should be");
        at.push(place);
    }
    ensure!(!at.is_empty(), "the lender has no value {param}");
    for place in at {
        for (k, v) in to.iter().enumerate() {
            d[place + 4 * k..place + 4 * k + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_material_says_what_it_is() {
        let plain = told(&json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 0.5, 0.5, 1.0] } }));
        assert_eq!((plain.kind, plain.bumps, plain.shine), (Kind::Plain, false, false));
        let shiny = told(&json!({ "pbrMetallicRoughness": { "metallicFactor": 0.0, "roughnessFactor": 0.2 } }));
        assert_eq!((shiny.kind, shiny.shine, shiny.rough), (Kind::Plain, true, 0.2));
        let bumpy = told(&json!({ "normalTexture": { "index": 0, "scale": 0.5 } }));
        assert_eq!((bumpy.kind, bumpy.bumps, bumpy.bumpiness), (Kind::Bumpy, true, 0.5));
        // glass by either way of saying it; a picture with holes isn't
        assert_eq!(told(&json!({ "extensions": { "KHR_materials_transmission": { "transmissionFactor": 1.0 } } })).kind, Kind::Glass);
        assert_eq!(told(&json!({ "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 0.2] } })).kind, Kind::Glass);
        assert_eq!(told(&json!({ "alphaMode": "BLEND", "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } })).kind, Kind::Plain);
        let lamp = told(&json!({ "emissiveFactor": [1.0, 0.5, 0.0], "extensions": { "KHR_materials_emissive_strength": { "emissiveStrength": 4.0 } } }));
        assert_eq!((lamp.kind, lamp.strength), (Kind::Glow, 4.0));
        assert_eq!(told(&json!({ "emissiveFactor": [0.0, 0.0, 0.0] })).kind, Kind::Plain);
    }

    #[test]
    fn a_dds_has_every_level() {
        let d = dds(&image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])));
        // 16, 8, 4, 2 and 1 pixels: 16, 4, 1, 1 and 1 blocks of 8 bytes
        assert_eq!((d.len(), u32::from_le_bytes(d[28..32].try_into().unwrap()), u32::from_le_bytes(d[128..132].try_into().unwrap())), (148 + 23 * 8, 5, 71));
        assert_eq!(&d[84..88], b"DX10");
    }
}
