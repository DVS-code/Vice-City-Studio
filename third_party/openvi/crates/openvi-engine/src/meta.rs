//! Metadata resources (type 0x7a): each carries its own schema, and its objects in blocks of one type.

use std::collections::HashMap;

use crate::resource::Resource;

/// A field of a type: where it lies in an object, and what it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub offset: u32,
    pub kind: u8,
}

#[derive(Debug, Default)]
struct Type {
    size: usize,
    /// By the hash of their names.
    fields: HashMap<u32, Field>,
}

/// Objects of one type, one after the other.
#[derive(Debug, Clone, Copy)]
struct Block {
    kind: u32,
    size: usize,
    /// `None` when it lies in graphics pages that were not read.
    at: Option<usize>,
}

pub struct Meta<'a> {
    pub resource: &'a Resource,
    types: HashMap<u32, Type>,
    blocks: Vec<Block>,
}

impl<'a> Meta<'a> {
    pub fn parse(resource: &'a Resource) -> Option<Self> {
        if !resource.is_meta() {
            return None;
        }
        let table = resource.offset(resource.u64(0x28))?;
        let mut types = HashMap::new();
        for at in 0..usize::from(resource.u16(0x48)) {
            let start = table + 32 * at;
            let members = resource.offset(resource.u64(start + 0x10))?;
            let fields = (0..usize::from(resource.u16(start + 0x1E)))
                .map(|member| {
                    let member = members + 16 * member;
                    let field = Field {
                        offset: resource.u32(member + 4),
                        kind: resource.u8(member + 8),
                    };
                    (resource.u32(member), field)
                })
                // An element of an array has no name.
                .filter(|(hash, _)| *hash != 0x100)
                .collect();
            let size = resource.u32(start + 0x18) as usize;
            types.insert(resource.u32(start), Type { size, fields });
        }
        let table = resource.offset(resource.u64(0x38))?;
        let blocks = (0..usize::from(resource.u16(0x4C)))
            .map(|at| {
                let start = table + 16 * at;
                Block {
                    kind: resource.u32(start),
                    size: resource.u32(start + 4) as usize,
                    at: resource.any_offset(resource.u64(start + 8)),
                }
            })
            .collect();
        Some(Self {
            resource,
            types,
            blocks,
        })
    }

    /// Where the objects of type `kind` lie.
    pub fn objects(&self, kind: u32) -> Vec<usize> {
        let Some(size) = self.types.get(&kind).map(|found| found.size.max(1)) else {
            return Vec::new();
        };
        self.blocks
            .iter()
            .filter(|block| block.kind == kind)
            .filter_map(|block| Some((block.at?, block.size / size)))
            .flat_map(|(start, count)| (0..count).map(move |at| start + at * size))
            .filter(|start| start + size <= self.resource.system.len())
            .collect()
    }

    pub fn has(&self, kind: u32) -> bool {
        self.types.contains_key(&kind) && self.blocks.iter().any(|block| block.kind == kind)
    }

    /// The field of a type by the hash of its name.
    pub fn field(&self, kind: u32, name: u32) -> Option<Field> {
        self.types.get(&kind)?.fields.get(&name).copied()
    }

    /// A whole number of an object; `None` for a field that is not there, or not one.
    pub fn integer(&self, object: usize, field: Option<Field>) -> Option<i64> {
        let field = field?;
        let at = object + field.offset as usize;
        let resource = self.resource;
        Some(match field.kind {
            0x10 => i64::from(resource.u8(at).cast_signed()),
            0x11 | 0x60 => i64::from(resource.u8(at)),
            0x12 => i64::from(resource.u16(at).cast_signed()),
            0x13 => i64::from(resource.u16(at)),
            0x15 | 0x4a => i64::from(resource.u32(at)),
            _ => return None,
        })
    }

    /// A number of an object, whole or not.
    pub fn number(&self, object: usize, field: Option<Field>) -> Option<f32> {
        match field {
            Some(Field { offset, kind: 0x21 }) => {
                let value = self.resource.f32(object + offset as usize);
                value.is_finite().then_some(value)
            }
            _ => self.integer(object, field).map(|value| value as f32),
        }
    }

    /// Where the array at `at` lies, and how many it holds: a reference into the blocks (the block from 1 in the low
    /// 12 bits, the offset in it above 20), or a plain pointer.
    pub fn array(&self, at: usize) -> Option<(usize, usize)> {
        let reference = self.resource.u64(at);
        let count = usize::from(self.resource.u16(at + 8));
        Some((self.target(reference)?, count))
    }

    fn target(&self, reference: u64) -> Option<usize> {
        let offset = (reference >> 20) as usize;
        let block = ((reference & 0xFFF) as usize)
            .checked_sub(1)
            .and_then(|at| self.blocks.get(at))
            .filter(|block| offset < block.size);
        match block.and_then(|block| block.at) {
            Some(start) => Some(start + offset),
            // References first: one of them may look like a pointer to the start of the page.
            None => self.resource.any_offset(reference),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A metadata page: types (hash, size, fields as hash, offset and kind) and blocks (type, objects).
    /// A field: the hash of its name, its offset and its kind.
    type Named = (u32, u32, u8);

    pub(crate) fn page(types: &[(u32, u32, &[Named])], blocks: &[(u32, Vec<u8>)]) -> Resource {
        let mut page = vec![0_u8; 0x50];
        page[0x10..0x15].copy_from_slice(b"0DRPz");
        let put = |page: &mut Vec<u8>, at: usize, bytes: &[u8]| page[at..at + bytes.len()].copy_from_slice(bytes);
        let pointer = |at: usize| (0x5000_0000 + at as u64).to_le_bytes();
        let table = page.len();
        page.resize(table + types.len() * 32, 0);
        put(&mut page, 0x28, &pointer(table));
        put(&mut page, 0x48, &(types.len() as u16).to_le_bytes());
        for (at, (hash, size, fields)) in types.iter().enumerate() {
            let members = page.len();
            for (name, offset, kind) in *fields {
                page.extend_from_slice(&name.to_le_bytes());
                page.extend_from_slice(&offset.to_le_bytes());
                page.extend_from_slice(&[*kind, 0, 0, 0, 0, 0, 0, 0]);
            }
            let start = table + at * 32;
            put(&mut page, start, &hash.to_le_bytes());
            put(&mut page, start + 0x10, &pointer(members));
            put(&mut page, start + 0x18, &size.to_le_bytes());
            put(&mut page, start + 0x1E, &(fields.len() as u16).to_le_bytes());
        }
        let table = page.len();
        page.resize(table + blocks.len() * 16, 0);
        put(&mut page, 0x38, &pointer(table));
        put(&mut page, 0x4C, &(blocks.len() as u16).to_le_bytes());
        for (at, (kind, bytes)) in blocks.iter().enumerate() {
            let start = page.len();
            page.extend_from_slice(bytes);
            put(&mut page, table + at * 16, &kind.to_le_bytes());
            put(&mut page, table + at * 16 + 4, &(bytes.len() as u32).to_le_bytes());
            put(&mut page, table + at * 16 + 8, &pointer(start));
        }
        Resource {
            system: page,
            ..Resource::default()
        }
    }

    #[test]
    fn objects_and_their_fields_are_read() {
        let mut objects = vec![0; 16];
        objects[0] = 250;
        objects[4..8].copy_from_slice(&1.5_f32.to_le_bytes());
        objects[8] = 3;
        let resource = page(&[(7, 8, &[(1, 0, 0x10), (2, 4, 0x21), (3, 0, 0x11)])], &[(7, objects)]);
        let meta = Meta::parse(&resource).unwrap();
        let found = meta.objects(7);
        assert_eq!(found.len(), 2);
        assert_eq!(meta.integer(found[0], meta.field(7, 1)), Some(-6));
        assert_eq!(meta.integer(found[0], meta.field(7, 3)), Some(250));
        assert_eq!(meta.number(found[0], meta.field(7, 2)), Some(1.5));
        assert_eq!(meta.integer(found[0], meta.field(7, 2)), None);
        assert_eq!(meta.integer(found[1], meta.field(7, 1)), Some(3));
        assert!(meta.field(7, 9).is_none() && meta.objects(8).is_empty());
        assert!(meta.has(7) && !meta.has(8));
        assert!(Meta::parse(&Resource::default()).is_none());
    }

    #[test]
    fn arrays_are_found_by_reference() {
        let mut holder = vec![0; 16];
        // Block 2, from its eighth byte; three of them.
        holder[..8].copy_from_slice(&((8_u64 << 20) | 2).to_le_bytes());
        holder[8] = 3;
        let resource = page(&[(7, 16, &[])], &[(7, holder), (9, vec![0; 64])]);
        let meta = Meta::parse(&resource).unwrap();
        let (start, count) = meta.array(meta.objects(7)[0]).unwrap();
        assert_eq!(count, 3);
        assert_eq!(start, resource.system.len() - 64 + 8);
    }
}
