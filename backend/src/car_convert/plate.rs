//! A license plate stands in front of what it hangs on: many models have a panel or a mount of their own a few millimetres before the
//! place their plate was at, which would come through the game's.

use super::Part;

/// Half the width and height of the game's plates, in metres.
const HALF: [f32; 2] = [0.15, 0.075];
const CELLS: [usize; 2] = [30, 15];
/// It comes out no further than this, and what is further in front than `NEAR` isn't looked at.
const MOST: f32 = 0.025;
const NEAR: f32 = 0.12;
/// How far in front of it the plate then is.
const GAP: f32 = 0.002;
/// The share of the plate that has to come free for each metre it comes out: a panel's face does at once, a lip over it never.
const WORTH: f32 = 10.0;

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far a plate at `at` that looks to `to` has to come out to be seen whole; 0 where it is, or where nothing helps.
pub fn out(parts: &[Part], at: [f32; 3], to: [f32; 3]) -> f32 {
    // the plate's own axes: along the car's width, and up its face
    let up = super::normalize([-to[0] * to[2], -to[1] * to[2], 1.0 - to[2] * to[2]]);
    let side = [up[1] * to[2] - up[2] * to[1], up[2] * to[0] - up[0] * to[2], up[0] * to[1] - up[1] * to[0]];
    let mut front = vec![f32::MIN; CELLS[0] * CELLS[1]];
    for p in parts {
        for t in p.idx.chunks_exact(3) {
            let c: [[f32; 3]; 3] = std::array::from_fn(|k| {
                let d = std::array::from_fn(|a| p.pos[t[k] as usize][a] - at[a]);
                [dot(d, side), dot(d, up), dot(d, to)]
            });
            let far = |a: usize, m: f32| c.iter().all(|v| v[a] > m) || c.iter().all(|v| v[a] < -m);
            if far(0, HALF[0]) || far(1, HALF[1]) || far(2, NEAR) {
                continue;
            }
            let area = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1]);
            if area.abs() < 1e-9 {
                continue;
            }
            for y in 0..CELLS[1] {
                for x in 0..CELLS[0] {
                    let q = [((x as f32 + 0.5) / CELLS[0] as f32 * 2.0 - 1.0) * HALF[0], ((y as f32 + 0.5) / CELLS[1] as f32 * 2.0 - 1.0) * HALF[1]];
                    let w = |a: usize, b: usize| ((c[a][0] - q[0]) * (c[b][1] - q[1]) - (c[b][0] - q[0]) * (c[a][1] - q[1])) / area;
                    let (u, v, s) = (w(1, 2), w(2, 0), w(0, 1));
                    let d = u * c[0][2] + v * c[1][2] + s * c[2][2];
                    if u >= 0.0 && v >= 0.0 && s >= 0.0 && d <= NEAR {
                        let cell = &mut front[y * CELLS[0] + x];
                        *cell = cell.max(d);
                    }
                }
            }
        }
    }
    // covered: what is in front of it, or so near behind that the two would flicker
    let share = |d: f32| front.iter().filter(|&&f| f > d - GAP).count() as f32 / front.len() as f32;
    let now = share(0.0);
    (1..=25).map(|k| k as f32 / 25.0 * MOST).map(|d| (now - share(d) - d * WORTH, d)).max_by(|a, b| a.0.total_cmp(&b.0)).filter(|(gain, _)| *gain > 0.0).map_or(0.0, |(_, d)| d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(y: f32, x: [f32; 2], z: [f32; 2]) -> Part {
        let pos = vec![[x[0], y, z[0]], [x[1], y, z[0]], [x[1], y, z[1]], [x[0], y, z[1]]];
        Part { name: "panel".into(), kind: super::super::Kind::Other, material: "Plastic".into(), colour: None, nrm: vec![[0.0, -1.0, 0.0]; 4], pos, uv: None, idx: vec![0, 1, 2, 0, 2, 3], picture: None, drawn: None, tag: None, opens: None }
    }

    #[test]
    fn a_plate_comes_out_of_what_covers_it() {
        let (at, back) = ([0.0, -2.4, 0.5], [0.0, -1.0, 0.0]);
        // behind it, a panel 4 mm in front over its lower half, a screw, and a bumper's edge 10 cm in front of it
        assert_eq!(out(&[panel(-2.35, [-1.0, 1.0], [0.0, 1.0])], at, back), 0.0);
        assert!((out(&[panel(-2.404, [-0.4, 0.4], [0.3, 0.5])], at, back) - 0.006).abs() < 0.0011);
        assert_eq!(out(&[panel(-2.41, [0.05, 0.06], [0.5, 0.51])], at, back), 0.0);
        assert_eq!(out(&[Part { idx: vec![0, 1, 2], ..panel(-2.5, [-0.4, 0.4], [0.5, 0.7]) }], at, back), 0.0);
        assert_eq!(out(&[panel(-2.5, [-0.4, 0.4], [0.5, 0.7])], at, back), 0.0);
    }
}
