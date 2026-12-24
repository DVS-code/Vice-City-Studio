//! Entry names. Archives store only hashes of them (crate::hash), so names come from a local list that
//! `vicerpf names build` collects from the user's own copy of the game: one name per line, kept on the
//! user's machine and never shipped with vicerpf.

use crate::hash::{murmur3_lo, name64};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Every run of the tool reads the list, a million names: they stay in the file's text, and only where
/// they are in it is put in order, which takes a tenth of the time of a map of them.
#[derive(Default)]
pub struct Names {
    /// The list's file, in lower case.
    text: String,
    /// The hash of each name in `text`, where it starts and its length, by the hash.
    list: Vec<(u64, u32, u32)>,
    /// Where the hashes with each first 16 bits start in `list`; empty when it is.
    starts: Vec<u32>,
    /// The names that came after the file.
    added: HashMap<u64, String>,
    pub path: Option<PathBuf>,
}

impl Names {
    /// The user's vicerpf data folder: where the default list and the plugins are.
    pub fn data_dir() -> Option<PathBuf> {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))?;
        Some(base.join("vicerpf"))
    }

    /// The default list: `VICERPF_NAMES`, else `names.txt` in the user's vicerpf data folder.
    pub fn default_path() -> Option<PathBuf> {
        if let Some(p) = std::env::var_os("VICERPF_NAMES") {
            return Some(p.into());
        }
        Some(Self::data_dir()?.join("names.txt"))
    }

    /// The list at `path`; empty when there is none yet.
    pub fn load(path: Option<PathBuf>) -> Result<Names> {
        let mut n = Names { path: path.clone(), ..Names::default() };
        let Some(p) = path else { return Ok(n) };
        let mut text = match std::fs::read_to_string(&p) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(n),
            Err(e) => return Err(e).with_context(|| format!("reading {}", p.display())),
        };
        ensure!(text.len() < u32::MAX as usize, "{} is too long", p.display());
        text.make_ascii_lowercase();
        let from = text.as_ptr() as usize;
        n.list = text.par_lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| (murmur3_lo(l.as_bytes()), (l.as_ptr() as usize - from) as u32, l.len() as u32)).collect();
        n.list.par_sort_unstable();
        n.list.dedup_by_key(|e| e.0);
        n.starts = vec![0; (1 << 16) + 1];
        for e in &n.list {
            n.starts[(e.0 >> 48) as usize + 1] += 1;
        }
        for i in 1..n.starts.len() {
            n.starts[i] += n.starts[i - 1];
        }
        n.text = text;
        Ok(n)
    }

    /// The name with this hash in the file.
    fn listed(&self, hash: u64) -> Option<&str> {
        let first = (hash >> 48) as usize;
        let some = &self.list[*self.starts.get(first)? as usize..self.starts[first + 1] as usize];
        some.binary_search_by_key(&hash, |e| e.0).ok().map(|i| self.at(&some[i]))
    }

    fn at(&self, e: &(u64, u32, u32)) -> &str {
        &self.text[e.1 as usize..(e.1 + e.2) as usize]
    }

    pub fn add(&mut self, name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        let hash = name64(name);
        self.listed(hash).is_none() && self.added.insert(hash, name.to_ascii_lowercase()).is_none()
    }

    pub fn get(&self, hash: u64) -> Option<&str> {
        self.listed(hash).or_else(|| self.added.get(&hash).map(String::as_str))
    }

    pub fn all(&self) -> impl Iterator<Item = &str> {
        self.list.iter().map(|e| self.at(e)).chain(self.added.values().map(String::as_str))
    }

    pub fn len(&self) -> usize {
        self.list.len() + self.added.len()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let mut all: Vec<&str> = self.all().collect();
        all.sort_unstable();
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut text = all.join("\n");
        text.push('\n');
        std::fs::write(path, text).with_context(|| format!("writing {}", path.display()))
    }
}

fn path_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'/' | b'\\' | b':' | b' ' | b'@' | b'&' | b'+' | b'#' | b'%' | b'$')
}

/// The strings in `data` that could be names: runs of path characters 2 to 255 long, as ASCII and as
/// UTF-16LE (4 or more characters).
pub fn tokens(data: &[u8], mut f: impl FnMut(&str)) {
    ascii_tokens(data, |_, s| f(s));
    wide_tokens(data, |_, s| f(s));
}

/// The ASCII ones, with where each starts.
fn ascii_tokens(data: &[u8], mut f: impl FnMut(usize, &str)) {
    let mut start = None;
    for i in 0..=data.len() {
        match (i < data.len() && path_char(data[i]), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if (2..256).contains(&(i - s)) {
                    f(s, std::str::from_utf8(&data[s..i]).unwrap());
                }
                start = None;
            }
            _ => {}
        }
    }
}

/// The UTF-16LE ones.
fn wide_tokens(data: &[u8], mut f: impl FnMut(usize, &str)) {
    let mut run = String::new();
    for (i, pair) in data.chunks(2).chain(std::iter::once(&[1u8, 1][..])).enumerate() {
        if pair.len() == 2 && pair[1] == 0 && path_char(pair[0]) {
            run.push(pair[0] as char);
        } else {
            if (4..256).contains(&run.len()) {
                f((i - run.len()) * 2, &run);
            }
            run.clear();
        }
    }
}

/// The short strings of a file that could be names (`tokens`), by their joaat; of several with one hash the
/// first. Read with all of the processor: an executable of 120 MB has some millions.
pub struct Words {
    data: Vec<u8>,
    /// Where each string starts, its length, and whether it is UTF-16; in parts, by the hash's first bits.
    parts: Vec<HashMap<u32, (u32, u8, bool)>>,
}

const PARTS: usize = 64;

impl Words {
    pub fn new(data: Vec<u8>) -> Words {
        Words::cut(data, 2 << 20)
    }

    /// Read in pieces of about `piece` bytes, none of which ends within a string.
    fn cut(data: Vec<u8>, piece: usize) -> Words {
        type Found = Vec<Vec<(u32, (u32, u8, bool))>>;
        let pieces = |ends: &dyn Fn(usize) -> bool, step: usize| {
            let (mut v, mut from) = (Vec::new(), 0);
            while from < data.len() {
                let mut to = (from + piece).min(data.len());
                while to < data.len() && !ends(to) {
                    to += step;
                }
                v.push((from, to.min(data.len())));
                from = to;
            }
            v
        };
        let narrow = pieces(&|i| !path_char(data[i]), 1);
        let wide = pieces(&|i| i + 1 >= data.len() || data[i + 1] != 0 || !path_char(data[i]), 2);
        let jobs: Vec<(usize, usize, bool)> = narrow.into_iter().map(|p| (p.0, p.1, false)).chain(wide.into_iter().map(|p| (p.0, p.1, true))).collect();
        let found: Vec<Found> = jobs.par_iter().map(|&(from, to, wide)| {
            let mut out: Found = vec![Vec::new(); PARTS];
            let add = |at: usize, t: &str| {
                if t.len() < 64 && !t.contains(' ') {
                    let h = crate::hash::joaat(t);
                    out[h as usize % PARTS].push((h, ((from + at) as u32, t.len() as u8, wide)));
                }
            };
            if wide { wide_tokens(&data[from..to], add) } else { ascii_tokens(&data[from..to], add) }
            out
        }).collect();
        let parts = (0..PARTS).into_par_iter().map(|p| {
            let mut map = HashMap::with_capacity(found.iter().map(|f| f[p].len()).sum::<usize>() / 2);
            for (h, at) in found.iter().flat_map(|f| &f[p]) {
                map.entry(*h).or_insert(*at);
            }
            map
        }).collect();
        Words { data, parts }
    }

    pub fn get(&self, hash: u32) -> Option<String> {
        let &(at, len, wide) = self.parts[hash as usize % PARTS].get(&hash)?;
        let (at, len) = (at as usize, len as usize);
        Some(if wide { (0..len).map(|i| self.data[at + i * 2] as char).collect() } else { self.data[at..at + len].iter().map(|&c| c as char).collect() })
    }
}

/// The names a string found in a file may stand for: the path without its mount prefix
/// (`platform:/`), its parts, and each without its extension.
pub fn variants(token: &str, mut f: impl FnMut(&str)) {
    let t = token.trim_matches(|c: char| c == ' ' || c == '.').replace('\\', "/").to_ascii_lowercase();
    let t = t.trim_start_matches('/');
    let rel = t.split_once(":/").map_or(t, |(_, r)| r).trim_start_matches('/');
    let mut emit = |s: &str| {
        if !s.is_empty() {
            f(s);
            if let Some((stem, _)) = s.rsplit_once('.') {
                if !stem.is_empty() {
                    f(stem);
                }
            }
        }
    };
    emit(t);
    if rel != t {
        emit(rel);
    }
    // every suffix of the path: a/b/c, b/c, c (archives nested in others name their files relative to themselves)
    let mut rest = rel;
    while let Some((_, r)) = rest.split_once('/') {
        emit(r);
        rest = r;
    }
    // words separated by spaces, for strings that list several names
    if rel.contains(' ') {
        for w in rel.split(' ') {
            emit(w);
        }
    }
}

/// The starts and ends of `names`, cut before each `_`, `/` or `@`, that each occur in at least `min`
/// names: map tiles and placements share their parts (`n07_w13_005` + `_slod_children3`), so a start
/// joined to an end is a candidate name.
pub fn parts<'a>(names: impl Iterator<Item = &'a str>, min: usize) -> (Vec<String>, Vec<String>) {
    let (mut starts, mut ends) = (HashMap::<&str, usize>::new(), HashMap::<&str, usize>::new());
    for n in names {
        for (i, _) in n.match_indices(['_', '/', '@']).filter(|&(i, _)| i > 0) {
            *starts.entry(&n[..i]).or_default() += 1;
            *ends.entry(&n[i..]).or_default() += 1;
        }
    }
    let keep = |m: HashMap<&str, usize>| m.into_iter().filter(|&(_, c)| c >= min).map(|(s, _)| s.to_string()).collect();
    (keep(starts), keep(ends))
}

/// The wrappings names put around other names: for each name, the longest part of it (cut at `_`, `@`,
/// `+` or `-`, four bytes or more) that is itself a name gives a (before, after) pair; the `max` most
/// common pairs seen in at least `min` names. Cloth and collision data, levels of detail and the like
/// are named after their model (`clothsim_<model>_cloth001`), so a pair around any name is a candidate.
pub fn wraps<'a>(names: impl Iterator<Item = &'a str> + Clone, min: usize, max: usize) -> Vec<(String, String)> {
    let set: HashSet<&str> = names.clone().collect();
    let mut pairs = HashMap::<(&str, &str), usize>::new();
    for n in names {
        let cuts: Vec<usize> = n.match_indices(['_', '@', '+', '-']).map(|(i, _)| i).collect();
        let mut best: Option<(usize, usize)> = None;
        for i in std::iter::once(0).chain(cuts.iter().map(|c| c + 1)) {
            for j in cuts.iter().copied().chain(std::iter::once(n.len())).filter(|&j| j >= i + 4) {
                if (i, j) != (0, n.len()) && best.is_none_or(|(a, b)| j - i > b - a) && set.contains(&n[i..j]) {
                    best = Some((i, j));
                }
            }
        }
        if let Some((i, j)) = best {
            *pairs.entry((&n[..i], &n[j..])).or_default() += 1;
        }
    }
    let mut v: Vec<_> = pairs.into_iter().filter(|&(_, c)| c >= min).collect();
    v.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter().take(max).map(|((a, b), _)| (a.to_string(), b.to_string())).collect()
}

/// The runs of digits in `name`, as byte ranges.
pub fn digit_runs(name: &str) -> Vec<(usize, usize)> {
    let b = name.as_bytes();
    let mut v = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let s = i;
            while i < b.len() && b[i].is_ascii_digit() { i += 1 }
            v.push((s, i));
        } else {
            i += 1;
        }
    }
    v
}

/// `name` with the digit runs `which` replaced by a placeholder (and their width when zero-padded): names
/// with the same template expand to the same candidates.
pub fn template(name: &str, runs: &[(usize, usize)], which: &[usize]) -> String {
    let mark = char::from(1u8);
    let mut t = String::new();
    let mut at = 0;
    for &k in which {
        let (s, e) = runs[k];
        t.push_str(&name[at..s]);
        let pad = if e - s > 1 && name.as_bytes()[s] == b'0' { e - s } else { 0 };
        t.push(mark);
        t.push_str(&pad.to_string());
        t.push(mark);
        at = e;
    }
    t.push_str(&name[at..]);
    t
}

/// Names that differ from `name` in the digit runs `which` (one or two): each takes every value up to a
/// bound, at the same width when zero-padded.
pub fn expand(name: &str, runs: &[(usize, usize)], which: &[usize], mut f: impl FnMut(&str)) {
    // 0..10^w for short runs; within 1000 of the value seen for long ones; grids up to 1000 x 1000
    let cap = if which.len() == 1 { 10_000 } else { 1000 };
    let range = |(s, e): (usize, usize)| -> (u64, u64, usize) {
        let w = e - s;
        let v: u64 = name[s..e].parse().unwrap_or(0);
        let (lo, hi) = if w <= 3 { (0, 10u64.pow(w as u32)) } else { (v.saturating_sub(1000), v + 1000) };
        (lo, hi.min(lo + cap), if w > 1 && name.as_bytes()[s] == b'0' { w } else { 0 })
    };
    let ranges: Vec<_> = which.iter().map(|&k| range(runs[k])).collect();
    let mut vals: Vec<u64> = ranges.iter().map(|r| r.0).collect();
    let mut buf = String::new();
    loop {
        use std::fmt::Write;
        buf.clear();
        let mut at = 0;
        for (i, &k) in which.iter().enumerate() {
            buf.push_str(&name[at..runs[k].0]);
            let _ = write!(buf, "{:0w$}", vals[i], w = ranges[i].2);
            at = runs[k].1;
        }
        buf.push_str(&name[at..]);
        f(&buf);
        // next combination
        let mut i = vals.len();
        loop {
            if i == 0 { return }
            i -= 1;
            vals[i] += 1;
            if vals[i] < ranges[i].1 { break }
            vals[i] = ranges[i].0;
        }
    }
}

//// Every name `name` gives with its digit run `k` replaced by each number below 100,000 (below 10^w at
/// the same width when zero-padded): for series, names that share a template many times
/// (`core_5708`: core_0 to core_16383 in a gesture archive), whose numbers go well past the ones seen.
pub fn expand_series(name: &str, runs: &[(usize, usize)], k: usize, mut f: impl FnMut(&str)) {
    use std::fmt::Write;
    let (s, e) = runs[k];
    let w = e - s;
    let padded = w > 1 && name.as_bytes()[s] == b'0';
    let hi = if padded { 10u64.pow(w.min(5) as u32) } else { 100_000 };
    let mut buf = String::new();
    for v in 0..hi {
        buf.clear();
        buf.push_str(&name[..s]);
        let _ = if padded { write!(buf, "{v:0w$}") } else { write!(buf, "{v}") };
        buf.push_str(&name[e..]);
        f(&buf);
    }
}

/// Naming conventions seen in the archives whose names appear nowhere as strings (checked against the
/// 1.0.2.1 entries); expanded like the format strings found in the game's files.
pub const PATTERNS: &[&str] = &["navmesh[%d][%d]", "coverregion[%d][%d]"];

/// Every name a printf-style format string with one or two integer conversions (`%d`, `%i`, `%u`, `%02d`)
/// and nothing else can produce, numbers up to 10000 (one) or 1000 x 1000 (two). Other formats give none.
pub fn format_names(fmt: &str, mut f: impl FnMut(&str)) {
    // split into literal parts and conversion widths
    let mut parts = vec![String::new()];
    let mut widths = Vec::new();
    let mut it = fmt.chars().peekable();
    while let Some(c) = it.next() {
        if c != '%' {
            parts.last_mut().unwrap().push(c);
            continue;
        }
        let mut spec = String::new();
        while let Some(&d) = it.peek() {
            if d.is_ascii_digit() { spec.push(d); it.next(); } else { break }
        }
        match it.next() {
            Some('d' | 'i' | 'u') => {
                let w = spec.trim_start_matches('0').parse::<usize>().unwrap_or(0);
                if w > 8 {
                    return;
                }
                widths.push(w);
                parts.push(String::new());
            }
            Some('%') if spec.is_empty() => parts.last_mut().unwrap().push('%'),
            _ => return,
        }
    }
    let n = match widths.len() { 1 => 10_000, 2 => 1000, _ => return };
    let mut vals = vec![0usize; widths.len()];
    let mut buf = String::new();
    loop {
        use std::fmt::Write;
        buf.clear();
        for (i, p) in parts.iter().enumerate() {
            buf.push_str(p);
            if let Some(&w) = widths.get(i) {
                let _ = write!(buf, "{:0w$}", vals[i]);
            }
        }
        f(&buf);
        let mut i = vals.len();
        loop {
            if i == 0 { return }
            i -= 1;
            vals[i] += 1;
            if vals[i] < n { break }
            vals[i] = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn parts_seen_often_enough_are_kept() {
        let names = ["n01_w02_slod", "n01_w02_lod", "n03_w04_slod"];
        let (mut s, mut e) = super::parts(names.into_iter(), 2);
        s.sort();
        e.sort();
        assert_eq!(s, ["n01", "n01_w02"]);
        assert_eq!(e, ["_slod"]);
    }

    #[test]
    fn format_strings_expand() {
        let mut v = Vec::new();
        format_names("block%02d_%i", |s| v.push(s.to_string()));
        assert_eq!((v.len(), v[1].as_str(), v[1001].as_str()), (1_000_000, "block00_1", "block01_1"));
        let mut none = 0;
        format_names("a%sb%d", |_| none += 1);
        format_names("plain", |_| none += 1);
        assert_eq!(none, 0);
    }

    #[test]
    fn numbers_expand_singly_and_in_pairs() {
        let n = "navmesh[120][7]";
        let r = digit_runs(n);
        let mut v = std::collections::HashSet::new();
        expand(n, &r, &[0, 1], |s| { v.insert(s.to_string()); });
        assert!(v.contains("navmesh[999][0]") && v.contains("navmesh[4][7]") && v.len() == 1000 * 10);
        assert_eq!(template(n, &r, &[0]), template("navmesh[40][7]", &digit_runs("navmesh[40][7]"), &[0]));
        let mut w = std::collections::HashSet::new();
        expand("tw2_05", &digit_runs("tw2_05"), &[1], |s| { w.insert(s.to_string()); });
        assert!(w.contains("tw2_17") && !w.contains("tw2_5") && !w.contains("tw7_05"));
    }

    use super::*;

    #[test]
    fn words_read_in_pieces_are_those_read_at_once() {
        let mut d = b"\x01first/name\x00Two words\x00ab\x02long_one_that_goes_on.xml\x00First/Name\x00".to_vec();
        d.extend("\u{1}wide_name\u{0}abc\u{0}First/name\u{0}".encode_utf16().flat_map(u16::to_le_bytes));
        // the wide ones are only read where they start at an even place
        let mut counts = Vec::new();
        for odd in [false, true] {
            if odd { d.insert(0, 0) }
            let mut all: HashMap<u32, String> = HashMap::new();
            tokens(&d, |t| if t.len() < 64 && !t.contains(' ') { all.entry(crate::hash::joaat(t)).or_insert_with(|| t.to_string()); });
            counts.push(all.len());
            for piece in [1, 2, 3, 7, 16, 1000] {
                let w = Words::cut(d.clone(), piece * 2);
                assert_eq!(w.parts.iter().map(HashMap::len).sum::<usize>(), all.len());
                assert!(all.iter().all(|(h, t)| w.get(*h).as_ref() == Some(t)), "{piece}");
            }
        }
        counts.sort_unstable();
        assert_eq!(counts, [3, 4]);
    }

    #[test]
    fn variants_cover_mounts_suffixes_and_extensions() {
        let mut v = Vec::new();
        variants("platform:/Data/UI/gps.meta", |s| v.push(s.to_string()));
        for want in ["data/ui/gps.meta", "data/ui/gps", "ui/gps", "gps.meta", "gps"] {
            assert!(v.iter().any(|s| s == want), "{want} missing from {v:?}");
        }
        let mut t = Vec::new();
        tokens(b"\x00\x01common:/data/version.txt\x00ab\x00x\x00", |s| t.push(s.to_string()));
        assert_eq!(t, ["common:/data/version.txt", "ab"]);
        let mut u = Vec::new();
        tokens(b"\x01\x00g\x00p\x00s\x00.\x00x\x00\x00\x00", |s| u.push(s.to_string()));
        assert!(u.contains(&"gps.x".to_string()), "{u:?}");
    }

    #[test]
    fn names_round_trip_through_a_file() {
        let dir = std::env::temp_dir().join(format!("vicerpf-names-{}", std::process::id()));
        let p = dir.join("names.txt");
        let mut n = Names::default();
        assert!(n.add("Data/Version.txt"));
        assert!(!n.add("data/version.txt"));
        n.save(&p).unwrap();
        let m = Names::load(Some(p)).unwrap();
        assert_eq!(m.get(0xb251_91f9_e85d_fda4), Some("data/version.txt"));
        // a list written by hand: other letters, spaces, empty lines, Windows' line ends, a name twice
        std::fs::write(dir.join("own.txt"), "Data/Version.txt\r\n\r\n  data/ui \r\ndata/version.txt\n").unwrap();
        let mut m = Names::load(Some(dir.join("own.txt"))).unwrap();
        assert_eq!((m.len(), m.get(0xb251_91f9_e85d_fda4), m.get(name64("data/ui"))), (2, Some("data/version.txt"), Some("data/ui")));
        assert!(!m.add("DATA/ui") && m.add("New") && !m.add("new"));
        assert_eq!((m.get(name64("new")), m.get(1), m.len()), (Some("new"), None, 3));
        let mut all: Vec<&str> = m.all().collect();
        all.sort_unstable();
        assert_eq!(all, ["data/ui", "data/version.txt", "new"]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod wrap_tests {
    #[test]
    fn wrappings_are_learned_around_whole_names() {
        let names = ["van_01", "car_02", "clothsim_van_01_cloth001", "clothsim_car_02_cloth001", "car_02_lod", "loner"];
        let w = super::wraps(names.iter().copied(), 2, 10);
        assert_eq!(w, [("clothsim_".to_string(), "_cloth001".to_string())]);
    }
}
