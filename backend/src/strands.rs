//! Strands of hair as a view draws them: three-sided, so that one is as wide from every side. A flat strip lying on the skin
//! (`Groom::coat_glb`) is next to nothing from its edge, and hair hanging beside a face broke up into dots.

use crate::hairdye::Dye;
use sixng_core::gltf;
use sixng_core::groom::{Coat, Groom};

type V3 = [f32; 3];

const LEAST: f32 = 0.85;
const MOST: f32 = 1.15;

/// Light, of what the screen shows.
pub fn linear(v: f32) -> f32 {
    if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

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

/// The coat of `g` as a GLB, a strand `width` metres across at its root. `dye`: its colours, `under`: the skin
/// it grows on (linear) and how much of that comes through. Light falls on a strand as
/// on the head of hair it is part of: away from `about`, the middle of the scalp; without it, as on the skin under its root.
pub fn glb(g: &Groom, name: &str, coat: &Coat, width: f32, dye: &Dye, under: Option<(V3, f32)>, about: Option<V3>) -> Vec<u8> {
    let (k, n) = (coat.k, coat.guides.len());
    let (mut positions, mut normals, mut tint, mut indices) = (Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 3), Vec::with_capacity(n * k * 18));
    // by how far along a strand it is, for each of the four
    let ramps: Vec<Vec<V3>> = dye
        .iter()
        .map(|ramp| {
            (0..k)
                .map(|j| {
                    let hair = ramp.at(j as f32 / (k.max(2) - 1) as f32).map(linear);
                    under.map_or(hair, |(skin, through)| [0, 1, 2].map(|q| hair[q] + (skin[q] - hair[q]) * through))
                })
                .collect()
        })
        .collect();
    // the colours are bytes, too coarse for black hair as they are: the brightest of them is 255, and the material's colour makes up for it
    let top = ramps.iter().flatten().flatten().copied().fold(0.004, f32::max) * MOST;
    let even = g.taper.iter().all(|&b| b == 0);
    for s in 0..n {
        let ramp = &ramps[coat.variants.get(s).map_or(0, |v| *v as usize) % ramps.len()];
        // no two hairs are the same shade
        let own = LEAST + (MOST - LEAST) * sixng_core::hairtone::scatter(s);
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
                let c = ramp[j].map(|c| (c * own / top * 255.0).round().min(255.0) as u8);
                tint.push([c[0], c[1], c[2], 255]);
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
        gltf: serde_json::json!({ "doubleSided": true, "pbrMetallicRoughness": { "baseColorFactor": [top, top, top, 1.0], "metallicFactor": 0.0, "roughnessFactor": 0.85 } }),
        extras: serde_json::json!({}),
    };
    gltf::mesh_glb(name, &[gltf::NodeGroup { name: name.to_string(), prims: vec![prim] }], &[material], &[], serde_json::json!({}))
}
