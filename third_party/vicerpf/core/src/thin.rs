//! Small rebuilt files (Vice City Studio): a rebuilt archive or texture store that holds only what is not
//! in the game's own file. It is a sparse file of the full size, with holes (no room on the disk, read as
//! zeros) where the game's bytes go, and a map of those holes in its stream `vcsmap`: which range of the
//! game's file fills each. The mod loader (modloader/thin.cpp) reads the two as one, and so does
//! `Reader` here; anything else sees zeros in the holes. The map goes with the file when it is renamed.
//!
//! The holes are whole 4 KiB pages, filled from whole pages of the game's file, so a read that has to be
//! page-aligned (unbuffered) stays so. That takes no layout of its own: entries of the game's archives lie
//! on a page or inside one, and a rebuild keeps that.
//!
//! The map: `VCSTHIN1`, the file's length, the game file's length and time (FILETIME), the number of
//! ranges and the length of the game file's path, each a u64; the ranges { at, from, length }, u64 each,
//! by `at`; the path (UTF-8); the FNV-1a 64 of all before it.

use anyhow::{bail, ensure, Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"VCSTHIN1";
const PAGE: u64 = 0x1000;

/// A stretch of a rebuilt file.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// bytes of its own
    Bytes(Vec<u8>),
    /// zeros
    Zeros(u64),
    /// the game's file from `off`, `len` bytes
    Game { off: u64, len: u64 },
}

impl Piece {
    pub fn len(&self) -> u64 {
        match self { Piece::Bytes(b) => b.len() as u64, Piece::Zeros(n) => *n, Piece::Game { len, .. } => *len }
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `len` bytes at `at` of the rebuilt file are those at `from` of the game's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range { pub at: u64, pub from: u64, pub len: u64 }

/// What the stream `vcsmap` of a small file says.
#[derive(Clone, Debug, PartialEq)]
pub struct Map { pub len: u64, pub game_len: u64, pub game_time: u64, pub ranges: Vec<Range>, pub game: PathBuf }

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
}

impl Map {
    fn to_bytes(&self) -> Result<Vec<u8>> {
        let path = self.game.to_str().context("the game's path is not text")?.as_bytes();
        let mut b = MAGIC.to_vec();
        for w in [self.len, self.game_len, self.game_time, self.ranges.len() as u64, path.len() as u64] { b.extend_from_slice(&w.to_le_bytes()); }
        for r in &self.ranges { for w in [r.at, r.from, r.len] { b.extend_from_slice(&w.to_le_bytes()); } }
        b.extend_from_slice(path);
        b.extend_from_slice(&fnv(&b).to_le_bytes());
        Ok(b)
    }

    fn from_bytes(b: &[u8]) -> Result<Map> {
        let word = |k: usize| b.get(8 + 8 * k..16 + 8 * k).map(|w| u64::from_le_bytes(w.try_into().unwrap())).context("the map is cut short");
        ensure!(b.len() >= 56 && &b[..8] == MAGIC, "not a map of a small file");
        let (body, sum) = b.split_at(b.len() - 8);
        ensure!(fnv(body).to_le_bytes() == sum, "the map is damaged");
        let (n, path) = (word(3)? as usize, word(4)? as usize);
        ensure!(n.checked_mul(24).and_then(|x| x.checked_add(48 + path)) == Some(body.len()), "the map is cut short");
        let ranges: Vec<Range> = (0..n).map(|i| Ok(Range { at: word(5 + 3 * i)?, from: word(6 + 3 * i)?, len: word(7 + 3 * i)? })).collect::<Result<_>>()?;
        let m = Map { len: word(0)?, game_len: word(1)?, game_time: word(2)?, ranges, game: PathBuf::from(std::str::from_utf8(&body[48 + 24 * n..])?) };
        let mut end = 0;
        for r in &m.ranges {
            ensure!(r.at >= end && r.len > 0 && r.at.checked_add(r.len).is_some_and(|e| e <= m.len) && r.from.checked_add(r.len).is_some_and(|e| e <= m.game_len), "the map has a range out of place");
            end = r.at + r.len;
        }
        Ok(m)
    }

    /// The map of the file at `path`; none when it is an ordinary one.
    pub fn of(path: &Path) -> Result<Option<Map>> {
        if !cfg!(windows) { return Ok(None); }
        match std::fs::read(stream(path)) {
            Ok(b) => Map::from_bytes(&b).map(Some).with_context(|| format!("{}", path.display())),
            Err(_) => Ok(None),
        }
    }

    /// The game's file, when it is still the one the map was made of.
    fn open_game(&self) -> Result<File> {
        let f = File::open(&self.game).with_context(|| format!("opening {}", self.game.display()))?;
        ensure!(state_of(&f)? == (self.game_len, self.game_time), "{} has changed since the mods were installed: install them again", self.game.display());
        Ok(f)
    }
}

fn stream(path: &Path) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(":vcsmap");
    s.into()
}

/// A file's length and the time it was last written (FILETIME).
fn state_of(f: &File) -> Result<(u64, u64)> {
    let m = f.metadata()?;
    #[cfg(windows)]
    let time = std::os::windows::fs::MetadataExt::last_write_time(&m);
    #[cfg(not(windows))]
    let time = 0;
    Ok((m.len(), time))
}

#[cfg(windows)]
mod sys {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    #[link(name = "kernel32")]
    extern "system" {
        fn DeviceIoControl(h: *mut std::ffi::c_void, code: u32, i: *const u8, n: u32, o: *mut u8, m: u32, got: *mut u32, ov: *mut u8) -> i32;
        fn GetVolumePathNameW(p: *const u16, out: *mut u16, n: u32) -> i32;
        fn GetVolumeInformationW(root: *const u16, name: *mut u16, n: u32, serial: *mut u32, part: *mut u32, flags: *mut u32, fs: *mut u16, m: u32) -> i32;
    }
    pub fn make_sparse(f: &std::fs::File) -> std::io::Result<()> {
        let mut got = 0;
        // SAFETY: FSCTL_SET_SPARSE without buffers, on a handle that is open
        let ok = unsafe { DeviceIoControl(f.as_raw_handle(), 0x900C4, std::ptr::null(), 0, std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut()) };
        if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }
    }
    pub fn supported(dir: &std::path::Path) -> bool {
        let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let (mut root, mut flags) = (vec![0u16; 1024], 0u32);
        let none = std::ptr::null_mut();
        // SAFETY: strings that end in 0, and room of the lengths given
        let ok = unsafe { GetVolumePathNameW(wide.as_ptr(), root.as_mut_ptr(), 1024) != 0 && GetVolumeInformationW(root.as_ptr(), none, 0, none.cast(), none.cast(), &mut flags, none, 0) != 0 };
        ok && flags & 0x40 != 0 && flags & 0x40000 != 0 // sparse files, named streams
    }
}

/// Whether the drive of the folder `dir` can hold small files (NTFS and ReFS can, exFAT and FAT32 cannot).
pub fn supported(dir: &Path) -> bool {
    #[cfg(windows)]
    return sys::supported(dir);
    #[cfg(not(windows))]
    { let _ = dir; false }
}

/// Writes `pieces` one after another as the small file `dest`, of the game's file `game`. Returns the bytes it holds itself.
pub fn write(dest: &Path, game: &Path, pieces: &[Piece]) -> Result<u64> {
    let game = std::path::absolute(game)?;
    let mut from = File::open(&game).with_context(|| format!("opening {}", game.display()))?;
    let (game_len, game_time) = state_of(&from)?;
    let mut out = File::create(dest).with_context(|| format!("creating {}", dest.display()))?;
    #[cfg(windows)]
    sys::make_sparse(&out).with_context(|| format!("{}: this drive has no sparse files", dest.display()))?;
    #[cfg(not(windows))]
    bail!("small files need Windows");
    let len: u64 = pieces.iter().map(Piece::len).sum();
    out.set_len(len)?;

    // stretches of the game's file that follow one another there as they do here are one, over zeros between them that the game's file has too
    let mut runs: Vec<Range> = Vec::new();
    let (mut at, mut own) = (0u64, 0u64);
    let mut open = false; // only zeros since the last run
    for p in pieces {
        match p {
            Piece::Bytes(b) => {
                out.seek(SeekFrom::Start(at))?;
                out.write_all(b)?;
                own += b.len() as u64;
                open &= b.is_empty();
            }
            Piece::Zeros(_) => {}
            Piece::Game { off, len } if *len > 0 => {
                ensure!(off.checked_add(*len).is_some_and(|e| e <= game_len), "a range past the end of {}", game.display());
                let joins = match runs.last() {
                    Some(r) if open && off.wrapping_sub(at) == r.from.wrapping_sub(r.at) => {
                        let gap = at - (r.at + r.len);
                        gap <= 0x1_0000 && {
                            let mut b = vec![0; gap as usize];
                            from.seek(SeekFrom::Start(r.from + r.len))?;
                            from.read_exact(&mut b)?;
                            b.iter().all(|&x| x == 0)
                        }
                    }
                    _ => false,
                };
                if joins {
                    let r = runs.last_mut().unwrap();
                    r.len = at + len - r.at;
                } else {
                    runs.push(Range { at, from: *off, len: *len });
                }
                open = true;
            }
            Piece::Game { .. } => {}
        }
        at += p.len();
    }
    // whole pages stay in the game's file; the rest of a run is copied
    let mut ranges = Vec::new();
    let mut copy = |at: u64, off: u64, len: u64| -> Result<u64> {
        from.seek(SeekFrom::Start(off))?;
        out.seek(SeekFrom::Start(at))?;
        let n = std::io::copy(&mut (&mut from).take(len), &mut out)?;
        ensure!(n == len, "{} ended early", game.display());
        Ok(n)
    };
    for r in runs {
        let end = r.at + r.len;
        let (first, last) = (r.at.next_multiple_of(PAGE), end / PAGE * PAGE);
        if r.at % PAGE != r.from % PAGE || first >= last {
            own += copy(r.at, r.from, r.len)?;
            continue;
        }
        own += copy(r.at, r.from, first - r.at)? + copy(last, r.from + (last - r.at), end - last)?;
        ranges.push(Range { at: first, from: r.from + (first - r.at), len: last - first });
    }
    out.sync_all()?;
    drop(out);
    let map = Map { len, game_len, game_time, ranges, game };
    std::fs::write(stream(dest), map.to_bytes()?).with_context(|| format!("writing the map of {}", dest.display()))?;
    ensure!(Map::of(dest)?.as_ref() == Some(&map), "{}: its map does not read back", dest.display());
    Ok(own)
}

/// The bytes at `at` of a small file, from the `own` file and the `game`'s.
pub(crate) fn fill(map: &Map, own: &[u8], game: &[u8], at: u64, out: &mut [u8]) -> Result<()> {
    ensure!(at.checked_add(out.len() as u64).is_some_and(|e| e <= map.len), "past the end");
    let end = at + out.len() as u64;
    out.copy_from_slice(&own[at as usize..end as usize]);
    let mut i = map.ranges.partition_point(|r| r.at + r.len <= at);
    while let Some(r) = map.ranges.get(i).filter(|r| r.at < end) {
        let (a, b) = (r.at.max(at), (r.at + r.len).min(end));
        let g = (r.from + (a - r.at)) as usize;
        out[(a - at) as usize..(b - at) as usize].copy_from_slice(&game[g..g + (b - a) as usize]);
        i += 1;
    }
    Ok(())
}

/// The file at `path`, mapped into memory, with the game's when it is a small one.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct Mapped { own: memmap2::Mmap, thin: Option<(Map, memmap2::Mmap)> }

#[cfg(not(target_arch = "wasm32"))]
impl Mapped {
    pub fn open(path: &Path) -> Result<Mapped> {
        let f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let map = |f: &File, p: &Path| unsafe { memmap2::Mmap::map(f) }.with_context(|| format!("mapping {}", p.display()));
        let thin = match Map::of(path)? { Some(m) => { let g = map(&m.open_game()?, &m.game)?; Some((m, g)) }, None => None };
        Ok(Mapped { own: map(&f, path)?, thin })
    }
    /// `len` bytes at `at`; none past the end.
    pub fn read(&self, at: usize, len: usize) -> Option<Vec<u8>> {
        let own = self.own.get(at..at.checked_add(len)?)?;
        match &self.thin {
            None => Some(own.to_vec()),
            Some((m, g)) => { let mut b = vec![0; len]; fill(m, &self.own, g, at as u64, &mut b).ok()?; Some(b) }
        }
    }
}

/// A file read as the game reads it: a small one with the game's bytes in its holes.
pub struct Reader { own: File, thin: Option<(Map, File)>, at: u64, len: u64 }

impl Reader {
    pub fn open(path: &Path) -> Result<Reader> {
        let own = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let len = own.metadata()?.len();
        let thin = match Map::of(path)? { Some(m) => { let g = m.open_game()?; Some((m, g)) }, None => None };
        Ok(Reader { own, thin, at: 0, len })
    }
    /// The file's length.
    pub fn size(&self) -> u64 {
        self.len
    }
}

impl Read for Reader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let mut n = (buf.len() as u64).min(self.len.saturating_sub(self.at));
        if n == 0 { return Ok(0); }
        let mut from = None;
        if let Some((m, _)) = &self.thin {
            match m.ranges.get(m.ranges.partition_point(|r| r.at + r.len <= self.at)) {
                Some(r) if r.at <= self.at => { n = n.min(r.at + r.len - self.at); from = Some(r.from + (self.at - r.at)); }
                Some(r) => n = n.min(r.at - self.at),
                None => {}
            }
        }
        let (f, at) = match (from, &mut self.thin) { (Some(o), Some((_, g))) => (g, o), _ => (&mut self.own, self.at) };
        f.seek(SeekFrom::Start(at))?;
        let got = f.read(&mut buf[..n as usize])?;
        self.at += got as u64;
        Ok(got)
    }
}

impl Seek for Reader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = match to { SeekFrom::Start(n) => Some(n), SeekFrom::End(n) => self.len.checked_add_signed(n), SeekFrom::Current(n) => self.at.checked_add_signed(n) };
        self.at = at.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

/// Where a rebuilt file's stretches go, in order: into a whole file, or kept as `Piece`s for a small one.
pub trait Sink {
    fn bytes(&mut self, b: &[u8]) -> Result<()>;
    fn game(&mut self, off: u64, len: u64) -> Result<()>;
}

impl Sink for Vec<Piece> {
    fn bytes(&mut self, b: &[u8]) -> Result<()> {
        self.push(if b.iter().all(|&x| x == 0) { Piece::Zeros(b.len() as u64) } else { Piece::Bytes(b.to_vec()) });
        Ok(())
    }
    fn game(&mut self, off: u64, len: u64) -> Result<()> {
        self.push(Piece::Game { off, len });
        Ok(())
    }
}

/// Everything into `out`, the game's stretches copied from `from`.
pub struct Whole<'a> { pub from: File, pub out: &'a mut dyn Write }

impl Sink for Whole<'_> {
    fn bytes(&mut self, b: &[u8]) -> Result<()> {
        Ok(self.out.write_all(b)?)
    }
    fn game(&mut self, off: u64, len: u64) -> Result<()> {
        self.from.seek(SeekFrom::Start(off))?;
        let n = std::io::copy(&mut (&mut self.from).take(len), self.out)?;
        if n != len { bail!("the game's file ended early") }
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    fn noise(n: usize, mut x: u64) -> Vec<u8> {
        (0..n).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 56) as u8 }).collect()
    }

    /// Pieces of every kind read back as the whole file they stand for, from every reader; the map holds whole pages only; and a
    /// game file that changed since is refused rather than read.
    #[test]
    fn a_small_file_reads_as_the_whole_one() {
        let dir = std::env::temp_dir().join(format!("vicerpf-thin-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(supported(&dir));
        let (game, small, moved) = (dir.join("g.rpf"), dir.join("s.rpf.partial"), dir.join("s.rpf"));
        let mut g = noise(1 << 20, 7);
        g[0x9000 - 0x40..0x9000].fill(0); // padding, as between entries
        std::fs::write(&game, &g).unwrap();
        let pieces = vec![
            Piece::Bytes(noise(5000, 1)), Piece::Zeros(0x2000 - 5000),
            Piece::Game { off: 0x5000, len: 0x4000 - 0x40 }, Piece::Zeros(0x40), Piece::Game { off: 0x9000, len: 0x3123 }, // one run
            Piece::Bytes(noise(77, 2)), Piece::Game { off: 0x20010, len: 0x5000 }, // not on the same place in a page: copied
            Piece::Game { off: 3, len: 0 }, Piece::Zeros(0x10000), Piece::Game { off: 0x40000 + 0x123, len: 0x30001 }, Piece::Bytes(noise(16, 3)),
        ];
        let mut want = Vec::new();
        for p in &pieces {
            match p { Piece::Bytes(b) => want.extend(b), Piece::Zeros(n) => want.resize(want.len() + *n as usize, 0), Piece::Game { off, len } => want.extend(&g[*off as usize..(*off + *len) as usize]) }
        }
        let own = write(&small, &game, &pieces).unwrap();
        std::fs::rename(&small, &moved).unwrap();
        let m = Map::of(&moved).unwrap().unwrap();
        assert!(!m.ranges.is_empty() && m.ranges.iter().all(|r| (r.at | r.from | r.len) % PAGE == 0), "{m:?}");
        assert!(m.ranges.contains(&Range { at: 0x2000, from: 0x5000, len: 0x7000 }), "{m:?}");
        assert!(own < want.len() as u64 && std::fs::metadata(&moved).unwrap().len() == want.len() as u64);
        let mut got = Vec::new();
        Reader::open(&moved).unwrap().read_to_end(&mut got).unwrap();
        assert!(got == want);
        let mapped = Mapped::open(&moved).unwrap();
        for (at, len) in [(0, want.len()), (0x1FFF, 3), (0x8FFF, 0x2000), (want.len() - 5, 5), (0x5000, 0)] {
            assert_eq!(mapped.read(at, len).as_deref(), Some(&want[at..at + len]), "{at:x}+{len:x}");
        }
        assert!(mapped.read(want.len() - 5, 6).is_none());
        drop(mapped);
        assert!(Map::of(&game).unwrap().is_none());
        let mut bad = std::fs::read(stream(&moved)).unwrap();
        bad[60] ^= 1;
        assert!(Map::from_bytes(&bad).is_err());
        std::fs::write(&game, &g[1..]).unwrap();
        assert!(Reader::open(&moved).is_err() && Mapped::open(&moved).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
