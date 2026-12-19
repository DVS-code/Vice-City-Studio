//! What lies under the map: the world's height map (`common.rpf`) as a shaded picture, and the grid the game streams
//! the world by (`levels.rpf`).

use std::path::Path;

use anyhow::{Context, Result};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::Serialize;
use sixng_core::export::Workspace;
use sixng_core::{heightmap, sectorgrid};

use crate::map::MAP_ARCHIVE;

/// The archive holding the height map.
pub const HEIGHT_ARCHIVE: &str = "common.rpf";

/// The height map as a picture: where it lies, and how its greys read.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Ground {
    /// `[min x, min y, max x, max y]`, metres.
    pub bounds: [f32; 4],
    /// Lowest and highest, metres.
    pub heights: [f32; 2],
    /// Samples a side.
    pub width: usize,
    pub height: usize,
}

/// A streaming grid: cells of a size, as their corners.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Grid {
    /// Side of a cell, metres.
    pub cell: f32,
    /// South-west corners, in cells.
    pub cells: Vec<[i32; 2]>,
}

fn best(game_root: &Path, work_dir: &Path) -> Result<heightmap::HeightMap> {
    let workspace = Workspace::new(game_root, work_dir);
    let mut maps = heightmap::load_all(&workspace, HEIGHT_ARCHIVE)?;
    let index = heightmap::best(&maps).with_context(|| format!("no height map in {HEIGHT_ARCHIVE}"))?;
    Ok(maps.swap_remove(index).1)
}

fn ground_of(map: &heightmap::HeightMap) -> Ground {
    Ground {
        bounds: [map.min[0], map.min[1], map.max[0], map.max[1]],
        heights: [map.min[2], map.max[2]],
        width: map.width,
        height: map.height,
    }
}

/// Where the height map lies.
pub fn ground(game_root: &Path, work_dir: &Path) -> Result<Ground> {
    Ok(ground_of(&best(game_root, work_dir)?))
}

/// The height map lit from the side, as a PNG, north up.
pub fn ground_png(game_root: &Path, work_dir: &Path) -> Result<Vec<u8>> {
    let map = best(game_root, work_dir)?;
    let mut png = Vec::new();
    PngEncoder::new(&mut png).write_image(
        &map.hillshade_rgb(),
        u32::try_from(map.width)?,
        u32::try_from(map.height)?,
        ExtendedColorType::Rgb8,
    )?;
    Ok(png)
}

/// The grids the world is streamed by (lists of cells only), the biggest cells first.
pub fn grids(game_root: &Path, work_dir: &Path) -> Result<Vec<Grid>> {
    let workspace = Workspace::new(game_root, work_dir);
    let mut grids: Vec<Grid> = sectorgrid::load_all(&workspace, MAP_ARCHIVE)?
        .into_iter()
        .filter(|(_, grid)| grid.kind() == sectorgrid::Kind::Cells)
        .map(|(_, grid)| {
            let mut cells: Vec<[i32; 2]> = grid.sectors.iter().map(|sector| [sector.x, sector.y]).collect();
            cells.sort_unstable();
            cells.dedup();
            Grid {
                cell: grid.cell_m,
                cells,
            }
        })
        .collect();
    grids.sort_by(|a, b| b.cell.total_cmp(&a.cell).then(b.cells.len().cmp(&a.cells.len())));
    // Several files of one cell size list the same ground: the fullest stands for them.
    grids.dedup_by(|a, b| a.cell == b.cell);
    Ok(grids)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn needs_the_archives() {
        let root = std::env::temp_dir().join(format!("openvi-ground-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let picture = ground_png(&root, &root.join("work"));
        let grids = grids(&root, &root.join("work"));
        std::fs::remove_dir_all(&root).unwrap();
        assert!(picture.is_err() && grids.is_err());
    }
}
