//! The archives' real tables of contents, through vicerpf-core (MIT, Copyright (c) 2026 Ethan Aldrich).
//!
//! OpenVI finds resources by carving the zlib streams out of an archive (about 95% of its bytes); the TOC, which
//! vicerpf-core decrypts with the keys of the user's own executable, gives every entry exactly: where it is, its
//! stored and decoded size, its type, cipher and chunks, and nested archives. Entry names come from the name list
//! (`Build name list`, vicerpf's `names.txt`): the archives hold only 64-bit hashes of them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use serde::Serialize;
use vicerpf_core::exe::Exe;
use vicerpf_core::names::Names;
use vicerpf_core::rpf::{Archive, Entry};

/// The executable and name list an archive is read with.
pub struct Reader {
    exe: Exe,
    names: Names,
    /// the archives `locate` has opened, nested ones by their path below the file; read again once the file changes
    kept: Mutex<HashMap<(PathBuf, String), Kept>>,
}

type Kept = (Option<(u64, SystemTime)>, Arc<Opened>);

/// An archive and where its entries are by name: as shown and without the extension, the first of a name.
struct Opened {
    archive: Archive,
    by_name: HashMap<String, usize>,
}

impl Opened {
    fn new(reader: &Reader, archive: Archive) -> Self {
        let mut by_name = HashMap::with_capacity(2 * archive.entries.len());
        for (i, e) in archive.entries.iter().enumerate() {
            by_name.entry(reader.shown(e).to_ascii_lowercase()).or_insert(i);
            by_name.entry(reader.names.get(e.name).map_or_else(|| format!("{:016x}", e.name), str::to_string)).or_insert(i);
        }
        Self { archive, by_name }
    }
}

impl Reader {
    /// `names`: a name list file; None for vicerpf's default (`VICERPF_NAMES`, else its data folder's `names.txt`).
    pub fn new(game: &Path, names: Option<PathBuf>) -> Result<Self> {
        let exe_path = game.join("game_scarlett_master.exe");
        let exe = Exe::load(&exe_path).with_context(|| format!("reading the keys from {}", exe_path.display()))?;
        let names = Names::load(names.or_else(Names::default_path))?;
        Ok(Self { exe, names, kept: Mutex::default() })
    }

    /// The archive at `inner` below the file at `path`, opened with `open` the first time.
    fn keep(&self, path: &Path, inner: &str, open: impl FnOnce() -> Result<Archive>) -> Result<Arc<Opened>> {
        let now = std::fs::metadata(path).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
        let key = (path.to_path_buf(), inner.to_string());
        if let Some((_, a)) = self.kept.lock().unwrap().get(&key).filter(|k| k.0 == now) {
            return Ok(a.clone());
        }
        // not under the lock: two that ask at once may both read it, and nobody waits
        let a = Arc::new(Opened::new(self, open()?));
        self.kept.lock().unwrap().insert(key, (now, a.clone()));
        Ok(a)
    }

    pub fn open(&self, path: &Path) -> Result<Archive> {
        Archive::open(&self.exe, path)
    }

    /// The archive that the entry `e` of `archive` is.
    pub fn nested(&self, archive: &Archive, e: &Entry) -> Result<Archive> {
        archive.nested(&self.exe, e, &self.shown(e))
    }

    pub fn read(&self, archive: &Archive, e: &Entry) -> Result<Vec<u8>> {
        archive.read(&self.exe, e)
    }

    /// An entry's name without its extension, when the name list has it.
    pub fn name(&self, e: &Entry) -> Option<&str> {
        self.names.get(e.name)
    }

    pub fn ext(&self, e: &Entry) -> Option<&str> {
        e.ty.and_then(|t| self.exe.ext(t))
    }

    /// How vicerpf shows an entry: its name, else its hash as 16 hex digits, plus its type's extension.
    pub fn shown(&self, e: &Entry) -> String {
        let base = self.names.get(e.name).map_or_else(|| format!("{:016x}", e.name), str::to_string);
        match e.ty.and_then(|t| self.exe.ext(t)) {
            Some(ext) => format!("{base}.{ext}"),
            None => base,
        }
    }
}

/// One entry of a table of contents.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TocEntry {
    /// `<archive id>/<name>`, nested archives as folders: `data.rpf/data/lang/american_final.rpf/global.zldbmt`.
    pub path: String,
    pub named: bool,
    pub hash: String,
    pub joaat: Option<String>,
    #[serde(rename = "type")]
    pub ext: Option<String>,
    /// Where its stored bytes start in the archive file on disk.
    pub offset: u64,
    pub stored: u64,
    pub size: u64,
    /// Resources: bytes of the virtual block (the physical block, pixels or vertices, follows it).
    pub virtual_size: u64,
    pub encrypted: bool,
    /// Its chunks' codecs (0 stored, 3 zlib, others BCPack-style); empty when stored whole.
    pub codecs: Vec<u8>,
    pub nested_archive: bool,
    /// Where OpenVI's carving found its first zlib stream (the offset the other commands take), when it did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_offset: Option<u64>,
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct TocSummary {
    pub entries: usize,
    pub named: usize,
    pub nested_archives: usize,
    pub encrypted: usize,
    /// With `--match-scan`: carved resources that match a TOC entry, carved ones that match none, and TOC
    /// entries with a zlib stream that the carving missed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_matched: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_unmatched: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_missed: Option<usize>,
}

/// Where the first zlib stream of `e` lies in the file: past the zero bytes some entries carry ahead of their
/// chunks. None when it has no plain zlib stream to carve (encrypted, stored, or other codecs).
fn first_stream(archive: &Archive, e: &Entry) -> Option<u64> {
    if e.cipher.is_some() {
        return None;
    }
    let first = e.chunks.first()?;
    if first.codec != 3 {
        return None;
    }
    let chunked: u64 = e.chunks.iter().map(|c| u64::from(c.stored + c.pad)).sum();
    Some(archive.base + e.offset + e.stored.checked_sub(chunked)?)
}

/// (name hash, offset in OpenVI's scan) of every entry of the archive at `path`, a file in the game folder: for SixNG's `hairlink::CONTENTS`.
pub fn hashes(path: &Path) -> Result<Vec<(u64, u64)>> {
    let game = path.parent().context("the archive has no folder")?;
    let reader = Reader { exe: Exe::load(&game.join("game_scarlett_master.exe"))?, names: Names::default(), kept: Mutex::default() };
    Ok(list(&reader, path, "")?.into_iter().filter_map(|(e, at)| Some((u64::from_str_radix(&e.hash, 16).ok()?, at?))).collect())
}

/// Every entry of the archive at `path` (`id` relative to the game folder), nested archives included.
pub fn list(reader: &Reader, path: &Path, id: &str) -> Result<Vec<(TocEntry, Option<u64>)>> {
    let archive = Archive::open(&reader.exe, path)?;
    let mut out = Vec::new();
    walk(reader, &archive, id, &mut out)?;
    Ok(out)
}

fn walk(reader: &Reader, archive: &Archive, prefix: &str, out: &mut Vec<(TocEntry, Option<u64>)>) -> Result<()> {
    for e in &archive.entries {
        let shown = reader.shown(e);
        let path = format!("{prefix}/{shown}");
        let nested = e.ty == Some(0) && archive.is_archive(e);
        out.push((
            TocEntry {
                path: path.clone(),
                named: reader.names.get(e.name).is_some(),
                hash: format!("{:016x}", e.name),
                joaat: e.hash32.map(|h| format!("{h:08x}")),
                ext: e.ty.and_then(|t| reader.exe.ext(t)).map(str::to_string),
                offset: archive.base + e.offset,
                stored: e.stored,
                size: e.size,
                virtual_size: e.virt,
                encrypted: e.cipher.is_some(),
                codecs: e.chunks.iter().map(|c| c.codec).collect(),
                nested_archive: nested,
                scan_offset: None,
            },
            first_stream(archive, e),
        ));
        if nested {
            let inner = archive.nested(&reader.exe, e, &shown)?;
            walk(reader, &inner, &path, out)?;
        }
    }
    Ok(())
}

/// Fills in `scan_offset` from OpenVI's carved offsets, and counts what matched.
pub fn match_scan(rows: &mut [(TocEntry, Option<u64>)], carved: &[u64], summary: &mut TocSummary) {
    let by_offset: HashMap<u64, usize> = rows.iter().enumerate().filter_map(|(i, (_, s))| s.map(|s| (s, i))).collect();
    let mut matched = 0;
    for offset in carved {
        if let Some(&i) = by_offset.get(offset) {
            rows[i].0.scan_offset = Some(*offset);
            matched += 1;
        }
    }
    summary.scan_matched = Some(matched);
    summary.scan_unmatched = Some(carved.len() - matched);
    summary.scan_missed = Some(rows.iter().filter(|(t, s)| s.is_some() && t.scan_offset.is_none()).count());
}

pub fn summarize(rows: &[(TocEntry, Option<u64>)]) -> TocSummary {
    TocSummary {
        entries: rows.len(),
        named: rows.iter().filter(|(t, _)| t.named).count(),
        nested_archives: rows.iter().filter(|(t, _)| t.nested_archive).count(),
        encrypted: rows.iter().filter(|(t, _)| t.encrypted).count(),
        ..TocSummary::default()
    }
}

/// The archive holding the entry at `inner` (its path below the archive, nested archives as folders; each part a
/// shown name, a name without its extension, or 16 hex digits), and the entry.
fn locate(reader: &Reader, path: &Path, inner: &str) -> Result<(Arc<Opened>, Entry)> {
    let mut a = reader.keep(path, "", || Archive::open(&reader.exe, path))?;
    let parts: Vec<&str> = inner.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    // A name can hold slashes (data/lang/american_final.rpf): take the longest run of parts that names an entry.
    let mut at = 0;
    while at < parts.len() {
        let mut found = None;
        for end in (at + 1..=parts.len()).rev() {
            let want = parts[at..end].join("/").to_ascii_lowercase();
            if let Some(&i) = a.by_name.get(&want) {
                found = Some((a.archive.entries[i].clone(), end));
                break;
            }
        }
        let Some((e, end)) = found else { bail!("no entry {} in {}", parts[at..].join("/"), a.archive.label) };
        if end == parts.len() {
            return Ok((a, e));
        }
        a = reader.keep(path, &parts[..end].join("/").to_ascii_lowercase(), || a.archive.nested(&reader.exe, &e, &reader.shown(&e)))?;
        at = end;
    }
    bail!("{inner} names an archive, not an entry in it")
}

/// The entries of the archive at `inner` (an archive nested in the one at `path`), as vicerpf shows them.
pub fn entries_in(reader: &Reader, path: &Path, inner: &str) -> Result<Vec<String>> {
    let (parent, e) = locate(reader, path, inner)?;
    let archive = reader.nested(&parent.archive, &e)?;
    Ok(archive.entries.iter().map(|e| reader.shown(e)).collect())
}

/// Is there an entry at this path (`levels.rpf/levels/...`)?
pub fn has(reader: &Reader, game: &Path, entry: &str) -> bool {
    entry.split_once('/').is_some_and(|(id, inner)| locate(reader, &game.join(id), inner).is_ok())
}

/// The decoded bytes of the entry at `inner` (see `locate`).
pub fn read(reader: &Reader, path: &Path, inner: &str) -> Result<Vec<u8>> {
    let (a, e) = locate(reader, path, inner)?;
    a.archive.read(&reader.exe, &e)
}

/// The decoded bytes of the entry at `inner` and the size of its virtual block.
pub fn read_resource(reader: &Reader, path: &Path, inner: &str) -> Result<(Vec<u8>, usize)> {
    let (a, e) = locate(reader, path, inner)?;
    Ok((a.archive.read(&reader.exe, &e)?, e.virt as usize))
}

/// The offset OpenVI's commands know the entry at `inner` by: where its first zlib stream starts in the file.
pub fn stream_offset(reader: &Reader, path: &Path, inner: &str) -> Result<u64> {
    let (a, e) = locate(reader, path, inner)?;
    first_stream(&a.archive, &e).with_context(|| format!("{inner} has no plain zlib stream (encrypted, stored or another codec): OpenVI cannot read it; use toc-read"))
}
