//! The game's steps of ride height (Vice City Studio). A step is a part of a vehicle's recipe whose feature (`FEATURE`) names an
//! entry of data.rpf/data/vehiclehandling.zmt, and that entry says by how much the springs of some of the wheels are changed.

use super::cars::File;
use super::Doc;
use anyhow::{Context, Result};
use std::collections::HashMap;

/// The structure of a part's feature that names an entry of the handling.
pub const FEATURE: u32 = 0xB8A8_7455;
/// The slots of a recipe's ride height, front and rear.
pub const SLOTS: [u32; 2] = [0x5DAB_D1FE, 0xD2BA_6A19];
/// The change of an entry for some of the wheels, and the bytes of the field's name in it that is the height.
const WHEELS: u32 = 0xD14B_D400;
const HEIGHT: &str = "0920d272";

/// For the entries that change it: the metres the front, the middle and the rear of the vehicle are lifted by. Below 0 it sits lower.
pub fn steps(d: &[u8], virt: u64) -> Result<HashMap<u32, [f32; 3]>> {
    let doc = Doc::parse(d, virt)?.context("vehiclehandling.zmt is not of the kind read here")?;
    let f = File::open(&doc)?;
    let mut out = HashMap::new();
    for e in f.list(f.root, 0xD7D2_768D) {
        let mut lift = [0.0f32; 3];
        for w in f.list(e, 0x41C8_DEC7).into_iter().flat_map(|s| f.list(s, 0xA749_4918)).filter(|w| w.0 == WHEELS) {
            // which wheels: a bit for each axle of a size feature (vehicle::Size): the front, the middle and the rear ones, all
            let at = u32::from_str_radix(f.text(w, 0x9534_DE4A).get(..2).unwrap_or(""), 16).unwrap_or(0);
            // a change is added (1) or is a part more (2)
            let by: f32 = f.list(w, 0x1F11_073A).into_iter()
                .filter(|m| f.text(*m, vicerpf_core::hash::joaat("name")) == HEIGHT && f.text(*m, 0x98B0_F52D) == "1")
                .filter_map(|m| f.text(m, 0xD76D_5429).parse::<f32>().ok()).sum();
            for (l, bit) in lift.iter_mut().zip([1 | 8, 2 | 8, 4 | 8]) {
                if at & bit != 0 {
                    *l += by;
                }
            }
        }
        if let (true, Some(n)) = (lift != [0.0; 3], f.hash(e, 0x93DB_5464)) {
            out.entry(n).or_insert(lift);
        }
    }
    Ok(out)
}
