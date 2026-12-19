//! Which model is which in `levels.rpf`. A resource holds one model, or many (a drawable dictionary): the ones a place
//! shares. A model is told by one number, which fits the numbers of the frontend: its resource's offset, and above it
//! its place in the dictionary.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::Result;
use sixng_core::scan::{ArchiveIndex, Entry};

use crate::map::MAP_ARCHIVE;

/// Bits of a key that are the offset: a terabyte.
const OFFSET_BITS: u32 = 40;

/// Most models of a dictionary, so that a key stays under 2^53.
const MOST_MEMBERS: usize = (1 << 12) - 1;

/// The models of `levels.rpf`, by key.
pub(crate) struct Shelf {
    index: Arc<ArchiveIndex>,
    by_offset: HashMap<u64, usize>,
}

type Loaded = (String, Arc<Shelf>);

impl Shelf {
    /// The models of the current scan of `levels.rpf`.
    pub(crate) fn load(index_dir: &Path) -> Result<Arc<Self>> {
        static MEMORY: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
        let index = crate::index_cache::load(index_dir, MAP_ARCHIVE)?;
        let state = format!("{}:{}_{}", index_dir.display(), index.size, index.mtime);
        let memory = MEMORY.get_or_init(Default::default);
        let mut held = memory.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((known, shelf)) = held.as_ref()
            && *known == state
        {
            return Ok(Arc::clone(shelf));
        }
        let shelf = Arc::new(Self::new(index));
        *held = Some((state, Arc::clone(&shelf)));
        Ok(shelf)
    }

    fn new(index: Arc<ArchiveIndex>) -> Self {
        let by_offset = index
            .entries
            .iter()
            .enumerate()
            .map(|(at, entry)| (entry.off, at))
            .collect();
        Self { index, by_offset }
    }

    fn at(&self, offset: u64) -> Option<&Entry> {
        self.index.entries.get(*self.by_offset.get(&offset)?)
    }

    /// The key of the model `id` (`levels.rpf@1a2b`, or `levels.rpf@1a2b#member`); `None` in another archive.
    pub(crate) fn key(&self, id: &str) -> Option<u64> {
        let rest = id.strip_prefix(MAP_ARCHIVE)?.strip_prefix('@')?;
        let (hex, member) = match rest.split_once('#') {
            Some((hex, member)) => (hex, Some(member)),
            None => (rest, None),
        };
        let offset = u64::from_str_radix(hex, 16).ok()?;
        let Some(member) = member else { return Some(offset) };
        let place = self.at(offset)?.members.iter().position(|name| name == member)?;
        (place < MOST_MEMBERS && offset < 1 << OFFSET_BITS).then(|| offset | ((place as u64 + 1) << OFFSET_BITS))
    }

    /// The resource to export for `key`: the member alone, when it is one of a dictionary.
    pub(crate) fn entry(&self, key: u64) -> Option<Entry> {
        let entry = self.at(key & ((1 << OFFSET_BITS) - 1))?;
        let Some(place) = ((key >> OFFSET_BITS) as usize).checked_sub(1) else {
            return Some(entry.clone());
        };
        let member = entry.members.get(place)?;
        let mut one = entry.clone();
        one.id = format!("{}#{member}", entry.id);
        one.name = Some(member.clone());
        Some(one)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shelf() -> Shelf {
        let index = serde_json::json!({
            "tool_version": "1", "archive": MAP_ARCHIVE, "path": "", "size": 1, "mtime": 1, "header": null,
            "container": "rpf9", "stats": sixng_core::scan::IndexStats::default(),
            "entries": [
                { "id": "levels.rpf@1da0b5010", "off": 0x1_da0b_5010_u64, "csize": 1, "usize": 1, "streams": [],
                  "kind": "rageobj", "sub": "", "ext": "", "name": "a_lod", "members": ["a_lod", "b_lod"] },
                { "id": "levels.rpf@20", "off": 0x20, "csize": 1, "usize": 1, "streams": [],
                  "kind": "rageobj", "sub": "", "ext": "", "name": "alone" },
            ],
        });
        Shelf::new(Arc::new(serde_json::from_value(index).unwrap()))
    }

    #[test]
    fn models_have_a_key_and_come_back_from_it() {
        let shelf = shelf();
        assert_eq!(shelf.key("levels.rpf@20"), Some(0x20));
        let member = shelf.key("levels.rpf@1da0b5010#b_lod").unwrap();
        assert!(member < 1 << 53);
        let entry = shelf.entry(member).unwrap();
        assert_eq!(entry.id, "levels.rpf@1da0b5010#b_lod");
        assert_eq!(entry.name.as_deref(), Some("b_lod"));
        assert_eq!(shelf.entry(0x20).unwrap().name.as_deref(), Some("alone"));
    }

    #[test]
    fn models_of_elsewhere_have_none() {
        let shelf = shelf();
        assert_eq!(shelf.key("packs.rpf@20"), None);
        assert_eq!(shelf.key("levels.rpf@1da0b5010#c_lod"), None);
        assert!(shelf.entry(0x21).is_none());
        assert!(shelf.entry(0x20 | (5 << OFFSET_BITS)).is_none());
    }
}
