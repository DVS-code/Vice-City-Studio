//! Map files: the entities they place, their prop batches, and the archetypes (kinds of model) they define.

use crate::meta::Meta;
use crate::resource::Resource;

const MAP: u32 = 0xd359_3fa6;
const ENTITY: u32 = 0xce50_1483;
const ARCHETYPE: u32 = 0x82d6_fc83;
const PROP_BATCH: u32 = 0xba04_9770;

/// Names of fields, as hashes.
mod name {
    pub const LEVEL: u32 = 0x6c8f_1715;
    pub const PARENT: u32 = 0xd892_31bd;
    pub const PARENT_INSTANCE: u32 = 0xe74c_3c23;
    pub const CHILDREN: u32 = 0xa687_ac89;
    pub const DISTANCE: u32 = 0xbf74_dfa7;
    pub const CHILD_DISTANCE: u32 = 0xca97_4bcd;
    pub const REGION: u32 = 0x6c0f_9c8c;
}

/// How detailed an entity is, and what it stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Level {
    /// Drawn up close; something stands for it farther away.
    High,
    Low,
    Lower1,
    Lower2,
    Lower3,
    Lower4,
    /// Drawn up close, and nothing stands for it.
    Alone,
    Unknown,
}

impl Level {
    fn of(value: Option<i64>) -> Self {
        match value {
            Some(0) => Self::High,
            Some(1) => Self::Low,
            Some(2) => Self::Lower1,
            Some(3) => Self::Lower2,
            Some(4) => Self::Lower3,
            Some(5) => Self::Alone,
            Some(6) => Self::Lower4,
            _ => Self::Unknown,
        }
    }

    /// The level that stands for this one.
    pub fn parent(self) -> Option<Self> {
        match self {
            Self::High => Some(Self::Low),
            Self::Low => Some(Self::Lower1),
            Self::Lower1 => Some(Self::Lower2),
            Self::Lower2 => Some(Self::Lower3),
            Self::Lower3 => Some(Self::Lower4),
            _ => None,
        }
    }

    /// How coarse a stand-in is, from 1 to 5; 0 for what is drawn up close.
    pub fn coarseness(self) -> u32 {
        match self {
            Self::Low => 1,
            Self::Lower1 => 2,
            Self::Lower2 => 3,
            Self::Lower3 => 4,
            Self::Lower4 => 5,
            Self::High | Self::Alone | Self::Unknown => 0,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Hash of the name of its archetype.
    pub archetype: u32,
    /// RAGE world space, Z-up, metres.
    pub position: [f32; 3],
    /// As stored: the inverse of its rotation (x, y, z, w).
    pub rotation: [f32; 4],
    pub scale_xy: f32,
    pub scale_z: f32,
    pub level: Level,
    /// Place of its stand-in in the parent file, or of the batch; -1 for none.
    pub parent: i64,
    /// With a batch for stand-in, which of its instances; -1 otherwise.
    pub instance: i64,
    pub children: i64,
    /// How far it is drawn from, when it says so (metres, above 0).
    pub distance: Option<f32>,
    /// Closer than this, what it stands for is drawn instead.
    pub child_distance: Option<f32>,
}

impl Entity {
    /// Entities left at the origin are templates, placed nowhere.
    pub fn is_placed(&self) -> bool {
        let [x, y, _] = self.position;
        self.position.iter().all(|value| value.is_finite()) && (x.abs() >= 1.0 || y.abs() >= 1.0)
    }

    /// Its translation, rotation (x, y, z, w) and scale in glTF space (Y-up): RAGE's (x, y, z) is (x, z, -y) there.
    pub fn transform(&self) -> ([f32; 3], [f32; 4], [f32; 3]) {
        let ([x, y, z], [qx, qy, qz, qw]) = (self.position, self.rotation);
        (
            [x, z, -y],
            [-qx, -qz, qy, qw],
            [self.scale_xy, self.scale_z, self.scale_xy],
        )
    }
}

/// Whether a model only helps the game (the shadow of an interior, the light of a lamp): it is not to be drawn.
pub fn is_proxy(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    (name.contains("vfx") && (name.contains("proxy") || name.contains("dummy")))
        || name.ends_with("_lit_proxy")
        || name.ends_with("_pxy")
        || name.ends_with("shell_proxy")
        || (name.starts_with("int_") && name.contains("_proxy"))
        || name.ends_with("_shadow")
}

/// Models placed by the thousand: one archetype, and where each is.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub archetype: u32,
    /// Lowest and highest corners, metres.
    pub corners: [[f32; 3]; 2],
    pub distance: f32,
    /// Empty when the graphics pages were not read.
    pub instances: Vec<Instance>,
}

/// One of a batch: the rows of its matrix (rotation and scale, then the translation).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Instance {
    pub rows: [[f32; 4]; 3],
}

impl Instance {
    /// Whether its numbers are numbers, and it has a size.
    pub fn is_sound(&self) -> bool {
        self.rows.iter().flatten().all(|value| value.is_finite())
            && (0..3).all(|column| self.rows.iter().any(|row| row[column] != 0.0))
    }

    /// Its matrix in glTF space (Y-up, column by column): RAGE's (x, y, z) is (x, z, -y) there.
    pub fn matrix(&self) -> [f32; 16] {
        let [x, y, z] = self.rows;
        [
            x[0], z[0], -y[0], 0.0, x[2], z[2], -y[2], 0.0, -x[1], -z[1], y[1], 0.0, x[3], z[3], -y[3], 1.0,
        ]
    }

    pub fn position(&self) -> [f32; 3] {
        [self.rows[0][3], self.rows[1][3], self.rows[2][3]]
    }
}

/// How an archetype is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Archetype {
    pub name: u32,
    /// How far it is drawn from, metres.
    pub distance: f32,
    /// The sphere around it.
    pub centre: [f32; 3],
    pub radius: f32,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapFile {
    pub name: u32,
    /// Name of the file its stand-ins are in, 0 when it does not say.
    pub parent: u32,
    pub region: u64,
    pub entities: Vec<Entity>,
    pub batches: Vec<Batch>,
    pub archetypes: Vec<Archetype>,
}

/// Whether a resource (its system page is enough) holds prop batches, whose instances lie in its graphics pages.
pub fn has_batches(resource: &Resource) -> bool {
    Meta::parse(resource).is_some_and(|meta| meta.has(PROP_BATCH))
}

fn entities(meta: &Meta) -> Vec<Entity> {
    let field = |name| meta.field(ENTITY, name);
    let level = field(name::LEVEL);
    let parent = field(name::PARENT);
    let instance = field(name::PARENT_INSTANCE);
    let children = field(name::CHILDREN);
    let distance = field(name::DISTANCE);
    let child_distance = field(name::CHILD_DISTANCE);
    let resource = meta.resource;
    meta.objects(ENTITY)
        .into_iter()
        .map(|at| Entity {
            archetype: resource.u32(at + 0x44),
            position: resource.vector(at + 0x38),
            rotation: std::array::from_fn(|part| resource.f32(at + 0x10 + part * 4)),
            scale_xy: resource.f32(at + 0x54),
            scale_z: resource.f32(at + 0x58),
            level: Level::of(meta.integer(at, level)),
            parent: meta.integer(at, parent).unwrap_or(-1),
            instance: meta.integer(at, instance).unwrap_or(-1),
            children: meta.integer(at, children).unwrap_or(-1),
            distance: meta.number(at, distance).filter(|value| *value > 0.0),
            child_distance: meta.number(at, child_distance).filter(|value| *value > 0.0),
        })
        .collect()
}

fn batches(meta: &Meta) -> Vec<Batch> {
    let resource = meta.resource;
    meta.objects(PROP_BATCH)
        .into_iter()
        .map(|at| {
            let (start, count) = meta.array(at + 0x90).unwrap_or((0, 0));
            let instances = (0..count)
                .map(|one| start + one * 64)
                .take_while(|one| one + 64 <= resource.system.len())
                .map(|one| Instance {
                    rows: std::array::from_fn(|row| {
                        std::array::from_fn(|column| resource.f32(one + row * 16 + column * 4))
                    }),
                })
                .collect();
            Batch {
                archetype: resource.u32(at + 0x44),
                corners: [resource.vector(at + 0xA0), resource.vector(at + 0xB0)],
                distance: resource.f32(at + 0x60),
                instances,
            }
        })
        .collect()
}

/// Reads a map file; `None` for a resource that places nothing and defines nothing.
pub fn read(resource: &Resource) -> Option<MapFile> {
    let meta = Meta::parse(resource)?;
    let root = meta.objects(MAP).first().copied();
    let file = MapFile {
        name: root.map_or(0, |at| resource.u32(at + 8)),
        parent: root.map_or(0, |at| resource.u32(at + 0x68)),
        region: root
            .and_then(|at| meta.integer(at, meta.field(MAP, name::REGION)))
            .and_then(|region| u64::try_from(region).ok())
            .unwrap_or(0),
        entities: entities(&meta),
        batches: batches(&meta),
        archetypes: meta
            .objects(ARCHETYPE)
            .into_iter()
            .map(|at| Archetype {
                name: resource.u32(at + 0x74),
                distance: resource.f32(at + 0x38),
                centre: resource.vector(at + 0x58),
                radius: resource.f32(at + 0x64),
            })
            .collect(),
    };
    let empty = root.is_none() && file.entities.is_empty() && file.batches.is_empty() && file.archetypes.is_empty();
    (!empty).then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::tests::page;

    #[test]
    fn entities_are_read_with_their_levels() {
        let mut one = vec![0_u8; 0x90];
        one[0x44..0x48].copy_from_slice(&0xABCD_u32.to_le_bytes());
        one[0x38..0x3C].copy_from_slice(&100.0_f32.to_le_bytes());
        // Its level, its parent, its own distance: -1 leaves it to its archetype.
        one[0x80] = 1;
        one[0x84..0x88].copy_from_slice(&7_u32.to_le_bytes());
        one[0x88..0x8C].copy_from_slice(&(-1.0_f32).to_le_bytes());
        one[0x8C..0x90].copy_from_slice(&171.0_f32.to_le_bytes());
        let fields: &[(u32, u32, u8)] = &[
            (name::LEVEL, 0x80, 0x60),
            (name::PARENT, 0x84, 0x15),
            (name::DISTANCE, 0x88, 0x21),
            (name::CHILD_DISTANCE, 0x8C, 0x21),
        ];
        let resource = page(&[(ENTITY, 0x90, fields)], &[(ENTITY, one)]);
        let file = read(&resource).unwrap();
        let entity = &file.entities[0];
        assert_eq!((entity.archetype, entity.level, entity.parent), (0xABCD, Level::Low, 7));
        assert_eq!(entity.position[0], 100.0);
        assert_eq!(
            (entity.instance, entity.distance, entity.child_distance),
            (-1, None, Some(171.0))
        );
        assert_eq!(entity.level.parent(), Some(Level::Lower1));
        assert!(!has_batches(&resource));
        assert!(read(&page(&[], &[])).is_none());
    }

    #[test]
    fn instances_are_turned_to_gltf() {
        // A quarter turn about Z (up), at (1, 2, 3).
        let instance = Instance {
            rows: [[0.0, -1.0, 0.0, 1.0], [1.0, 0.0, 0.0, 2.0], [0.0, 0.0, 1.0, 3.0]],
        };
        let matrix = instance.matrix();
        assert_eq!(matrix[12..15], [1.0, 3.0, -2.0]);
        // Its X points along RAGE's Y, which is glTF's -Z; what is up stays up.
        assert_eq!(matrix[..3], [0.0, 0.0, -1.0]);
        assert_eq!(matrix[4..7], [0.0, 1.0, 0.0]);
        assert!(instance.is_sound());
        let flat = Instance { rows: [[0.0; 4]; 3] };
        assert!(!flat.is_sound());
    }

    #[test]
    fn proxies_are_told_by_their_names() {
        assert!(is_proxy("int_bar_proxy_01") && is_proxy("wall_shadow") && is_proxy("x_vfx_dummy"));
        assert!(!is_proxy("prop_bench_01") && !is_proxy("bar_proxy_01"));
    }

    #[test]
    fn batches_are_read_with_their_instances() {
        let mut batch = vec![0_u8; 0x170];
        batch[0x44..0x48].copy_from_slice(&5_u32.to_le_bytes());
        // Two instances, at the start of the second block.
        batch[0x90..0x98].copy_from_slice(&2_u64.to_le_bytes());
        batch[0x98] = 2;
        let mut instances = vec![0_u8; 128];
        instances[12..16].copy_from_slice(&42.0_f32.to_le_bytes());
        let resource = page(&[(PROP_BATCH, 0x170, &[])], &[(PROP_BATCH, batch), (1, instances)]);
        assert!(has_batches(&resource));
        let file = read(&resource).unwrap();
        assert_eq!(file.batches[0].archetype, 5);
        assert_eq!(file.batches[0].instances.len(), 2);
        assert_eq!(file.batches[0].instances[0].position(), [42.0, 0.0, 0.0]);
    }
}
