//! What Vice City Studio reads of all the vehicles at once (`vicerpf vehicles`), straight from the data: the recipes and
//! their parts, the rims and tyres, each vehicle's light records with their groups of lamps, the light models, and the options
//! of its kit that are models of their own (bumpers, bonnets, spoilers...). As XML the same three entries are 150 MB.

use super::items::Reader;
use super::height;
use super::{size, Doc, Member};
use anyhow::{Context, Result};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use vicerpf_core::hash::joaat;

const ALL: u32 = 0xB411_FA7E;
const RECIPE: u32 = 0x5101_9114;
const PART: u32 = 0x0CAE_F606;
const RECORD: u32 = 0xDA59_2D57;
const GROUP: u32 = 0x8654_00AA;
const KIT: u32 = 0x7881_4510;
const ELEMENT: u32 = 0x77F2_B89E;
/// What many kits have, under one name, and the parts of one kind.
const COLLECTION: u32 = 0x02EB_C22C;
const SET: u32 = 0x6336_8D27;

/// What a recipe says of a license plate, each in a slot of its own: how it looks, what holds it, the switch for one at the front,
/// the text on it and what makes one up.
const PLATE: [(&str, u32); 5] = [("styles", 0xA239_AC32), ("mounts", 0xE619_0438), ("fronts", 0x18AC_F659), ("texts", 0xA622_A940), ("controls", 0x5F2A_C772)];
/// The slots of a body's paint, layer by layer: its colour, and the tint of its shine.
/// The last is no layer of the body's but the first of a cabin's four colours.
const PAINT: [[u32; 2]; 4] = [[0xFDB5_08CB, 0xACE6_8306], [0x9685_3611, 0x7F52_0968], [0x5A3D_8325, 0x0527_1C29], [0xA00E_9BB6, 0xCEC3_14C1]];
/// The slot of what says which of the cabin's colours its leather (piece 47) takes.
const CABIN: u32 = 0x5968_2587;
/// The slots of what that paint is like (satin, metallic, chrome), layer by layer.
const FINISH: [u32; 3] = [0xC22B_0BD3, 0x1FD5_96CB, 0xDD9E_4400];
/// What such a part puts on (a colour, a tint), each with the member that names its palette; a palette's colour; and a set of parts.
const COLOUR_ON: (u32, u32) = (0xC328_E66E, 0xC8D2_7281);
/// The member it is in where that one is empty: a cabin's colours, with others for some materials.
const COLOUR_ELSE: u32 = 0x2C89_A8D2;
const TINT_ON: (u32, u32) = (0x84F5_099B, 0xB2E1_5619);
const PALETTE: u32 = 0xF137_9639;
/// A shine's palette, and its colour.
const SHINE: (u32, u32) = (0xE50E_FCDE, 0x8D7D_1121);
const PART_SET: u32 = 0xF5E9_D7DF;
/// A plate's fixed text, and where a style names the set of its pictures.
const PLATE_TEXT: u32 = 0x7E09_36DE;
const PLATE_SET: u32 = 0x2711_8382;

fn hex(h: u32) -> String {
    format!("{h:08X}")
}

pub(super) struct File<'a> {
    rd: Reader<'a>,
    pub root: (u32, usize),
}

impl<'a> File<'a> {
    pub fn open(doc: &'a Doc<'a>) -> Result<File<'a>> {
        let r = doc.root.context("a data resource without a root")?;
        Ok(File { rd: Reader::new(doc), root: (r.0, r.1) })
    }

    /// The structs of the list `name` of the struct `s`: type and place.
    pub fn list(&self, s: (u32, usize), name: u32) -> Vec<(u32, usize)> {
        let Ok((m, at)) = self.rd.member(s.0, s.1, name) else { return Vec::new() };
        let Ok(a) = self.rd.items(s.0, &m, at) else { return Vec::new() };
        (0..a.count).filter_map(|i| self.rd.inside(&a.el, a.base + i * a.stride).ok()).collect()
    }

    fn hashes(&self, s: (u32, usize), m: &Member, at: usize) -> Vec<u32> {
        self.rd.items(s.0, m, at).ok().filter(|a| a.hashes()).and_then(|a| self.rd.list(&a).ok()).unwrap_or_default()
    }

    pub fn hashes_of(&self, s: (u32, usize), name: u32) -> Vec<u32> {
        self.rd.member(s.0, s.1, name).map(|(m, at)| self.hashes(s, &m, at)).unwrap_or_default()
    }

    /// Every list of hashes a struct has.
    pub fn all_hashes(&self, s: (u32, usize)) -> Vec<u32> {
        let mems = self.rd.doc.structs.get(&s.0).map(|x| &x.1[..]).unwrap_or_default();
        mems.iter().filter(|m| matches!(m.ty, 82 | 92) && m.name != 0x100).flat_map(|m| self.hashes(s, m, s.1 + m.off as usize)).collect()
    }

    pub fn hash(&self, s: (u32, usize), name: u32) -> Option<u32> {
        let (m, at) = self.rd.member(s.0, s.1, name).ok()?;
        (size(m.ty) == Some(4)).then(|| self.rd.doc.num(at, 4).ok().map(|v| v as u32)).flatten()
    }

    /// A value of eight bytes, as a model's name is.
    pub fn wide(&self, s: (u32, usize), name: u32) -> Option<u64> {
        let (m, at) = self.rd.member(s.0, s.1, name).ok()?;
        at.checked_add(8).filter(|end| *end <= self.rd.doc.d.len())?;
        (size(m.ty).is_none_or(|n| n == 8)).then(|| self.rd.doc.num(at, 8).ok().map(|v| v as u64)).flatten()
    }

    /// The struct a member is or points at.
    pub fn inner(&self, s: (u32, usize), name: u32) -> Option<(u32, usize)> {
        let (m, at) = self.rd.member(s.0, s.1, name).ok()?;
        self.rd.inside(&m, at).ok()
    }

    /// The hashes of a list whose items the schema doesn't describe: where they are, then how many.
    pub fn far_hashes(&self, s: (u32, usize), name: u32) -> Vec<u32> {
        let read = || -> Result<Vec<u32>> {
            let (_, at) = self.rd.member(s.0, s.1, name)?;
            let (_, from, end) = self.rd.doc.reference(self.rd.doc.ref_at(at)?)?.context("a list that is nowhere")?;
            let n = self.rd.doc.num(at + 8, 2)? as usize;
            (0..n).map(|i| from + 4 * i).take_while(|p| p + 4 <= end).map(|p| Ok(self.rd.doc.num(p, 4)? as u32)).collect()
        };
        read().unwrap_or_default()
    }

    /// The bone a struct names: the XML shows its hash as bytes.
    fn bone(&self, s: (u32, usize)) -> u32 {
        u32::from_str_radix(&self.text(s, 0x079B_ABA7), 16).map(u32::swap_bytes).unwrap_or(0)
    }

    /// A value as the XML shows it.
    pub fn text(&self, s: (u32, usize), name: u32) -> String {
        let Ok((m, at)) = self.rd.member(s.0, s.1, name) else { return String::new() };
        let room = || self.rd.doc.structs[&s.0].1.iter().filter(|x| x.name != 0x100 && x.off > m.off).map(|x| x.off).min().unwrap_or(self.rd.doc.structs[&s.0].0) - m.off;
        let len = size(m.ty).unwrap_or_else(|| room() as usize);
        if at + len > self.rd.doc.d.len() { String::new() } else { self.rd.doc.show(at, m.ty, len, m.extra, None) }
    }

    pub fn numbers(&self, s: (u32, usize), name: u32) -> Vec<f64> {
        if let Ok((m, at)) = self.rd.member(s.0, s.1, name) {
            if let Ok(a) = self.rd.items(s.0, &m, at) {
                let len = a.stride;
                return (0..a.count).filter_map(|i| self.rd.doc.show(a.base + i * len, a.el.ty, len, 0, None).parse().ok()).collect();
            }
        }
        self.text(s, name).split(',').filter_map(|v| v.trim().parse().ok()).collect()
    }
}

/// The eight characters of a plate's text, from the sixteen bytes it is shown as.
fn plate_text(hex: &str) -> String {
    let byte = |i: usize| hex.get(2 * i..2 * i + 2).and_then(|b| u8::from_str_radix(b, 16).ok()).unwrap_or(0);
    (0..8).map(byte).take_while(|b| *b != 0).map(char::from).collect()
}

/// `lights` and `common`: lights_and_vehicleinfo.zmt and common_vehicle.zmt; `models`: am_lights_proxy.ztyp (the decoded
/// bytes and the size of the virtual block). `wheels`: the slots of rims and tyres. `lifts`: the handling's ride heights (height::steps).
pub fn dump(lights: (&[u8], u64), common: (&[u8], u64), models: (&[u8], u64), wheels: [u32; 2], lifts: &HashMap<u32, [f32; 3]>) -> Result<Value> {
    let parse = |f: (&'static str, (&[u8], u64))| -> Result<()> { Doc::parse(f.1.0, f.1.1)?.with_context(|| format!("{} is not of the kind read here", f.0)).map(|_| ()) };
    parse(("lights_and_vehicleinfo.zmt", lights))?;
    let (a, b, m) = (Doc::parse(lights.0, lights.1)?.unwrap(), Doc::parse(common.0, common.1)?.context("common_vehicle.zmt")?, Doc::parse(models.0, models.1)?.context("am_lights_proxy.ztyp")?);
    let files = [File::open(&a)?, File::open(&b)?];
    let name = joaat("name");
    let slot = joaat("slot");

    let mut recipes = Vec::new();
    // the kits of each vehicle, what each kit can have, and the parts and their elements
    let (mut kits, mut lists) = (BTreeMap::<u32, BTreeSet<u32>>::new(), HashMap::<u32, Vec<u32>>::new());
    let (mut options, mut elements) = (HashMap::<u32, (u32, Vec<u32>)>::new(), HashMap::<u32, Value>::new());
    let mut own: [Vec<String>; 2] = Default::default();
    // what a kit holds, down to the parts; the features that lift a vehicle, and the parts that have one
    let (mut holds, mut lifting, mut raised) = (HashMap::<u32, Vec<u32>>::new(), HashMap::<u32, u32>::new(), Vec::<(u32, usize, Vec<u32>)>::new());
    let (mut parts, mut records, mut groups) = (HashMap::<u32, Vec<u32>>::new(), HashMap::<u32, (usize, (u32, usize))>::new(), Map::new());
    // the plates' parts by their slots, each with what it puts on; the texts, and the sets of pictures by the name a style has for them
    let (mut plates, mut texts, mut sets): ([BTreeMap<u32, Vec<u32>>; 5], _, _) = (Default::default(), HashMap::<u32, String>::new(), HashMap::<u32, u32>::new());
    let (mut paints, mut palettes, mut packs, mut packed) = (BTreeMap::<u32, (usize, usize, Vec<u32>)>::new(), HashMap::<u32, u32>::new(), HashMap::<u32, Vec<u32>>::new(), Vec::<(u32, Vec<u32>)>::new());
    let mut puts = HashMap::<u32, u32>::new();
    let mut shines = HashMap::<u32, u32>::new();
    let items: Vec<Vec<(u32, usize)>> = files.iter().map(|f| f.list(f.root, ALL)).collect();
    for (k, f) in files.iter().enumerate() {
        for &s in &items[k] {
            let Some(n) = f.hash(s, name) else { continue };
            match s.0 {
                RECIPE if k == 0 => {
                    let of = f.hash(s, 0xFB1F_80FF).unwrap_or(0);
                    if let Some(kit) = f.hash(s, 0x7204_A391).filter(|h| *h != 0) {
                        kits.entry(of).or_default().insert(kit);
                    }
                    // the colour that stands for its paint (the paint itself is of its parts): the bytes are red, green, blue (linear) and 255
                    recipes.push((n, of, f.hashes_of(s, 0xE89B_8540), f.text(s, joaat("colour")).parse::<u32>().unwrap_or(0)));
                }
                KIT | COLLECTION | SET => {
                    holds.entry(n).or_insert_with(|| f.all_hashes(s));
                }
                _ => {}
            }
            match s.0 {
                KIT => {
                    lists.entry(n).or_insert_with(|| f.hashes_of(s, 0x381B_AF1B));
                }
                PART => {
                    let of = f.hash(s, slot).unwrap_or(0);
                    if let Some(axle) = height::SLOTS.iter().position(|h| *h == of) {
                        raised.push((n, axle, f.hashes_of(s, 0x61E1_E572)));
                    }
                    if let Some(i) = PLATE.iter().position(|p| p.1 == of) {
                        plates[i].entry(n).or_insert_with(|| f.hashes_of(s, 0x61E1_E572));
                    }
                    let on = f.hashes_of(s, 0x61E1_E572);
                    if let Some((layer, kind)) = PAINT.iter().enumerate().find_map(|(l, p)| p.iter().position(|x| *x == of).map(|k| (l, k))) {
                        paints.entry(n).or_insert((layer, kind, on));
                    } else if !on.is_empty() {
                        packed.push((n, on));
                    }
                    options.entry(n).or_insert_with(|| (of, f.hashes_of(s, joaat("elements"))));
                }
                PALETTE => {
                    palettes.entry(n).or_insert_with(|| f.text(s, 0x5BDC_13E3).parse().unwrap_or(0));
                }
                t if t == SHINE.0 => {
                    shines.entry(n).or_insert_with(|| f.text(s, SHINE.1).parse().unwrap_or(0));
                }
                PART_SET => {
                    packs.entry(n).or_insert_with(|| f.hashes_of(s, 0xBF34_0AAB));
                }
                t if t == COLOUR_ON.0 || t == TINT_ON.0 => {
                    let palette = f.hash(s, if t == COLOUR_ON.0 { COLOUR_ON.1 } else { TINT_ON.1 }).filter(|p| *p != 0);
                    puts.entry(n).or_insert(palette.or_else(|| f.hash(s, COLOUR_ELSE).filter(|_| t == COLOUR_ON.0)).unwrap_or(0));
                }
                PLATE_TEXT => {
                    texts.entry(n).or_insert_with(|| plate_text(&f.text(s, 0x3ACB_CE85)));
                }
                PLATE_SET => {
                    sets.entry(n).or_insert(f.hash(s, 0xA899_14E5).unwrap_or(0));
                }
                height::FEATURE => {
                    lifting.entry(n).or_insert(f.hash(s, joaat("HASH")).unwrap_or(0));
                }
                ELEMENT => {
                    if let Some(model) = f.wide(s, 0x8605_BF0E).filter(|m| *m != 0) {
                        elements.entry(n).or_insert_with(|| json!([hex(n), format!("{model:016x}"), hex(f.bone(s)), f.hashes_of(s, 0x2B49_0AB7).into_iter().map(hex).collect::<Vec<_>>(), k == 1]));
                    }
                }
                RECORD => {
                    records.entry(n).or_insert((k, s));
                }
                GROUP => {
                    let lamps: Vec<Value> = f.list(s, 0x804F_DCA7).into_iter()
                        .map(|l| {
                            json!({ "name": hex(f.hash(l, name).unwrap_or(0)), "bone": hex(f.bone(l)), "model": f.text(l, joaat("Archetype")), "light": hex(f.hash(l, 0x0665_32DD).unwrap_or(0)), "turn": f.numbers(l, joaat("rotation")), "at": f.numbers(l, joaat("position")) })
                        })
                        .collect();
                    groups.entry(hex(n)).or_insert_with(|| json!({ "slot": hex(f.hash(s, slot).unwrap_or(0)), "common": k == 1, "lamps": lamps }));
                }
                _ => {}
            }
            if k == 0 {
                if let Some(i) = f.hash(s, slot).and_then(|s| wheels.iter().position(|w| *w == s)) {
                    own[i].push(hex(n));
                }
            }
        }
    }
    for (k, f) in files.iter().enumerate() {
        for &s in items[k].iter().filter(|s| s.0 == PART) {
            let its: Vec<u32> = f.all_hashes(s).into_iter().filter(|h| records.contains_key(h)).collect();
            if let (Some(n), false) = (f.hash(s, name), its.is_empty()) {
                parts.entry(n).or_insert(its);
            }
        }
    }

    // each vehicle's light records, and which vehicles have each
    let (mut of, mut by) = (BTreeMap::<u32, BTreeMap<u32, usize>>::new(), HashMap::<u32, BTreeSet<u32>>::new());
    for (_, v, list, _) in &recipes {
        let its: HashSet<u32> = list.iter().filter_map(|p| parts.get(p)).flatten().copied().collect();
        for r in its {
            *of.entry(*v).or_default().entry(r).or_default() += 1;
            by.entry(r).or_default().insert(*v);
        }
    }
    let cars: Map<String, Value> = of.into_iter()
        .map(|(v, its)| {
            let list: Vec<Value> = its.into_iter()
                .map(|(r, n)| {
                    let (k, s) = records[&r];
                    json!({ "record": hex(r), "common": k == 1, "recipes": n, "groups": files[k].hashes_of(s, 0xDD46_6DFE).into_iter().map(hex).collect::<Vec<_>>(), "also": by[&r].iter().filter(|x| **x != v).map(|x| hex(*x)).collect::<Vec<_>>() })
                })
                .collect();
            (hex(v), Value::from(list))
        })
        .collect();

    let f = File::open(&m)?;
    let mut lamps = Map::new();
    for (i, s) in f.list(f.root, 0x018A_3B1B).into_iter().enumerate() {
        let mut lights = Map::new();
        for (e, ext) in f.list(s, joaat("Extensions")).into_iter().enumerate().filter(|e| e.1.0 == 0x7AF0_58F7) {
            for v in f.list(ext, 0x1057_9DF2) {
                let Some(n) = f.hash(v, name) else { continue };
                let its: Vec<Value> = f.list(v, 0x1057_9DF2).into_iter()
                    .map(|l| json!({ "colour": f.numbers(l, 0x5BDC_13E3), "power": f.numbers(l, joaat("intensity")).first(), "reach": f.numbers(l, 0xCC68_06E8).first(), "inner": f.numbers(l, 0x455C_3938).first(), "outer": f.numbers(l, 0xF8D9_E344).first(), "picture": f.wide(l, 0x3593_C602).filter(|p| *p != 0).map(|p| format!("{p:016x}")) }))
                    .collect();
                lights.entry(hex(n)).or_insert_with(|| json!({ "extension": e, "lights": its }));
            }
        }
        lamps.insert(f.text(s, 0x8BFB_6095), json!({ "index": i, "name": hex(f.hash(s, name).unwrap_or(0)), "lights": lights }));
    }
    // the steps of ride height: a part, its axle (0 the front, 1 the rear) and the metres; and the vehicles whose kits have any
    let heights: BTreeMap<u32, (usize, f32)> = raised.into_iter()
        .filter_map(|(n, axle, its)| {
            let m: f32 = its.iter().filter_map(|i| lifts.get(lifting.get(i)?)).map(|l| l[2 * axle]).sum();
            (m != 0.0).then_some((n, (axle, (m * 1e4).round() / 1e4)))
        })
        .collect();
    let lifted: Vec<String> = kits.iter()
        .filter(|(_, its)| {
            let (mut todo, mut seen) = (its.iter().copied().collect::<Vec<_>>(), HashSet::new());
            while let Some(h) = todo.pop() {
                if heights.contains_key(&h) {
                    return true;
                }
                if seen.insert(h) {
                    todo.extend(holds.get(&h).into_iter().flatten());
                }
            }
            false
        })
        .map(|(v, _)| hex(*v))
        .collect();
    let heights: Vec<Value> = heights.into_iter().map(|(n, (axle, m))| json!([hex(n), axle, (m as f64 * 1e4).round() / 1e4])).collect();
    // a part, its slot, and for each of its models: the element, the model's id, the bone it hangs on, the bones it hides, and whether
    // it is in the file of what the vehicles share
    let slots: HashMap<u32, u32> = options.iter().map(|(n, o)| (*n, o.0)).collect();
    let options: Map<String, Value> = kits.into_iter()
        .filter_map(|(v, its)| {
            let mut seen = HashSet::new();
            let list: Vec<Value> = its.iter().filter_map(|k| lists.get(k)).flatten()
                .filter(|p| seen.insert(**p))
                .filter_map(|p| {
                    let (slot, els) = options.get(p)?;
                    let models: Vec<&Value> = els.iter().filter_map(|e| elements.get(e)).collect();
                    (!models.is_empty()).then(|| json!([hex(*p), hex(*slot), models]))
                })
                .collect();
            (!list.is_empty()).then(|| (hex(v), Value::from(list)))
        })
        .collect();
    let [styles, mounts, fronts, texted, controls] = plates;
    let names = |m: BTreeMap<u32, Vec<u32>>| m.into_keys().map(hex).collect::<Vec<_>>();
    // a style, what it puts on, which of that names its pictures, and the set of them
    let styles: Vec<Value> = styles.into_iter()
        .map(|(n, on)| {
            let set = on.iter().find_map(|o| sets.get(o).map(|s| (*o, *s)));
            json!([hex(n), on.into_iter().map(hex).collect::<Vec<_>>(), set.map(|s| hex(s.0)), set.map(|s| hex(s.1))])
        })
        .collect();
    let texts: Map<String, Value> = texted.into_iter().map(|(n, on)| (hex(n), json!(on.iter().find_map(|o| texts.get(o))))).collect();
    let plates = json!({ "styles": styles, "mounts": names(mounts), "fronts": names(fronts), "texts": texts, "controls": names(controls) });
    // a paint part, its slot, its layer, whether it is the shine's tint, what it puts on, the palette that names, that one's colour, and the
    // colour of a tint; and the parts that are sets with paint in them, with what is in each
    let colours: Vec<Value> = paints.iter()
        .filter_map(|(n, (layer, kind, on))| {
            let (put, palette) = on.iter().find_map(|o| puts.get(o).map(|p| (*o, *p)))?;
            Some(json!([hex(*n), hex(PAINT[*layer][*kind]), layer, *kind == 1, hex(put), hex(palette), palettes.get(&palette), shines.get(&palette).filter(|_| *kind == 1)]))
        })
        .collect();
    let sets: Map<String, Value> = packed.into_iter()
        .filter_map(|(n, on)| {
            let its: Vec<u32> = on.iter().filter_map(|o| packs.get(o)).flatten().copied().collect();
            its.iter().any(|p| paints.contains_key(p) || slots.get(p).is_some_and(|s| FINISH.contains(s))).then(|| (hex(n), json!(its.into_iter().map(|p| json!([hex(p), hex(slots.get(&p).copied().unwrap_or(0))])).collect::<Vec<_>>())))
        })
        .collect();
    // the parts that say what a paint is like, by their slots
    let finishes: Vec<Value> = FINISH.iter().chain([&CABIN])
        .map(|f| {
            let mut its: Vec<u32> = slots.iter().filter(|s| s.1 == f).map(|s| *s.0).collect();
            its.sort_unstable();
            json!([hex(*f), its.into_iter().map(hex).collect::<Vec<_>>()])
        })
        .collect();
    // those of the recipes' parts that are a livery, or none: the first in a recipe is the one a car wears
    let mut liveries: Vec<u32> = recipes.iter().flat_map(|r| &r.2).copied().filter(|p| slots.get(p).is_some_and(|s| super::liveries::SLOTS.iter().any(|l| l.0 == *s))).collect();
    liveries.sort_unstable();
    liveries.dedup();
    // the last of them is the cabin's
    let paints = json!({ "parts": colours, "sets": sets, "finishes": finishes });
    let recipes: Vec<Value> = recipes.into_iter().map(|(n, v, p, c)| json!([hex(n), hex(v), p.into_iter().map(hex).collect::<Vec<_>>(), c])).collect();
    Ok(json!({ "recipes": recipes, "rims": own[0], "tyres": own[1], "cars": cars, "groups": groups, "models": lamps, "options": options, "heights": heights, "lifted": lifted, "plates": plates, "paints": paints, "liveries": liveries.into_iter().map(hex).collect::<Vec<_>>() }))
}
