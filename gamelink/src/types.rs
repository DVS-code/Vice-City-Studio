//! The game's store of type files (`.ztyp`, MapTypesStore): finding a file's slot, and asking for it to be loaded
//! and kept, as the game's own loader of listed type files does (and VISE's loader, issue #300 / commit 6632fdb).
//! The game only knows the models of a type file it has loaded this way or that a map needs.
//!
//! The addresses are those of build 1.0.2.1; each function's first bytes are checked before it is called.

use zrox::__private::rt::engine::{plausible, rd};
use zrox::__private::rt::hash::joaat;
use zrox::__private::rt::link::game_addr;

const GET_MODULE: u32 = 0x055A_EC90; // the streaming module of a file type
const MAKE_STR_INDEX: u32 = 0x04D9_EDB0; // a module's slot -> global streaming index
const IS_LOADED: u32 = 0x04E5_1F40; // whether a streaming index is in memory
const GET_SLOT: u32 = 0x04DA_24A0; // a module's slot record
const REQUEST_KEPT: u32 = 0x01A2_4810; // a permanent request for a type file (the stock loader at 0x05807E81)
const STORE: u32 = 0x07C2_1AC8; // MapTypesStore
// the vtable of the store as the game runs: the static initializer at 0x05BB1EA0 builds the base (vtable 0x061D0ED0,
// the value VISE checks for) and then puts the derived class's in
const STORE_VTABLE: u32 = 0x061C_EEA0;
const TYPE_ID: u32 = 0x4A;
const NO_SLOT: u32 = 0x3F_FFFF;

/// The first bytes of each function, as build 1.0.2.1 has them.
const EXPECTED: [(u32, &[u8]); 5] = [
    (GET_MODULE, &[0x81, 0xF9, 0xFF, 0x00, 0x00, 0x00, 0x74, 0x0F]),
    (MAKE_STR_INDEX, &[0x41, 0x81, 0xE0, 0xFF, 0xFF, 0x3F, 0x00, 0x41]),
    (IS_LOADED, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0x89, 0xCE, 0xE8]),
    (GET_SLOT, &[0x89, 0xD0, 0x25, 0xFF, 0xFF, 0x3F, 0x00, 0x3D]),
    (REQUEST_KEPT, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x49, 0x89, 0xCE]),
];

#[repr(C)]
struct Key {
    kind: u32, // 3: a 32-bit hash, 4: a 64-bit one
    pad: u32,
    hash: u64,
}

#[repr(C)]
struct Lookup {
    table: usize,
    capacity: u32,
    slot: u32,
    inserted: u8, // at 0x10: 1 when this made the request, 0 when it was there already
}

/// A type file's slot in the store.
pub struct Slot {
    pub store_index: u32,
    pub str_index: u32,
    module: usize,
}

fn checked() -> Result<(), &'static str> {
    for (rva, bytes) in EXPECTED {
        // SAFETY: an address inside the game's code section, read only.
        if (0..bytes.len()).any(|i| unsafe { rd::<u8>(game_addr(rva) + i) } != bytes[i]) {
            return Err("this game version's type store isn't the one known (1.0.2.1)");
        }
    }
    Ok(())
}

fn module() -> Result<usize, &'static str> {
    checked()?;
    // SAFETY: checked above.
    let get = unsafe { core::mem::transmute::<usize, extern "C" fn(u32) -> usize>(game_addr(GET_MODULE)) };
    let m = get(TYPE_ID);
    // SAFETY: `m` is read only once it is the store itself.
    if m != game_addr(STORE) || unsafe { rd::<usize>(m) } != game_addr(STORE_VTABLE) {
        return Err("the type store isn't ready");
    }
    Ok(m)
}

/// The slot of the type file `name` (no folder, no extension, as `am_utilities`).
pub fn find(name: &str, name64: u64) -> Result<Option<Slot>, &'static str> {
    let m = module()?;
    // SAFETY: the store and its vtable were checked; the vtable's entries are game functions.
    unsafe {
        let vt = rd::<usize>(m);
        let (uses64, find) = (rd::<usize>(vt + 0xC8), rd::<usize>(vt + 0x10));
        if !plausible(uses64) || !plausible(find & !7) {
            return Err("the type store's functions aren't where they should be");
        }
        let uses64 = core::mem::transmute::<usize, extern "C" fn(usize) -> u8>(uses64)(m) != 0;
        let key = if uses64 { Key { kind: 4, pad: 0, hash: name64 } } else { Key { kind: 3, pad: 0, hash: joaat(name).into() } };
        let mut local = NO_SLOT;
        core::mem::transmute::<usize, extern "C" fn(usize, *mut u32, *const Key)>(find)(m, &mut local, &key);
        if local == NO_SLOT {
            return Ok(None);
        }
        let (base, pool) = (rd::<u32>(m + 8), rd::<u32>(m + 0xC));
        let store_index = (pool & 0x3F) << 22 | (local & NO_SLOT);
        let mut str_index = u32::MAX;
        core::mem::transmute::<usize, extern "C" fn(u32, *mut u32, u32) -> *mut u32>(game_addr(MAKE_STR_INDEX))(base, &mut str_index, store_index);
        Ok(Some(Slot { store_index, str_index, module: m }))
    }
}

impl Slot {
    /// Whether the file is in memory.
    pub fn loaded(&self) -> bool {
        // SAFETY: checked in `find`.
        unsafe { core::mem::transmute::<usize, extern "C" fn(u32) -> u8>(game_addr(IS_LOADED))(self.str_index) != 0 }
    }

    fn record(&self) -> Option<usize> {
        // SAFETY: checked in `find`.
        let r = unsafe { core::mem::transmute::<usize, extern "C" fn(usize, u32) -> usize>(game_addr(GET_SLOT))(self.module, self.store_index) };
        (r != 0).then_some(r)
    }

    /// The slot's flags byte (bit 0: kept by a permanent request).
    pub fn flags(&self) -> Option<u8> {
        // SAFETY: the slot record the game gave.
        self.record().map(|r| unsafe { rd::<u8>(r + 0xC) })
    }

    /// Asks for the file to be loaded and kept, as the game's loader of listed type files does. `Some(true)` when
    /// this made the request, `Some(false)` when one was there already.
    pub fn keep(&self) -> Option<bool> {
        let r = self.record()?;
        // SAFETY: as the stock loader: mark the slot, then the request with flags 2.
        unsafe {
            *(r as *mut u8).add(0xC) |= 1;
            let mut lookup = Lookup { table: 0, capacity: 0, slot: 0, inserted: 0xFF };
            let flags: u16 = 2;
            core::mem::transmute::<usize, extern "C" fn(*mut Lookup, *const u32, *const u32, *const u16)>(game_addr(REQUEST_KEPT))(
                &mut lookup,
                &self.store_index,
                &self.str_index,
                &flags,
            );
            (lookup.inserted <= 1).then_some(lookup.inserted == 1)
        }
    }
}
