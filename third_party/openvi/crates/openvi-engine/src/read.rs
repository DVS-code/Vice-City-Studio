//! Reading an archive: one open file for every thread, and for each stream exactly its own bytes.

use std::fs::File;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use flate2::{Decompress, FlushDecompress, Status};

/// A zlib stream of an archive: its offset, its bytes there, and how many it inflates to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    pub offset: u64,
    pub packed: u64,
    pub size: u64,
}

impl From<[u64; 3]> for Stream {
    fn from([offset, packed, size]: [u64; 3]) -> Self {
        Self { offset, packed, size }
    }
}

/// Largest stream read: what is larger is not a page of a resource.
const LARGEST: u64 = 1 << 30;

/// An archive open for reading, from any number of threads.
pub struct Source {
    path: PathBuf,
    file: File,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        Ok(Self {
            path: path.to_path_buf(),
            file,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads at `offset`, as much as there is, up to the length of `bytes`; how much that was.
    pub fn read_at(&self, offset: u64, bytes: &mut [u8]) -> Result<usize> {
        let mut done = 0;
        while done < bytes.len() {
            let read = self.some_at(offset + done as u64, &mut bytes[done..])?;
            if read == 0 {
                break;
            }
            done += read;
        }
        Ok(done)
    }

    #[cfg(windows)]
    fn some_at(&self, offset: u64, bytes: &mut [u8]) -> Result<usize> {
        use std::os::windows::fs::FileExt;
        Ok(self.file.seek_read(bytes, offset)?)
    }

    #[cfg(unix)]
    fn some_at(&self, offset: u64, bytes: &mut [u8]) -> Result<usize> {
        use std::os::unix::fs::FileExt;
        Ok(self.file.read_at(bytes, offset)?)
    }

    /// Inflates `stream` after what `out` holds.
    pub fn inflate(&self, stream: Stream, out: &mut Vec<u8>) -> Result<()> {
        ensure!(
            stream.packed <= LARGEST && stream.size <= LARGEST,
            "a stream of {} bytes at {:#x}",
            stream.size,
            stream.offset
        );
        let mut packed = vec![0; stream.packed as usize];
        let read = self.read_at(stream.offset, &mut packed)?;
        ensure!(
            read == packed.len(),
            "the archive ends inside a stream at {:#x}",
            stream.offset
        );
        let before = out.len();
        out.reserve_exact(stream.size as usize);
        let mut inflate = Decompress::new(true);
        let status = inflate
            .decompress_vec(&packed, out, FlushDecompress::Finish)
            .with_context(|| format!("inflating at {:#x}", stream.offset))?;
        ensure!(
            status == Status::StreamEnd && (out.len() - before) as u64 == stream.size,
            "the stream at {:#x} is not what the scan found",
            stream.offset
        );
        Ok(())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::io::Write;

    use super::*;

    /// A file of `pages`, each a zlib stream on a 16-byte boundary after 64 bytes; and the streams.
    pub(crate) fn archive(name: &str, pages: &[Vec<u8>], tail: &[u8]) -> (PathBuf, Vec<Stream>) {
        let mut bytes = vec![0; 64];
        let mut streams = Vec::new();
        for page in pages {
            let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            encoder.write_all(page).unwrap();
            let packed = encoder.finish().unwrap();
            streams.push(Stream {
                offset: bytes.len() as u64,
                packed: packed.len() as u64,
                size: page.len() as u64,
            });
            bytes.extend(packed);
            bytes.resize(bytes.len().next_multiple_of(16), 0);
        }
        bytes.extend_from_slice(tail);
        let path = std::env::temp_dir().join(format!("openvi-engine-{name}-{}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        (path, streams)
    }

    #[test]
    fn streams_inflate_to_what_they_were() {
        let pages = [vec![7; 100_000], (0..200).collect::<Vec<u8>>()];
        let (path, streams) = archive("read", &pages, &[]);
        let source = Source::open(&path).unwrap();
        let mut out = Vec::new();
        for stream in &streams {
            source.inflate(*stream, &mut out).unwrap();
        }
        assert_eq!(out, pages.concat());
        // Not the size the scan found, or cut short: an error, not a panic.
        let wrong = Stream {
            size: streams[0].size - 1,
            ..streams[0]
        };
        assert!(source.inflate(wrong, &mut Vec::new()).is_err());
        let past = Stream {
            offset: 1 << 40,
            ..streams[0]
        };
        assert!(source.inflate(past, &mut Vec::new()).is_err());
        drop(source);
        std::fs::remove_file(path).unwrap();
    }
}
