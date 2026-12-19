//! Which entity stands for which. A file tells the place of the parent, but rarely the file it is in: that is found
//! from the region, the levels, and how many children lie inside the parent they would have.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::map::{Archetype, Entity, MapFile};

/// A map file, and its offset in the archive.
pub struct Placed {
    pub offset: u64,
    pub file: MapFile,
}

/// Entity `place` of the file at `file`.
pub type Place = (u64, u32);

/// Side of the cells files are looked for by, metres.
const CELL: f32 = 256.0;

fn cell(position: [f32; 3]) -> (i32, i32) {
    ((position[0] / CELL).floor() as i32, (position[1] / CELL).floor() as i32)
}

fn apart(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3).map(|axis| (a[axis] - b[axis]).powi(2)).sum::<f32>().sqrt()
}

/// The archetypes of every file, by name: the definition whose distance is the commonest, the largest when several are.
pub fn archetypes(files: &[Placed]) -> HashMap<u32, Archetype> {
    let mut all: HashMap<u32, Vec<Archetype>> = HashMap::new();
    for archetype in files.iter().flat_map(|placed| &placed.file.archetypes) {
        all.entry(archetype.name).or_default().push(*archetype);
    }
    all.into_iter()
        .filter_map(|(name, list)| {
            let mut counts: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
            for (at, archetype) in list.iter().enumerate() {
                counts.entry(archetype.distance.to_bits()).or_insert((0, at)).0 += 1;
            }
            let (_, (_, best)) = counts.into_iter().max_by(|(a, (more, _)), (b, (less, _))| {
                more.cmp(less).then(f32::from_bits(*a).total_cmp(&f32::from_bits(*b)))
            })?;
            Some((name, list[best]))
        })
        .collect()
}

struct Finder<'a> {
    files: &'a [Placed],
    archetypes: &'a HashMap<u32, Archetype>,
    by_name: HashMap<u32, Vec<usize>>,
    by_region: HashMap<u64, Vec<usize>>,
    by_cell: HashMap<(i32, i32), Vec<usize>>,
}

/// How well a file fits as the parent of another's entities: children inside their parents, parents with too many
/// children, children one level under their parent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fit {
    inside: usize,
    crowded: usize,
    level: usize,
}

impl<'a> Finder<'a> {
    fn new(files: &'a [Placed], archetypes: &'a HashMap<u32, Archetype>) -> Self {
        let mut by_name: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut by_region: HashMap<u64, Vec<usize>> = HashMap::new();
        let mut by_cell: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (at, Placed { file, .. }) in files.iter().enumerate() {
            if file.name != 0 {
                by_name.entry(file.name).or_default().push(at);
            }
            if file.entities.is_empty() {
                continue;
            }
            by_region.entry(file.region).or_default().push(at);
            let cells: HashSet<(i32, i32)> = file.entities.iter().map(|entity| cell(entity.position)).collect();
            for cell in cells {
                by_cell.entry(cell).or_default().push(at);
            }
        }
        Self {
            files,
            archetypes,
            by_name,
            by_region,
            by_cell,
        }
    }

    /// Whether `child` lies inside the sphere around `parent`.
    fn holds(&self, parent: &Entity, child: &Entity) -> bool {
        let (radius, centre) = self
            .archetypes
            .get(&parent.archetype)
            .map_or((0.0, 0.0), |found| (found.radius, apart(found.centre, [0.0; 3])));
        let scale = parent.scale_xy.abs().max(parent.scale_z.abs()).max(1.0);
        apart(parent.position, child.position) <= (radius + centre) * scale + 2.0
    }

    fn fit(&self, candidate: usize, children: &[(u32, &Entity)]) -> Option<Fit> {
        let parents = &self.files[candidate].file.entities;
        let mut fit = Fit {
            inside: 0,
            crowded: 0,
            level: 0,
        };
        let mut counts: HashMap<i64, i64> = HashMap::new();
        for (_, child) in children {
            let parent = parents.get(usize::try_from(child.parent).ok()?)?;
            if Some(parent.level) != child.level.parent() || parent.children <= 0 {
                continue;
            }
            fit.level += 1;
            *counts.entry(child.parent).or_default() += 1;
            if self.holds(parent, child) {
                fit.inside += 1;
            }
        }
        if fit.level == 0 {
            return None;
        }
        fit.crowded = counts
            .iter()
            .filter(|(parent, count)| **count > parents[**parent as usize].children)
            .count();
        Some(fit)
    }

    /// The best of some files as the parent of `child`'s entities.
    fn best(&self, child: usize, candidates: &[usize], children: &[(u32, &Entity)]) -> Option<usize> {
        let from = self.files[child].offset;
        // Parents follow their children in the archive, more often than not.
        let after = |at: usize| {
            let offset = self.files[at].offset;
            if offset > from {
                offset - from
            } else {
                u64::MAX / 2 + (from - offset)
            }
        };
        candidates
            .iter()
            .filter(|candidate| **candidate != child)
            .filter_map(|candidate| Some((*candidate, self.fit(*candidate, children)?)))
            .min_by(|(a, x), (b, y)| {
                y.inside
                    .cmp(&x.inside)
                    .then(x.crowded.cmp(&y.crowded))
                    .then(y.level.cmp(&x.level))
                    .then(after(*a).cmp(&after(*b)))
            })
            .map(|(candidate, _)| candidate)
    }

    /// The file that holds the parents of `child`'s entities.
    fn parent(&self, child: usize, children: &[(u32, &Entity)]) -> Option<usize> {
        let file = &self.files[child].file;
        let named = match file.parent {
            0 => None,
            name => self
                .by_name
                .get(&name)
                .and_then(|list| self.best(child, list, children)),
        };
        let nearby = || {
            let mut list: Vec<usize> = children
                .iter()
                .filter_map(|(_, entity)| self.by_cell.get(&cell(entity.position)))
                .flatten()
                .copied()
                .collect();
            list.sort_unstable();
            list.dedup();
            self.best(child, &list, children)
        };
        named
            .or_else(|| {
                self.by_region
                    .get(&file.region)
                    .and_then(|list| self.best(child, list, children))
            })
            .or_else(nearby)
    }
}

/// The parent of every entity of the file at `at` that has one: its place there, and its parent.
pub fn parents_of<'a>(
    files: &'a [Placed],
    archetypes: &'a HashMap<u32, Archetype>,
) -> impl Fn(usize) -> Vec<(u32, Place)> + Sync + use<'a> {
    let finder = Finder::new(files, archetypes);
    move |at| {
        let children: Vec<(u32, &Entity)> = finder.files[at]
            .file
            .entities
            .iter()
            .enumerate()
            // Those of a batch have an instance of it for a stand-in.
            .filter(|(_, entity)| entity.instance < 0 && entity.parent >= 0)
            .map(|(place, entity)| (place as u32, entity))
            .collect();
        if children.is_empty() {
            return Vec::new();
        }
        let Some(parent) = finder.parent(at, &children) else {
            return Vec::new();
        };
        let Placed { offset, file } = &finder.files[parent];
        children
            .into_iter()
            .filter(|(_, child)| {
                // A place that leads to another level is a wrong one.
                file.entities
                    .get(child.parent as usize)
                    .is_some_and(|parent| Some(parent.level) == child.level.parent())
            })
            .map(|(place, child)| (place, (*offset, child.parent as u32)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Level;

    fn entity(level: Level, parent: i64, children: i64, x: f32) -> Entity {
        Entity {
            archetype: 1,
            position: [x, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale_xy: 1.0,
            scale_z: 1.0,
            level,
            parent,
            instance: -1,
            children,
            distance: None,
            child_distance: None,
        }
    }

    fn placed(offset: u64, region: u64, entities: Vec<Entity>) -> Placed {
        let file = MapFile {
            region,
            entities,
            archetypes: vec![Archetype {
                name: 1,
                distance: 100.0,
                centre: [0.0; 3],
                radius: 20.0,
            }],
            ..MapFile::default()
        };
        Placed { offset, file }
    }

    #[test]
    fn parents_are_found_where_their_children_lie() {
        let files = [
            placed(
                10,
                5,
                vec![entity(Level::High, 0, 0, 5.0), entity(Level::High, 1, 0, 300.0)],
            ),
            // Of the same region, but far away.
            placed(
                20,
                5,
                vec![entity(Level::Low, -1, 1, 9000.0), entity(Level::Low, -1, 1, 9000.0)],
            ),
            placed(
                30,
                5,
                vec![entity(Level::Low, -1, 1, 0.0), entity(Level::Low, -1, 1, 310.0)],
            ),
        ];
        let known = archetypes(&files);
        let parents = parents_of(&files, &known);
        assert_eq!(parents(0), [(0, (30, 0)), (1, (30, 1))]);
        assert!(parents(1).is_empty());
    }

    #[test]
    fn a_parent_is_one_level_up_and_not_of_a_batch() {
        let mut of_batch = entity(Level::High, 0, 0, 0.0);
        of_batch.instance = 3;
        let files = [
            placed(
                10,
                1,
                vec![of_batch, entity(Level::High, 0, 0, 0.0), entity(Level::High, 1, 0, 0.0)],
            ),
            placed(
                20,
                1,
                vec![entity(Level::Low, -1, 2, 0.0), entity(Level::Lower2, -1, 2, 0.0)],
            ),
        ];
        let known = archetypes(&files);
        assert_eq!(parents_of(&files, &known)(0), [(1, (20, 0))]);
    }

    #[test]
    fn the_commonest_distance_wins() {
        let mut files = vec![placed(1, 1, vec![]), placed(2, 1, vec![]), placed(3, 1, vec![])];
        files[0].file.archetypes[0].distance = 900.0;
        assert_eq!(archetypes(&files)[&1].distance, 100.0);
        files[1].file.archetypes[0].distance = 900.0;
        assert_eq!(archetypes(&files)[&1].distance, 900.0);
    }
}
