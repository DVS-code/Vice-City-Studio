//! Shaders: the effects (a material's shader) and compiled programs `shaders.rpf` declares in plain bytes: their
//! techniques and passes, the textures and constants they take. The compiled code itself is not disassembled.

use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use sixng_core::names::{Ctx, lookup};
use sixng_core::shaderfx::{self, Shaders, Table, Var};

use crate::model::version;

/// The archive holding the shaders.
pub const SHADER_ARCHIVE: &str = "shaders.rpf";

/// The stages programs are stored by; two of the six are empty in the game's file.
const STAGES: [&str; 6] = ["Vertex or mesh", "Pixel", "Geometry", "Stage 4", "Stage 5", "Compute"];

/// An effect, as the list shows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectRow {
    pub name: String,
    /// The hash models call it by (joaat of its name), 8 hex digits.
    pub hash: String,
    pub techniques: usize,
    pub programs: usize,
    /// Textures a material gives it.
    pub textures: usize,
    /// Constants a material gives it.
    pub constants: usize,
}

/// A constant of a buffer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Constant {
    /// Its name, or its hash when no name is known.
    pub name: String,
    pub hash: String,
    /// The material parameter that sets it, when named otherwise.
    pub parameter: Option<String>,
    pub kind: String,
    pub offset: u32,
}

/// Something a program or effect declares: a texture, a sampler, a buffer.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Declared {
    pub name: String,
    pub hash: String,
    pub kind: String,
    /// A material sets it (else the engine does).
    pub material: bool,
    pub register: u32,
    /// Bytes of a buffer.
    pub size: Option<u32>,
    pub constants: Vec<Constant>,
}

/// A program an effect uses.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramView {
    pub name: String,
    pub stage: &'static str,
    /// Bytes of its compressed code.
    pub code: usize,
    pub resources: Vec<Declared>,
}

/// A pass of a technique: the program of each stage it runs.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PassView {
    pub name: String,
    pub programs: Vec<(&'static str, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TechniqueView {
    pub name: String,
    pub passes: Vec<PassView>,
}

/// An effect in full.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EffectView {
    #[serde(flatten)]
    pub row: EffectRow,
    pub resources: Vec<Declared>,
    pub techniques: Vec<TechniqueView>,
    pub programs: Vec<ProgramView>,
}

/// What the archive holds.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShaderList {
    pub effects: Vec<EffectRow>,
    /// Programs per stage (empty stages left out).
    pub programs: Vec<(&'static str, usize)>,
}

fn named(hash: u32) -> String {
    lookup(hash, Ctx::Param).unwrap_or_else(|| format!("{hash:08x}"))
}

fn constant(var: &Var) -> Constant {
    Constant {
        name: named(var.name),
        hash: format!("{:08x}", var.name),
        parameter: (var.alias != var.name && var.alias != 0).then(|| named(var.alias)),
        kind: var.member_type(),
        offset: var.a,
    }
}

fn declared(table: &Table) -> Vec<Declared> {
    table
        .resources
        .iter()
        .enumerate()
        .map(|(index, var)| Declared {
            name: table.sampler_name(index).map_or_else(|| named(var.name), str::to_owned),
            hash: format!("{:08x}", var.name),
            kind: var.resource_kind().replace('_', " "),
            material: var.flags() & 0x80 != 0,
            register: var.register(),
            size: var.is_cbuffer().then_some(var.c & 0xffff),
            constants: table.members_of(index).iter().map(constant).collect(),
        })
        .collect()
}

fn row(effect: &shaderfx::Effect) -> EffectRow {
    let resources = effect.table.iter().flat_map(|table| &table.resources);
    let constants = effect.table.iter().flat_map(|table| {
        table
            .resources
            .iter()
            .enumerate()
            .filter(|(_, var)| var.is_cbuffer() && var.flags() & 0x80 != 0)
            .map(|(index, _)| table.members_of(index).len())
    });
    EffectRow {
        name: effect.name.clone(),
        hash: format!("{:08x}", crate::names::hash(&effect.name)),
        techniques: effect.techniques.len(),
        programs: effect.programs.iter().map(Vec::len).sum(),
        textures: resources.filter(|var| var.material_texture().is_some()).count(),
        constants: constants.sum(),
    }
}

fn list(shaders: &Shaders) -> ShaderList {
    let mut effects: Vec<_> = shaders.effects.iter().map(row).collect();
    effects.sort_by(|a, b| a.name.cmp(&b.name));
    ShaderList {
        effects,
        programs: STAGES
            .into_iter()
            .zip(shaders.sections)
            .filter(|(_, (_, count))| *count > 0)
            .map(|(stage, (_, count))| (stage, count))
            .collect(),
    }
}

fn view(shaders: &Shaders, name: &str) -> Result<EffectView> {
    let effect = shaders
        .effects
        .iter()
        .find(|effect| effect.name == name)
        .with_context(|| format!("no effect {name} in {SHADER_ARCHIVE}"))?;
    // Program numbers count within their stage.
    let program = |stage: usize, number: u32| shaders.programs.get(shaders.sections[stage].0 + number as usize);
    let programs = effect
        .programs
        .iter()
        .enumerate()
        .flat_map(|(stage, numbers)| {
            numbers
                .iter()
                .filter_map(move |&number| Some((stage, program(stage, number)?)))
        })
        .map(|(stage, program)| ProgramView {
            name: program.name.clone(),
            stage: STAGES[stage],
            code: program.data.1,
            resources: declared(&program.table),
        })
        .collect();
    let techniques = effect
        .techniques
        .iter()
        .map(|technique| TechniqueView {
            name: technique.name.clone(),
            passes: technique
                .passes
                .iter()
                .map(|pass| PassView {
                    name: pass.name.clone(),
                    programs: pass
                        .programs
                        .iter()
                        .enumerate()
                        .filter_map(|(stage, slot)| {
                            let number = *effect.programs[stage].get(usize::from((*slot)?))?;
                            Some((STAGES[stage], program(stage, number)?.name.clone()))
                        })
                        .collect(),
                })
                .collect(),
        })
        .collect();
    Ok(EffectView {
        row: row(effect),
        resources: effect.table.as_ref().map(declared).unwrap_or_default(),
        techniques,
        programs,
    })
}

/// The shaders read for one state of the archive.
type Loaded = (String, Arc<Shaders>);

fn shaders(game_root: &Path) -> Result<Arc<Shaders>> {
    static MEMORY: OnceLock<Mutex<Option<Loaded>>> = OnceLock::new();
    let path = game_root.join(SHADER_ARCHIVE);
    ensure!(path.is_file(), "{SHADER_ARCHIVE} not found in {}", game_root.display());
    let state = format!("{}@{}", path.display(), version(&path));
    let mut memory = MEMORY
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((known, shaders)) = memory.as_ref()
        && *known == state
    {
        return Ok(Arc::clone(shaders));
    }
    let bytes = std::fs::read(&path)?;
    let read = Arc::new(shaderfx::read(&bytes).with_context(|| format!("cannot read {SHADER_ARCHIVE}"))?);
    *memory = Some((state, Arc::clone(&read)));
    Ok(read)
}

/// The effects of `shaders.rpf` (read once: a few seconds), by name.
pub fn shader_list(game_root: &Path, work_dir: &Path) -> Result<ShaderList> {
    let _ = sixng_core::export::Workspace::new(game_root, work_dir);
    Ok(list(&*shaders(game_root)?))
}

/// One effect in full: what a material gives it, its techniques and programs.
pub fn shader_effect(game_root: &Path, work_dir: &Path, name: &str) -> Result<EffectView> {
    let _ = sixng_core::export::Workspace::new(game_root, work_dir);
    view(&*shaders(game_root)?, name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn var(kind: u8, a: u32, name: &str) -> Var {
        let hash = crate::names::hash(name);
        Var {
            name: hash,
            alias: hash,
            kind,
            dim: 0,
            index: 1,
            a,
            b: 0,
            c: 16,
        }
    }

    /// One effect with a material texture and a one-constant buffer, drawn by one pixel program.
    fn shaders() -> Shaders {
        let table = Table {
            // A buffer's first member follows its own record: 24 bytes further per record skipped.
            resources: vec![var(0x02, 0x8000, "diffuse"), var(0x30, 0x8001 | (24 << 16), "params")],
            members: vec![var(0x0c, 0, "tint")],
            names: Vec::new(),
        };
        let mut shaders = Shaders::default();
        shaders.sections[1] = (0, 1);
        shaders.programs.push(shaderfx::Program {
            section: 1,
            name: "PS_Test".into(),
            kind: 0,
            id: 1,
            mask: 0,
            data: (0, 12),
            table: table.clone(),
        });
        shaders.effects.push(shaderfx::Effect {
            name: "test_effect".into(),
            programs: [vec![], vec![0], vec![], vec![], vec![], vec![]],
            table: Some(table),
            techniques: vec![shaderfx::Technique {
                name: "draw".into(),
                passes: vec![shaderfx::Pass {
                    name: "p0".into(),
                    programs: [None, Some(0), None, None, None, None],
                    flags: [0; 8],
                }],
            }],
        });
        shaders
    }

    #[test]
    fn lists_effects_with_what_materials_give_them() {
        let list = list(&shaders());
        assert_eq!(list.programs, [("Pixel", 1)]);
        let effect = &list.effects[0];
        assert_eq!((effect.techniques, effect.programs), (1, 1));
        assert_eq!((effect.textures, effect.constants), (1, 1));
    }

    #[test]
    fn shows_the_program_of_each_stage_of_a_pass() {
        let view = view(&shaders(), "test_effect").unwrap();
        assert_eq!(view.techniques[0].passes[0].programs, [("Pixel", "PS_Test".to_owned())]);
        assert_eq!(view.resources[1].constants[0].kind, "float4");
        assert!(super::view(&shaders(), "other").is_err());
    }
}
