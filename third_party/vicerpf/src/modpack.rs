//! `vicerpf mod pack`: loose files laid out like the package (`common.rpf/data/version.txt`,
//! `data.rpf/data/credits/credits.rpf/scroll_final/writing.zmt`) into rebuilt archives, for the mod
//! loader (tools/modloader) to give the game in place of its own. Each archive is rebuilt once, with
//! every file meant for it and for the archives nested in it. `vicerpf mod check` does the same work
//! without writing the archives (the writer's own checks run, `write::check`), and lists every problem
//! instead of stopping at the first. A texture store (`data/ttdb/**/*.ttpf`, a loose file) is written
//! again the same way, from `<store>.ttpf/<texture>.png` or `.dds` (src/ttpf.rs).

use rayon::prelude::*;
use crate::{texttable, ttpf, unconvert, Ctx};
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vicerpf_core::{platform::Platform, rpf::Archive, thin, write};

/// The files under `dir`, by their path relative to it (with '/').
pub fn files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for f in std::fs::read_dir(&d).with_context(|| format!("reading {}", d.display()))? {
            let f = f?;
            let p = f.path();
            // a junction or link in a mod or work folder would bring in files from outside it
            if f.file_type()?.is_symlink() {
                eprintln!("warning: {}: a link, not followed, so it is left out", p.display());
            } else if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), p));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The files of the mod folder `src` that `mod check`, `pack` and `install` take: the ones its manifest
/// lists when it has one (a file there that the manifest does not name is left out, said in a warning),
/// else every file but the manifest.
pub fn mod_files(src: &Path, warnings: &mut Vec<String>) -> Result<Vec<(String, PathBuf)>> {
    let all: Vec<_> = files(src)?.into_iter().filter(|f| f.0 != crate::mods::MANIFEST).collect();
    let path = src.join(crate::mods::MANIFEST);
    let Ok(m) = std::fs::read(&path) else { return Ok(all) };
    let m: serde_json::Value = serde_json::from_slice(&m).with_context(|| format!("{} is not JSON", path.display()))?;
    let listed: Vec<&str> = m["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()).collect();
    let (kept, left): (Vec<_>, Vec<_>) = all.into_iter().partition(|f| listed.iter().any(|l| l.eq_ignore_ascii_case(&f.0)));
    warnings.extend(left.into_iter().map(|f| format!("{}: not in the files of {}, so it is left out (add it there, or run `mod init` again)", f.1.display(), crate::mods::MANIFEST)));
    Ok(kept)
}

/// A file's bytes read from the file each time, not from a memory map: `Archive::open` maps a file once
/// for the life of the process, and an archive this process writes again (`mod live`, the window, a
/// second build of one path) must be read as it is now.
pub struct Unmapped(pub PathBuf);

impl vicerpf_core::rpf::Source for Unmapped {
    fn read_at(&self, off: u64, len: usize) -> Result<Vec<u8>> {
        use std::io::{Read, Seek};
        let mut f = thin::Reader::open(&self.0)?;
        f.seek(std::io::SeekFrom::Start(off))?;
        let mut b = vec![0; len];
        f.read_exact(&mut b).with_context(|| format!("0x{off:X}+0x{len:X} is past the end of {}", self.0.display()))?;
        Ok(b)
    }
}

/// The archive at `path` as it is on disk now (`Unmapped`).
pub fn open_unmapped(ctx: &Ctx, path: &Path) -> Result<Archive> {
    let len = std::fs::metadata(path).with_context(|| format!("opening {}", path.display()))?.len();
    let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Archive::open_source(&ctx.exe, std::sync::Arc::new(Unmapped(path.to_path_buf())), path, 0, len, label)
}

/// What a pack or a check found: errors stop a pack, warnings do not.
#[derive(Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// store new contents in stored (codec 0) chunks, a resource after its 16 zero bytes (`mod live`: an
    /// edit of the same size can then be written in place)
    pub stored: bool,
}

/// What kind of contents `d` is, by its magic, for the ones a raw replacement must keep.
fn kind(d: &[u8]) -> Option<&'static str> {
    Some(match () {
        _ if d.starts_with(b"PSIN") => "a PSIN file",
        _ if d.starts_with(crate::rbf::MAGIC) => "an RBF0 file",
        _ if d.starts_with(b"ADAT") => "an AWC file",
        _ if d.starts_with(b"9FPR") => "an RPF9 archive",
        _ if crate::convert::pso_resource(d) => "a PSO resource",
        _ if texttable::is_table(d) => "a text table",
        _ => return None,
    })
}

/// What the readers of `convert` find in `d` (the entry `name`, `virt` bytes of virtual block): its
/// format, what it holds, and how many of them, or why it does not read. `0DRP` at +0x10 is read as a
/// text table when `table`, else as a PSO resource of another kind (the entry's kind decides).
fn contents(pf: &'static Platform, d: &[u8], name: &str, virt: u64, table: bool) -> Option<(&'static str, &'static str, Result<usize>)> {
    let v = virt as usize;
    Some(match () {
        _ if d.starts_with(b"PSIN") => ("a PSIN file", "documents", crate::convert::psin_xml(d, &crate::psin::Dict(&|_| None)).map(|_| 1)),
        _ if d.starts_with(crate::rbf::MAGIC) => ("an RBF0 file", "documents", crate::rbf::to_xml(d).map(|_| 1)),
        _ if texttable::is_table(d) && !table => ("a PSO resource", "documents", crate::pso::to_xml(d, virt, &crate::psin::Dict(&|_| None)).and_then(|x| x.map(|_| 1).context("its data does not decode"))),
        _ if texttable::is_table(d) => ("a text table", "texts", texttable::entries(d).map(|l| l.map_or(0, |l| l.len()))),
        _ if name.ends_with(&pf.ext("td")) && virt > 0 => ("a texture dictionary", "textures", crate::texture::dictionary(pf, d, v).map(|t| t.len())),
        _ if name.ends_with(&pf.ext("vert")) && virt > 0 => ("a vertex buffer dictionary", "vertex buffers", crate::model::vertex_sets(d, v).map(|m| m.len())),
        _ if ["dr", "dd", "ft"].iter().any(|x| name.ends_with(&pf.ext(x))) && virt > 0 => ("a model", "drawables", crate::model::drawables(d, v).map(|m| m.len())),
        _ if d.starts_with(b"ADAT") => ("an AWC file", "sounds", crate::awc::streams(d).map(|s| s.len())),
        _ => return None,
    })
}

/// The converted form `convert` writes for the entry `name` (`d`, `virt` bytes of virtual block), for a
/// message that refuses another.
fn taken(pf: &'static Platform, d: &[u8], name: &str, virt: u64) -> String {
    match () {
        _ if d.starts_with(b"PSIN") || d.starts_with(crate::rbf::MAGIC) || crate::convert::pso_resource(d) => format!("{name}.xml"),
        _ if texttable::is_table(d) => format!("{name}.json"),
        _ if name.ends_with(&pf.ext("td")) && virt > 0 => format!("{name}/<texture>.png or .dds"),
        _ if d.starts_with(b"ADAT") => format!("{name}.opus or .wav, or {name}/<NNN_hash>.opus or .wav for one of its sounds"),
        _ => "no converted form: a whole file of its own kind replaces it".into(),
    }
}

/// Why `d` (the entry `name`, `virt` bytes of virtual block) does not read as what it is, as `convert`
/// reads it; None when it reads, or is of a kind vicerpf does not read. `verify --deep` asks it of every
/// entry, `mod check` and `mod pack` of every entry they write.
pub(crate) fn unreadable(pf: &'static Platform, d: &[u8], name: &str, virt: u64) -> Option<String> {
    match contents(pf, d, name, virt, !crate::convert::pso_resource(d)) {
        Some((k, _, Err(err))) => Some(format!("{k} that does not read: {err:#}")),
        _ if crate::convert::pso_resource(d) => crate::pso::across(d, virt).map(|i| format!("a PSO resource whose region {i} lies across two pieces of the game's memory: the game would crash reading it")),
        _ => None,
    }
}

/// A raw replacement's problems: contents of another kind than the entry's, or that do not read as
/// that kind, a broken archive for an archive, or a resource whose physical block (pixels, vertices)
/// would not keep its size.
/// `virt`: where its virtual block ends, when the file says it (`write::virtual_tag`): its physical
/// block may then have another size.
pub(crate) fn check_raw(ctx: &Ctx, a: &Archive, e: &vicerpf_core::rpf::Entry, bytes: &[u8], virt: Option<u64>, path: &str, r: &mut Report) {
    let Ok(old) = a.read(&ctx.exe, e) else { return };
    let name = ctx.name(e);
    // a text table's header with a body that does not read is told by contents() below
    let other = kind(&old).filter(|&k| kind(bytes) != Some(k) && !(k == "a text table" && texttable::is_table(bytes)));
    let table = !crate::convert::pso_resource(&old);
    if let Some(k) = other {
        r.errors.push(format!("{path}: the entry is {k}, the file is not"));
    } else if a.is_archive(e) {
        let src = std::sync::Arc::new(Bytes(bytes.to_vec()));
        check_archive(ctx, Archive::open_source(&ctx.exe, src, Path::new(""), 0, bytes.len() as u64, name.clone()), path, r);
    }
    // a body of garbage behind the right header, or of the right size, is not the entry's format
    if let (None, Some((k, what, Ok(n)))) = (other, contents(ctx.exe.platform, &old, &name, e.virt, table).filter(|c| c.2.as_ref().is_ok_and(|&n| n > 0))) {
        let virt = if e.virt > 0 { virt.unwrap_or((bytes.len() as u64).saturating_sub(e.size - e.virt)) } else { 0 };
        match contents(ctx.exe.platform, bytes, &name, virt, table) {
            Some((_, _, Ok(m))) if m > 0 => {}
            Some((_, _, Err(err))) => r.errors.push(format!("{path}: the entry is {k} ({what}: {n}); the file does not read as one: {err:#}")),
            _ => r.errors.push(format!("{path}: the entry is {k} ({what}: {n}); the file holds none")),
        }
    }
    if e.virt > 0 {
        let phys = e.size - e.virt;
        if virt.is_none() && ((bytes.len() as u64) < phys + 16 || (bytes.len() as u64 - phys) % 16 != 0) {
            r.errors.push(format!("{path}: a resource whose physical block is {phys} bytes; this file ({} bytes) does not keep it", bytes.len()));
        }
        if path.ends_with(&ctx.exe.platform.ext("td")) {
            r.warnings.push(format!("{path}: a whole texture dictionary replaced; PNG or DDS files in {path}/ replace single textures, in the game's own format"));
        }
    }
}

/// A file's bytes as an archive's source. Not `Archive::open`: it maps the file for the life of the
/// process, and `mod live` and the window go on while the author changes the files checked.
struct Bytes(Vec<u8>);

impl vicerpf_core::rpf::Source for Bytes {
    fn read_at(&self, off: u64, len: usize) -> Result<Vec<u8>> {
        let at = usize::try_from(off)?;
        Ok(self.0.get(at..at.checked_add(len).context("range overflow")?).with_context(|| format!("0x{off:X}+0x{len:X} is past the end of the file"))?.to_vec())
    }
}

/// The problems `verify` finds in the table of contents of `a` (a file given for a nested archive,
/// shown as `path`) and of the archives nested in it. The signature is left aside: a rebuilt
/// archive's never matches, and the mod loader switches the check off.
fn check_archive(ctx: &Ctx, a: Result<Archive>, path: &str, r: &mut Report) {
    let a = match a {
        Ok(a) => a,
        Err(err) => return r.errors.push(format!("{path}: {err:#}")),
    };
    // a file cut short leaves every entry after the cut past its end: one line says so
    let (past, other): (Vec<String>, Vec<String>) = vicerpf_core::verify::toc(&ctx.names, &a).into_iter().partition(|p| p.contains("past the archive"));
    match &past[..] {
        [one] => r.errors.push(format!("{path}: {one}")),
        [first, ..] => r.errors.push(format!("{path}: the file is cut short: {} of its entries end past its end (the first: {first})", past.len())),
        [] => {}
    }
    r.errors.extend(other.into_iter().map(|p| format!("{path}: {p}")));
    for e in a.entries.iter().filter(|e| a.is_archive(e)) {
        let name = ctx.name(e);
        check_archive(ctx, a.nested(&ctx.exe, e, &name), &format!("{path}/{name}"), r);
    }
}

/// What the writer refuses in `a` with `changes` (`paths`: the file each came from), as errors against
/// the files that cause them; the whole archive when it refuses with no change at all.
fn refusals(ctx: &Ctx, a: &Archive, changes: &[write::Change], paths: &[String], r: &mut Report) {
    let dup = |c: &write::Change| write::Change { virt: c.virt, name: c.name, hash32: c.hash32, ty: c.ty, bytes: c.bytes.clone(), raw: c.raw };
    let Err(e) = write::check(&ctx.exe, a, changes.iter().map(dup).collect()) else { return };
    if let Err(e) = write::check(&ctx.exe, a, Vec::new()) {
        r.errors.push(format!("{}: {e:#}", a.label));
        return;
    }
    let n = r.errors.len();
    for (p, c) in paths.iter().zip(changes) {
        if let Err(e) = write::check(&ctx.exe, a, vec![dup(c)]) {
            r.errors.push(format!("{p}: {e:#}"));
        }
    }
    if r.errors.len() == n {
        r.errors.push(format!("{}: {e:#}", a.label)); // refused only with several changes together
    }
}

/// `a` with `files` (paths relative to it, in the order the mods load) put in, into `out` (none: only
/// checked). A raw file and converted edits of one entry follow that order: edits after the raw file are
/// applied to it, a raw file after edits replaces them.
fn rebuild(ctx: &Ctx, a: &Archive, files: Vec<(Vec<String>, PathBuf)>, out: Option<&mut dyn std::io::Write>, r: &mut Report) -> Result<usize> {
    let (n, changes, _) = changes_of(ctx, a, files, out.is_some(), false, r)?;
    let (paths, changes): (Vec<_>, Vec<_>) = changes.into_iter().unzip();
    match out {
        Some(out) if r.errors.is_empty() => write::rebuild(&ctx.exe, a, changes, out)?,
        Some(_) => {}
        None => refusals(ctx, a, &changes, &paths, r),
    }
    Ok(n)
}

/// A model of a mod with its counts of vertices put right (`model::recount`). `entry`: where the virtual block of the one it replaces ends.
fn recounted(path: &str, (mut bytes, virt): (Vec<u8>, Option<u64>), entry: u64) -> (Vec<u8>, Option<u64>) {
    if [".zft", ".zdr", ".zdd"].iter().any(|x| path.to_ascii_lowercase().ends_with(x)) {
        crate::model::recount(&mut bytes, virt.unwrap_or(entry) as usize);
    }
    (bytes, virt)
}

/// A mod's resource that says where its virtual block ends: one whose block was made longer than the entry's (`stock`), or
/// that has a list across two pieces of the game's memory, gets it padded to whole 64 KiB (`pso::one_block`). Vice City
/// Studio wrote such files up to 0.6.0, and they would crash the game.
fn settled((bytes, virt): (Vec<u8>, Option<u64>), stock: Option<u64>) -> Result<(Vec<u8>, Option<u64>)> {
    match virt {
        Some(v) if v % 0x1_0000 != 0 && (stock.is_some_and(|s| v > s) || crate::convert::pso_resource(&bytes) && crate::pso::across(&bytes, v).is_some()) => {
            let (bytes, v) = crate::pso::one_block(bytes, v as usize)?;
            Ok((bytes, Some(v as u64)))
        }
        _ => Ok((bytes, virt)),
    }
}

/// The entry a new resource says it is like (`write::LIKE_TAG`), its virtual tag taken off.
fn like_of(bytes: &[u8]) -> Option<u64> {
    let n = bytes.len().checked_sub(16)?;
    (&bytes[n..n + 8] == write::LIKE_TAG).then(|| u64::from_le_bytes(bytes[n + 8..].try_into().unwrap()))
}

/// What `rebuild` puts into `a`: the changes of its own entries (each with the file it came from), the
/// archives nested in it built (`built`) or only checked, and how many files went in. `small`: what is built of the nested
/// archives is kept in pieces (`write::pieces`), and their changes have no bytes.
#[allow(clippy::type_complexity)]
fn changes_of(ctx: &Ctx, a: &Archive, files: Vec<(Vec<String>, PathBuf)>, built: bool, small: bool, r: &mut Report) -> Result<(usize, Vec<(String, write::Change)>, Nested)> {
    // each file names an entry of `a` (the longest run of its parts that does), or one inside a nested archive
    let mut changes: Vec<(String, write::Change)> = Vec::new();
    // whole-file replacements by entry, with the file's path; kept until the edits are known
    // (looked at all at once below: here which of `looks` it is)
    let mut raws: BTreeMap<usize, usize> = BTreeMap::new();
    let mut looks: Vec<(usize, String, PathBuf)> = Vec::new();
    let mut nested: BTreeMap<usize, Vec<(Vec<String>, PathBuf)>> = BTreeMap::new();
    // converted forms (unconvert.rs): `<entry>.json`, or files in a folder named after the entry
    let mut converted: BTreeMap<usize, Vec<(String, PathBuf)>> = BTreeMap::new();
    let find = |s: &str| a.entries.iter().position(|e| ctx.names_entry(s, e));
    let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    for (parts, file) in files {
        let found = (1..=parts.len()).rev().find_map(|j| find(&parts[..j].join("/")).map(|i| (j, i)));
        let path = format!("{}/{}", a.label, parts.join("/"));
        match found {
            Some((j, i)) if j < parts.len() && a.is_archive(&a.entries[i]) => nested.entry(i).or_default().push((parts[j..].to_vec(), file)),
            Some((j, i)) if j == parts.len() => {
                converted.remove(&i);
                raws.insert(i, looks.len());
                looks.push((i, path, file));
            }
            Some((j, i)) => converted.entry(i).or_default().push((parts[j..].join("/"), file)),
            None => {
                let plugin_ext = |x: &str| ctx.plugins.iter().any(|p| vicerpf_core::plugin::Converter::ext(p) == x);
                // `<entry>.png` too: a converted form, of another kind than the entry's, is refused as one, not added
                let form = |x: &str| unconvert::WHOLE.contains(&x.to_ascii_lowercase().as_str()) || ["png", "dds"].contains(&x.to_ascii_lowercase().as_str()) || plugin_ext(x);
                let whole = path.rsplit_once('.').filter(|(_, ext)| form(ext)).and_then(|_| {
                    let rel = parts.join("/");
                    let (stem, ext) = rel.rsplit_once('.')?;
                    Some((find(stem)?, ext.to_string()))
                });
                if let Some((i, ext)) = whole {
                    converted.entry(i).or_default().push((format!(".{ext}"), file));
                    continue;
                }
                r.warnings.push(format!("{path}: no such entry, so it is added; the game reads it only where something names it"));
                let (name, ty, hash32) = write::naming(&ctx.exe, &parts.join("/"));
                // a new resource says where its virtual block ends, as a replacing one may
                // (one like an entry that is here, a new car's model like its donor's, is held against that one)
                let (bytes, virt) = write::virtual_tag(read(&file)?);
                let stock = like_of(&bytes).and_then(|l| a.entries.iter().find(|e| e.name == l && e.ty == ty && e.virt > 0)).map(|e| e.virt);
                let (bytes, virt) = recounted(&path, settled((bytes, virt), stock)?, 0);
                changes.push((path, write::Change { virt, name, hash32, ty, bytes, raw: ty == Some(0) || r.stored }));
            }
        }
    }
    // each reads the game's entry and the file: a converted car has hundreds
    type Raw = (String, Vec<u8>, Option<u64>);
    let looked = looks.into_par_iter().map(|(i, path, file)| -> Result<(Report, Raw)> {
        let (e, mut r) = (&a.entries[i], Report::default());
        let (bytes, virt) = if e.virt > 0 { recounted(&path, settled(write::virtual_tag(read(&file)?), Some(e.virt))?, e.virt) } else { (read(&file)?, None) };
        check_raw(ctx, a, e, &bytes, virt, &path, &mut r);
        Ok((r, (path, bytes, virt)))
    }).collect::<Result<Vec<_>>>()?;
    let mut whole: Vec<Option<Raw>> = Vec::with_capacity(looked.len());
    for (one, raw) in looked {
        r.errors.extend(one.errors);
        r.warnings.extend(one.warnings);
        whole.push(Some(raw));
    }
    let mut raws: BTreeMap<usize, Raw> = raws.into_iter().map(|(i, k)| (i, whole[k].take().unwrap())).collect();
    drop(whole);
    let edited: Vec<(usize, Vec<(String, PathBuf)>, Option<Raw>)> = converted.into_iter().map(|(i, files)| (i, files, raws.remove(&i))).collect();
    let stored = r.stored;
    let edited = edited.into_par_iter().map(|(i, files, raw)| -> Result<Result<(String, write::Change), String>> {
        let e = &a.entries[i];
        let name = ctx.name(e);
        // a raw file that says where its virtual block ends has its own physical block
        let (base, virt_end) = match raw {
            Some((_, bytes, virt)) => (bytes, virt.unwrap_or(e.virt)),
            None => (a.read(&ctx.exe, e)?, e.virt),
        };
        let phys = if e.virt > 0 { (base.len() as u64).saturating_sub(virt_end) } else { 0 };
        Ok(match unconvert::entry(&ctx.plugins, ctx.exe.platform, &base, &name, virt_end, &files) {
            // what is written must read as what it is (verify --deep's reading)
            Ok(bytes) => {
                // a converted form keeps the physical block and may grow the virtual one (items added to a PSO resource's arrays)
                let virt = (e.virt > 0).then(|| (bytes.len() as u64).saturating_sub(phys));
                match unreadable(ctx.exe.platform, &bytes, &name, virt.unwrap_or(0)) {
                    Some(p) => Err(format!("{}/{name}: as written, {p}", a.label)),
                    None => Ok((format!("{}/{name}", a.label), write::Change { virt, name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: stored })),
                }
            }
            Err(err) if format!("{err:#}").contains("not a converted form") => Err(format!("{}/{err:#}; {name} takes {}", a.label, taken(ctx.exe.platform, &base, &name, e.virt))),
            Err(err) => Err(format!("{}/{name}: {err:#}", a.label)),
        })
    }).collect::<Result<Vec<_>>>()?;
    for one in edited {
        match one {
            Ok(change) => changes.push(change),
            Err(said) => r.errors.push(said),
        }
    }
    for (i, (path, bytes, virt)) in raws {
        let e = &a.entries[i];
        // the nested rebuild below is built from the game's archive and would win over this file whatever the mod order
        if nested.contains_key(&i) {
            r.errors.push(format!("{path}: a whole file for an archive that other files go into: give the archive or the files inside it, not both"));
            continue;
        }
        changes.push((path, write::Change { virt, name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: e.ty == Some(0) || r.stored }));
    }
    let mut n = changes.len();
    let mut kept = Nested::new();
    for (i, files) in nested {
        let e = &a.entries[i];
        let inner = a.nested(&ctx.exe, e, &ctx.name(e))?;
        let mut bytes = Vec::new();
        if small {
            let (more, changes, inside) = changes_of(ctx, &inner, files, true, true, r)?;
            n += more;
            if r.errors.is_empty() {
                kept.insert((e.name, e.ty), write::pieces(&ctx.exe, &inner, changes.into_iter().map(|c| c.1).collect(), inside)?);
            }
        } else {
            n += rebuild(ctx, &inner, files, built.then_some(&mut bytes as &mut dyn std::io::Write), r)?;
        }
        changes.push((format!("{}/{}", a.label, ctx.name(e)), write::Change { virt: None, name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: true }));
    }
    Ok((n, changes, kept))
}

/// Changed nested archives in pieces, by name and type.
type Nested = std::collections::HashMap<(u64, Option<u8>), Vec<thin::Piece>>;

/// What the mods folder keeps of a rebuilt top-level archive (`<state>/base/<rel>.json`), so the next build
/// can patch it in place (`write::patch`) instead of writing it whole: the game archive and the file it
/// was built as (size and time: either changed, it is rebuilt whole), and the entries that hold other than
/// the game's contents.
fn base_file(state: &Path, rel: &str) -> PathBuf {
    state.join("base").join(format!("{}.json", rel.to_ascii_lowercase().replace(['/', '\\'], "%")))
}

fn stamp(p: &Path) -> Option<String> {
    let m = std::fs::metadata(p).ok()?;
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos();
    Some(format!("{}:{t}", m.len()))
}

fn entry_key(name: u64, ty: Option<u8>) -> String {
    format!("{name:016x}:{}", ty.map_or(-1, i32::from))
}

/// The patch of `dest` (a file this folder's last build wrote whole or patched, from `game`, the game's
/// archive `a`) with `changes`: the entries changed since, and those no mod changes any more given back
/// the game's contents. None when it is to be built whole (no record of it, or the files have changed
/// since, or the TOC would not fit, or more than 64 MB and a fifth of the file would be left unused).
fn patch_of(ctx: &Ctx, a: &Archive, game: &Path, dest: &Path, state: &Path, rel: &str, changes: &[(String, write::Change)]) -> Result<Option<write::Patch>> {
    let Ok(base) = std::fs::read(base_file(state, rel)).map_err(anyhow::Error::from).and_then(|b| Ok(serde_json::from_slice::<serde_json::Value>(&b)?)) else { return Ok(None) };
    if thin::Map::of(dest)?.is_some() || base["game"].as_str() != stamp(game).as_deref() || base["dest"].as_str() != stamp(dest).as_deref() {
        return Ok(None);
    }
    let d = open_unmapped(ctx, dest)?;
    let len = std::fs::metadata(dest)?.len();
    let find = |x: &Archive, name: u64, ty: Option<u8>| x.entries.iter().find(|e| e.name == name && e.ty == ty).cloned();
    let dup = |c: &write::Change| write::Change { virt: c.virt, name: c.name, hash32: c.hash32, ty: c.ty, bytes: c.bytes.clone(), raw: c.raw };
    let mut list = Vec::new();
    for (_, c) in changes {
        // already so in the file: left where it is
        if let Some(e) = find(&d, c.name, c.ty) {
            if e.size == c.bytes.len() as u64 && c.virt.is_none_or(|v| v == e.virt) && d.read(&ctx.exe, &e).is_ok_and(|b| b == c.bytes) {
                continue;
            }
        }
        list.push(dup(c));
    }
    let wanted: std::collections::HashSet<String> = changes.iter().map(|(_, c)| entry_key(c.name, c.ty)).collect();
    for k in base["changed"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter(|k| !wanted.contains(*k)) {
        let (name, ty) = k.split_once(':').context("a base record not as written")?;
        let (name, ty) = (u64::from_str_radix(name, 16)?, ty.parse::<i32>().ok().filter(|&t| t >= 0).map(|t| t as u8));
        // one a mod had added: a patch can't take it out
        let Some(e) = find(a, name, ty) else { return Ok(None) };
        let bytes = a.read(&ctx.exe, &e)?;
        list.push(write::Change { virt: (e.virt > 0).then_some(e.virt), name, hash32: e.hash32, ty, bytes, raw: true });
    }
    let Some(p) = write::patch(&ctx.exe, &d, list, len)? else { return Ok(None) };
    // past 64 MB unused and a fifth of the file, a whole build gives the room back
    Ok((p.dead <= ((p.at + p.data.len() as u64) / 5).max(64 << 20)).then_some(p))
}

const PATCH_MAGIC: &[u8; 8] = b"VCSPTCH1";
const UNDO_MAGIC: &[u8; 8] = b"VCSUNDO2";

/// Where `commit` keeps what a patch of `p` writes over, until the change is kept (a `.old`: removed then).
fn undo_of(p: &Path) -> PathBuf {
    PathBuf::from(format!("{}.undo.old", p.display()))
}

/// Writes the patch staged in `tmp` into `dest`: first what it writes over is kept (`undo_of`), then the new
/// entries past the end, then the TOC, each flushed to disk.
/// `held`: the staged patch when it was kept in memory instead. `base`: the record the next patch goes by (`base_file`), which an undo
/// puts back too.
fn apply_patch(dest: &Path, tmp: &Path, held: Option<&[u8]>, base: Option<&Path>) -> Result<()> {
    use std::io::{Read, Seek, SeekFrom, Write};
    let staged = match held {
        Some(b) => std::borrow::Cow::Borrowed(b),
        None => std::borrow::Cow::Owned(std::fs::read(tmp).with_context(|| format!("reading {}", tmp.display()))?),
    };
    ensure!(staged.len() >= 32 && &staged[..8] == PATCH_MAGIC, "{}: not a staged patch", tmp.display());
    let word = |k: usize| u64::from_le_bytes(staged[8 + 8 * k..16 + 8 * k].try_into().unwrap());
    let (at, room, toc_len) = (word(0), word(1) as usize, word(2) as usize);
    ensure!(toc_len <= room && staged.len() >= 32 + toc_len, "{}: a staged patch cut short", tmp.display());
    let (toc, data) = (&staged[32..32 + toc_len], &staged[32 + toc_len..]);
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(dest).with_context(|| format!("opening {} to patch it", dest.display()))?;
    let meta = f.metadata()?;
    let old_len = meta.len();
    let time = meta.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos() as u64;
    ensure!(at >= old_len, "{}: the patch starts inside the file", dest.display());
    let mut head = vec![0u8; room];
    f.read_exact(&mut head)?;
    let mut undo = UNDO_MAGIC.to_vec();
    for w in [old_len, time, room as u64] {
        undo.extend_from_slice(&w.to_le_bytes());
    }
    undo.extend_from_slice(&head);
    if let Some((p, text)) = base.and_then(|p| Some((p.to_str()?, std::fs::read(p).ok()?))) {
        undo.extend_from_slice(&(p.len() as u64).to_le_bytes());
        undo.extend_from_slice(p.as_bytes());
        undo.extend_from_slice(&text);
    }
    let u = undo_of(dest);
    {
        let mut uf = std::fs::File::create(&u).with_context(|| format!("writing {}", u.display()))?;
        uf.write_all(&undo)?;
        uf.sync_all()?;
    }
    // past the end: the gap reads as zeros (no set_len, which a mapped file refuses)
    f.seek(SeekFrom::Start(old_len))?;
    f.write_all(&vec![0u8; (at - old_len) as usize])?;
    f.write_all(data)?;
    f.sync_all()?;
    let mut new_head = toc.to_vec();
    new_head.resize(room, 0);
    f.seek(SeekFrom::Start(0))?;
    f.write_all(&new_head)?;
    f.sync_all()?;
    Ok(())
}

/// Undoes `apply_patch` of `dest` when its record is there: the start of the file as it was, its length and its time, and the record the
/// next patch goes by, or that one would write the whole file.
fn unpatch(dest: &Path) -> std::io::Result<bool> {
    use std::io::{Seek, SeekFrom, Write};
    let u = undo_of(dest);
    let Ok(undo) = std::fs::read(&u) else { return Ok(false) };
    let word = |at: usize| undo.get(at..at + 8).map(|b| u64::from_le_bytes(b.try_into().unwrap()));
    // `1` had the length and the start alone
    let (old_len, time, head, rest) = match undo.get(..8) {
        Some(b"VCSUNDO1") => (word(8), None, undo.get(16..), &[][..]),
        Some(m) if m == UNDO_MAGIC => {
            let end = word(24).map_or(usize::MAX, |n| 32usize.saturating_add(n as usize));
            (word(8), word(16), undo.get(32..end), undo.get(end..).unwrap_or_default())
        }
        _ => return Ok(false),
    };
    // cut short: it was being written, and nothing of the archive had been
    let (Some(old_len), Some(head)) = (old_len, head) else {
        std::fs::remove_file(&u)?;
        return Ok(true);
    };
    let mut f = std::fs::OpenOptions::new().write(true).open(dest)?;
    f.seek(SeekFrom::Start(0))?;
    f.write_all(head)?;
    f.set_len(old_len)?;
    if let Some(t) = time {
        let _ = f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_nanos(t));
    }
    f.sync_all()?;
    drop(f);
    if let Some((n, rest)) = rest.split_first_chunk::<8>() {
        let n = u64::from_le_bytes(*n) as usize;
        if let Some((p, text)) = rest.split_at_checked(n).and_then(|(p, t)| Some((std::str::from_utf8(p).ok()?, t))) {
            let _ = std::fs::write(p, text);
        }
    }
    std::fs::remove_file(&u)?;
    Ok(true)
}

/// Whether a file of the package that mod files go into is a texture store (`.ttpf`), not an archive.
fn is_store(rel: &str) -> bool {
    rel.to_ascii_lowercase().ends_with(".ttpf")
}

/// The texture store `src` (`rel` in the package) with `files` (`<texture>.png` or `.dds`) put in, written to
/// `dest` (none: only checked), then read back: every problem goes into `r`, and stops a write.
/// `small`: as a small file (`vicerpf_core::thin`).
fn store(src: &Path, rel: &str, files: Vec<(Vec<String>, PathBuf)>, dest: Option<&Path>, small: bool, r: &mut Report) -> Result<()> {
    let st = ttpf::Store::open(src).with_context(|| format!("reading {}", src.display()))?;
    let mut members = Vec::new();
    for (parts, file) in files {
        match &parts[..] {
            [m] => members.push((m.clone(), file)),
            _ => r.errors.push(format!("{rel}/{}: a texture store holds textures only (<store>.ttpf/<texture>.png or .dds)", parts.join("/"))),
        }
    }
    let (edits, errors) = ttpf::edits(&st, &members, r.stored);
    r.errors.extend(errors.into_iter().map(|e| format!("{rel}/{e}")));
    let Some(dest) = dest else { return Ok(()) };
    print_warnings(r);
    if !r.errors.is_empty() {
        bail!("{}", r.errors.join("\n"));
    }
    if small {
        let mut pieces = Vec::new();
        ttpf::write_to(&st, &edits, &mut pieces)?;
        thin::write(dest, src, &pieces)?;
    } else {
        let mut f = std::io::BufWriter::new(std::fs::File::create(dest).with_context(|| format!("creating {}", dest.display()))?);
        ttpf::write(&st, &edits, &mut f)?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    }
    ttpf::read_back(dest, &edits).context("reading back the store written")
}

pub fn pack(ctx: &Ctx, game: &Path, src: &Path, out: &Path) -> Result<()> {
    let mut w = Vec::new();
    let list = mod_files(src, &mut w)?;
    print_warnings(&Report { warnings: w, ..Report::default() });
    if list.is_empty() {
        bail!("{} holds no files", src.display());
    }
    pack_files(ctx, game, list, out).map(|_| ())
}

/// The files by the archive on disk they go into (the longest leading path that is a file of the
/// package), the archive's path in the package without case (`COMMON.RPF` is `common.rpf`, as for the
/// game and the loader) -> (the archive, its path in the package as first spelled, [(path inside it, file)]).
type Plan = BTreeMap<String, (PathBuf, String, Vec<(Vec<String>, PathBuf)>)>;

/// The plan of `files`, and a warning for each file left out: one under no folder named as an archive
/// or store of the game (a readme.txt or Thumbs.db at the top of the mod folder).
fn plan(game: &Path, files: Vec<(String, PathBuf)>) -> (Plan, Vec<String>) {
    let mut by = Plan::new();
    let mut left = Vec::new();
    for (rel, file) in files {
        let parts: Vec<&str> = rel.split('/').collect();
        let Some(k) = archive_parts(game, &rel) else {
            left.push(format!("{}: not in a folder named as an archive or texture store of {}, so it is left out", file.display(), game.display()));
            continue;
        };
        let at = parts[..k].join("/");
        let slot = by.entry(at.to_ascii_lowercase()).or_insert_with(|| (game.join(&at), at, Vec::new()));
        slot.2.push((parts[k..].iter().map(|s| s.to_string()).collect(), file));
    }
    (by, left)
}

/// How many leading parts of `rel` (a path in the package, '/' between parts) name the archive or texture
/// store of the game it goes into; none for a file in no folder named as one (a readme.txt).
pub fn archive_parts(game: &Path, rel: &str) -> Option<usize> {
    let parts: Vec<&str> = rel.split('/').collect();
    (1..parts.len()).rev().find(|&k| game.join(parts[..k].join("/")).is_file())
}

/// Nothing to pack: no file goes into an archive or texture store of the game.
const NOTHING: &str = "none of the files is in a folder named as an archive or texture store of the game, so there is nothing to pack";

fn print_warnings(r: &Report) {
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
}

/// Rebuilds the archives `files` (path in the package, file) go into, under `out`; returns the paths
/// of the archives written, relative to `out`. Files of the same path are all used, in order: a later
/// one replaces an earlier one, or for converted forms is merged with it (unconvert.rs). Of a raw file
/// and converted edits of one entry, the later wins: edits after the raw file go on top of it, a raw
/// file after the edits replaces them.
pub fn pack_files(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path) -> Result<Vec<String>> {
    pack_files_with(ctx, game, files, out, false)
}

/// `pack_files`, new contents in stored chunks when `stored` (`Report::stored`).
pub fn pack_files_with(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path, stored: bool) -> Result<Vec<String>> {
    let written = commit(ctx, build(ctx, game, files, out, stored)?)?;
    for w in &written {
        let _ = std::fs::remove_file(aside(&out.join(w)));
    }
    Ok(written)
}

/// The most bytes of patches kept in memory until they are written into their archives.
const HELD: usize = 1 << 30;

/// The bytes free for this user on the drive of the folder `dir`, when the system tells.
#[cfg(windows)]
fn free_space(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: a string that ends in 0, and a place for the number; the other two may be null
    (unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } != 0).then_some(free)
}
#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

/// An archive or texture store written beside its place, `<dest>.partial`, and read back.
pub struct Built {
    /// its path in the package (and under the output folder)
    pub rel: String,
    tmp: PathBuf,
    dest: PathBuf,
    files: usize,
    /// `tmp` holds a patch of `dest` (`apply_patch`), not a whole file
    patch: bool,
    /// the patch itself, when it wasn't written to `tmp`: writing it twice took as long again
    held: Option<Vec<u8>>,
    /// for the base record (`base_file`): the mods folder's state folder, the game's archive, the entries changed
    base: Option<(PathBuf, PathBuf, Vec<String>)>,
}

/// Every archive and store `files` go into, written beside its place under `out` and read back; on any
/// error none of them is left, and nothing in `out` has changed (`commit` puts them in place).
pub fn build(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path, stored: bool) -> Result<Vec<Built>> {
    build_with(ctx, game, files, out, stored, None)
}

/// `build`, for the mods folder whose state folder is `state`: a top-level archive it built before is
/// patched in place when it can be (`patch_of`), which writes only what changed instead of the whole file.
/// With `--small` (`Ctx::small`) and a drive that can hold them, each is written as a small file instead: what is not in
/// the game's own (`vicerpf_core::thin`).
pub fn build_with(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path, stored: bool, state: Option<&Path>) -> Result<Vec<Built>> {
    let (plan, left) = plan(game, files);
    print_warnings(&Report { warnings: left, ..Report::default() });
    ensure!(!plan.is_empty(), NOTHING);
    let total = plan.len();
    let small = ctx.small && state.is_some() && !stored && thin::supported(out);
    let mut built: Vec<Built> = Vec::new();
    let r = (|| -> Result<()> {
        for (number, (_, (archive, rel, files))) in plan.into_iter().enumerate() {
            let kind = if is_store(&rel) { "texture store" } else { "archive" };
            eprintln!("building {kind} {}/{}: {rel}", number + 1, total);
            let dest = out.join(&rel);
            ensure!(dest.canonicalize().ok() != Some(archive.canonicalize()?), "{rel}: the output folder is the game's: rebuilt files go elsewhere (the mods folder's rpf)");
            std::fs::create_dir_all(dest.parent().unwrap())?;
            let mut r = Report { stored, ..Report::default() };
            let n = files.len();
            let tmp = PathBuf::from(format!("{}.partial", dest.display()));
            built.push(Built { rel: rel.clone(), tmp: tmp.clone(), dest: dest.clone(), files: n, patch: false, held: None, base: None });
            if is_store(&rel) {
                store(&archive, &rel, files, Some(&tmp), small, &mut r)?;
                eprintln!("built {kind} {}/{}: {rel}", number + 1, total);
                continue;
            }
            let a = Archive::open(&ctx.exe, &archive)?;
            let (n, changes, nested) = changes_of(ctx, &a, files, true, small, &mut r)?;
            print_warnings(&r);
            if !r.errors.is_empty() {
                bail!("{}", r.errors.join("\n"));
            }
            built.last_mut().unwrap().files = n;
            if small {
                let pieces = write::pieces(&ctx.exe, &a, changes.into_iter().map(|c| c.1).collect(), nested)?;
                let own = thin::write(&tmp, &archive, &pieces)?;
                open_unmapped(ctx, &tmp).context("reading back the archive written")?;
                eprintln!("built {kind} {}/{}: {rel}, {} MB beside the game's own", number + 1, total, own.div_ceil(1_000_000));
                continue;
            }
            let keys: Vec<String> = changes.iter().map(|(_, c)| entry_key(c.name, c.ty)).collect();
            if let Some(state) = state {
                built.last_mut().unwrap().base = Some((state.to_path_buf(), archive.clone(), keys));
                if dest.is_file() {
                    if let Some(p) = patch_of(ctx, &a, &archive, &dest, state, &rel, &changes).with_context(|| format!("{rel}: planning a patch"))? {
                        let tmp = PathBuf::from(format!("{}.patch.partial", dest.display()));
                        let mut staged = PATCH_MAGIC.to_vec();
                        for w in [p.at, p.room, p.toc.len() as u64] {
                            staged.extend_from_slice(&w.to_le_bytes());
                        }
                        staged.extend_from_slice(&p.toc);
                        staged.extend_from_slice(&p.data);
                        // several large ones wait on the disk for the others to be built
                        let held: usize = built.iter().filter_map(|b| b.held.as_ref()).map(Vec::len).sum();
                        let written = (p.data.len() as u64 + p.room) >> 20;
                        let b = built.last_mut().unwrap();
                        if held + staged.len() <= HELD {
                            b.held = Some(staged);
                        } else {
                            std::fs::write(&tmp, &staged).with_context(|| format!("writing {}", tmp.display()))?;
                        }
                        (b.tmp, b.patch) = (tmp, true);
                        eprintln!("built {kind} {}/{}: {rel} (a patch: {} MB written instead of the whole file)", number + 1, total, written);
                        continue;
                    }
                }
            }
            // only here is it known that the whole file is written: said now, not after minutes of it
            let need = std::fs::metadata(&archive)?.len() + (1 << 28);
            if let Some(free) = free_space(dest.parent().unwrap()).filter(|&f| f < need) {
                bail!("{rel} is written anew, which takes {} GB, and the drive of {} has {} GB free", need.div_ceil(1 << 30), out.display(), free >> 30);
            }
            let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?);
            let (_, changes): (Vec<_>, Vec<_>) = changes.into_iter().unzip();
            write::rebuild(&ctx.exe, &a, changes, &mut f)?;
            f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
            // as it is on disk: a map of an earlier file of this path would be read otherwise
            open_unmapped(ctx, &tmp).context("reading back the archive written")?;
            eprintln!("built {kind} {}/{}: {rel}", number + 1, total);
        }
        Ok(())
    })();
    if let Err(e) = r {
        for b in &built {
            let _ = std::fs::remove_file(&b.tmp);
            // and the folders made for it, when empty (`out` too)
            let mut d = b.tmp.parent();
            while let Some(dir) = d.filter(|d| d.starts_with(out) && std::fs::remove_dir(d).is_ok()) {
                d = dir.parent();
            }
        }
        return Err(e);
    }
    Ok(built)
}

/// Where `commit` keeps the file `p` it replaces or removes until the change is kept.
pub fn aside(p: &Path) -> PathBuf {
    PathBuf::from(format!("{}.old", p.display()))
}

/// Undoes `commit` for `dest`: the file kept aside goes back, and a file that was not there before (`had`
/// false) is removed.
pub fn put_back(dest: &Path, had: bool) -> std::io::Result<()> {
    if unpatch(dest)? {
        return Ok(());
    }
    let a = aside(dest);
    if a.is_file() {
        crate::mods::patiently(|| std::fs::rename(&a, dest))
    } else if !had && dest.is_file() {
        crate::mods::patiently(|| std::fs::remove_file(dest))
    } else {
        Ok(())
    }
}

/// Puts what `build` wrote in place, all or none (the mod loader never sees half an archive, nor half a
/// change): a file it replaces is moved aside first (`aside`), and when one cannot be put in place those
/// before it are put back. Returns their paths relative to the output folder; the files kept aside are
/// left for the caller to delete once the change is kept.
pub fn commit(ctx: &Ctx, built: Vec<Built>) -> Result<Vec<String>> {
    let mut written = Vec::new();
    let mut done: Vec<(&Path, bool)> = Vec::new();
    for b in &built {
        let had = b.dest.is_file();
        let r = if b.patch {
            apply_patch(&b.dest, &b.tmp, b.held.as_deref(), b.base.as_ref().map(|(state, ..)| base_file(state, &b.rel)).as_deref())
                .and_then(|_| open_unmapped(ctx, &b.dest).map(|_| ()).context("reading back the archive patched"))
                .and_then(|_| if b.held.is_some() { Ok(()) } else { Ok(std::fs::remove_file(&b.tmp)?) })
                .map_err(|e| std::io::Error::other(format!("{e:#}")))
        } else {
            (|| {
                if had {
                    crate::mods::patiently(|| std::fs::rename(&b.dest, aside(&b.dest)))?;
                }
                crate::mods::patiently(|| std::fs::rename(&b.tmp, &b.dest))
            })()
        };
        // what the next build patches from; a stale record (the file put back) is never used: its times differ
        if r.is_ok() {
            if let Some((state, game, keys)) = &b.base {
                let rec = serde_json::json!({ "game": stamp(game), "dest": stamp(&b.dest), "changed": keys });
                let p = base_file(state, &b.rel);
                let _ = std::fs::create_dir_all(p.parent().unwrap()).and_then(|_| std::fs::write(&p, rec.to_string()));
            }
        }
        if let Err(e) = r {
            // this one only when it was moved aside
            for (d, had) in done.iter().copied().chain([(b.dest.as_path(), true)]) {
                let _ = put_back(d, had);
            }
            for rest in &built {
                let _ = std::fs::remove_file(&rest.tmp);
            }
            return Err(e).with_context(|| format!("replacing {}", b.dest.display()));
        }
        done.push((&b.dest, had));
        if ctx.json {
            println!("{}", serde_json::json!({ (if is_store(&b.rel) { "store" } else { "archive" }): b.rel, "written": b.dest, "files": b.files }));
        } else {
            println!("{}: {} files -> {}", b.rel, b.files, b.dest.display());
        }
        written.push(b.rel.clone());
    }
    Ok(written)
}

/// `vicerpf mod check`: every problem `mod pack` would meet, without writing (and a missing loader in
/// `mods`, the mods folder it is for, when given). Fails when there are errors.
pub fn check(ctx: &Ctx, game: &Path, src: &Path, mods: Option<&Path>) -> Result<()> {
    let mut r = Report::default();
    let list = mod_files(src, &mut r.warnings)?;
    if list.is_empty() {
        bail!("{} holds no files", src.display());
    }
    if let Ok(m) = std::fs::read(src.join(crate::mods::MANIFEST)) {
        let m: serde_json::Value = serde_json::from_slice(&m).unwrap_or_default();
        let (want, have) = (m["build"].as_str().unwrap_or_default().to_string(), crate::mods::game_build(game)?);
        if want != have {
            r.warnings.push(format!("the manifest says game version {want:?}, the game is {have}"));
        }
    }
    if let Some(w) = mods.and_then(crate::mods::loader_missing) {
        r.warnings.push(w);
    }
    let n = list.len();
    let (p, left) = plan(game, list);
    r.warnings.extend(left);
    if p.is_empty() {
        r.errors.push(NOTHING.into());
    }
    let stored = r.stored;
    let told: Vec<Result<Report>> = p.into_par_iter().map(|(_, (archive, rel, files))| {
        let mut r = Report { stored, ..Report::default() };
        if is_store(&rel) {
            store(&archive, &rel, files, None, false, &mut r)?;
        } else {
            rebuild(ctx, &Archive::open(&ctx.exe, &archive)?, files, None, &mut r)?;
        }
        Ok(r)
    }).collect();
    for one in told {
        let one = one?;
        r.errors.extend(one.errors);
        r.warnings.extend(one.warnings);
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "files": n, "errors": r.errors, "warnings": r.warnings }));
    } else {
        print_warnings(&r);
        for e in &r.errors {
            eprintln!("error: {e}");
        }
        println!("{n} files: {} errors, {} warnings", r.errors.len(), r.warnings.len());
    }
    if !r.errors.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::texttable::{self, tests::table};
    use std::sync::atomic::AtomicUsize;
    use vicerpf_core::{exe::Exe, hash, names::Names, rpf::{COL_LOC, COL_LOC_RSC, COL_NAME}};

    pub(crate) fn ctx() -> Ctx {
        Ctx { exe: Exe::empty(), names: Names::default(), failed: AtomicUsize::new(0), json: false, small: false, plugins: Vec::new() }
    }

    /// `path` an archive holding `entries` (name, type, contents), as the writer makes one.
    pub(crate) fn archive(ctx: &Ctx, path: &Path, cols: &[(u64, u16)], entries: Vec<(&str, Option<u8>, Vec<u8>)>) {
        let start = path.with_extension("start");
        write::empty_archive(&start, cols);
        let changes = entries.into_iter().map(|(n, ty, bytes)| write::Change { virt: None, name: hash::name64(n), hash32: None, ty, bytes, raw: ty == Some(0) }).collect();
        write::rebuild(&ctx.exe, &Archive::open(&ctx.exe, &start).unwrap(), changes, &mut std::fs::File::create(path).unwrap()).unwrap();
    }

    /// The errors `rebuild` finds in `bytes` given as the whole file for `entry` of `a`.
    fn raw_errors(ctx: &Ctx, a: &Archive, entry: &str, bytes: &[u8], dir: &Path) -> Vec<String> {
        let file = dir.join("given");
        std::fs::write(&file, bytes).unwrap();
        let mut r = Report::default();
        rebuild(ctx, a, vec![(vec![entry.to_string()], file)], None, &mut r).unwrap();
        r.errors
    }

    /// A file for a nested archive must be an archive whose table of contents holds, as `verify`
    /// checks it: a cut-off one is refused, the archive as it was is not.
    #[test]
    fn a_cut_off_archive_for_a_nested_one_is_refused() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-cut-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cols = [(COL_LOC, 24), (COL_NAME, 8)];
        archive(&ctx, &dir.join("inner.rpf"), &cols, vec![("hello.txt", None, vec![7; 0x3000])]);
        let inner = std::fs::read(dir.join("inner.rpf")).unwrap();
        archive(&ctx, &dir.join("outer.rpf"), &cols, vec![("inner.rpf", Some(0), inner.clone())]);
        let a = Archive::open(&ctx.exe, &dir.join("outer.rpf")).unwrap();
        assert_eq!(raw_errors(&ctx, &a, "inner.rpf", &inner, &dir), Vec::<String>::new());
        let cut = raw_errors(&ctx, &a, "inner.rpf", &inner[..inner.len() - 16], &dir);
        assert!(cut.len() == 1 && cut[0].starts_with("outer.rpf/inner.rpf: ") && cut[0].contains("past the archive"), "{cut:?}");
        let toc = raw_errors(&ctx, &a, "inner.rpf", &inner[..0x40], &dir);
        assert!(toc.len() == 1 && toc[0].contains("reading the TOC"), "{toc:?}");
        // cut through several entries: one line says so, not one per entry
        archive(&ctx, &dir.join("inner3.rpf"), &cols, (0..3).map(|i| (["a", "b", "c"][i], None, vec![i as u8; 0x3000])).collect());
        let inner3 = std::fs::read(dir.join("inner3.rpf")).unwrap();
        archive(&ctx, &dir.join("outer3.rpf"), &cols, vec![("inner.rpf", Some(0), inner3.clone())]);
        let a3 = Archive::open(&ctx.exe, &dir.join("outer3.rpf")).unwrap();
        let cut = raw_errors(&ctx, &a3, "inner.rpf", &inner3[..inner3.len() - 0x5000], &dir);
        assert!(cut.len() == 1 && cut[0].contains("the file is cut short: 2 of its entries end past its end"), "{cut:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A link in a mod folder is not followed: the files of the folder it names are not the mod's.
    #[cfg(unix)]
    #[test]
    fn a_link_in_a_mod_folder_is_not_followed() {
        let dir = std::env::temp_dir().join(format!("vicerpf-link-{}", std::process::id()));
        let (src, outside) = (dir.join("src"), dir.join("outside"));
        std::fs::create_dir_all(src.join("common.rpf")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(src.join("common.rpf/a.txt"), b"a").unwrap();
        std::fs::write(outside.join("secret.txt"), b"s").unwrap();
        std::os::unix::fs::symlink(&outside, src.join("common.rpf/linked")).unwrap();
        std::os::unix::fs::symlink(outside.join("secret.txt"), src.join("common.rpf/b.txt")).unwrap();
        assert_eq!(files(&src).unwrap().into_iter().map(|f| f.0).collect::<Vec<_>>(), ["common.rpf/a.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A file at the top of the mod folder (readme.txt) is left out with a warning, not a failure; a file
    /// the manifest does not list is left out with a warning too; a converted form of another kind than
    /// the entry's (a .png for a text table) is refused, naming the form the entry takes.
    #[test]
    fn loose_files_are_left_out_and_wrong_forms_named() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-loose-{}", std::process::id()));
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        archive(&ctx, &game.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("lang", None, table())]);
        let src = dir.join("src");
        std::fs::create_dir_all(src.join("x.rpf")).unwrap();
        std::fs::write(src.join("readme.txt"), b"hi").unwrap();
        std::fs::write(src.join("x.rpf").join("lang.json"), br#"{"0x7C407083": "Edit"}"#).unwrap();
        let (p, left) = plan(&game, files(&src).unwrap());
        assert_eq!(p.keys().collect::<Vec<_>>(), ["x.rpf"]);
        assert!(left.len() == 1 && left[0].contains("readme.txt") && left[0].contains("left out"), "{left:?}");
        pack(&ctx, &game, &src, &dir.join("out")).unwrap();
        // the manifest's list is the mod's
        std::fs::write(src.join(crate::mods::MANIFEST), br#"{"name": "m", "files": ["x.rpf/lang.json"]}"#).unwrap();
        let mut w = Vec::new();
        assert_eq!(mod_files(&src, &mut w).unwrap().len(), 1);
        assert!(w.len() == 1 && w[0].contains("readme.txt") && w[0].contains("not in the files of"), "{w:?}");
        // a .png for a text table
        let png = dir.join("lang.png");
        std::fs::write(&png, b"\x89PNG").unwrap();
        let a = Archive::open(&ctx.exe, &game.join("x.rpf")).unwrap();
        let mut r = Report::default();
        rebuild(&ctx, &a, vec![(vec!["lang.png".into()], png)], None, &mut r).unwrap();
        let lang = format!("{:016x}", vicerpf_core::hash::name64("lang"));
        assert!(r.errors.len() == 1 && r.errors[0].ends_with(&format!("{lang} takes {lang}.json")), "{:?}", r.errors);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A raw replacement is checked as what the entry is: a PSO resource that is not a text table is
    /// "a PSO resource" whose data must read, not "a text table" of no texts, and a text table given
    /// for it is another kind.
    #[test]
    fn a_pso_resource_is_checked_as_one() {
        let pf = Exe::empty().platform;
        let (d, virt) = crate::pso::resource::tests::resource(&[(0xB2, 4, &[(0x61, 0, 21, 0, 0)])], (0xE1, &[]), &[(0xB2, 7u32.to_le_bytes().to_vec())], 1);
        assert_eq!((kind(&d), kind(&table())), (Some("a PSO resource"), Some("a text table")));
        let c = contents(pf, &d, "x.zmt", virt, false).unwrap();
        assert_eq!((c.0, c.1, c.2.unwrap()), ("a PSO resource", "documents", 1));
        assert_eq!((taken(pf, &d, "x.zmt", virt), taken(pf, &table(), "t", 0)), ("x.zmt.xml".to_string(), "t.json".to_string()));
        let mut bad = d.clone();
        bad[0x40..].fill(0xFF);
        assert_eq!(kind(&bad), Some("a PSO resource"));
        assert!(contents(pf, &bad, "x.zmt", virt, false).unwrap().2.is_err());
        // what verify --deep says of an entry: nothing when it reads, why when it does not
        assert_eq!((unreadable(pf, &d, "x.zmt", virt), unreadable(pf, &table(), "t", 0), unreadable(pf, b"text", "x.txt", 0)), (None, None, None));
        // a list over the line between the whole 64 KiB parts and the rest, as the first versions wrote them: refused when it
        // is in an archive, put right when a mod's file says where its virtual block ends
        let one: &[_] = &[(0x61, 0, 21, 0, 0)];
        let lists = [(0xB2, [7u32.to_le_bytes(); 8].concat()), (0xB2, 7u32.to_le_bytes().to_vec())];
        let (g, gv) = crate::pso::resource::tests::resource(&[(0xB2, 4, one)], (0xE1, &[]), &lists, 2);
        assert_eq!(unreadable(pf, &g, "x.zmt", gv), None);
        let mut long = g[..gv as usize].to_vec();
        long.resize(0x1_0100, 0);
        let table = u64::from_le_bytes(long[0x38..0x40].try_into().unwrap()) as usize - 0x5000_0000;
        let from = u64::from_le_bytes(long[table + 8..table + 16].try_into().unwrap()) as usize - 0x5000_0000;
        long.copy_within(from..from + 32, 0xFFF0);
        long[table + 8..table + 16].copy_from_slice(&0x5000_FFF0u64.to_le_bytes());
        long.extend_from_slice(&g[gv as usize..]);
        assert!(unreadable(pf, &long, "x.zmt", 0x1_0100).is_some_and(|p| p.contains("region 1 lies across two pieces")));
        let (better, v) = settled((long.clone(), Some(0x1_0100)), None).unwrap();
        assert_eq!((v, better.len()), (Some(0x2_0000), long.len() + 0xFF00));
        assert_eq!(unreadable(pf, &better, "x.zmt", 0x2_0000), None);
        // one as the game has it stays, and so does one that says nothing; any that is longer than the game's is padded
        assert_eq!(settled((g.clone(), Some(gv)), Some(gv)).unwrap(), (g.clone(), Some(gv)));
        assert_eq!(settled((g.clone(), None), Some(gv)).unwrap(), (g.clone(), None));
        assert_eq!(settled((vec![1; 48], Some(32)), Some(16)).unwrap().1, Some(0x1_0000));
        // a new car's model, longer than its donor's: the tag that names the donor stays at the end
        let mut new = vec![1; 48];
        new.extend(write::LIKE_TAG);
        new.extend(7u64.to_le_bytes());
        assert_eq!(like_of(&new), Some(7));
        let (new, v) = settled((new, Some(32)), Some(16)).unwrap();
        assert_eq!((v, new.len(), like_of(&new)), (Some(0x1_0000), 0x1_0000 + 32, Some(7)));
        assert_eq!(like_of(&[0; 8]), None);
        assert!(unreadable(pf, &bad, "x.zmt", virt).is_some_and(|p| p.starts_with("a PSO resource that does not read: ")));
        assert!(unreadable(pf, b"ADAT\x01\x00\x00\xFF", "x.awc", 0).is_some_and(|p| p.starts_with("an AWC file that does not read: ")));
    }

    /// A whole file for an entry that `convert` reads must read as the same format: a text table's
    /// header with garbage or zeros behind it is refused, the table itself is not.
    #[test]
    fn a_whole_file_must_read_as_the_entrys_format() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-garbage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        archive(&ctx, &dir.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("lang", None, table())]);
        let a = Archive::open(&ctx.exe, &dir.join("x.rpf")).unwrap();
        assert_eq!(raw_errors(&ctx, &a, "lang", &table(), &dir), Vec::<String>::new());
        for fill in [0xFF, 0] {
            let mut bad = table();
            bad[0x60..].fill(fill);
            let errors = raw_errors(&ctx, &a, "lang", &bad, &dir);
            assert!(errors.len() == 1 && errors[0].contains("the entry is a text table (texts: 1); the file does not read as one"), "{errors:?}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A raw file and converted edits of one entry follow the mod order: edits after the raw file go on
    /// top of it, a raw file after the edits replaces them.
    #[test]
    fn a_raw_file_and_edits_of_one_entry_follow_the_mod_order() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-order-{}", std::process::id()));
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        archive(&ctx, &game.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("lang", None, table())]);
        let mut raw = table();
        raw[0xF0] = 0xAA; // a byte of the raw file that the game's table does not have
        let (raw_f, edit_f) = (dir.join("lang"), dir.join("lang.json"));
        std::fs::write(&raw_f, &raw).unwrap();
        std::fs::write(&edit_f, br#"{"0x7C407083": "Edit"}"#).unwrap();
        let packed = |files: Vec<(String, PathBuf)>, name: &str| {
            let out = dir.join(name);
            pack_files(&ctx, &game, files, &out).unwrap();
            let a = Archive::open(&ctx.exe, &out.join("x.rpf")).unwrap();
            a.read(&ctx.exe, &a.entries[0]).unwrap()
        };
        let (r, e) = (("x.rpf/lang".to_string(), raw_f), ("x.rpf/lang.json".to_string(), edit_f));
        let text = |d: &[u8]| texttable::entries(d).unwrap().unwrap()[0].1.clone();
        let on_top = packed(vec![r.clone(), e.clone()], "a");
        assert_eq!((on_top[0xF0], text(&on_top)), (0xAA, "Edit".to_string()));
        let replaced = packed(vec![e, r], "b");
        assert_eq!((replaced, text(&raw)), (raw, "Cash".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A whole file for an archive and files inside that archive cannot be put together: the second would
    /// silently replace the first.
    #[test]
    fn a_whole_archive_and_files_inside_it_are_refused() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-rawnest-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (inner, file) = (dir.join("inner.rpf"), dir.join("hello.txt"));
        write::empty_archive(&inner, &[(COL_LOC, 24), (COL_NAME, 8)]);
        std::fs::write(&file, b"hi").unwrap();
        let bytes = std::fs::read(&inner).unwrap();
        archive(&ctx, &dir.join("outer.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("inner.rpf", Some(0), bytes)]);
        let a = Archive::open(&ctx.exe, &dir.join("outer.rpf")).unwrap();
        let files = vec![(vec!["inner.rpf".to_string()], inner), (vec!["inner.rpf".to_string(), "hello.txt".to_string()], file)];
        let mut r = Report::default();
        rebuild(&ctx, &a, files, None, &mut r).unwrap();
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert!(r.errors[0].starts_with("outer.rpf/inner.rpf: a whole file for an archive"), "{:?}", r.errors);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `check` reports what the writer refuses, in a nested archive too, against the file that causes it.
    #[test]
    fn check_reports_what_the_writer_refuses_in_nested_archives() {
        let mut ctx = ctx();
        ctx.names.add("inner.rpf");
        let dir = std::env::temp_dir().join(format!("vicerpf-nested-{}", std::process::id()));
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        // an archive with only resource locations takes no added file
        write::empty_archive(&dir.join("inner.rpf"), &[(COL_NAME, 8), (COL_LOC_RSC, 20)]);
        let inner = std::fs::read(dir.join("inner.rpf")).unwrap();
        archive(&ctx, &game.join("outer.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("inner.rpf", Some(0), inner)]);
        let file = dir.join("hello.txt");
        std::fs::write(&file, b"hi").unwrap();
        let a = Archive::open(&ctx.exe, &game.join("outer.rpf")).unwrap();
        let files = vec![(vec!["inner.rpf".to_string(), "hello.txt".to_string()], file.clone())];
        let mut r = Report::default();
        rebuild(&ctx, &a, files, None, &mut r).unwrap();
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert!(r.errors[0].starts_with("outer.rpf/inner.rpf/hello.txt: ") && r.errors[0].contains("only resource locations"), "{:?}", r.errors);
        // and pack refuses it the same way
        let err = pack_files(&ctx, &game, vec![("outer.rpf/inner.rpf/hello.txt".into(), file.clone())], &dir.join("out")).unwrap_err();
        assert!(format!("{err:#}").contains("only resource locations"), "{err:#}");
        // an archive the writer refuses whatever the change is is named itself, once
        write::empty_archive(&dir.join("noname.rpf"), &[(COL_LOC, 24)]);
        let a = Archive::open(&ctx.exe, &dir.join("noname.rpf")).unwrap();
        let files = vec![(vec!["a".to_string()], file.clone()), (vec!["b".to_string()], file)];
        let mut r = Report::default();
        rebuild(&ctx, &a, files, None, &mut r).unwrap();
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert!(r.errors[0].starts_with("noname.rpf: ") && r.errors[0].contains("no name column"), "{:?}", r.errors);
        let _ = std::fs::remove_dir_all(dir);
    }
}
