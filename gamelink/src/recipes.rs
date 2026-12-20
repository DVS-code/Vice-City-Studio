// SPDX-License-Identifier: GPL-3.0-only
//! The recipes of the game's vehicles: a car the game makes from one has its trim, its colours and lamps that light up; one made
//! without stays dark (seen in the game, 2026-12-20).

use alloc::format;
use alloc::vec::Vec;

/// What `make_recipes.py` wrote: the count of vehicles, then for each, sorted, its model's hash, where its recipes start and how many
/// it has, then all the recipes.
static TABLE: &[u8] = include_bytes!("recipes.bin");
const ROW: usize = 12;

fn u16_at(o: usize) -> usize {
    u16::from_le_bytes([TABLE[o], TABLE[o + 1]]) as usize
}

fn u32_at(o: usize) -> u32 {
    u32::from_le_bytes([TABLE[o], TABLE[o + 1], TABLE[o + 2], TABLE[o + 3]])
}

/// The recipes of the vehicle whose model has the hash `model`; none for a vehicle the game has none of.
pub fn of(model: u64) -> Vec<u32> {
    let rows = u32_at(0) as usize;
    let key = |i: usize| u64::from(u32_at(4 + ROW * i)) | u64::from(u32_at(8 + ROW * i)) << 32;
    let (mut lo, mut hi) = (0, rows);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if key(mid) < model { lo = mid + 1 } else { hi = mid }
    }
    if lo == rows || key(lo) != model {
        return Vec::new();
    }
    let (from, count) = (u16_at(12 + ROW * lo), u16_at(14 + ROW * lo));
    (from..from + count).map(|i| u32_at(4 + ROW * rows + 4 * i)).collect()
}

/// What the recipe `recipe` of its donor is called on the add-on car `name` (vicerpf's addon.rs gives them these names).
pub fn on_add_on(name: &str, recipe: u32) -> u32 {
    zrox::hash::joaat(&format!("{}_{recipe:08x}", name.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_reads() {
        // zion2's and sentinelclassic2's, as the game's vehicle data has them
        let zion2 = of(0x460a_e9e4_bc79_92d1);
        assert_eq!(zion2.len(), 9);
        assert!(zion2.contains(&0x5C54_47A2) && zion2.contains(&0xB4B2_88A3));
        assert!(of(1).is_empty() && of(u64::MAX).is_empty());
        let rows = u32_at(0) as usize;
        assert_eq!(4 + ROW * rows + 4 * (0..rows).map(|i| u16_at(14 + ROW * i)).sum::<usize>(), TABLE.len());
    }

    #[test]
    fn an_add_on_has_its_own_names() {
        assert_eq!(on_add_on("MyCar", 0x5C54_47A2), zrox::hash::joaat("mycar_5c5447a2"));
    }
}
