//! What of an own model is solid, as boxes: the game's props carry one box, and an own model may have as many invisible
//! pieces with one as it needs. A doorway, the space under a table or a bridge stays open.

use crate::geometry_edit::Prim;

pub type Box3 = ([f32; 3], [f32; 3]);

/// The smallest detail that counts, metres.
const FINE: f32 = 0.15;

/// The model's boxes, at most `most`: what it fills of a grid, whose cells get larger until so few are enough.
pub fn boxes(prims: &[Prim], most: usize) -> Vec<Box3> {
    let tris: Vec<[[f32; 3]; 3]> = prims.iter().flat_map(|p| p.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|k| p.positions[t[k] as usize]))).collect();
    let (lo, hi) = tris.iter().flatten().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), v| (std::array::from_fn(|a| lo[a].min(v[a])), std::array::from_fn(|a| hi[a].max(v[a]))));
    if tris.is_empty() || most == 0 {
        return Vec::new();
    }
    let long = (0..3).map(|a| hi[a] - lo[a]).fold(0.0, f32::max);
    let mut cell = (long / 48.0).max(FINE);
    loop {
        let found = Grid::of(&tris, lo, hi, cell).cut();
        if found.len() <= most {
            return found;
        }
        // a cell as large as the model ends it
        if cell > long {
            return vec![(lo, hi)];
        }
        cell *= 1.3;
    }
}

struct Grid {
    n: [usize; 3],
    lo: [f32; 3],
    cell: f32,
    /// what of the model is in each cell; None: nothing
    held: Vec<Option<Box3>>,
}

impl Grid {
    fn at(&self, c: [usize; 3]) -> usize {
        c[0] + self.n[0] * (c[1] + self.n[1] * c[2])
    }

    fn of(tris: &[[[f32; 3]; 3]], lo: [f32; 3], hi: [f32; 3], cell: f32) -> Grid {
        let n: [usize; 3] = std::array::from_fn(|a| ((hi[a] - lo[a]) / cell).floor() as usize + 1);
        let mut g = Grid { n, lo, cell, held: vec![None; n[0] * n[1] * n[2]] };
        for t in tris {
            let side = |a: usize, b: usize| (0..3).map(|k| (t[a][k] - t[b][k]).powi(2)).sum::<f32>().sqrt();
            // so close that no cell between them is missed
            let steps = (side(0, 1).max(side(1, 2)).max(side(2, 0)) / (cell * 0.45)).ceil().max(1.0) as usize;
            for i in 0..=steps {
                for j in 0..=steps - i {
                    let (u, v) = (i as f32 / steps as f32, j as f32 / steps as f32);
                    let p: [f32; 3] = std::array::from_fn(|k| t[0][k] + (t[1][k] - t[0][k]) * u + (t[2][k] - t[0][k]) * v);
                    let c = std::array::from_fn(|a| (((p[a] - lo[a]) / cell) as usize).min(n[a] - 1));
                    let i = g.at(c);
                    let h = g.held[i].get_or_insert((p, p));
                    for a in 0..3 {
                        h.0[a] = h.0[a].min(p[a]);
                        h.1[a] = h.1[a].max(p[a]);
                    }
                }
            }
        }
        g.fill();
        g
    }

    /// What no way leads to from outside is solid too.
    fn fill(&mut self) {
        let mut out = vec![false; self.held.len()];
        let mut todo: Vec<[usize; 3]> = Vec::new();
        for z in 0..self.n[2] {
            for y in 0..self.n[1] {
                for x in 0..self.n[0] {
                    if [x, y, z].iter().zip(&self.n).any(|(c, n)| *c == 0 || c + 1 == *n) {
                        todo.push([x, y, z]);
                    }
                }
            }
        }
        while let Some(c) = todo.pop() {
            let i = self.at(c);
            if out[i] || self.held[i].is_some() {
                continue;
            }
            out[i] = true;
            for a in 0..3 {
                for d in [-1isize, 1] {
                    if let Some(v) = c[a].checked_add_signed(d).filter(|v| *v < self.n[a]) {
                        let mut to = c;
                        to[a] = v;
                        todo.push(to);
                    }
                }
            }
        }
        for z in 0..self.n[2] {
            for y in 0..self.n[1] {
                for x in 0..self.n[0] {
                    let i = self.at([x, y, z]);
                    if !out[i] && self.held[i].is_none() {
                        let lo: [f32; 3] = std::array::from_fn(|a| self.lo[a] + [x, y, z][a] as f32 * self.cell);
                        self.held[i] = Some((lo, lo.map(|v| v + self.cell)));
                    }
                }
            }
        }
    }

    /// The grid as few boxes: each grows from a corner as far as it goes, the way first that makes it largest.
    fn cut(&self) -> Vec<Box3> {
        let mut left: Vec<bool> = self.held.iter().map(Option::is_some).collect();
        let mut out = Vec::new();
        for z in 0..self.n[2] {
            for y in 0..self.n[1] {
                for x in 0..self.n[0] {
                    if !left[self.at([x, y, z])] {
                        continue;
                    }
                    let from = [x, y, z];
                    let ways = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
                    let to = ways.iter().map(|w| self.grow(&left, from, w)).max_by_key(|to| (0..3).map(|a| to[a] - from[a] + 1).product::<usize>()).unwrap();
                    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
                    for c in cells(from, to) {
                        let i = self.at(c);
                        left[i] = false;
                        let h = self.held[i].unwrap();
                        for a in 0..3 {
                            lo[a] = lo[a].min(h.0[a]);
                            hi[a] = hi[a].max(h.1[a]);
                        }
                    }
                    out.push((lo, hi));
                }
            }
        }
        out
    }

    fn grow(&self, left: &[bool], from: [usize; 3], way: &[usize; 3]) -> [usize; 3] {
        let mut to = from;
        for &a in way {
            while to[a] + 1 < self.n[a] {
                let (mut lo, mut hi) = (from, to);
                (lo[a], hi[a]) = (to[a] + 1, to[a] + 1);
                if !cells(lo, hi).all(|c| left[self.at(c)]) {
                    break;
                }
                to[a] += 1;
            }
        }
        to
    }
}

fn cells(from: [usize; 3], to: [usize; 3]) -> impl Iterator<Item = [usize; 3]> {
    (from[2]..=to[2]).flat_map(move |z| (from[1]..=to[1]).flat_map(move |y| (from[0]..=to[0]).map(move |x| [x, y, z])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slab(lo: [f32; 3], hi: [f32; 3]) -> Prim {
        let pos = (0..8).map(|i| std::array::from_fn(|a| if i >> a & 1 == 0 { lo[a] } else { hi[a] })).collect();
        let quads = [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]];
        Prim::plain(pos, quads.iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).collect())
    }
    fn inside(b: &[Box3], p: [f32; 3]) -> bool {
        b.iter().any(|(lo, hi)| (0..3).all(|a| p[a] >= lo[a] - 1e-3 && p[a] <= hi[a] + 1e-3))
    }

    #[test]
    fn a_block_is_one_box_and_a_table_is_open_below() {
        let block = boxes(&[slab([0.0; 3], [2.0, 3.0, 1.0])], 16);
        assert_eq!(block.len(), 1, "{block:?}");
        assert!((0..3).all(|a| block[0].0[a].abs() < 0.01 && (block[0].1[a] - [2.0, 3.0, 1.0][a]).abs() < 0.01));
        let legs = [[0.0, 0.0], [1.9, 0.0], [0.0, 2.9], [1.9, 2.9]].map(|[x, y]| slab([x, y, 0.0], [x + 0.1, y + 0.1, 1.0]));
        let table = boxes(&legs.into_iter().chain([slab([0.0, 0.0, 1.0], [2.0, 3.0, 1.1])]).collect::<Vec<_>>(), 16);
        assert!(table.len() <= 16 && inside(&table, [1.0, 1.5, 1.05]) && inside(&table, [0.05, 0.05, 0.5]), "{table:?}");
        assert!(!inside(&table, [1.0, 1.5, 0.5]), "{table:?}");
        assert_eq!(boxes(&[slab([0.0; 3], [2.0, 3.0, 1.0]), slab([5.0, 0.0, 0.0], [6.0, 1.0, 1.0])], 1).len(), 1);
    }
}
