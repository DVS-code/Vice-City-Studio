//! A resource: a system page, where structures point at each other (`0x5…` addresses), and graphics pages (`0x6…`).

use anyhow::{Result, ensure};
use flate2::{Decompress, FlushDecompress, Status};

use crate::read::{Source, Stream};

#[derive(Debug, Default)]
pub struct Resource {
    pub system: Vec<u8>,
    pub graphics: Vec<u8>,
    /// Above 0, the graphics pages lie in `system` from there ([`Resource::meta`]).
    pub graphics_base: usize,
}

/// How far past the last stream the page of a metadata resource is looked for.
const PAGE_SEARCH: usize = 256 << 10;

/// Largest page read beside the streams.
const LARGEST_PAGE: usize = 64 << 20;

fn four(bytes: &[u8], at: usize) -> Option<[u8; 4]> {
    bytes.get(at..at.checked_add(4)?)?.try_into().ok()
}

fn eight(bytes: &[u8], at: usize) -> Option<[u8; 8]> {
    bytes.get(at..at.checked_add(8)?)?.try_into().ok()
}

/// The system page, and how many streams it took. Usually it is the first; large resources split it, and its length is
/// told by the pointer to its page map, then by what its own pointers reach.
fn system(source: &Source, streams: &[Stream]) -> Result<(Vec<u8>, usize)> {
    ensure!(!streams.is_empty(), "a resource without streams");
    let mut page = Vec::new();
    source.inflate(streams[0], &mut page)?;
    let mut used = 1;
    let map = eight(&page, 8).map_or(0, u64::from_le_bytes);
    if map >> 28 == 5 {
        let needed = (map & 0x0FFF_FFFF) as usize + 8;
        while page.len() < needed && used < streams.len() {
            source.inflate(streams[used], &mut page)?;
            used += 1;
        }
    }
    while used < streams.len() {
        let length = page.len();
        let next = streams[used].size as usize;
        // Aligned pointers into the next stream. Hashes and packed numbers may look like some: a page is pointed at
        // often, or at its very start when it is small.
        let (mut targets, mut start) = (0_usize, false);
        for word in page.as_chunks::<8>().0 {
            let pointer = u64::from_le_bytes(*word);
            let at = (pointer & 0x0FFF_FFFF) as usize;
            if pointer >> 28 == 5 && pointer & 3 == 0 && at >= length && at < length + next {
                targets += 1;
                start |= at == length;
            }
        }
        if targets < 2.max(next / 65_536) && !(next <= 1 << 20 && start) {
            break;
        }
        source.inflate(streams[used], &mut page)?;
        used += 1;
    }
    Ok((page, used))
}

/// The first zlib stream on a 16-byte boundary of `bytes` that inflates to between `needed` and the next 64 KiB.
fn page_stream(bytes: &[u8], needed: usize) -> Option<Vec<u8>> {
    let most = needed.next_multiple_of(0x1_0000);
    let mut at = 0;
    while at + 2 <= bytes.len().min(PAGE_SEARCH + 2) {
        let (first, second) = (bytes[at], bytes[at + 1]);
        if first == 0x78 && ((u16::from(first) << 8) | u16::from(second)).is_multiple_of(31) {
            let mut out = vec![0; most + 1];
            let mut inflate = Decompress::new(true);
            let status = inflate.decompress(&bytes[at..], &mut out, FlushDecompress::Finish);
            let size = inflate.total_out() as usize;
            if matches!(status, Ok(Status::StreamEnd)) && (needed..=most).contains(&size) {
                out.truncate(size);
                return Some(out);
            }
        }
        at += 16;
    }
    None
}

impl Resource {
    /// Its system page alone.
    pub fn system(source: &Source, streams: &[Stream]) -> Result<Self> {
        let (system, _) = system(source, streams)?;
        Ok(Self {
            system,
            ..Self::default()
        })
    }

    /// Its system page and its graphics pages.
    pub fn whole(source: &Source, streams: &[Stream]) -> Result<Self> {
        let (system, used) = system(source, streams)?;
        let rest = &streams[used..];
        let mut graphics = Vec::new();
        for stream in rest {
            source.inflate(*stream, &mut graphics)?;
        }
        Ok(Self {
            system,
            graphics,
            graphics_base: 0,
        })
    }

    /// A metadata resource, its graphics pages after its system page: some of its blocks lie there. A small one is
    /// stored after the last stream, as it is or as a stream of its own.
    pub fn meta(source: &Source, streams: &[Stream]) -> Result<Self> {
        let mut resource = Self::whole(source, streams)?;
        if resource.graphics.is_empty() && resource.is_meta() {
            let needed = resource.graphics_reach();
            if needed > 0
                && needed <= LARGEST_PAGE
                && let Some(last) = streams.last()
            {
                // Only a whole chunk is followed by a stream of its own: small pages match unrelated streams.
                let full = last.size > 0 && last.size.is_multiple_of(0x1_0000);
                let window = if full {
                    PAGE_SEARCH + needed + needed / 8 + 1024
                } else {
                    needed
                };
                let mut bytes = vec![0; window];
                let read = source.read_at((last.offset + last.packed).next_multiple_of(16), &mut bytes)?;
                bytes.truncate(read);
                let found = if full { page_stream(&bytes, needed) } else { None };
                resource.graphics = found.unwrap_or_else(|| {
                    bytes.truncate(needed);
                    bytes
                });
            }
        }
        if !resource.graphics.is_empty() {
            let base = resource.system.len().next_multiple_of(16);
            resource.system.resize(base, 0);
            resource.system.append(&mut resource.graphics);
            resource.graphics_base = base;
        }
        Ok(resource)
    }

    pub fn is_meta(&self) -> bool {
        self.system.get(0x10..0x15) == Some(b"0DRPz")
    }

    /// How far the blocks of a metadata resource reach in its graphics pages.
    fn graphics_reach(&self) -> usize {
        let Some(table) = self.offset(self.u64(0x38)) else {
            return 0;
        };
        (0..usize::from(self.u16(0x4C)))
            .filter_map(|at| {
                let pointer = self.u64(table + 16 * at + 8);
                (pointer >> 28 == 6).then(|| (pointer & 0x0FFF_FFFF) as usize + self.u32(table + 16 * at + 4) as usize)
            })
            .max()
            .unwrap_or(0)
    }

    /// The numbers at an offset of the system page; 0 past its end.
    pub fn u8(&self, at: usize) -> u8 {
        self.system.get(at).copied().unwrap_or(0)
    }

    pub fn u16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.u8(at), self.u8(at.wrapping_add(1))])
    }

    pub fn u32(&self, at: usize) -> u32 {
        four(&self.system, at).map_or(0, u32::from_le_bytes)
    }

    pub fn u64(&self, at: usize) -> u64 {
        eight(&self.system, at).map_or(0, u64::from_le_bytes)
    }

    pub fn f32(&self, at: usize) -> f32 {
        f32::from_bits(self.u32(at))
    }

    pub fn vector(&self, at: usize) -> [f32; 3] {
        [self.f32(at), self.f32(at + 4), self.f32(at + 8)]
    }

    /// Where a system pointer points in the system page.
    pub fn offset(&self, pointer: u64) -> Option<usize> {
        let at = (pointer & 0x0FFF_FFFF) as usize;
        (pointer >> 28 == 5 && at < self.system.len()).then_some(at)
    }

    /// The same, or a graphics pointer of a resource read by [`Resource::meta`].
    pub fn any_offset(&self, pointer: u64) -> Option<usize> {
        self.offset(pointer).or_else(|| {
            let at = self.graphics_base + (pointer & 0x0FFF_FFFF) as usize;
            (pointer >> 28 == 6 && self.graphics_base > 0 && at < self.system.len()).then_some(at)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read::tests::archive;

    fn put(page: &mut [u8], at: usize, value: u64) {
        page[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn a_system_page_takes_the_streams_it_points_at() {
        let mut first = vec![0; 256];
        // The page map lies in the second stream; three pointers reach the third; none the fourth.
        put(&mut first, 8, 0x5000_0120);
        let mut second = vec![0; 256];
        for at in 0..3 {
            put(&mut second, at * 8, 0x5000_0210 + at as u64 * 8);
        }
        let pages = [first, second, vec![1; 128], vec![2; 64]];
        let (path, streams) = archive("system", &pages, &[]);
        let source = Source::open(&path).unwrap();
        let resource = Resource::whole(&source, &streams).unwrap();
        assert_eq!(resource.system.len(), 256 + 256 + 128);
        assert_eq!(resource.graphics, vec![2; 64]);
        assert_eq!(resource.offset(0x5000_0210), Some(0x210));
        assert_eq!(resource.offset(0x5000_0280), None);
        assert_eq!(resource.u32(1 << 40), 0);
        drop(source);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_small_graphics_page_is_read_after_the_streams() {
        let mut page = vec![0; 256];
        page[0x10..0x15].copy_from_slice(b"0DRPz");
        put(&mut page, 0x38, 0x5000_0080);
        page[0x4C] = 1;
        // One block of 32 bytes, at the start of the graphics pages.
        page[0x84] = 32;
        put(&mut page, 0x88, 0x6000_0000);
        let (path, streams) = archive("meta", &[page], &[9; 40]);
        let source = Source::open(&path).unwrap();
        let resource = Resource::meta(&source, &streams).unwrap();
        assert_eq!(resource.graphics_base, 256);
        assert_eq!(resource.any_offset(0x6000_0004), Some(260));
        assert_eq!(resource.u8(287), 9);
        assert_eq!(resource.system.len(), 288);
        drop(source);
        std::fs::remove_file(path).unwrap();
    }
}
