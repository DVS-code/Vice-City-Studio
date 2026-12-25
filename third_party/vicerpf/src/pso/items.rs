//! Changes to a PSO resource put straight into its data (Vice City Studio): those of an `<entry>.vcsadd`, which names the
//! items it changes, and those of an XML (as pso.rs writes it, edited) that changes values and lists of hashes only. An XML
//! is read along with the data instead of as a document, so one of 130 MB takes a second or two; and what several mods
//! change is put together, the later one's where two change the same thing.
//!
//! ```json
//! { "copies": [{ "in": "B411FA7E", "of": "9CEDB475", "as": "0BADCAFE", "values": { "804FDCA7[#0]/066532DD": "0x12345678" }, "lists": { "DD466DFE": ["0x00000001"] } }],
//!   "lists":  [{ "at": "B411FA7E[F73124A5]/E89B8540", "was": ["0x00000001"], "now": ["0x00000002", "0x00000003"] }],
//!   "values": [{ "at": "B411FA7E[F18E71BA]/37B97719", "was": "0x0B12576B", "now": "0x00000000" }] }
//! ```
//!
//! A path goes from the root by member (eight hex digits of its hash, or its name); `[F73124A5]` is the item of an array
//! whose `name` is that, `[#0]` the first. `was` is what the game has: when that isn't there, the game has another
//! version of the file and nothing is changed. Items of two kinds can have one name: what a copy is `of` can tell the kind too, as
//! `9CEDB475:0CAEF606` (else it is the first one). A copy of an item holds arrays of its own, so its values can be others.
//! `"records": ["mycar/vehicleinfo.zmt"]` puts every record of another resource of the mod (its path from the file's own
//! folder) at the end of the root's list: the game's list of vehicles repeats those of each vehicle's own vehicleinfo, and
//! the garages and the phone's car app go by it.
//! A list can be emptied, and one that is empty filled: what goes into it lies beside the same list of another item.

use super::{rd, size, Doc, Leaf, Member};
use anyhow::{bail, ensure, Context, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use vicerpf_core::hash::joaat;

const OTHER: &str = "made for another version of the game: save the mod again in Vice City Studio";

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Edits {
    #[serde(default)]
    copies: Vec<CopyOf>,
    #[serde(default)]
    lists: Vec<List>,
    #[serde(default)]
    values: Vec<Value>,
    #[serde(default)]
    records: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CopyOf {
    r#in: String,
    of: String,
    r#as: String,
    #[serde(default)]
    values: BTreeMap<String, String>,
    #[serde(default)]
    lists: BTreeMap<String, Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    at: String,
    was: Vec<String>,
    now: Vec<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Value {
    at: String,
    was: String,
    now: String,
}

/// `F73124A5`, `0xF73124A5` or a name, as its joaat.
fn hash(s: &str) -> u32 {
    let h = s.trim().strip_prefix("0x").unwrap_or(s.trim());
    if h.len() == 8 { u32::from_str_radix(h, 16).unwrap_or_else(|_| joaat(s.trim())) } else { joaat(s.trim()) }
}

/// A value of an XML or a list: `0x` and a hash, or a name.
fn named(s: &str) -> u32 {
    let s = s.trim();
    s.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| joaat(s))
}

enum Pick {
    Name(u32),
    Number(usize),
}

/// A path's steps: the member, and which item of it.
fn steps(path: &str) -> Result<Vec<(u32, Option<Pick>)>> {
    path.split('/')
        .map(|s| {
            let (name, pick) = match s.split_once('[') {
                None => (s, None),
                Some((n, p)) => {
                    let p = p.strip_suffix(']').with_context(|| format!("{path:?}: a `[` without its `]`"))?;
                    let pick = match p.strip_prefix('#') {
                        Some(i) => Pick::Number(i.parse().with_context(|| format!("{path:?}: {p} is not a number"))?),
                        None => Pick::Name(hash(p)),
                    };
                    (n, Some(pick))
                }
            };
            ensure!(!name.is_empty(), "{path:?} has an empty step");
            Ok((hash(name), pick))
        })
        .collect()
}

/// An array of the data that has items: its header, where they are and what one is.
#[derive(Clone)]
pub(super) struct Items {
    pub header: usize,
    ty: u8,
    pub refr: u64,
    pub count: usize,
    pub base: usize,
    pub stride: usize,
    pub el: Member,
}

impl Items {
    pub fn hashes(&self) -> bool {
        matches!(self.ty, 82 | 92) && matches!(self.el.ty, 74 | 75)
    }

    /// The header when it has `count` items at `off` of their region; without any it points nowhere, as the game's do.
    pub fn header(&self, count: usize, off: usize) -> Result<Vec<u8>> {
        if count == 0 {
            return Ok(vec![0; if self.ty == 82 { 12 } else { 16 }]);
        }
        let r = self.refr & 0xFF00_0000_0000_0000 | (off as u64) << 20 | self.refr & 0xF_FFFF;
        Ok(if self.ty == 82 {
            let n = u16::try_from(count).context("an array of this kind holds at most 65,535 items")?.to_le_bytes();
            [&r.to_le_bytes()[..], &n, &n].concat()
        } else {
            let n = (count as u32).to_le_bytes();
            [&n[..], &n, &r.to_le_bytes()].concat()
        })
    }
}

pub(super) struct Reader<'a> {
    pub doc: &'a Doc<'a>,
    /// per array (its header): the items by their names
    names: HashMap<usize, HashMap<u32, usize>>,
}

impl<'a> Reader<'a> {
    pub fn new(doc: &'a Doc<'a>) -> Reader<'a> {
        Reader { doc, names: HashMap::new() }
    }

    pub fn member(&self, t: u32, at: usize, name: u32) -> Result<(Member, usize)> {
        let (sz, list) = self.doc.structs.get(&t).context("a struct that is not in the schema")?;
        ensure!(at + *sz as usize <= self.doc.d.len(), "a struct past the end");
        let m = list.iter().find(|m| m.name == name && m.name != 0x100).with_context(|| format!("no member {name:08X} there"))?;
        Ok((*m, at + m.off as usize))
    }

    /// How many items an array has.
    fn count(&self, m: &Member, at: usize) -> Result<usize> {
        Ok(match m.ty {
            80 => m.extra as usize,
            82 => self.doc.num(at + 8, 2)? as usize,
            92 => self.doc.num(at, 4)? as usize,
            113 => self.doc.num(at + 16, 2)? as usize,
            _ => bail!("{:08X} is not an array", m.name),
        })
    }

    /// The array `m` of the struct `t` at `at`; an error when it has no items or what they are isn't known.
    pub fn items(&self, t: u32, m: &Member, at: usize) -> Result<Items> {
        let doc = self.doc;
        let count = self.count(m, at)?;
        ensure!(count > 0, "an empty list");
        let refr = match m.ty {
            80 => 0,
            82 => doc.ref_at(at)?,
            _ => doc.ref_at(at + 8)?,
        };
        let to = if m.ty == 80 { None } else { Some(doc.reference(refr)?.context("an array that is nowhere")?) };
        let el = match to {
            Some(to) if m.ty == 113 => Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: to.0 },
            _ => doc.structs.get(&t).and_then(|s| s.1.get(m.refi as usize)).filter(|e| e.name == 0x100).copied().context("an array of nothing known")?,
        };
        let stride = doc.stride(&el).context("an array of items without a size")?;
        let base = to.map_or(at, |x| x.1);
        ensure!(base + count * stride <= doc.d.len(), "an array past the end");
        Ok(Items { header: at, ty: m.ty, refr, count, base, stride, el })
    }

    pub fn list(&self, a: &Items) -> Result<Vec<u32>> {
        (0..a.count).map(|i| self.doc.num(a.base + i * a.stride, 4).map(|v| v as u32)).collect()
    }

    /// The struct a value is or points at.
    pub fn inside(&self, m: &Member, at: usize) -> Result<(u32, usize)> {
        match m.ty {
            5 => Ok((m.extra, at)),
            7 => self.doc.reference(self.doc.ref_at(at)?)?.map(|x| (x.0, x.1)).context("a reference to nothing"),
            t => bail!("a value of type {t} holds nothing"),
        }
    }

    fn name_at(&self, el: &Member, at: usize) -> Option<u32> {
        let (t, at) = self.inside(el, at).ok()?;
        let (m, at) = self.member(t, at, joaat("name")).ok()?;
        (matches!(m.ty, 74 | 75)).then(|| self.doc.num(at, 4).ok().map(|v| v as u32)).flatten()
    }

    fn find(&mut self, items: &Items, pick: &Pick) -> Result<usize> {
        let i = match pick {
            Pick::Number(i) => *i,
            Pick::Name(n) => {
                if !self.names.contains_key(&items.header) {
                    let mut map = HashMap::new();
                    for i in (0..items.count).rev() {
                        if let Some(n) = self.name_at(&items.el, items.base + i * items.stride) {
                            map.insert(n, i);
                        }
                    }
                    self.names.insert(items.header, map);
                }
                *self.names[&items.header].get(n).with_context(|| format!("no item {n:08X}: {OTHER}"))?
            }
        };
        ensure!(i < items.count, "item {i} of {}", items.count);
        Ok(i)
    }

    /// The item of the name `n` that is a struct of the type `kind`.
    fn find_kind(&self, items: &Items, n: u32, kind: u32) -> Result<usize> {
        let at = |i: usize| items.base + i * items.stride;
        (0..items.count).find(|&i| self.inside(&items.el, at(i)).is_ok_and(|s| s.0 == kind) && self.name_at(&items.el, at(i)) == Some(n)).with_context(|| format!("no item {n:08X} of the kind {kind:08X}: {OTHER}"))
    }

    /// What is at the end of `path`, from the struct `t` at `at`: the struct that has it, the member and where it is.
    fn go(&mut self, mut t: u32, mut at: usize, path: &str) -> Result<(u32, Member, usize)> {
        let steps = steps(path)?;
        let last = steps.len() - 1;
        for (i, (name, pick)) in steps.iter().enumerate() {
            let (mut m, mut p) = self.member(t, at, *name)?;
            if let Some(pick) = pick {
                let items = self.items(t, &m, p)?;
                p = items.base + self.find(&items, pick)? * items.stride;
                m = items.el;
            }
            if i == last {
                return Ok((t, m, p));
            }
            (t, at) = self.inside(&m, p)?;
        }
        bail!("an empty path")
    }

    /// The list at the end of `path`, which may be empty: its items then are to go where those of the same list of another item are.
    fn any_list(&mut self, root: u32, root_at: usize, path: &str) -> Result<Items> {
        let (t, m, at) = self.go(root, root_at, path)?;
        if self.count(&m, at)? > 0 {
            return self.items(t, &m, at);
        }
        ensure!(matches!(m.ty, 82 | 92), "a list that can't grow");
        let (open, close) = path.find('[').zip(path.find(']')).context("an empty list")?;
        let (list, rest) = (&path[..open], &path[close + 1..]);
        let (lt, lm, lat) = self.go(root, root_at, list)?;
        let of = self.items(lt, &lm, lat)?.count;
        for i in 0..of {
            let Ok((st, sm, sat)) = self.go(root, root_at, &format!("{list}[#{i}]{rest}")) else { continue };
            if (st, sm.name) != (t, m.name) {
                continue;
            }
            if let Ok(a) = self.items(st, &sm, sat) {
                return Ok(Items { header: at, count: 0, ..a });
            }
        }
        bail!("an empty list, and no other like it to go by")
    }

    /// The value at `at`, to be written: the member `m` of the struct `t`, or an item of an array in it.
    fn leaf(&self, t: u32, m: &Member, at: usize) -> Result<Leaf> {
        let len = size(m.ty).filter(|_| !matches!(m.ty, 7 | 82 | 92)).or_else(|| self.wide_name(t, m)).context("not a value")?;
        ensure!(at + len <= self.doc.d.len(), "a value past the end");
        Ok(Leaf { at, ty: m.ty, len, extra: m.extra })
    }

    /// The eight bytes of a member that names a picture or a model, or the sixteen of a short text, whose type isn't one of the
    /// known ones: shown as hex digits.
    fn wide_name(&self, t: u32, m: &Member) -> Option<usize> {
        let (len, members) = self.doc.structs.get(&t)?;
        let here = |x: &&Member| x.name != 0x100 && x.off == m.off && x.ty == m.ty;
        (size(m.ty).is_none() && m.ty != 5 && members.iter().any(|x| here(&x))).then_some(())?;
        let end = members.iter().filter(|x| x.name != 0x100 && x.off > m.off).map(|x| x.off).min().unwrap_or(*len);
        Some((end - m.off) as usize).filter(|n| matches!(n, 8 | 16))
    }
}

/// What the files change, in load order.
#[derive(Default)]
struct Changes {
    values: BTreeMap<usize, Vec<u8>>,
    lists: BTreeMap<usize, (Items, Vec<u32>)>,
}

// ---- an XML, read along with the data ----

/// An XML with something in it that this can't put into the data (items added that aren't hashes, or a mistake, which pso.rs
/// then says in words).
struct NotHere;
type Along<T> = std::result::Result<T, NotHere>;

struct Tag<'a> {
    name: &'a str,
    attrs: &'a str,
    close: bool,
    empty: bool,
}

struct Follow<'a, 'b> {
    rd: &'b Reader<'a>,
    text: &'b str,
    at: usize,
    out: Changes,
}

/// An attribute's value.
fn attr<'a>(attrs: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = attrs;
    loop {
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let end = after[1..].find(quote)? + 1;
        if key == name {
            return Some(&after[1..end]);
        }
        rest = &after[end + 1..];
    }
}

/// Whether a tag or type is the hash `h`: written as one, or its name.
fn is(text: &str, h: u32) -> bool {
    text.strip_prefix("_0x").and_then(|x| u32::from_str_radix(x, 16).ok()) == Some(h) || joaat(text) == h
}

impl<'b> Follow<'_, 'b> {
    /// The next tag, past white space and comments.
    fn tag(&mut self) -> Along<Tag<'b>> {
        loop {
            let rest = self.text[self.at..].trim_start();
            self.at = self.text.len() - rest.len();
            let skip = |end: &str| rest.find(end).map(|i| i + end.len()).ok_or(NotHere);
            if rest.starts_with("<!--") {
                self.at += skip("-->")?;
            } else if rest.starts_with("<?") {
                self.at += skip("?>")?;
            } else {
                break;
            }
        }
        let rest = self.text[self.at..].strip_prefix('<').ok_or(NotHere)?;
        let end = rest.find('>').ok_or(NotHere)?;
        self.at += end + 2;
        let inner = &rest[..end];
        let (inner, close) = inner.strip_prefix('/').map_or((inner, false), |i| (i, true));
        let (inner, empty) = inner.strip_suffix('/').map_or((inner, false), |i| (i, true));
        let (name, attrs) = inner.split_once(|c: char| c.is_whitespace()).unwrap_or((inner, ""));
        Ok(Tag { name, attrs, close, empty })
    }

    /// The next tag, which must open the member `name` (None: an array's item).
    fn open(&mut self, name: Option<u32>) -> Along<Tag<'b>> {
        let t = self.tag()?;
        let same = name.map_or(t.name == "Item", |h| is(t.name, h));
        (same && !t.close).then_some(t).ok_or(NotHere)
    }

    /// The end of the element `of`.
    fn close(&mut self, of: &Tag) -> Along<()> {
        if of.empty {
            return Ok(());
        }
        let t = self.tag()?;
        (t.close && t.name == of.name).then_some(()).ok_or(NotHere)
    }

    /// The text of the element `of`, and its end.
    fn text(&mut self, of: &Tag) -> Along<&'b str> {
        if of.empty {
            return Ok("");
        }
        let rest = &self.text[self.at..];
        let end = rest.find('<').ok_or(NotHere)?;
        self.at += end;
        self.close(of)?;
        let text = rest[..end].trim();
        (!text.contains('&')).then_some(text).ok_or(NotHere)
    }

    fn strukt(&mut self, t: u32, at: usize, depth: usize) -> Along<()> {
        let doc = self.rd.doc;
        let (sz, mems) = doc.structs.get(&t).ok_or(NotHere)?;
        if depth >= 64 || at + *sz as usize > doc.d.len() {
            return Err(NotHere);
        }
        for m in mems.iter().filter(|m| m.name != 0x100) {
            let next = || mems.iter().filter(|x| x.name != 0x100 && x.off > m.off).map(|x| x.off).min().unwrap_or(*sz);
            self.value(t, m, at + m.off as usize, &|| next().saturating_sub(m.off) as usize, Some(m.name), depth)?;
        }
        Ok(())
    }

    /// As `walk_value` of pso.rs goes.
    fn value(&mut self, t: u32, m: &Member, at: usize, room: &dyn Fn() -> usize, name: Option<u32>, depth: usize) -> Along<()> {
        let doc = self.rd.doc;
        let typed = |tag: &Tag, ty: u32| !tag.empty && attr(tag.attrs, "type").is_some_and(|s| is(s, ty));
        match m.ty {
            5 if doc.structs.contains_key(&m.extra) => {
                let tag = self.open(name)?;
                if !typed(&tag, m.extra) {
                    return Err(NotHere);
                }
                self.strukt(m.extra, at, depth + 1)?;
                self.close(&tag)
            }
            7 => match doc.reference(doc.ref_at(at).map_err(|_| NotHere)?).map_err(|_| NotHere)? {
                None => {
                    let tag = self.open(name)?;
                    attr(tag.attrs, "null").ok_or(NotHere)?;
                    self.close(&tag)
                }
                Some((ty, p, _)) if doc.structs.contains_key(&ty) => {
                    let tag = self.open(name)?;
                    if !typed(&tag, ty) {
                        return Err(NotHere);
                    }
                    self.strukt(ty, p, depth + 1)?;
                    self.close(&tag)
                }
                Some(_) => self.leaf(name, at, 0, 8, 0),
            },
            80 | 82 | 92 | 113 => {
                if self.rd.count(m, at).map_err(|_| NotHere)? == 0 {
                    let tag = self.open(name)?;
                    if attr(tag.attrs, "n") != Some("0") {
                        return Err(NotHere);
                    }
                    return self.close(&tag);
                }
                let Ok(a) = self.rd.items(t, m, at) else {
                    return self.leaf(name, at, 0, if matches!(m.ty, 80 | 113) { room() } else { 16 }, 0);
                };
                let tag = self.open(name)?;
                let n: usize = attr(tag.attrs, "n").and_then(|n| n.parse().ok()).ok_or(NotHere)?;
                if a.hashes() {
                    let mut now = Vec::new();
                    for _ in 0..n {
                        let item = self.open(None)?;
                        now.push(named(self.text(&item)?));
                    }
                    if now != self.rd.list(&a).map_err(|_| NotHere)? {
                        // none left is for pso.rs to refuse
                        if now.is_empty() {
                            return Err(NotHere);
                        }
                        self.out.lists.insert(at, (a, now));
                    }
                    return self.close(&tag);
                }
                if n != a.count {
                    return Err(NotHere);
                }
                for i in 0..n {
                    self.value(t, &a.el, a.base + i * a.stride, &|| a.stride, None, depth + 1)?;
                }
                self.close(&tag)
            }
            ty => match size(ty) {
                Some(len) => self.leaf(name, at, ty, len, m.extra),
                None => self.leaf(name, at, ty, room().min(doc.d.len().saturating_sub(at)), 0),
            },
        }
    }

    fn leaf(&mut self, name: Option<u32>, at: usize, ty: u8, len: usize, extra: u32) -> Along<()> {
        let tag = self.open(name)?;
        let text = self.text(&tag)?;
        let doc = self.rd.doc;
        // the ids of an array, beside its header: more of them are for pso.rs
        if let Some(ids) = attr(tag.attrs, "items") {
            let base = doc.reference(doc.ref_at(at + 8).map_err(|_| NotHere)?).map_err(|_| NotHere)?.ok_or(NotHere)?.1;
            let given = ids.split_whitespace().map(|x| u64::from_str_radix(x, 16).map(u64::swap_bytes)).collect::<std::result::Result<Vec<_>, _>>().map_err(|_| NotHere)?;
            let there = doc.d.get(base..base + 8 * given.len()).ok_or(NotHere)?;
            if doc.num(at, 4).ok() != Some(given.len() as u64) || there.chunks(8).zip(&given).any(|(b, g)| b != g.to_le_bytes()) {
                return Err(NotHere);
            }
        }
        let was = doc.d.get(at..at + len).ok_or(NotHere)?;
        let l = Leaf { at, ty, len, extra };
        if matches!(ty, 48 | 50) && doc.shown_before(&l).is_some_and(|s| s == text) {
            return Ok(());
        }
        let bytes = doc.parse_value(text, &l).map_err(|_| NotHere)?;
        if bytes != was {
            self.out.values.insert(at, bytes);
        }
        Ok(())
    }
}

// ---- writing ----

/// The regions that change, each as it will be; a region that grows goes to the end of the virtual block.
struct Regions<'a> {
    doc: &'a Doc<'a>,
    new: BTreeMap<usize, Vec<u8>>,
}

impl Regions<'_> {
    fn of(&self, at: usize) -> Result<(usize, usize)> {
        let i = self.doc.blocks.iter().position(|b| (b.1..b.1 + b.2).contains(&at)).context("a value outside the regions")?;
        Ok((i, at - self.doc.blocks[i].1))
    }
    fn get(&mut self, i: usize) -> &mut Vec<u8> {
        let (_, at, n) = self.doc.blocks[i];
        self.new.entry(i).or_insert_with(|| self.doc.d[at..at + n].to_vec())
    }
    fn put(&mut self, at: usize, bytes: &[u8]) -> Result<()> {
        let (i, o) = self.of(at)?;
        self.get(i).get_mut(o..o + bytes.len()).context("a value past its region")?.copy_from_slice(bytes);
        Ok(())
    }
    /// `bytes` at the end of region `i`; where they went.
    fn append(&mut self, i: usize, bytes: &[u8]) -> usize {
        let unit = self.doc.unit(i);
        let r = self.get(i);
        r.resize(r.len().next_multiple_of(unit), 0);
        let o = r.len();
        r.extend_from_slice(bytes);
        o
    }

    fn finish(self, virt: usize) -> Result<Vec<u8>> {
        let d = self.doc.d;
        let (mut out, mut tail, mut moved) = (d.to_vec(), Vec::new(), Vec::new());
        for (i, bytes) in self.new {
            let (_, at, n) = self.doc.blocks[i];
            if bytes.len() == n {
                out[at..at + n].copy_from_slice(&bytes);
                continue;
            }
            ensure!(bytes.len() <= u32::MAX as usize, "a region would pass 4 GiB");
            self.doc.whole(i, bytes.len())?;
            moved.push((i, virt + tail.len(), bytes.len()));
            tail.extend_from_slice(&bytes);
            tail.resize(tail.len().next_multiple_of(16), 0);
        }
        if moved.is_empty() {
            return Ok(out);
        }
        let physical = out.split_off(virt);
        out.extend_from_slice(&tail);
        out.extend_from_slice(&physical);
        let (mut out, nv) = super::one_block(out, virt + tail.len())?;
        let table = match u64::from_le_bytes(rd(d, 0x38)?) {
            p @ 0x5000_0000..0x6000_0000 => (p - 0x5000_0000) as usize,
            p => (p - 0x6000_0000) as usize + nv,
        };
        for (i, at, n) in moved {
            let rec = table + 16 * i;
            out[rec + 4..rec + 8].copy_from_slice(&(n as u32).to_le_bytes());
            out[rec + 8..rec + 16].copy_from_slice(&(0x5000_0000 + at as u64).to_le_bytes());
        }
        // the used size: a nonzero one would free what lies past it
        out[0x4E..0x50].fill(0);
        Ok(out)
    }
}

/// A copy of an item, the arrays in it copied too: what was where (its length), and where it went (a region, the place in it).
struct Made(Vec<(usize, usize, usize, usize)>);

impl Made {
    /// Copies the arrays that the struct `t` at `at` holds, and points the copy, at `to` of `region`, at them.
    #[allow(clippy::too_many_arguments)]
    fn arrays(&mut self, rd: &Reader, out: &mut Regions, t: u32, at: usize, region: usize, to: usize, depth: usize) -> Result<()> {
        ensure!(depth < 16, "an item that holds too much to copy");
        let members = &rd.doc.structs.get(&t).context("a struct that is not in the schema")?.1;
        for m in members.iter().filter(|m| m.name != 0x100) {
            let (p, q) = (at + m.off as usize, to + m.off as usize);
            match m.ty {
                5 if rd.doc.structs.contains_key(&m.extra) => self.arrays(rd, out, m.extra, p, region, q, depth + 1)?,
                82 | 92 => {
                    // one that is empty, or of a kind not known, stays as it is
                    let Ok(a) = rd.items(t, m, p) else { continue };
                    let (r, _) = out.of(a.base)?;
                    let o = out.append(r, &rd.doc.d[a.base..a.base + a.count * a.stride]);
                    self.0.push((a.base, a.count * a.stride, r, o));
                    let h = a.header(a.count, o)?;
                    out.get(region)[q..q + h.len()].copy_from_slice(&h);
                    if a.el.ty == 5 {
                        for i in 0..a.count {
                            self.arrays(rd, out, a.el.extra, a.base + i * a.stride, r, o + i * a.stride, depth + 1)?;
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn place(&self, at: usize, len: usize) -> Result<(usize, usize)> {
        self.0.iter().find(|p| at >= p.0 && at + len <= p.0 + p.1).map(|p| (p.2, p.3 + at - p.0)).context("something the copy shares with the item it is of")
    }
}

type Added = BTreeMap<usize, (Items, Vec<u8>)>;

fn copy(rd: &mut Reader, out: &mut Regions, added: &mut Added, (root, root_at): (u32, usize), c: &CopyOf) -> Result<()> {
    let (t, m, at) = rd.go(root, root_at, &c.r#in)?;
    let items = rd.items(t, &m, at)?;
    ensure!(matches!(items.ty, 82 | 92), "{} can't have more items", c.r#in);
    let new = hash(&c.r#as);
    ensure!(rd.find(&items, &Pick::Name(new)).is_err(), "there is an item {} already", c.r#as);
    let of = match c.of.split_once(':') {
        Some((n, kind)) => rd.find_kind(&items, hash(n), hash(kind))?,
        None => rd.find(&items, &Pick::Name(hash(&c.of)))?,
    };
    let from = items.base + of * items.stride;
    let (st, sat) = rd.inside(&items.el, from)?;
    let len = rd.doc.structs.get(&st).context("a struct that is not in the schema")?.0 as usize;
    let (r, _) = out.of(sat)?;
    let o = out.append(r, &rd.doc.d[sat..sat + len]);
    let mut made = Made(vec![(sat, len, r, o)]);
    made.arrays(rd, out, st, sat, r, o, 0)?;
    for (path, v) in std::iter::once(("name".to_string(), format!("0x{new:08X}"))).chain(c.values.clone()) {
        let mut one = || -> Result<()> {
            let (t, m, at) = rd.go(st, sat, &path)?;
            let leaf = rd.leaf(t, &m, at)?;
            let (r, o) = made.place(at, leaf.len)?;
            let bytes = rd.doc.parse_value(&v, &leaf)?;
            out.get(r)[o..o + leaf.len].copy_from_slice(&bytes);
            Ok(())
        };
        one().with_context(|| path.clone())?;
    }
    for (path, now) in &c.lists {
        let mut one = || -> Result<()> {
            let (t, m, at) = rd.go(st, sat, path)?;
            let a = rd.items(t, &m, at)?;
            ensure!(a.hashes() && !now.is_empty(), "not a list of hashes");
            let (hr, ho) = made.place(at, 16)?;
            let (r, _) = out.of(a.base)?;
            let o = out.append(r, &now.iter().flat_map(|v| named(v).to_le_bytes()).collect::<Vec<u8>>());
            let h = a.header(now.len(), o)?;
            out.get(hr)[ho..ho + h.len()].copy_from_slice(&h);
            Ok(())
        };
        one().with_context(|| path.clone())?;
    }
    // last, as the copy now is: the array, with it at the end
    let list = &mut added.entry(items.header).or_insert_with(|| (items.clone(), rd.doc.d[items.base..items.base + items.count * items.stride].to_vec())).1;
    if items.el.ty == 5 {
        list.extend_from_slice(&out.get(r)[o..o + len]);
    } else {
        let was = rd.doc.ref_at(from)?;
        list.extend_from_slice(&(was & 0xFF00_0000_0000_0000 | (o as u64) << 20 | was & 0xF_FFFF).to_le_bytes());
    }
    Ok(())
}

/// The records at an item's root list by their type and name.
fn named_records(rd: &Reader, a: &Items) -> std::collections::HashSet<(u32, u32)> {
    (0..a.count).filter_map(|i| Some((rd.inside(&a.el, a.base + i * a.stride).ok()?.0, rd.name_at(&a.el, a.base + i * a.stride)?))).collect()
}

/// The root's list of records.
fn root_records(rd: &Reader, (t, at): (u32, usize)) -> Result<Items> {
    let m = rd.doc.structs.get(&t).context("a root that is not in the schema")?.1.iter().find(|m| m.ty == 92 && m.name != 0x100).context("a root without a list")?;
    let a = rd.items(t, m, at + m.off as usize)?;
    ensure!(a.el.ty == 7, "the root's list is not one of records");
    Ok(a)
}

/// The names of the records of `other` that `list` has already, of the same type (both decoded, with the size of their virtual blocks).
pub fn same_records(list: (&[u8], u64), other: (&[u8], u64)) -> Result<Vec<u32>> {
    let of = |(d, virt): (&[u8], u64)| -> Result<std::collections::HashSet<(u32, u32)>> {
        let doc = Doc::parse(d, virt)?.context("not a PSO resource")?;
        let (root, at, _) = doc.root.context("a PSO resource without a root")?;
        let rd = Reader::new(&doc);
        Ok(named_records(&rd, &root_records(&rd, (root, at))?))
    };
    let (list, other) = (of(list)?, of(other)?);
    Ok(other.intersection(&list).map(|n| n.1).collect())
}

/// No region of the game's resources is larger.
const REGION: usize = 1 << 20;

/// Puts every record of `other`'s root list behind those of the document's own: its regions go to the ends of the
/// document's of the same type, and what points into them is moved along. `there`: they may be in the list already.
fn records(rd: &Reader, out: &mut Regions, added: &mut Added, (root, root_at): (u32, usize), other: &Doc, there: bool) -> Result<()> {
    let doc = rd.doc;
    let from = Reader::new(other);
    let (ot, oat, oblock) = other.root.context("no root")?;
    ensure!(ot == root, "a resource of another kind");
    let (mine, theirs) = (root_records(rd, (root, root_at))?, root_records(&from, (ot, oat))?);
    ensure!(there || named_records(rd, &mine).is_disjoint(&named_records(&from, &theirs)), "a record of it is in the list already: a new car with another name helps");
    let alike = |a: &Member, b: &Member| (a.name, a.off, a.ty, a.refi, a.extra) == (b.name, b.off, b.ty, b.refi, b.extra);

    // each region of the other: where it goes
    let mut to: HashMap<usize, (usize, usize)> = HashMap::new();
    for (i, &(t, at, n)) in other.blocks.iter().enumerate() {
        // the root, and its list, which is made longer below
        if n == 0 || i + 1 == oblock || (at..at + n).contains(&theirs.base) {
            continue;
        }
        let t = match other.structs.get(&t) {
            Some((size, members)) => {
                let same = |u: u32| doc.structs.get(&u).is_some_and(|s| s.0 == *size && s.1.len() == members.len() && s.1.iter().zip(members).all(|(a, b)| alike(a, b)));
                // structs without a name are numbered in each file by itself
                let found = Some(t).filter(|&t| same(t)).or_else(|| doc.structs.keys().copied().filter(|&u| t < 0x1_0000 && u < 0x1_0000 && same(u)).min());
                found.with_context(|| format!("a record {t:08X} laid out in another way: {OTHER}"))?
            }
            None => t,
        };
        let len = |out: &Regions, k: usize| out.new.get(&k).map_or(doc.blocks[k].2, |b| b.len());
        let of: Vec<usize> = (0..doc.blocks.len()).filter(|&k| doc.blocks[k].0 == t && doc.blocks[k].2 > 0 && k + 1 != doc.root.unwrap().2).collect();
        let k = of.iter().copied().find(|&k| len(out, k) + n + 16 <= REGION).or(of.iter().copied().min_by_key(|&k| len(out, k))).with_context(|| format!("no place for a record {t:08X}"))?;
        let o = out.append(k, &other.d[at..at + n]);
        to.insert(i, (k, o));
    }
    let moved = |r: u64| -> Result<u64> {
        if r << 8 == 0 {
            return Ok(r);
        }
        let (b, off) = ((r & 0xF_FFFF) as usize, (r >> 20 & 0xF_FFFF_FFFF) as usize);
        let &(k, o) = b.checked_sub(1).and_then(|b| to.get(&b)).context("a record that points out of its resource")?;
        Ok(r & 0xFF00_0000_0000_0000 | ((o + off) as u64) << 20 | (k + 1) as u64)
    };
    // where the pointers of a struct are
    fn pointers(doc: &Doc, t: u32, at: usize, out: &mut Vec<usize>) -> Result<()> {
        let (size, members) = doc.structs.get(&t).context("a struct that is not in the schema")?;
        for m in members.iter().filter(|m| m.name != 0x100) {
            let p = at + m.off as usize;
            let next = members.iter().filter(|x| x.name != 0x100 && x.off > m.off).map(|x| x.off).min().unwrap_or(*size);
            match m.ty {
                5 if doc.structs.contains_key(&m.extra) => pointers(doc, m.extra, p, out)?,
                7 | 66 | 67 | 82 => out.push(p),
                92 => out.push(p + 8),
                // a short text is kept in the field itself
                68 if doc.d.get(p + 15).is_some_and(|b| b & 0x80 == 0) => out.push(p),
                68 => {}
                80 | 83 => {
                    let el = members.get(m.refi as usize).context("an array of nothing known")?;
                    match el.ty {
                        5 => {
                            let s = doc.structs.get(&el.extra).context("a struct that is not in the schema")?.0 as usize;
                            (0..m.extra as usize).try_for_each(|i| pointers(doc, el.extra, p + i * s, out))?;
                        }
                        7 => out.extend((0..m.extra as usize).map(|i| p + 8 * i)),
                        t => ensure!(size_known(t), "an array of a kind that can't be moved ({t})"),
                    }
                }
                // a kind not known could be a pointer: fine while there is nothing in it
                t => ensure!(size_known(t) || doc.d.get(p..at + next as usize).is_some_and(|b| b.iter().all(|x| *x == 0)), "a member of a kind that can't be moved ({t})"),
            }
        }
        Ok(())
    }
    // 77 to 79 are names, a picture's or a model's, 99 to 104 sets of flags
    fn size_known(t: u8) -> bool {
        size(t).is_some() || matches!(t, 5 | 77..=79 | 99..=104)
    }
    for (i, &(t, at, n)) in other.blocks.iter().enumerate() {
        let Some(&(k, o)) = to.get(&i) else { continue };
        let mut ps = Vec::new();
        match t {
            7 | 66 | 67 | 82 => ps.extend((0..n / if t == 82 { 16 } else { 8 }).map(|j| at + j * if t == 82 { 16 } else { 8 })),
            68 => ps.extend((0..n / 16).map(|j| at + 16 * j).filter(|p| other.d[p + 15] & 0x80 == 0)),
            92 => ps.extend((0..n / 16).map(|j| at + 16 * j + 8)),
            _ => {
                if let Some(s) = other.structs.get(&t).filter(|s| s.0 > 0) {
                    (0..n / s.0 as usize).try_for_each(|j| pointers(other, t, at + j * s.0 as usize, &mut ps))?;
                }
            }
        }
        for p in ps {
            let r = moved(other.ref_at(p)?)?;
            out.get(k)[o + p - at..o + p - at + 8].copy_from_slice(&r.to_le_bytes());
        }
    }
    let whole = &mut added.entry(mine.header).or_insert_with(|| (mine.clone(), doc.d[mine.base..mine.base + mine.count * mine.stride].to_vec())).1;
    for i in 0..theirs.count {
        whole.extend_from_slice(&moved(other.ref_at(theirs.base + 8 * i)?)?.to_le_bytes());
    }
    Ok(())
}

/// `d` (`virt` bytes of virtual block) with the changes of `files` (what each is called, whether it is an XML, and its text,
/// in load order); None when one of the XMLs changes more than this puts in.
pub fn apply(d: &[u8], virt: u64, files: &[(String, bool, String)]) -> Result<Option<Vec<u8>>> {
    let doc = Doc::parse(d, virt)?.filter(|_| !d.starts_with(b"PSIN")).context("not a PSO resource")?;
    let (root, root_at, block) = doc.root.context("a PSO resource without a root")?;
    let mut rd = Reader::new(&doc);
    let (mut changes, mut copies, mut more) = (Changes::default(), BTreeMap::new(), Vec::new());
    for (name, xml, text) in files {
        if *xml {
            let mut f = Follow { rd: &rd, text, at: 0, out: Changes::default() };
            let mut all = || -> Along<()> {
                let top = f.open(Some(root))?;
                if attr(top.attrs, "block") != Some(block.to_string().as_str()) {
                    return Err(NotHere);
                }
                f.strukt(root, root_at, 0)?;
                f.close(&top)?;
                f.text[f.at..].trim().is_empty().then_some(()).ok_or(NotHere)
            };
            if all().is_err() {
                return Ok(None);
            }
            changes.values.extend(f.out.values);
            changes.lists.extend(f.out.lists);
            continue;
        }
        let e: Edits = serde_json::from_str(text).with_context(|| format!("reading {name}"))?;
        for r in &e.records {
            let at = std::path::Path::new(name).parent().unwrap_or(std::path::Path::new("")).join(r);
            let bytes = std::fs::read(&at).with_context(|| format!("{name}: reading {}", at.display()))?;
            let (bytes, virt) = vicerpf_core::write::virtual_tag(bytes);
            let bytes = vicerpf_core::write::dep_tags(vicerpf_core::write::like_tag(bytes).0).0;
            more.push((at.display().to_string(), virt.unwrap_or(bytes.len() as u64), bytes));
        }
        for c in e.copies {
            // what a later mod makes under the same name is the one that counts
            copies.insert((c.r#in.clone(), hash(&c.r#as)), (name, c));
        }
        for l in &e.lists {
            let mut one = || -> Result<()> {
                let a = rd.any_list(root, root_at, &l.at)?;
                ensure!(a.hashes(), "not a list of hashes");
                ensure!(rd.list(&a)? == l.was.iter().map(|s| named(s)).collect::<Vec<_>>(), "{OTHER}");
                let mut now: Vec<u32> = l.now.iter().map(|s| named(s)).collect();
                // two mods that each only add to a list (stickers to a shop's): it gets what both add
                if let Some((_, other)) = changes.lists.get(&a.header).filter(|o| o.1.len() > l.was.len() && now.len() > l.was.len()) {
                    let was: Vec<u32> = l.was.iter().map(|s| named(s)).collect();
                    if other.starts_with(&was) && now.starts_with(&was) {
                        let more: Vec<u32> = now[was.len()..].iter().filter(|n| !other.contains(n)).copied().collect();
                        now = [&other[..], &more].concat();
                    }
                }
                changes.lists.insert(a.header, (a, now));
                Ok(())
            };
            one().with_context(|| format!("{name}: {}", l.at))?;
        }
        for v in &e.values {
            let mut one = || -> Result<()> {
                let (t, m, at) = rd.go(root, root_at, &v.at)?;
                let leaf = rd.leaf(t, &m, at)?;
                ensure!(doc.parse_value(&v.was, &leaf)? == doc.d[at..at + leaf.len], "{OTHER}");
                changes.values.insert(at, doc.parse_value(&v.now, &leaf)?);
                Ok(())
            };
            one().with_context(|| format!("{name}: {}", v.at))?;
        }
    }

    let mut out = Regions { doc: &doc, new: BTreeMap::new() };
    let mut added = Added::new();
    for (name, c) in copies.values() {
        copy(&mut rd, &mut out, &mut added, (root, root_at), c).with_context(|| format!("{name}: {} as {}", c.of, c.r#as))?;
    }
    for (name, virt, bytes) in &more {
        let mut one = || -> Result<()> { records(&rd, &mut out, &mut added, (root, root_at), &Doc::parse(bytes, *virt)?.context("not a PSO resource")?, false) };
        one().with_context(|| format!("{name}, into the list"))?;
    }
    // an array that has items added is whole in its new place: what is changed in its old one goes there too
    let mut moved = Vec::new();
    for (a, bytes) in added.into_values() {
        let (r, _) = out.of(a.base)?;
        let o = out.append(r, &bytes);
        out.put(a.header, &a.header(bytes.len() / a.stride, o)?)?;
        moved.push((a.base, a.count * a.stride, r, o));
    }
    let put = |out: &mut Regions, at: usize, bytes: &[u8]| -> Result<()> {
        if let Some(m) = moved.iter().find(|m| (m.0..m.0 + m.1).contains(&at)) {
            let o = m.3 + at - m.0;
            out.get(m.2)[o..o + bytes.len()].copy_from_slice(bytes);
        }
        out.put(at, bytes)
    };
    for (a, now) in changes.lists.into_values() {
        let bytes: Vec<u8> = now.iter().flat_map(|v| v.to_le_bytes()).collect();
        let off = if now.len() <= a.count {
            put(&mut out, a.base, &bytes)?;
            (a.refr >> 20 & 0xF_FFFF_FFFF) as usize
        } else {
            let (r, _) = out.of(a.base)?;
            out.append(r, &bytes)
        };
        let h = a.header(now.len(), off)?;
        put(&mut out, a.header, &h)?;
    }
    for (at, bytes) in changes.values {
        put(&mut out, at, &bytes)?;
    }
    out.finish(virt as usize).map(Some)
}

#[cfg(test)]
mod tests {
    use super::super::{apply as whole, resource::tests::resource, to_xml};
    use super::*;
    use crate::psin::Dict;

    /// Items as the vehicles' file has them: references to structs with a name, a list of hashes, and an array of structs
    /// in it that hold a list of their own.
    fn sample() -> (Vec<u8>, u64, String) {
        let name = joaat("name");
        let part: &[_] = &[(0x51, 0, 33, 0, 0), (0x52, 8, 82, 2, 0), (0x100, 0, 74, 0, 0)];
        let item: &[_] = &[(name, 0, 74, 0, 0), (0x53, 4, 21, 0, 0), (0x54, 8, 82, 4, 0), (0x55, 24, 82, 5, 0), (0x100, 0, 74, 0, 0), (0x100, 0, 5, 0, 0xA2)];
        let top: &[_] = &[(0x61, 0, 21, 0, 0), (0x63, 8, 82, 2, 0), (0x100, 0, 7, 0, 0)];
        let array = |region: u64, off: u64, n: u8| [(off << 20 | region).to_le_bytes(), [n, 0, n, 0, 0, 0, 0, 0]].concat();
        // the hashes: 1 2 (of item 0), 3 4 5 (of item 1), 6 (of item 1's part), 7 (of item 0's)
        let hashes: Vec<u8> = (1u32..8).flat_map(|n| n.to_le_bytes()).collect();
        let a_part = |v: f32, list: Vec<u8>| [&v.to_le_bytes()[..], &[0; 4], &list].concat();
        let parts = [a_part(1.5, array(1, 24, 1)), a_part(2.5, array(1, 20, 1))].concat();
        let an_item = |n: u32, v: u32, list: Vec<u8>, part: Vec<u8>| [&n.to_le_bytes()[..], &v.to_le_bytes(), &list, &part].concat();
        let items = [an_item(0xAAAA, 10, array(1, 0, 2), array(2, 0, 1)), an_item(0xBBBB, 20, array(1, 8, 3), array(2, 24, 1))].concat();
        let refs: Vec<u8> = [3u64, 40 << 20 | 3].iter().flat_map(|r| r.to_le_bytes()).collect();
        let root = [&5u32.to_le_bytes()[..], &[0; 4], &array(4, 0, 2)].concat();
        let (mut d, virt) = resource(&[(0xA1, 40, item), (0xA2, 24, part), (0xB2, 24, top)], (0xE1, &[(1, 0x71)]), &[(0xC1, hashes), (0xA2, parts), (0xA1, items), (0xC3, refs), (0xB2, root)], 5);
        d[0x4E] = 1;
        let x = read(&d, virt, d.len());
        (d, virt, x)
    }

    /// The XML of `d`, made from a resource of `was` bytes of which `virt` virtual.
    fn read(d: &[u8], virt: u64, was: usize) -> String {
        let none = |_: u32| None;
        to_xml(d, (d.len() - (was - virt as usize)) as u64, &Dict(&none)).unwrap().unwrap()
    }
    fn put(d: &[u8], virt: u64, files: &[(bool, &str)]) -> Result<Option<Vec<u8>>> {
        apply(d, virt, &files.iter().enumerate().map(|(i, f)| (format!("file {i}"), f.0, f.1.to_string())).collect::<Vec<_>>())
    }

    /// What a record holds, pointers followed: the same for a record and its copy in another file.
    fn told(doc: &Doc, t: u32, at: usize, deep: usize, out: &mut String) {
        use std::fmt::Write;
        let rd = Reader::new(doc);
        let (size, members) = &doc.structs[&t];
        for m in members.iter().filter(|m| m.name != 0x100) {
            let p = at + m.off as usize;
            let next = members.iter().filter(|x| x.name != 0x100 && x.off > m.off).map(|x| x.off).min().unwrap_or(*size);
            let follow = |r: u64, out: &mut String| match doc.reference(r).unwrap() {
                Some((u, q, _)) if doc.structs.contains_key(&u) && deep < 20 => told(doc, u, q, deep + 1, out),
                Some((_, q, end)) => write!(out, "{:x?}", &doc.d[q..doc.d[q..end].iter().position(|b| *b == 0).map_or(end, |n| q + n)]).unwrap(),
                None => out.push('-'),
            };
            match m.ty {
                5 if doc.structs.contains_key(&m.extra) => told(doc, m.extra, p, deep + 1, out),
                7 | 66 | 67 => follow(doc.ref_at(p).unwrap(), out),
                68 if doc.d[p + 15] & 0x80 == 0 => follow(doc.ref_at(p).unwrap(), out),
                82 | 92 => {
                    if let Ok(a) = rd.items(t, m, p) {
                        for i in 0..a.count {
                            let q = a.base + i * a.stride;
                            match a.el.ty {
                                5 => told(doc, a.el.extra, q, deep + 1, out),
                                7 => follow(doc.ref_at(q).unwrap(), out),
                                66 | 67 | 82 | 92 => {}
                                _ => write!(out, "{:x?}", &doc.d[q..q + a.stride]).unwrap(),
                            }
                        }
                    }
                }
                _ => write!(out, "{:x?}", &doc.d[p..at + next as usize]).unwrap(),
            }
        }
    }

    /// Every vehicle's records put into the game's list once more (VICERPF_GAME_DIR): they are at its end, and hold what they
    /// did.
    #[test]
    #[ignore = "needs the game"]
    fn every_vehicle_goes_into_the_list() {
        let (dir, ctx) = crate::tests::game().unwrap();
        let (a, _) = ctx.open(&format!("{}/packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf", dir.display())).unwrap();
        let find = |n: u64| a.entries.iter().find(|e| e.name == n && e.virt > 0).map(|e| (a.read(&ctx.exe, e).unwrap(), e.virt));
        let name = vicerpf_core::hash::name64;
        let (list, virt) = find(name("lights_and_vehicleinfo")).unwrap();
        let doc = Doc::parse(&list, virt).unwrap().unwrap();
        let (root, root_at, _) = doc.root.unwrap();
        let names = std::env::var("VICERPF_VEHICLES").unwrap();
        let (mut n, mut bad) = (0, Vec::new());
        for v in names.split_whitespace() {
            let Some((d, dv)) = find(name(&format!("{v}/vehicleinfo"))) else { continue };
            n += 1;
            let labels = crate::pso::handling::labels(&d, dv).unwrap();
            if labels.iter().any(|l| l.is_none()) {
                println!("{v}: labels {labels:x?}");
            }
            let one = || -> Result<()> {
                let other = Doc::parse(&d, dv)?.context("no document")?;
                let rd = Reader::new(&doc);
                let mut out = Regions { doc: &doc, new: BTreeMap::new() };
                let mut added = Added::new();
                records(&rd, &mut out, &mut added, (root, root_at), &other, true)?;
                let (a, bytes) = added.into_values().next().context("nothing")?;
                let (r, _) = out.of(a.base)?;
                let o = out.append(r, &bytes);
                out.put(a.header, &a.header(bytes.len() / a.stride, o)?)?;
                let made = out.finish(virt as usize)?;
                let made_doc = Doc::parse(&made, made.len() as u64 - (list.len() as u64 - virt))?.context("no document")?;
                let of = |doc: &Doc| -> Vec<String> {
                    let (t, at, _) = doc.root.unwrap();
                    let m = doc.structs[&t].1.iter().find(|m| m.ty == 92 && m.name != 0x100).unwrap();
                    let a = Reader::new(doc).items(t, m, at + m.off as usize).unwrap();
                    (0..a.count).map(|i| { let (u, q) = Reader::new(doc).inside(&a.el, a.base + 8 * i).unwrap(); let mut s = String::new(); told(doc, u, q, 0, &mut s); s }).collect()
                };
                let (mine, all) = (of(&other), of(&made_doc));
                ensure!(all.ends_with(&mine) && all.len() == a.count + mine.len(), "not the same records");
                Ok(())
            };
            if let Err(e) = one() {
                bad.push(format!("{v}: {e:#}"));
            }
        }
        println!("{n} vehicles, {} fail: {bad:#?}", bad.len());
        assert!(n > 0 && bad.is_empty());
    }

    #[test]
    fn values_lists_and_copies_of_named_items() {
        let (d, virt, x) = sample();
        let name = format!("_0x{:08X}", joaat("name"));
        // a value, by the name of the item, and a list that grows; another mod's beside them
        let one = r#"{"values":[{"at":"00000063[0000AAAA]/00000053","was":"10","now":"11"}],"lists":[{"at":"00000063[#1]/00000054","was":["0x3","0x4","0x5"],"now":["0x3","0x4","0x5","0x9"]}]}"#;
        let two = r#"{"values":[{"at":"00000063[0000BBBB]/00000055[#0]/00000051","was":"2.5","now":"4"}],"lists":[{"at":"00000063[#0]/00000054","was":["0x1","0x2"],"now":["0x8"]}]}"#;
        let e = put(&d, virt, &[(false, one), (false, two)]).unwrap().unwrap();
        let item = |v: &str| format!("        <Item>0x{v:0>8}</Item>\n");
        let list = |n: usize, l: &[&str]| format!("n=\"{n}\">\n{}", l.iter().map(|v| item(v)).collect::<String>());
        let want = x.replace(">10<", ">11<").replace(">2.5<", ">4<").replace(&list(3, &["3", "4", "5"]), &list(4, &["3", "4", "5", "9"])).replace(&list(2, &["1", "2"]), &list(1, &["8"]));
        let (got, want) = (read(&e, virt, d.len()).replace("  ", ""), want.replace("  ", ""));
        assert!(want != x.replace("  ", "") && want.contains(">0x00000009<") && want.contains("n=\"4\""), "{x}");
        assert_eq!(got, want);
        // two that add to one list: both; one that changes it: the later one's
        let add = |now: &str| format!(r#"{{"lists":[{{"at":"00000063[#1]/00000054","was":["0x3","0x4","0x5"],"now":[{now}]}}]}}"#);
        let both = |a: &str, b: &str| read(&put(&d, virt, &[(false, &add(a)), (false, &add(b))]).unwrap().unwrap(), virt, d.len()).replace("  ", "");
        assert!(both(r#""0x3","0x4","0x5","0x9""#, r#""0x3","0x4","0x5","0xA","0x9""#).contains(&list(5, &["3", "4", "5", "9", "A"]).replace("  ", "")));
        assert!(both(r#""0x3","0x4","0x5","0x9""#, r#""0x3","0x4""#).contains(&list(2, &["3", "4"]).replace("  ", "")));
        // a copy under another name, with values and a list of its own; the one it is of stays
        let copy = r#"{"copies":[{"in":"00000063","of":"0000BBBB","as":"0000CCCC","values":{"00000055[#0]/00000051":"9"},"lists":{"00000055[#0]/00000052":["0xD","0xE"]}}],"values":[{"at":"00000063[0000AAAA]/00000053","was":"10","now":"12"}]}"#;
        let e = put(&d, virt, &[(false, copy)]).unwrap().unwrap();
        let y = read(&e, virt, d.len());
        assert!(y.contains("n=\"3\">\n    <Item type=\"_0x000000A1\">") && y.contains(">12<") && e[0x4E..0x50] == [0, 0], "{y}");
        let items: Vec<&str> = y.split("\n    <Item ").skip(1).collect();
        let own: Vec<&str> = x.split("\n    <Item ").skip(1).collect();
        assert_eq!(items[1].trim_end(), own[1].split("\n  </_0x00000063>").next().unwrap());
        assert!(items[2].contains(&format!("<{name}>0x0000CCCC<")) && items[2].contains(">20<") && items[2].contains(">0x00000003<") && items[2].contains("<_0x00000051>9<") && items[2].contains(">0x0000000D<") && items[2].contains(">0x0000000E<"), "{y}");
        // the kind told too: the same copy, and an error for another kind
        assert_eq!(put(&d, virt, &[(false, &copy.replace("\"of\":\"0000BBBB\"", "\"of\":\"0000BBBB:000000A1\""))]).unwrap().unwrap(), e);
        assert!(put(&d, virt, &[(false, &copy.replace("\"of\":\"0000BBBB\"", "\"of\":\"0000BBBB:000000A2\""))]).is_err());
        // what the game doesn't have as the file says: another version
        for bad in [one.replace("\"10\"", "\"99\""), one.replace("\"0x5\"]", "\"0x6\"]"), one.replace("0000AAAA", "0000DDDD")] {
            let err = format!("{:#}", put(&d, virt, &[(false, &bad)]).unwrap_err());
            assert!(err.contains("another version of the game"), "{err}");
        }
        assert!(format!("{:#}", put(&d, virt, &[(false, &copy.replace("0000CCCC", "0000AAAA"))]).unwrap_err()).contains("already"));
    }

    /// Every region of structs is a whole number of them, as in the game's own files: it walks each from its first
    /// byte to its last by the struct's size. (An added lamp of 40 bytes at a multiple of 16 crashed it, 2026-12-20.)
    #[test]
    fn what_is_added_starts_where_a_struct_would() {
        let (d, virt, _) = sample();
        let whole_regions = |e: &[u8]| {
            let doc = Doc::parse(e, (e.len() - (d.len() - virt as usize)) as u64).unwrap().unwrap();
            for (i, b) in doc.blocks.iter().enumerate() {
                assert!(doc.structs.get(&b.0).is_none_or(|s| b.2 % s.0 as usize == 0), "region {} of {} bytes", i + 1, b.2);
            }
            doc.blocks.iter().map(|b| b.2).collect::<Vec<_>>()
        };
        assert_eq!(whole_regions(&d)[1..3], [48, 80]);
        // one copy, then three: regions of 40 and 24 bytes each, of which an odd number isn't a multiple of 16
        let copy = |n: u32| format!(r#"{{"in":"00000063","of":"0000BBBB","as":"0000CC{n:02X}"}}"#);
        for n in 1..4u32 {
            let e = put(&d, virt, &[(false, &format!(r#"{{"copies":[{}]}}"#, (0..n).map(copy).collect::<Vec<_>>().join(",")))]).unwrap().unwrap();
            assert_eq!(whole_regions(&e)[1..3], [48 + 24 * n as usize, 80 + 40 * n as usize]);
        }
    }

    /// Nothing lies across the line between a virtual block's whole 64 KiB parts and its rest: the game has two pieces of
    /// memory there. (The lamps of a converted car did, and crashed it, 2026-12-20.)
    #[test]
    fn what_is_added_stays_in_one_piece_of_memory() {
        let (d, virt, x) = sample();
        // so many that the moved regions pass 64 KiB somewhere, at a place that differs each time
        for n in [700u32, 900, 1100, 1700] {
            let copies: Vec<String> = (0..n).map(|k| format!(r#"{{"in":"00000063","of":"0000BBBB","as":"{:08X}"}}"#, 0x10000 + k)).collect();
            let e = put(&d, virt, &[(false, &format!(r#"{{"copies":[{}]}}"#, copies.join(",")))]).unwrap().unwrap();
            let nv = e.len() - (d.len() - virt as usize);
            assert!(nv > 0x1_0000 && nv % 0x1_0000 == 0 && e[0x4E..0x50] == [0, 0], "{nv:x}");
            assert_eq!(crate::pso::across(&e, nv as u64), None);
            // cut off where the data ends, as it was: it can lie across, and is told
            let doc = Doc::parse(&e, nv as u64).unwrap().unwrap();
            let end = doc.blocks.iter().filter(|b| b.1 < nv).map(|b| b.1 + b.2).max().unwrap().next_multiple_of(16);
            let cut = [&e[..end], &e[nv..]].concat();
            let line = end & !0xFFFF;
            let on = doc.blocks.iter().position(|b| b.1 < line && line < b.1 + b.2).map(|i| i + 1);
            assert_eq!(crate::pso::across(&cut, end as u64), on);
            assert!(on.is_some(), "{n}: the test has to make one");
        }
        assert!(!x.is_empty() && crate::pso::across(&d, virt).is_none());
    }

    #[test]
    fn a_list_is_emptied_and_an_empty_one_filled() {
        let (d, virt, x) = sample();
        let change = |at: &str, was: &str, now: &str| format!(r#"{{"lists":[{{"at":"{at}","was":[{was}],"now":[{now}]}}]}}"#);
        let gone = put(&d, virt, &[(false, &change("00000063[0000AAAA]/00000054", r#""0x1","0x2""#, ""))]).unwrap().unwrap();
        let y = read(&gone, virt, d.len());
        assert!(x.matches("<_0x00000054 n=\"0\"").count() == 0 && y.matches("<_0x00000054 n=\"0\"").count() == 1 && !y.contains(">0x00000001<"), "{y}");
        // and back: it comes to lie with the other item's
        let back = change("00000063[0000AAAA]/00000054", "", r#""0x1","0x2""#);
        assert_eq!(read(&put(&gone, virt, &[(false, &back)]).unwrap().unwrap(), virt, d.len()), x);
        // it isn't empty in the game
        assert!(format!("{:#}", put(&d, virt, &[(false, &back)]).unwrap_err()).contains("another version of the game"));
    }

    #[test]
    fn an_xml_read_along_is_as_one_read_whole() {
        let (d, virt, x) = sample();
        assert_eq!(put(&d, virt, &[(true, &x)]).unwrap().unwrap(), d);
        let y = x.replace(">10<", ">17<").replace(">1.5<", ">-3<").replace("        <Item>0x00000005</Item>\n", "        <Item>0x00000005</Item>\n        <Item>name</Item>\n").replace("n=\"3\"", "n=\"4\"");
        assert!(y.contains("n=\"4\"") && y.contains("<Item>name<"), "{y}");
        let (a, b) = (put(&d, virt, &[(true, &y)]).unwrap().unwrap(), whole(&d, virt, &y).unwrap());
        assert_eq!(read(&a, virt, d.len()), read(&b, virt, d.len()));
        // two XMLs that each make a list longer, and a file of named changes
        let z = x.replace("        <Item>0x00000002</Item>\n", "        <Item>0x00000002</Item>\n        <Item>0x00000077</Item>\n").replacen("n=\"2\">\n        ", "n=\"3\">\n        ", 1);
        let named = r#"{"values":[{"at":"00000063[0000BBBB]/00000053","was":"20","now":"21"}]}"#;
        let all = read(&put(&d, virt, &[(true, &y), (true, &z), (false, named)]).unwrap().unwrap(), virt, d.len());
        assert!(z != x && ["n=\"4\"", ">0x00000077<", ">17<", ">-3<", ">21<"].iter().all(|w| all.contains(w)), "{all}");
        // an item that isn't a hash, or a mistake: for pso.rs
        let i = x.rfind("    <Item type=\"_0x000000A1\">").unwrap();
        let more = format!("{}{}", &x[..i], &x[i..].replacen("\n    </Item>", &format!("\n    </Item>\n{}", &x[i..i + x[i..].find("\n    </Item>").unwrap() + 12]), 1)).replace("<_0x00000063 n=\"2\">", "<_0x00000063 n=\"3\">");
        for other in [more, x.replace("_0x00000053>", "_0x00000059>"), x.replace(">10<", ">ten<")] {
            assert!(other != x && put(&d, virt, &[(true, &other)]).unwrap().is_none());
        }
    }

    /// With VICERPF_GAME_DIR and VCS_XML (an edited XML of the vehicles' file): the XML read along gives what reading it
    /// whole gives, value for value.
    #[test]
    #[ignore = "reads the game: VICERPF_GAME_DIR=... VCS_XML=..."]
    fn a_wheel_mod_read_along() {
        let (Some((dir, ctx)), Ok(xml)) = (crate::tests::game(), std::env::var("VCS_XML")) else { return };
        let text = std::fs::read_to_string(xml).unwrap();
        let (a, e) = ctx.open(&dir.join("packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf/lights_and_vehicleinfo.zmt").to_string_lossy()).unwrap();
        let e = e.unwrap();
        let d = a.read(&ctx.exe, &e).unwrap();
        let fast = put(&d, e.virt, &[(true, &text)]).unwrap().unwrap();
        let slow = whole(&d, e.virt, &text).unwrap();
        assert!(fast != d);
        assert_eq!(read(&fast, e.virt, d.len()), read(&slow, e.virt, d.len()));
    }
}
