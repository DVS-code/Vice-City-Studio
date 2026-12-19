//! The engine's reader on what the scans found: each archive opened once.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use anyhow::Result;
use openvi_engine::read::{Source, Stream};
use openvi_engine::resource::Resource;
use sixng_core::scan::Entry;

/// The archive at `path`, opened once and shared. Opened anew when its file has changed.
pub(crate) fn open(path: &Path) -> Result<Arc<Source>> {
    type Stamp = (u64, Option<std::time::SystemTime>);
    type Open = HashMap<PathBuf, (Stamp, Arc<Source>)>;
    static OPEN: OnceLock<Mutex<Open>> = OnceLock::new();
    let metadata = std::fs::metadata(path)?;
    let stamp = (metadata.len(), metadata.modified().ok());
    let mut open = OPEN
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((known, source)) = open.get(path)
        && *known == stamp
    {
        return Ok(Arc::clone(source));
    }
    let source = Arc::new(Source::open(path)?);
    open.insert(path.to_path_buf(), (stamp, Arc::clone(&source)));
    Ok(source)
}

pub(crate) fn streams(entry: &Entry) -> Vec<Stream> {
    entry.streams.iter().map(|stream| Stream::from(*stream)).collect()
}

/// The system page of a resource.
pub(crate) fn system(source: &Source, entry: &Entry) -> Result<Resource> {
    Resource::system(source, &streams(entry))
}

/// A metadata resource, with the blocks of its graphics pages.
pub(crate) fn meta(source: &Source, entry: &Entry) -> Result<Resource> {
    Resource::meta(source, &streams(entry))
}
