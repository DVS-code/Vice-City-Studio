//! Raw bytes for the hex view: of a file of the game folder, of a resource once inflated, of a stored video.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use anyhow::{Context, Result, ensure};
use openvi_formats::{movies, resource_bytes};
use tauri::AppHandle;
use tauri::ipc::Response;

use crate::fs::locate;
use crate::job::{self, Job};

/// Most bytes one read answers with.
const READ_LIMIT: u64 = 1 << 20;

/// Bytes a search reads at a time.
const SEARCH_WINDOW: usize = 4 << 20;

/// Where bytes come from.
#[derive(Debug, Clone)]
enum Source {
    /// `size` bytes of a file, from `start`.
    File { path: PathBuf, start: u64, size: u64 },
    /// A resource, inflated.
    Memory(Arc<Vec<u8>>),
}

impl Source {
    fn size(&self) -> u64 {
        match self {
            Self::File { size, .. } => *size,
            Self::Memory(bytes) => bytes.len() as u64,
        }
    }

    /// At most `length` bytes from `offset` (fewer at the end).
    fn read(&self, offset: u64, length: u64) -> Result<Vec<u8>> {
        let length = length.min(self.size().saturating_sub(offset));
        match self {
            Self::File { path, start, .. } => {
                let mut file = File::open(path)?;
                file.seek(SeekFrom::Start(start + offset))?;
                let mut bytes = Vec::with_capacity(usize::try_from(length)?);
                file.take(length).read_to_end(&mut bytes)?;
                Ok(bytes)
            }
            Self::Memory(bytes) => {
                let from = usize::try_from(offset)?.min(bytes.len());
                Ok(bytes[from..from + usize::try_from(length)?].to_vec())
            }
        }
    }

    /// Where `needle` next stands, from `from`.
    fn find(&self, needle: &[u8], from: u64) -> Result<Option<u64>> {
        ensure!(!needle.is_empty(), "nothing to look for");
        let finder = memchr::memmem::Finder::new(needle);
        let overlap = needle.len() - 1;
        let mut at = from;
        while at + needle.len() as u64 <= self.size() {
            let window = self.read(at, (SEARCH_WINDOW + overlap) as u64)?;
            if let Some(found) = finder.find(&window) {
                return Ok(Some(at + found as u64));
            }
            at += SEARCH_WINDOW as u64;
        }
        Ok(None)
    }
}

/// The last resource inflated: scrolling through it does not inflate it again for each read.
static LAST: Mutex<Option<(String, Arc<Vec<u8>>)>> = Mutex::new(None);

fn source(root: &Path, cache: &Path, path: &str) -> Result<Source> {
    if !path.contains('#') {
        let located = locate(root, Path::new(path))?;
        ensure!(located.path.is_file(), "{} is not a file", located.path.display());
        let size = std::fs::metadata(&located.path)?.len();
        return Ok(Source::File {
            path: located.path,
            start: 0,
            size,
        });
    }
    let target = job::resource(root, path)?;
    if movies::holds_movies(&target.id)
        && let Some(movie) = movies::movies(&target.archive, &target.id, cache, |_, _| {})?
            .into_iter()
            .find(|movie| movie.offset == target.offset)
    {
        return Ok(Source::File {
            path: target.archive,
            start: movie.offset,
            size: movie.size,
        });
    }
    let key = format!("{}#{:x}", target.archive.display(), target.offset);
    if let Some((known, bytes)) = LAST.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
        && *known == key
    {
        return Ok(Source::Memory(Arc::clone(bytes)));
    }
    let bytes = Arc::new(resource_bytes(&target.archive, &target.id, cache, target.offset)?);
    *LAST.lock().unwrap_or_else(PoisonError::into_inner) = Some((key, Arc::clone(&bytes)));
    Ok(Source::Memory(bytes))
}

fn source_of(job: &Job, path: &str) -> Result<Source> {
    source(&job.root, &job.cache(), path).with_context(|| format!("cannot read {path}"))
}

/// How many bytes the file or resource at `path` holds.
#[tauri::command]
pub async fn bytes_size(app: AppHandle, root: PathBuf, path: String) -> Result<u64, String> {
    job::run(app, root, move |job| Ok(source_of(job, &path)?.size())).await
}

/// `length` bytes (at most 1 MiB) from `offset` of the file or resource at `path`.
#[tauri::command]
pub async fn bytes_read(
    app: AppHandle,
    root: PathBuf,
    path: String,
    offset: u64,
    length: u64,
) -> Result<Response, String> {
    job::run(app, root, move |job| {
        source_of(job, &path)?.read(offset, length.min(READ_LIMIT))
    })
    .await
    .map(Response::new)
}

/// Where `needle` next stands in the file or resource at `path`, from `from`.
#[tauri::command]
pub async fn bytes_find(
    app: AppHandle,
    root: PathBuf,
    path: String,
    needle: Vec<u8>,
    from: u64,
) -> Result<Option<u64>, String> {
    job::run(app, root, move |job| source_of(job, &path)?.find(&needle, from)).await
}

#[cfg(test)]
mod tests {
    use openvi_formats::{fixtures, scan_archive};

    use super::*;

    #[test]
    fn reads_and_searches_files_and_resources() {
        let root = std::env::temp_dir().join(format!("openvi-bytes-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let root = dunce::canonicalize(root).unwrap();
        let (bytes, offsets) = fixtures::archive();
        std::fs::write(root.join("common.rpf"), &bytes).unwrap();
        let cache = root.join(".cache");
        scan_archive(&root.join("common.rpf"), "common.rpf", &cache, |_, _, _| {}).unwrap();

        let file = root.join("common.rpf").display().to_string();
        let whole = source(&root, &cache, &file).unwrap();
        let xml = source(&root, &cache, &format!("{file}#{:x}", offsets[2])).unwrap();
        let head = xml.read(0, 5).unwrap();
        let found = xml.find(b"vehicles", 0).unwrap();
        let again = xml.find(b"nothing like it", 0).unwrap();
        let outside = source(&root.join(".cache"), &cache, &file).is_err();
        let past = whole.read(whole.size() - 2, 10).unwrap();
        std::fs::remove_dir_all(&root).unwrap();

        assert_eq!(whole.size(), bytes.len() as u64);
        assert_eq!(head, b"<?xml");
        assert!(found.is_some() && again.is_none() && outside);
        assert_eq!(past, bytes[bytes.len() - 2..]);
    }

    #[test]
    fn finds_what_straddles_two_windows() {
        let mut bytes = vec![0u8; SEARCH_WINDOW + 10];
        bytes[SEARCH_WINDOW - 2..SEARCH_WINDOW + 2].copy_from_slice(b"seam");
        let source = Source::Memory(Arc::new(bytes));
        assert_eq!(source.find(b"seam", 0).unwrap(), Some(SEARCH_WINDOW as u64 - 2));
        assert!(source.find(b"", 0).is_err());
    }
}
