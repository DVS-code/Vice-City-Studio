//! Strands of hair as a view draws them: three-sided, so that one is as wide from every side. A flat strip lying on the skin
//! (`Groom::coat_glb`) is next to nothing from its edge, and hair hanging beside a face broke up into dots.

use sixng_core::gltf;
use sixng_core::groom::{Coat, Groom};

type V3 = [f32; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn unit(a: V3, or: V3) -> V3 {
    let l = dot(a, a).sqrt();
    if l > 1e-9 { a.map(|x| x / l) } else { or }
}

/// The middle of the skin that strands of `pieces` grow from.
pub fn middle(pieces: &[Groom]) -> Option<V3> {
    let roots: Vec<V3> = pieces.iter().flat_map(|g| g.points.chunks(g.points_per_strand.max(1)).filter_map(|s| s.first().copied())).collect();
    let edge = |pick: fn(f32, f32) -> f32| -> Option<V3> { roots.iter().copied().reduce(|a, b| [0, 1, 2].map(|k| pick(a[k], b[k]))) };
    let (lo, hi) = (edge(f32::min)?, edge(f32::max)?);
    Some([0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0))
}

/// The coat of `g` as a GLB, a strand `width` metres across at its root. `colours`: linear, one a guide. Light falls on a strand as
/// on the head of hair it is part of: away from `about`, the middle of the scalp; without it, as on the skin under its root.
pub fn glb(g: &Groom, name: &str, coat: &Coat, width: f32, colours: &[[u8; 3]], about: Option<V3>) -> Vec<u8> {
    let (k, n) = (coat.k, coat.guides.len());
    let (mut positions, mut normals, mut tint, mut indices) = (Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 18));
    let even = g.taper.iter().all(|&b| b == 0);
    for (s, (guides, w)) in coat.guides.iter().enumerate() {
        let mut colour = [255u8; 4];
        if let (Some(a), Some(b), Some(c)) = (colours.get(guides[0] as usize), colours.get(guides[1] as usize), colours.get(guides[2] as usize)) {
            for q in 0..3 {
                colour[q] = (a[q] as f32 * w[0] + b[q] as f32 * w[1] + c[q] as f32 * w[2] + 0.5) as u8;
            }
        }
        let (strand, skin) = (&coat.points[s * k..(s + 1) * k], coat.normals[s]);
        let base = positions.len() as u32;
        for j in 0..k {
            let p = strand[j];
            let along = unit(sub(strand[(j + 1).min(k - 1)], strand[j.saturating_sub(1)]), [0.0, 1.0, 0.0]);
            // two directions across the strand
            let a = unit(cross(along, skin), unit(cross(along, [1.0, 0.0, 0.0]), [0.0, 0.0, 1.0]));
            let b = cross(along, a);
            let out = about.map_or(skin, |c| unit(sub(p, c), skin));
            let light = unit(sub(out, along.map(|x| x * dot(out, along) * 0.9)), out);
            let f = j as f32 / (k.max(2) - 1) as f32;
            let r = width * 0.5 * if even { 1.0 - 0.6 * f } else { (g.taper[((f * 15.0) as usize).min(15)] as f32 / 255.0).max(0.15) };
            for turn in 0..3 {
                let (sin, cos) = (turn as f32 * std::f32::consts::TAU / 3.0).sin_cos();
                positions.push([0, 1, 2].map(|q| p[q] + (a[q] * cos + b[q] * sin) * r));
                normals.push(light);
                tint.push(colour);
            }
        }
        for j in 0..k.saturating_sub(1) as u32 {
            for turn in 0..3 {
                let (v, u) = (base + j * 3 + turn, base + j * 3 + (turn + 1) % 3);
                indices.extend([v, u, u + 3, v, u + 3, v + 3]);
            }
        }
    }
    let prim = gltf::TriPrim {
        name: name.to_string(), positions, normals: Some(normals), tangents: None, uvs: vec![], colors: None, colors1: None, tint: Some(tint), indices,
        material: Some(0), joints: None, weights: None, joints1: None, weights1: None,
    };
    let material = gltf::Material {
        name: "fur".into(), base_color_uri: None, normal_uri: None,
        gltf: serde_json::json!({ "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.85 } }),
        extras: serde_json::json!({}),
    };
    gltf::mesh_glb(name, &[gltf::NodeGroup { name: name.to_string(), prims: vec![prim] }], &[material], &[], serde_json::json!({}))
}
