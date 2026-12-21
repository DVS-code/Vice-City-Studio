//! An OBJ with its materials and pictures (the `.mtl` it names, and the PNG, JPEG, TGA, BMP or DDS files that names) as
//! one `.glb` with the pictures in it: the Map Editor takes a model of your own as a `.glb`. One mesh per material,
//! the material that covers most first, less what its picture cuts away (a model built for the game shows the first
//! material's picture, map.rs `write_picture`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sixng_core::texture::{Fmt, mip_bytes, to_rgba};

use crate::car_convert::{Group, Picture, read_obj, write_glb};

/// The largest side a picture is kept at.
const LARGEST: u32 = 2048;

/// What an OBJ's material says of its look.
struct Look {
    colour: [f32; 3],
    alpha: f32,
    picture: Option<PathBuf>,
}

/// Writes `obj` as `out`. What is returned: the .glb, how many materials and pictures it has, and the pictures that
/// could not be read (their meshes keep their plain colour).
pub fn obj_to_glb(obj: &Path, out: &Path) -> Result<Value> {
    let parts = read_obj(obj)?;
    ensure!(parts.iter().any(|p| !p.idx.is_empty()), "{} has no faces", obj.display());
    let looks = looks(obj);
    let mut groups: Vec<Group> = Vec::new();
    let mut textured: Vec<bool> = Vec::new();
    let mut area: Vec<f32> = Vec::new();
    let mut by_material: HashMap<String, usize> = HashMap::new();
    // each picture, and how much of it is solid
    let mut pictures: HashMap<PathBuf, Option<(Picture, f32)>> = HashMap::new();
    let mut solid: Vec<f32> = Vec::new();
    let mut unread = Vec::new();
    for p in parts.into_iter().filter(|p| !p.idx.is_empty()) {
        let at = *by_material.entry(p.material.clone()).or_insert_with(|| {
            let look = looks.get(&p.material);
            let (c, alpha) = look.map_or(([0.8; 3], 1.0), |l| (l.colour, l.alpha));
            let mut g = Group::new(if p.material.is_empty() { "model".into() } else { p.material.clone() }, None, [c[0], c[1], c[2], alpha]);
            g.uv = Some(Vec::new());
            let read = look.and_then(|l| l.picture.as_ref()).and_then(|file| {
                pictures
                    .entry(file.clone())
                    .or_insert_with(|| {
                        picture(file).map_err(|e| unread.push(format!("{}: {e:#}", file.display()))).ok()
                    })
                    .clone()
            });
            solid.push(read.as_ref().map_or(1.0, |r| r.1));
            g.picture = read.map(|r| r.0);
            groups.push(g);
            textured.push(false);
            area.push(0.0);
            groups.len() - 1
        });
        let g = &mut groups[at];
        let first = g.pos.len() as u32;
        if let Some(uv) = g.uv.as_mut() {
            match &p.uv {
                Some(own) => {
                    uv.extend_from_slice(own);
                    textured[at] = true;
                }
                None => uv.extend(std::iter::repeat_n([0.0, 0.0], p.pos.len())),
            }
        }
        area[at] += p.idx.chunks_exact(3).map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| p.pos[i as usize]);
            let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|k| b[k] - a[k]), std::array::from_fn(|k| c[k] - a[k]));
            let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt() / 2.0
        }).sum::<f32>();
        g.pos.extend_from_slice(&p.pos);
        g.nrm.extend_from_slice(&p.nrm);
        g.idx.extend(p.idx.iter().map(|k| k + first));
    }
    // a material none of whose faces has UVs shows its colour
    for (at, g) in groups.iter_mut().enumerate() {
        if !textured[at] {
            g.uv = None;
            g.picture = None;
            solid[at] = 1.0;
        }
        area[at] *= solid[at];
    }
    let mut order: Vec<usize> = (0..groups.len()).collect();
    order.sort_by(|a, b| area[*b].total_cmp(&area[*a]));
    let mut slots: Vec<Option<Group>> = groups.into_iter().map(Some).collect();
    let groups: Vec<Group> = order.iter().filter_map(|&i| slots[i].take()).collect();
    write_glb(out, &groups, "Vice City Studio (OBJ)")?;
    Ok(json!({
        "glb": out,
        "materials": groups.len(),
        "pictures": groups.iter().filter(|g| g.picture.is_some()).count(),
        "unread": unread,
    }))
}

/// The looks of the OBJ's materials, by name, from the `.mtl` files beside it that it names.
fn looks(obj: &Path) -> HashMap<String, Look> {
    let text = std::fs::read(obj).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let mut out = HashMap::new();
    for name in text.lines().filter_map(|l| l.trim_start().strip_prefix("mtllib ")) {
        let Some(mtl) = beside(obj, name) else { continue };
        let Ok((list, _)) = tobj::load_mtl(&mtl) else { continue };
        for m in list {
            let picture = m.diffuse_texture.as_deref().and_then(|t| {
                // a file name, or the last word after options such as "-s 1 1 1"
                beside(&mtl, t).or_else(|| t.split_whitespace().last().and_then(|last| beside(&mtl, last)))
            });
            out.insert(m.name, Look { colour: m.diffuse.unwrap_or([0.8; 3]), alpha: m.dissolve.unwrap_or(1.0).clamp(0.0, 1.0), picture });
        }
    }
    out
}

/// A file `name`s beside `from`: where the name leads, inside its folder, or else by its last part, in that folder.
fn beside(from: &Path, name: &str) -> Option<PathBuf> {
    let dir = from.parent().unwrap_or(Path::new(""));
    let name = name.trim().replace('\\', "/");
    let inside = Path::new(&name).components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir));
    [inside.then(|| dir.join(&name)), name.rsplit('/').next().map(|last| dir.join(last))].into_iter().flatten().find(|p| p.is_file())
}

/// A picture file as PNG bytes, no larger than [`LARGEST`] a side, and the share of it its alpha leaves solid.
fn picture(file: &Path) -> Result<(Picture, f32)> {
    let bytes = std::fs::read(file).with_context(|| format!("reading {}", file.display()))?;
    let mut img = if bytes.starts_with(b"DDS ") { dds(&bytes)? } else { image::load_from_memory(&bytes)?.to_rgba8() };
    // an alpha no one wrote (all of it nought) is no cut-out
    if img.pixels().all(|p| p[3] < 8) {
        img.pixels_mut().for_each(|p| p[3] = 255);
    }
    let (w, h) = img.dimensions();
    if w.max(h) > LARGEST {
        let s = LARGEST as f32 / w.max(h) as f32;
        img = image::imageops::resize(&img, ((w as f32 * s).round() as u32).max(1), ((h as f32 * s).round() as u32).max(1), image::imageops::FilterType::Triangle);
    }
    let solid = img.pixels().filter(|p| p[3] >= 128).count() as f32 / (img.width() * img.height()).max(1) as f32;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    Ok((Arc::new(png), solid))
}

/// The largest picture of a DDS file: block compressed (BC1 to BC7) or 8 bits a channel.
fn dds(bytes: &[u8]) -> Result<image::RgbaImage> {
    ensure!(bytes.len() >= 128, "a DDS cut short");
    let u = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
    let (h, w, flags, four) = (u(12), u(16), u(80), &bytes[84..88]);
    ensure!(w > 0 && h > 0 && w <= 16384 && h <= 16384, "a DDS of {w} by {h}");
    let (fmt, start, opaque) = if four == b"DX10" {
        ensure!(bytes.len() >= 148, "a DDS cut short");
        (Fmt::from_dxgi(u(128)), 148, false)
    } else if flags & 4 != 0 {
        let fmt = match four {
            b"DXT1" => Fmt::Bc1,
            b"DXT2" | b"DXT3" => Fmt::Bc2,
            b"DXT4" | b"DXT5" => Fmt::Bc3,
            b"ATI1" | b"BC4U" => Fmt::Bc4,
            b"ATI2" | b"BC5U" => Fmt::Bc5,
            _ => Fmt::Unknown,
        };
        (fmt, 128, false)
    } else if flags & 0x40 != 0 && u(88) == 32 {
        // red in the lowest byte, or blue (the usual); no alpha without its flag
        (if u(92) == 0xff { Fmt::Rgba8 } else { Fmt::Bgra8 }, 128, flags & 1 == 0)
    } else {
        (Fmt::Unknown, 128, false)
    };
    ensure!(fmt != Fmt::Unknown, "a kind of DDS not read here");
    let need = mip_bytes(fmt, w, h, 0) as usize;
    let data = bytes.get(start..start + need).context("a DDS cut short")?;
    let mut rgba = to_rgba(fmt, data, w, h)?;
    if opaque {
        rgba.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    image::RgbaImage::from_raw(w, h, rgba).context("a DDS's picture")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_obj_becomes_a_glb_with_its_pictures_inside() {
        let dir = std::env::temp_dir().join(format!("vcs-obj-glb-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tex")).unwrap();
        // a 4 by 4 picture of red, as a DDS of 8 bits a channel (DX10, R8G8B8A8_UNORM)
        let mut dds = vec![0u8; 148];
        dds[..4].copy_from_slice(b"DDS ");
        dds[12..16].copy_from_slice(&4u32.to_le_bytes());
        dds[16..20].copy_from_slice(&4u32.to_le_bytes());
        dds[80..84].copy_from_slice(&4u32.to_le_bytes());
        dds[84..88].copy_from_slice(b"DX10");
        dds[128..132].copy_from_slice(&28u32.to_le_bytes());
        dds.extend((0..16).flat_map(|_| [200u8, 10, 10, 255]));
        std::fs::write(dir.join("tex").join("red.dds"), &dds).unwrap();
        std::fs::write(dir.join("m.mtl"), "newmtl big\nKd 1 1 1\nmap_Kd tex/red.dds\nnewmtl small\nKd 0 0 1\n").unwrap();
        std::fs::write(
            dir.join("m.obj"),
            "mtllib m.mtl\nv 0 0 0\nv 1 0 0\nv 0 0 1\nv 0 0 0\nv 9 0 0\nv 0 0 9\nvt 0 0\nvt 1 0\nvt 0 1\nusemtl small\nf 1/1 2/2 3/3\nusemtl big\nf 4/1 5/2 6/3\n",
        )
        .unwrap();
        let out = dir.join("m.glb");
        let said = obj_to_glb(&dir.join("m.obj"), &out).unwrap();
        assert_eq!((said["materials"].as_u64(), said["pictures"].as_u64()), (Some(2), Some(1)), "{said}");
        let (doc, _, images) = gltf::import(&out).unwrap();
        let first = doc.materials().next().unwrap();
        assert_eq!(first.name(), Some("big"), "the material that covers most comes first");
        assert!(first.pbr_metallic_roughness().base_color_texture().is_some());
        assert_eq!((images.len(), images[0].width, images[0].pixels[0]), (1, 4, 200));
        std::fs::remove_dir_all(&dir).ok();
    }
}
