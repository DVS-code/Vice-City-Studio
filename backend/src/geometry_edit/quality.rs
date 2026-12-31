//! Topology of the decoded geometry, with coincident positions joined for counting only.

use std::collections::HashMap;

use serde::Serialize;

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeshQuality {
    vertices: usize,
    triangles: usize,
    invalid_triangles: usize,
    degenerate_triangles: usize,
    repeated_triangles: usize,
    opposite_triangles: usize,
    boundary_edges: usize,
    non_manifold_edges: usize,
    winding_conflicts: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct GeometryQuality {
    pub(super) lod: usize,
    pub(super) geometry: usize,
    pub(super) materials: Vec<String>,
    pub(super) before: Option<MeshQuality>,
    pub(super) after: Option<MeshQuality>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum UnmatchedAction {
    OtherDrawable,
    MissingMaterialAtLevel,
    UnnamedMaterial,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct UnmatchedPrimitive {
    pub(super) lod: usize,
    pub(super) mesh: usize,
    pub(super) primitive: usize,
    pub(super) material: Option<String>,
    pub(super) triangles: usize,
    pub(super) target_geometry: Option<usize>,
    pub(super) action: UnmatchedAction,
}

pub(super) fn measure(positions: &[[f32; 3]], indices: &[u32]) -> MeshQuality {
    let mut result = MeshQuality { vertices: positions.len(), triangles: indices.len() / 3, ..Default::default() };
    let mut by_position = HashMap::new();
    let corners: Vec<Option<usize>> = positions.iter().map(|p| {
        if p.iter().any(|n| !n.is_finite()) {
            return None;
        }
        let key = p.map(|n| if n == 0.0 { 0 } else { n.to_bits() });
        let next = by_position.len();
        Some(*by_position.entry(key).or_insert(next))
    }).collect();
    let corner = |i: u32| corners.get(i as usize).copied().flatten();
    let mut faces = HashMap::<[usize; 3], [usize; 2]>::new();
    let mut edges = HashMap::<[usize; 2], [usize; 2]>::new();
    for t in indices.chunks_exact(3) {
        let (Some(a), Some(b), Some(c)) = (corner(t[0]), corner(t[1]), corner(t[2])) else {
            result.invalid_triangles += 1;
            continue;
        };
        let pa = positions[t[0] as usize];
        let sub = |i: u32| std::array::from_fn::<_, 3, _>(|k| f64::from(positions[i as usize][k]) - f64::from(pa[k]));
        let u = sub(t[1]);
        let v = sub(t[2]);
        if (0..3).all(|i| u[(i + 1) % 3] * v[(i + 2) % 3] == u[(i + 2) % 3] * v[(i + 1) % 3]) {
            result.degenerate_triangles += 1;
            continue;
        }
        let mut key = [a, b, c];
        key.sort_unstable();
        let winding = usize::from((a > b) ^ (a > c) ^ (b > c));
        faces.entry(key).or_default()[winding] += 1;
        for [from, to] in [[a,b], [b,c], [c,a]] {
            edges.entry([from.min(to), from.max(to)]).or_default()[usize::from(from > to)] += 1;
        }
    }
    for [a,b] in faces.into_values() {
        result.repeated_triangles += a.saturating_sub(1) + b.saturating_sub(1);
        result.opposite_triangles += a.min(b);
    }
    for [a,b] in edges.into_values() {
        result.boundary_edges += usize::from(a + b == 1);
        result.non_manifold_edges += usize::from(a + b > 2);
        result.winding_conflicts += usize::from(a == 2 && b == 0 || a == 0 && b == 2);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uv_split_is_not_a_geometric_boundary() {
        let points = [[0.,0.,0.], [1.,0.,0.], [0.,1.,0.], [-0.,1.,0.], [1.,0.,0.], [1.,1.,0.]];
        let good = measure(&points, &[0,1,2, 3,4,5]);
        assert_eq!((good.vertices, good.triangles, good.boundary_edges, good.winding_conflicts), (6, 2, 4, 0));
        let folded = measure(&points, &[0,1,2, 4,3,5]);
        assert_eq!((folded.boundary_edges, folded.winding_conflicts), (4, 1));
    }

    #[test]
    fn bad_faces_are_classified_without_joining_invalid_edges() {
        let points = [[0.,0.,0.], [1.,0.,0.], [0.,1.,0.], [2.,0.,0.], [f32::NAN,1.,0.]];
        let q = measure(&points, &[0,1,2, 1,2,0, 0,2,1, 0,1,3, 0,1,4, 0,1,5]);
        assert_eq!((q.triangles, q.degenerate_triangles, q.invalid_triangles), (6, 1, 2));
        assert_eq!((q.repeated_triangles, q.opposite_triangles, q.non_manifold_edges), (1, 1, 3));
        assert_eq!(q.boundary_edges, 0);
    }
}
