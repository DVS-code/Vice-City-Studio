// SPDX-License-Identifier: GPL-3.0-only
//! The game side of Vice City Studio's Lua scripts (modloader/scripts.cpp).
//!
//! The mod loader loads this DLL into the game, fills its link block and hooks it in. From then on it calls the loader's
//! tick on the game's own thread, many times a second, and inside that tick the loader may call [`vcs_call`]: one
//! function by name, with plain values in and out. Everything in the game goes through Z-ROX (third_party/zrox).
#![no_std]
extern crate alloc;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

use zrox::commands::Args;
use zrox::{Flow, Game, Mod, Model, ScriptHandle, Vec3, Vehicle, Weapon};

zrox::register!(register);

/// The loader's tick (`extern "C" fn()`), and the game as long as it runs.
static TICK: AtomicUsize = AtomicUsize::new(0);
static GAME: AtomicUsize = AtomicUsize::new(0);

fn register(m: &mut Mod) {
    m.author("Vice City Studio").description("Lua scripts");
    m.on_start(|g| {
        g.every(1, |g| {
            let tick = TICK.load(Ordering::Acquire);
            if tick != 0 {
                GAME.store(g as *const Game<'_> as usize, Ordering::Release);
                // SAFETY: only vcs_set_tick stores here.
                let tick: extern "C" fn() = unsafe { core::mem::transmute(tick) };
                tick();
                GAME.store(0, Ordering::Release);
            }
            Ok(Flow::Continue)
        });
        Ok(())
    });
}

#[no_mangle]
pub extern "C" fn vcs_set_tick(tick: usize) {
    TICK.store(tick, Ordering::Release);
}

const NIL: u32 = 0;
const INT: u32 = 1;
const NUM: u32 = 2;
const BOOL: u32 = 3;
const TEXT: u32 = 4;
const ENTITY: u32 = 5;

/// A value between Lua and the game, as modloader/scripts.cpp has it. Text is UTF-8, `a` its address and `len` its
/// bytes; text that comes out stays good until the next call.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Value {
    kind: u32,
    len: u32,
    a: u64,
    b: u64,
}

/// Text and lists on their way out.
struct Kept(UnsafeCell<Vec<String>>);
// SAFETY: used inside the tick only, which one thread runs.
unsafe impl Sync for Kept {}
static KEPT: Kept = Kept(UnsafeCell::new(Vec::new()));

enum Out {
    Int(i64),
    Num(f64),
    Bool(bool),
    Text(String),
    Entity(ScriptHandle),
}

fn three(v: Vec3) -> Vec<Out> {
    [v.x, v.y, v.z].into_iter().map(|n| Out::Num(n.into())).collect()
}

struct In<'a>(&'a [Value]);

impl In<'_> {
    fn at(&self, i: usize) -> Value {
        self.0.get(i).copied().unwrap_or(Value { kind: NIL, len: 0, a: 0, b: 0 })
    }
    fn has(&self, i: usize) -> bool {
        self.at(i).kind != NIL
    }
    fn num(&self, i: usize) -> Result<f32, String> {
        let v = self.at(i);
        match v.kind {
            INT => Ok(v.a as i64 as f32),
            NUM => Ok(f64::from_bits(v.a) as f32),
            _ => Err(format!("value {} should be a number", i + 1)),
        }
    }
    fn int(&self, i: usize) -> Result<i64, String> {
        let v = self.at(i);
        match v.kind {
            INT => Ok(v.a as i64),
            NUM => Ok(f64::from_bits(v.a) as i64),
            _ => Err(format!("value {} should be a whole number", i + 1)),
        }
    }
    fn on(&self, i: usize) -> bool {
        let v = self.at(i);
        v.kind != NIL && !(v.kind == BOOL && v.a == 0)
    }
    fn text(&self, i: usize) -> Result<&str, String> {
        let v = self.at(i);
        if v.kind != TEXT {
            return Err(format!("value {} should be text", i + 1));
        }
        // SAFETY: the loader's promise: `len` bytes at `a`, good for the call.
        core::str::from_utf8(unsafe { core::slice::from_raw_parts(v.a as *const u8, v.len as usize) }).map_err(|_| "the text isn't UTF-8".to_string())
    }
    fn vec(&self, i: usize) -> Result<Vec3, String> {
        Ok(Vec3::new(self.num(i)?, self.num(i + 1)?, self.num(i + 2)?))
    }
    fn entity(&self, i: usize) -> Result<ScriptHandle, String> {
        let v = self.at(i);
        if v.kind == ENTITY { Ok(handle(v.a, v.b)) } else { Err(format!("value {} should be a vehicle, person or object", i + 1)) }
    }
}

fn handle(a: u64, b: u64) -> ScriptHandle {
    ScriptHandle([a, b])
}

fn e(error: zrox::Error) -> String {
    format!("{error}")
}

/// The low half of MurmurHash3 x64-128 with seed 0, of the name in lower case: the game's hash of a model's name.
fn name64(name: &str) -> u64 {
    const C1: u64 = 0x87c3_7b91_1142_53d5;
    const C2: u64 = 0x4cf5_ad43_2745_937f;
    let data = name.to_ascii_lowercase().into_bytes();
    let (mut h1, mut h2) = (0u64, 0u64);
    let mix1 = |k: u64| k.wrapping_mul(C1).rotate_left(31).wrapping_mul(C2);
    let mix2 = |k: u64| k.wrapping_mul(C2).rotate_left(33).wrapping_mul(C1);
    let le = |b: &[u8]| b.iter().rev().fold(0u64, |v, &x| v << 8 | u64::from(x));
    let blocks = data.len() / 16;
    for block in data[..blocks * 16].chunks(16) {
        h1 = (h1 ^ mix1(le(&block[..8]))).rotate_left(27).wrapping_add(h2).wrapping_mul(5).wrapping_add(0x52dc_e729);
        h2 = (h2 ^ mix2(le(&block[8..]))).rotate_left(31).wrapping_add(h1).wrapping_mul(5).wrapping_add(0x3849_5ab5);
    }
    let tail = &data[blocks * 16..];
    if tail.len() > 8 {
        h2 ^= mix2(le(&tail[8..]));
    }
    if !tail.is_empty() {
        h1 ^= mix1(le(&tail[..tail.len().min(8)]));
    }
    h1 ^= data.len() as u64;
    h2 ^= data.len() as u64;
    h1 = h1.wrapping_add(h2);
    h2 = h2.wrapping_add(h1);
    let fmix = |mut k: u64| {
        k ^= k >> 33;
        k = k.wrapping_mul(0xff51_afd7_ed55_8ccd);
        k ^= k >> 33;
        k = k.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        k ^ (k >> 33)
    };
    fmix(h1).wrapping_add(fmix(h2))
}

/// A vehicle by its hash, its name in the files (italirsx) or the name the game shows (Itali RSX).
fn vehicle_model(g: &Game<'_>, v: &In<'_>, i: usize) -> Result<Model, String> {
    if v.at(i).kind == INT {
        return Ok(Model::from_hash(v.at(i).a));
    }
    let name = v.text(i)?;
    let file = Model::from_hash(name64(name));
    if g.vehicle_models().iter().any(|m| m.model == file) {
        return Ok(file);
    }
    g.find_vehicle_models(name).first().map(|m| m.model).ok_or_else(|| format!("there is no vehicle called {name}"))
}

fn vehicle<'g>(g: &'g Game<'_>, v: &In<'_>, i: usize) -> Result<Vehicle<'g>, String> {
    if !v.has(i) {
        return g.player().map_err(e)?.ped_vehicle(g);
    }
    g.vehicle_from_handle(v.entity(i)?).ok_or_else(|| "that vehicle is gone".to_string())
}

/// The vehicle the player is in.
trait Riding {
    fn ped_vehicle<'g>(&self, g: &'g Game<'_>) -> Result<Vehicle<'g>, String>;
}
impl Riding for zrox::Player<'_> {
    fn ped_vehicle<'g>(&self, g: &'g Game<'_>) -> Result<Vehicle<'g>, String> {
        let h = zrox::commands::player_vehicle(g);
        g.vehicle_from_handle(h).ok_or_else(|| "the player isn't in a vehicle".to_string())
    }
}

fn call(g: &Game<'_>, name: &str, v: &In<'_>) -> Result<Vec<Out>, String> {
    let none = Ok(Vec::new());
    Ok(match name {
        // ---- the screen ----
        "notify" => { g.notify(v.text(0)?).map_err(e)?; return none }
        "help" => { g.help_text(v.text(0)?, if v.has(1) { v.int(1)? as u32 } else { 5000 }).map_err(e)?; return none }
        "subtitle" => { g.subtitle(v.text(0)?, if v.has(1) { v.int(1)? as u32 } else { 4000 }).map_err(e)?; return none }
        "message" => { g.big_message(v.text(0)?, if v.has(1) { v.text(1)? } else { "" }, if v.has(2) { v.num(2)? } else { 4.0 }).map_err(e)?; return none }
        // ---- the world ----
        "time" => {
            if v.has(0) {
                g.set_clock(v.int(0)? as u32, if v.has(1) { v.int(1)? as u32 } else { 0 }).map_err(e)?;
                return none;
            }
            let (h, m, s) = g.clock_time();
            alloc::vec![Out::Int(h.into()), Out::Int(m.into()), Out::Int(s.into())]
        }
        "freeze_time" => { g.freeze_clock(v.on(0)); return none }
        "weather" => {
            if !v.has(0) {
                g.clear_weather();
                return none;
            }
            let wanted = v.text(0)?;
            let hash = zrox::hash::joaat(wanted);
            g.set_weather(hash).map_err(|_| format!("there is no weather called {wanted}"))?;
            return none;
        }
        "slow_motion" => { g.set_slow_motion(if v.has(0) { Some(v.num(0)?) } else { None }).map_err(e)?; return none }
        "traffic" => { g.set_traffic_density(if v.has(0) { Some(v.num(0)?) } else { None }).map_err(e)?; return none }
        "explosion" => { g.add_explosion(v.vec(0)?, if v.has(3) { v.int(3)? as u32 } else { 0 }, 1.0, true, false, 1.0).map_err(e)?; return none }
        "waypoint" => match g.waypoint() {
            Some((x, y)) => alloc::vec![Out::Num(x.into()), Out::Num(y.into())],
            None => return none,
        },
        "set_waypoint" => { g.set_waypoint(Vec3::new(v.num(0)?, v.num(1)?, 0.0)).map_err(e)?; return none }
        // ---- the player ----
        "player_position" => three(g.player().map_err(e)?.position().map_err(e)?),
        "player_heading" => {
            let p = g.player().map_err(e)?;
            if v.has(0) {
                p.set_heading(v.num(0)?.to_radians()).map_err(e)?;
                return none;
            }
            alloc::vec![Out::Num(p.heading().map_err(e)?.to_degrees().into())]
        }
        "player_teleport" => { g.player().map_err(e)?.teleport(v.vec(0)?).map_err(e)?; return none }
        "player_to_waypoint" => { g.player().map_err(e)?.teleport_to_waypoint().map_err(e)?; return none }
        "player_heal" => { g.player().map_err(e)?.heal().map_err(e)?; return none }
        "player_invincible" => { g.player().map_err(e)?.set_invincible(v.on(0)).map_err(e)?; return none }
        "player_wanted" => {
            let p = g.player().map_err(e)?;
            if !v.has(0) {
                return Ok(alloc::vec![Out::Int(p.wanted_level().map_err(e)?.into())]);
            }
            let level = v.int(0)? as u32;
            if level == 0 { p.clear_wanted_level() } else { p.set_wanted_level(level) }.map_err(e)?;
            return none;
        }
        "player_weapon" => {
            let wanted = v.text(0)?;
            let w: Weapon = g.weapons().into_iter().find(|w| w.name.eq_ignore_ascii_case(wanted)).map(|w| w.weapon).ok_or_else(|| format!("there is no weapon called {wanted}"))?;
            g.player().map_err(e)?.give_weapon(w, if v.has(1) { v.int(1)? as u32 } else { 250 }).map_err(e)?;
            return none;
        }
        "player_outfit" => {
            let outfit = match v.at(0).kind {
                TEXT => u32::from_str_radix(v.text(0)?, 16).map_err(|_| "an outfit is given by its id, like 3ba7edf3".to_string())?,
                _ => v.int(0)? as u32,
            };
            let me = g.player().map_err(e)?;
            // the game's list of ready-made outfits of this model, else its clothing commands
            if me.wear_outfit(outfit).map_err(e)? {
                return none;
            }
            // it holds the whole look: the body, the hair and the clothes
            let look = zrox::appearance::Outfit::new(g).map_err(e)?;
            if look.add(g, zrox::appearance::Item { hash: outfit, variant: 0 }).is_err() {
                look.release(g);
                return Err(format!("this character has no outfit {outfit:08x}"));
            }
            for item in look.items(g) {
                zrox::log!("outfit {outfit:08x}: {:08x} {:08x} {:?}", item.hash, item.variant, g.prepare_item(item));
            }
            look.apply_whole(g, &me, move |_, r| Ok(zrox::log!("outfit {outfit:08x}: {r:?}"))).map_err(e)?;
            return none;
        }
        "player_wears" => {
            let look = zrox::appearance::Outfit::of(g, &*g.player().map_err(e)?).map_err(e)?;
            let items: Vec<String> = look.items(g).iter().map(|i| format!("{:08x} {:08x}", i.hash, i.variant)).collect();
            look.release(g);
            alloc::vec![Out::Text(items.join("\n"))]
        }
        "player_vehicle" => {
            let h = zrox::commands::player_vehicle(g);
            if h.is_none() { return none }
            alloc::vec![Out::Entity(h)]
        }
        "player_ped" => alloc::vec![Out::Entity(zrox::commands::player_ped(g))],
        "player_enter" => {
            let car = vehicle(g, v, 0)?;
            g.player().map_err(e)?.enter(&car).map_err(e)?;
            return none;
        }
        // ---- vehicles ----
        "vehicle_spawn" => {
            let model = vehicle_model(g, v, 0)?;
            let me = g.player().map_err(e)?;
            let (at, heading) = if v.has(1) { (v.vec(1)?, if v.has(4) { v.num(4)?.to_radians() } else { 0.0 }) } else { (me.ahead(6.0).map_err(e)?, me.heading().map_err(e)?) };
            // "busy" while the model loads: the caller tries again on a later tick
            let car = match g.spawn_vehicle(model, at, heading) {
                Ok(car) => car,
                Err(zrox::Error::ModelStreaming) => return Ok(alloc::vec![Out::Bool(false)]),
                Err(error) => return Err(e(error)),
            };
            alloc::vec![Out::Entity(car.entity().handle().map_err(e)?)]
        }
        "vehicle_repair" => { vehicle(g, v, 0)?.repair().map_err(e)?; return none }
        "vehicle_flip" => { vehicle(g, v, 0)?.flip_upright().map_err(e)?; return none }
        "vehicle_boost" => { vehicle(g, v, 1)?.boost(v.num(0)?).map_err(e)?; return none }
        "vehicle_names" => {
            let names: Vec<String> = g.vehicle_models().iter().map(|m| m.label()).collect();
            alloc::vec![Out::Text(names.join("\n"))]
        }
        "weapon_names" => {
            let names: Vec<String> = g.weapons().iter().map(|m| m.label()).collect();
            alloc::vec![Out::Text(names.join("\n"))]
        }
        // ---- anything placed ----
        "position" => three(g.entity_from_handle(v.entity(0)?).map_err(e)?.position().map_err(e)?),
        "move" => { g.entity_from_handle(v.entity(0)?).map_err(e)?.set_position(v.vec(1)?).map_err(e)?; return none }
        "turn" => { g.entity_from_handle(v.entity(0)?).map_err(e)?.set_heading(v.num(1)?.to_radians()).map_err(e)?; return none }
        "delete" => { g.entity_from_handle(v.entity(0)?).map_err(e)?.delete().map_err(e)?; return none }
        // ---- any command of the game's scripts, by its hash ----
        "native" => {
            let mut args = Args::new();
            if v.0.len() > 12 {
                return Err("a native takes at most 11 values here".to_string());
            }
            for i in 1..v.0.len() {
                let x = v.at(i);
                match x.kind {
                    INT | BOOL => { args.u64(x.a); }
                    NUM => { args.f32(f64::from_bits(x.a) as f32); }
                    ENTITY => { args.handle(handle(x.a, x.b)); }
                    _ => return Err(format!("value {} can't be given to a native", i + 1)),
                }
            }
            // SAFETY: what the script asks for; nothing can check it (the documentation says so).
            let r = unsafe { g.call_by_hash(v.at(0).a, &args, 4) }.ok_or_else(|| "the game has no native with that hash".to_string())?;
            (0..4).map(|i| Out::Int(r.0[i] as i64)).collect()
        }
        _ => return Err(format!("{name} isn't a function of the game")),
    })
}

/// Calls `name`. Returns how many values it wrote to `out`, or -1 with the reason as the first, or -2 outside the tick.
///
/// # Safety
/// `name`, `args` and `out` must hold what their lengths say.
#[no_mangle]
pub unsafe extern "C" fn vcs_call(name: *const u8, len: usize, args: *const Value, count: usize, out: *mut Value, room: usize) -> i32 {
    let game = GAME.load(Ordering::Acquire) as *const Game<'static>;
    if game.is_null() || room == 0 {
        return -2;
    }
    let name = core::str::from_utf8(core::slice::from_raw_parts(name, len)).unwrap_or("");
    let values = In(if count == 0 { &[] } else { core::slice::from_raw_parts(args, count) });
    let kept = &mut *KEPT.0.get();
    kept.clear();
    let (found, failed) = match call(&*game, name, &values) {
        Ok(found) => (found, false),
        Err(why) => (alloc::vec![Out::Text(why)], true),
    };
    let n = found.len().min(room);
    for (i, one) in found.into_iter().take(n).enumerate() {
        let v = match one {
            Out::Int(x) => Value { kind: INT, len: 0, a: x as u64, b: 0 },
            Out::Num(x) => Value { kind: NUM, len: 0, a: x.to_bits(), b: 0 },
            Out::Bool(x) => Value { kind: BOOL, len: 0, a: x.into(), b: 0 },
            Out::Entity(h) => Value { kind: ENTITY, len: 0, a: h.0[0], b: h.0[1] },
            Out::Text(t) => {
                kept.push(t);
                let t = &kept[kept.len() - 1];
                Value { kind: TEXT, len: t.len() as u32, a: t.as_ptr() as u64, b: 0 }
            }
        };
        *out.add(i) = v;
    }
    if failed { -1 } else { n as i32 }
}

/// Whether the executable mapped at `image` (`size` bytes) is the version of the game this DLL knows: every address it
/// uses is checked. Called before the DLL is linked.
///
/// # Safety
/// `image` must be the game's executable, mapped as an image: `size` readable bytes.
#[no_mangle]
pub unsafe extern "C" fn vcs_fits(image: *const u8, size: usize) -> i32 {
    use zrox::__private::rt::layout::{game::SUPPORTED, Build, Image};
    struct Mapped(*const u8, usize);
    impl Image for Mapped {
        fn read(&self, rva: u32, len: usize) -> Option<&[u8]> {
            // SAFETY: inside the mapped image.
            (rva as usize + len <= self.1).then(|| unsafe { core::slice::from_raw_parts(self.0.add(rva as usize), len) })
        }
    }
    let image = Mapped(image, size);
    // Windows can have moved the addresses in it to another base, which it then writes into the header.
    let number = |at: u32| image.read(at, 8).map_or(0, |b| b.iter().rev().fold(0u64, |v, &x| v << 8 | u64::from(x)));
    let base = number((number(0x3C) as u32).saturating_add(48));
    (size == SUPPORTED.size_of_image as usize && Build { preferred_base: base, ..SUPPORTED }.verify(&image).is_ok()).into()
}

/// The name of the game's import number `i` that the link block wants (NUL-terminated); null after the last.
#[no_mangle]
pub extern "C" fn vcs_import(i: usize) -> *const u8 {
    use zrox::__private::rt::layout::IMPORTS;
    struct Name(UnsafeCell<[u8; 64]>);
    // SAFETY: asked for by one thread, while the loader links the DLL.
    unsafe impl Sync for Name {}
    static NAME: Name = Name(UnsafeCell::new([0; 64]));
    let Some((_, name)) = IMPORTS.get(i) else { return core::ptr::null() };
    let out = NAME.0.get() as *mut u8;
    for (k, b) in name.bytes().chain([0]).enumerate().take(64) {
        // SAFETY: inside the 64 bytes. Written by hand: memcpy is the game's, which isn't linked yet.
        unsafe { core::ptr::write_volatile(out.add(k), b) };
    }
    out
}
