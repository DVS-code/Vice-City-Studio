//! What a resource becomes when it leaves the app: textures as PNG or DDS, models as GLB, metadata as JSON, the rest
//! as stored.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sixng_core::classify::Kind;
use sixng_core::meta7a::Meta;
use sixng_core::resource::Resource;
use sixng_core::{bounds, navmesh, pso, rbf, scan, texture};

use crate::{TextPreview, cached_entry};

/// The form a batch gives each resource.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    /// Inflated, otherwise as stored.
    Raw,
    /// Its textures as PNG.
    Png,
    /// Its textures as DDS.
    Dds,
    /// Its metadata or text as JSON or XML.
    Text,
    /// Its mesh as GLB, with the textures.
    Glb,
}

/// `name` as a file name: no separator, no character a file system refuses.
pub fn file_name(name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let clean = clean.trim().trim_end_matches('.');
    if clean.is_empty() {
        "unnamed".into()
    } else {
        clean.to_owned()
    }
}

/// Whether an entry is self-describing metadata that reads as JSON or XML.
fn is_metadata(entry: &scan::Entry) -> bool {
    matches!(entry.kind, Kind::Pso | Kind::Rbf) || (entry.kind == Kind::Resource && entry.sub == "7a")
}

/// The metadata of the resource at `offset` as text: JSON for the self-describing kinds, XML for binary XML. `None`
/// when the resource is something else.
pub fn metadata_text(path: &Path, archive_id: &str, cache_dir: &Path, offset: u64) -> Result<Option<String>> {
    let entry = cached_entry(archive_id, cache_dir, offset)?;
    if !is_metadata(&entry) {
        return Ok(None);
    }
    let json = match entry.kind {
        Kind::Rbf => {
            let bytes = scan::read_entry(path, &entry)?;
            return match rbf::to_xml(&bytes) {
                Ok((xml, _)) => Ok(Some(xml)),
                Err(_) => bail!("this binary XML has a part that is not understood yet"),
            };
        }
        Kind::Pso => {
            let bytes = scan::read_entry(path, &entry)?;
            pso::parse(&bytes).context("this metadata does not parse")?.to_json()
        }
        _ => {
            let resource = Resource::load_sys(path, &entry)?;
            Meta::parse(&resource).context("this metadata does not parse")?.dump()
        }
    };
    Ok(Some(serde_json::to_string_pretty(&json)?))
}

/// [`metadata_text`] cut at `max_bytes`, for the text viewer.
pub fn metadata_preview(
    path: &Path,
    archive_id: &str,
    cache_dir: &Path,
    offset: u64,
    max_bytes: usize,
) -> Result<TextPreview> {
    let text = metadata_text(path, archive_id, cache_dir, offset)?
        .with_context(|| format!("the resource at {offset:#x} is not metadata"))?;
    let truncated = text.len() > max_bytes;
    let mut end = text.len().min(max_bytes);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok(TextPreview {
        text: text[..end].to_owned(),
        truncated,
    })
}

/// What [`object_glb`] found a RAGE object to be.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectModel {
    pub glb: PathBuf,
    /// `Collision` or `Navigation mesh`.
    pub kind: &'static str,
}

/// The mesh of an object that is not drawn (collision bounds, a navigation mesh), as a GLB in the work folder; `None`
/// when the object at `offset` is something else.
pub fn object_glb(path: &Path, archive_id: &str, work_dir: &Path, offset: u64) -> Result<Option<ObjectModel>> {
    let entry = cached_entry(archive_id, &work_dir.join("index"), offset)?;
    if entry.kind != Kind::RageObj {
        return Ok(None);
    }
    let mut resource = Resource::load(path, &entry)?;
    if bounds::is_bound(&resource) {
        // The last vertices of a bound may follow its system page, uncompressed.
        let need = bounds::sys_extent(&resource);
        if need > resource.sys.len() {
            resource.extend_sys_tail(path, &entry, need)?;
        }
    }
    let extras = serde_json::json!({ "source": entry.id });
    let name = entry.name.clone().unwrap_or_else(|| format!("{offset:#x}"));
    let (kind, glb) = if navmesh::is_navmesh(&resource) {
        let glb = navmesh::decode(&resource).and_then(|mesh| mesh.glb(&name, false, extras));
        ("Navigation mesh", glb)
    } else if bounds::is_bound(&resource) {
        (
            "Collision",
            bounds::decode(&resource).map(|shape| shape.glb(&name, extras)),
        )
    } else {
        return Ok(None);
    };
    let Some(glb) = glb else { return Ok(None) };
    let folder = work_dir.join("models").join("objects").join(file_name(archive_id));
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(format!("{offset:x}.glb"));
    std::fs::write(&file, glb)?;
    Ok(Some(ObjectModel { glb: file, kind }))
}

/// Writes texture `info` of `resource` to `dest`, as DDS (every mip that can be untiled) or PNG by its extension.
fn write_texture(resource: &Resource, info: &texture::TexInfo, dest: &Path) -> Result<()> {
    if dest.extension().is_some_and(|e| e.eq_ignore_ascii_case("dds")) {
        // One-row textures (tint palettes) are stored linear.
        let (format, first) = texture::mip0_linear(resource, info, info.height == 1)?;
        let mut mips = vec![first];
        for mip in 1..texture::exportable_mips(info) {
            // A mip that cannot be read ends the chain: the file stays valid with the ones before it.
            let Ok((_, data, ..)) = texture::mip_linear(resource, info, mip) else {
                break;
            };
            mips.push(data);
        }
        return texture::save_dds_mips(dest, info, format, &mips);
    }
    let (format, data) = texture::mip0_linear(resource, info, info.height == 1)?;
    let rgba = texture::to_rgba(format, &data, info.width, info.height)?;
    texture::save_png(dest, &rgba, info.width, info.height)
}

/// Writes texture `index` of the resource at `offset` to `dest`, as DDS or PNG by its extension.
pub fn save_texture(
    path: &Path,
    archive_id: &str,
    cache_dir: &Path,
    offset: u64,
    index: usize,
    dest: &Path,
) -> Result<()> {
    let entry = cached_entry(archive_id, cache_dir, offset)?;
    let resource = Resource::load(path, &entry)?;
    let info = texture::find_textures(&resource)
        .into_iter()
        .nth(index)
        .with_context(|| format!("no texture {index} in the resource at {offset:#x}"))?;
    write_texture(&resource, &info, dest)
}

/// Writes every texture of the resource at `offset` into `folder`, named after themselves; returns how many, and the
/// ones that failed.
pub fn save_textures(
    path: &Path,
    archive_id: &str,
    cache_dir: &Path,
    offset: u64,
    folder: &Path,
    format: Format,
) -> Result<(usize, Vec<String>)> {
    let extension = match format {
        Format::Png => "png",
        Format::Dds => "dds",
        _ => bail!("textures are written as PNG or DDS"),
    };
    let entry = cached_entry(archive_id, cache_dir, offset)?;
    let resource = Resource::load(path, &entry)?;
    let textures = texture::find_textures(&resource);
    std::fs::create_dir_all(folder)?;
    let mut taken = HashSet::new();
    let mut failed = Vec::new();
    let mut written = 0;
    for (index, info) in textures.iter().enumerate() {
        let mut name = file_name(&info.name);
        if info.name.is_empty() || !taken.insert(name.clone()) {
            name = format!("{name}_{index}");
        }
        match write_texture(&resource, info, &folder.join(format!("{name}.{extension}"))) {
            Ok(()) => written += 1,
            Err(error) => failed.push(format!("{name}: {error:#}")),
        }
    }
    Ok((written, failed))
}

/// The resource an export reads.
#[derive(Debug, Clone, Copy)]
pub struct Source<'a> {
    pub game_root: &'a Path,
    /// Its archive, and the archive's id (path from the game folder).
    pub path: &'a Path,
    pub archive_id: &'a str,
    pub work_dir: &'a Path,
    pub offset: u64,
}

/// Writes the resource of `source` into `folder` in `format`, under `name`. Returns what was written; `None` when the
/// resource has nothing in that form (a batch skips it).
pub fn save_as(source: &Source, format: Format, folder: &Path, name: &str) -> Result<Option<PathBuf>> {
    let Source {
        game_root,
        path,
        archive_id,
        work_dir,
        offset,
    } = *source;
    let cache = work_dir.join("index");
    let entry = cached_entry(archive_id, &cache, offset)?;
    // Two resources of one name do not overwrite each other.
    let name = file_name(name);
    let free = |extension: &str| {
        let first = folder.join(format!("{name}.{extension}"));
        if first.exists() {
            folder.join(format!("{name}_{offset:x}.{extension}"))
        } else {
            first
        }
    };
    match format {
        Format::Raw => {
            let dest = free(&entry.ext);
            std::fs::write(&dest, scan::read_entry(path, &entry)?)?;
            Ok(Some(dest))
        }
        Format::Text => {
            if matches!(entry.kind, Kind::Xml | Kind::Text) {
                let dest = free(&entry.ext);
                std::fs::write(&dest, scan::read_entry(path, &entry)?)?;
                return Ok(Some(dest));
            }
            let Some(text) = metadata_text(path, archive_id, &cache, offset)? else {
                return Ok(None);
            };
            let dest = free(if entry.kind == Kind::Rbf { "xml" } else { "json" });
            std::fs::write(&dest, text)?;
            Ok(Some(dest))
        }
        Format::Png | Format::Dds => {
            if entry.kind == Kind::Png && format == Format::Png {
                let dest = free("png");
                std::fs::write(&dest, scan::read_entry(path, &entry)?)?;
                return Ok(Some(dest));
            }
            if !crate::may_hold_textures(&entry) {
                return Ok(None);
            }
            let target = folder.join(&name);
            let target = if target.exists() {
                folder.join(format!("{name}_{offset:x}"))
            } else {
                target
            };
            let (written, failed) = save_textures(path, archive_id, &cache, offset, &target, format)?;
            if written == 0 {
                let _ = std::fs::remove_dir(&target);
            }
            ensure!(written > 0 || failed.is_empty(), "{}", failed.join("; "));
            Ok((written > 0).then_some(target))
        }
        Format::Glb => {
            let drawn = matches!(entry.rtype.as_deref(), Some("dr" | "ft" | "dd"));
            let glb = if drawn {
                crate::model::model_glb(game_root, work_dir, archive_id, offset)?
            } else {
                match object_glb(path, archive_id, work_dir, offset)? {
                    Some(object) => object.glb,
                    None => return Ok(None),
                }
            };
            if !drawn {
                let dest = free("glb");
                std::fs::copy(&glb, &dest)?;
                return Ok(Some(dest));
            }
            // The GLB names its textures by relative path: its folder goes as a whole.
            let source = glb.parent().context("the export has no folder")?;
            let target = folder.join(&name);
            let target = if target.exists() {
                folder.join(format!("{name}_{offset:x}"))
            } else {
                target
            };
            copy_tree(source, &target)?;
            Ok(Some(target))
        }
    }
}

/// Copies a folder; returns how many files.
pub fn copy_tree(from: &Path, to: &Path) -> Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut files = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            files += copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
            files += 1;
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{fixtures, scan_archive};

    fn game(test: &str) -> (PathBuf, PathBuf, Vec<u64>) {
        let root = std::env::temp_dir().join(format!("openvi-export-formats-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let (bytes, offsets) = fixtures::archive();
        std::fs::write(root.join("common.rpf"), bytes).unwrap();
        let work = root.join("work");
        scan_archive(
            &root.join("common.rpf"),
            "common.rpf",
            &work.join("index"),
            |_, _, _| {},
        )
        .unwrap();
        (root, work, offsets)
    }

    #[test]
    fn writes_a_texture_dictionary_as_png_and_dds() {
        let (root, work, offsets) = game("textures");
        let archive = root.join("common.rpf");
        let out = root.join("out");
        let cache = work.join("index");
        let png = save_textures(&archive, "common.rpf", &cache, offsets[4], &out, Format::Png).unwrap();
        let dds = save_textures(&archive, "common.rpf", &cache, offsets[4], &out, Format::Dds).unwrap();
        let refused = save_textures(&archive, "common.rpf", &cache, offsets[4], &out, Format::Raw).is_err();
        let file =
            |extension: &str| std::fs::read(out.join(format!("{}.{extension}", fixtures::TEXTURE_NAME))).unwrap();
        let (png_bytes, dds_bytes) = (file("png"), file("dds"));
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!((png, dds), ((1, vec![]), (1, vec![])));
        assert!(refused);
        assert!(png_bytes.starts_with(b"\x89PNG"));
        assert!(dds_bytes.starts_with(b"DDS "));
    }

    #[test]
    fn a_batch_skips_what_has_no_such_form_and_keeps_names_apart() {
        let (root, work, offsets) = game("batch");
        let archive = root.join("common.rpf");
        let out = root.join("out");
        std::fs::create_dir_all(&out).unwrap();
        let save = |offset, format| {
            let source = Source {
                game_root: &root,
                path: &archive,
                archive_id: "common.rpf",
                work_dir: &work,
                offset,
            };
            save_as(&source, format, &out, "a:b")
        };
        let xml = save(offsets[2], Format::Text).unwrap().unwrap();
        let again = save(offsets[2], Format::Text).unwrap().unwrap();
        let no_texture = save(offsets[2], Format::Png).unwrap();
        let no_mesh = save(offsets[2], Format::Glb).unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        assert!(xml.file_name().unwrap().to_string_lossy().starts_with("a_b."));
        assert_ne!(xml, again);
        assert!(no_texture.is_none() && no_mesh.is_none());
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("a/b:c?"), "a_b_c_");
        assert_eq!(file_name(" .. "), "unnamed");
        assert_eq!(file_name("prop_bench_01"), "prop_bench_01");
    }
}
