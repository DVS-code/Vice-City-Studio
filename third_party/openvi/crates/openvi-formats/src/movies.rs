//! Bink videos: `movies.rpf` stores them uncompressed, so the zlib carver finds nothing there. Their public container
//! header says what they are (size, frames, audio tracks); the frames are not decoded.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sixng_core::bink;

use crate::model::version;

/// The name of the explorer's type for a video.
pub const TYPE_NAME: &str = "Bink Video";

/// An audio track of a video.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioTrack {
    pub id: u32,
    pub sample_rate: u32,
    pub stereo: bool,
}

/// A video, from its header.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Movie {
    /// Where it starts in its archive (0 for a loose file).
    pub offset: u64,
    pub size: u64,
    /// `KB2` (Bink 2) or `BIK`, and the revision letter.
    pub signature: String,
    pub width: u32,
    pub height: u32,
    pub frames: u32,
    pub fps: f64,
    pub seconds: f64,
    pub keyframes: u32,
    pub audio: Vec<AudioTrack>,
    /// The frame table is whole: offsets rise and end at the file's size.
    pub intact: bool,
}

impl From<bink::Movie> for Movie {
    fn from(movie: bink::Movie) -> Self {
        Self {
            offset: movie.offset,
            size: movie.size,
            signature: movie.signature,
            width: movie.width,
            height: movie.height,
            frames: movie.frames,
            fps: movie.fps,
            seconds: movie.seconds,
            keyframes: movie.keyframes,
            audio: movie
                .audio
                .into_iter()
                .map(|track| AudioTrack {
                    id: track.id,
                    sample_rate: track.sample_rate,
                    stereo: track.stereo,
                })
                .collect(),
            intact: movie.frame_table_ok,
        }
    }
}

/// Whether the archive `archive_id` is one that holds videos (`movies.rpf`).
pub fn holds_movies(archive_id: &str) -> bool {
    Path::new(archive_id)
        .file_stem()
        .is_some_and(|stem| stem.to_string_lossy().to_lowercase().contains("movie"))
}

#[derive(Serialize, Deserialize)]
struct Cached {
    state: String,
    movies: Vec<Movie>,
}

/// The videos of the archive at `path`, read once per state of it (then from `cache_dir`).
pub fn movies(
    path: &Path,
    archive_id: &str,
    cache_dir: &Path,
    progress: impl Fn(u64, u64) + Send + Sync + 'static,
) -> Result<Vec<Movie>> {
    let state = version(path);
    let cache = cache_dir.join(format!("{}.movies.json", archive_id.replace(['/', '\\'], "_")));
    if let Some(cached) = std::fs::read(&cache)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Cached>(&bytes).ok())
        .filter(|cached| cached.state == state)
    {
        return Ok(cached.movies);
    }
    let report: sixng_core::export::Progress = Arc::new(move |_, done, total| progress(done, total));
    let movies: Vec<Movie> = bink::scan(path, &report)?.into_iter().map(Movie::from).collect();
    std::fs::create_dir_all(cache_dir)?;
    std::fs::write(
        &cache,
        serde_json::to_vec(&Cached {
            state,
            movies: movies.clone(),
        })?,
    )?;
    Ok(movies)
}

/// The video a loose file is, from its header.
pub fn movie_file(path: &Path) -> Result<Movie> {
    let report: sixng_core::export::Progress = Arc::new(|_, _, _| {});
    bink::scan(path, &report)?
        .into_iter()
        .next()
        .map(Movie::from)
        .with_context(|| format!("{} is not a Bink video", path.display()))
}

/// Copies `size` bytes from `offset` of the archive at `path` into `dest`: a video as it is stored.
pub fn extract(path: &Path, offset: u64, size: u64, dest: &Path) -> Result<()> {
    let mut archive = File::open(path)?;
    archive.seek(SeekFrom::Start(offset))?;
    let copied = std::io::copy(&mut archive.take(size), &mut File::create(dest)?)?;
    anyhow::ensure!(copied == size, "the archive ends before the video does");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Bink 2 header with one audio track and two frames, then `body` bytes.
    fn video(body: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; 72 + body];
        let size = u32::try_from(bytes.len()).unwrap();
        bytes[..4].copy_from_slice(b"KB2n");
        for (at, value) in [
            (4, size - 8),
            (8, 2),
            (16, 2),
            (20, 64),
            (24, 32),
            (28, 30),
            (32, 1),
            (40, 1),
        ] {
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes[52..56].copy_from_slice(&(48_000u32 | (0x2000 << 16)).to_le_bytes());
        for (i, value) in [72 | 1, 80, size].iter().enumerate() {
            bytes[60 + i * 4..64 + i * 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes
    }

    #[test]
    fn lists_the_videos_of_an_archive_and_copies_one_out() {
        let dir = std::env::temp_dir().join(format!("openvi-movies-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // Videos start on 4 KiB boundaries.
        let mut archive = vec![0u8; 4096];
        archive.extend(video(100));
        archive.resize(3 * 4096, 0);
        archive.extend(video(9));
        let path = dir.join("movies.rpf");
        std::fs::write(&path, &archive).unwrap();

        let found = movies(&path, "movies.rpf", &dir, |_, _| {}).unwrap();
        let again = movies(&path, "movies.rpf", &dir, |_, _| panic!("read again")).unwrap();
        extract(&path, found[0].offset, found[0].size, &dir.join("one.bk2")).unwrap();
        let alone = movie_file(&dir.join("one.bk2")).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert_eq!(found, again);
        assert_eq!(found.iter().map(|m| m.offset).collect::<Vec<_>>(), [4096, 3 * 4096]);
        assert_eq!((alone.width, alone.height, alone.frames), (64, 32, 2));
        assert!(alone.audio[0].stereo);
    }

    #[test]
    fn only_movie_archives_are_read_for_videos() {
        assert!(holds_movies("movies.rpf"));
        assert!(!holds_movies("levels.rpf"));
    }
}
