// SPDX-License-Identifier: GPL-3.0-only
//! The game side of Vice City Studio's Lua scripts (modloader/scripts.cpp).
//!
//! The mod loader loads this DLL into the game, fills its link block and hooks it in. From then on it calls the loader's
//! tick on the game's own thread, many times a second, and inside that tick the loader may call [`vcs_call`]: one
//! function by name, with plain values in and out. Everything in the game goes through Z-ROX (third_party/zrox).
#![no_std]
extern crate alloc;

mod recipes;
mod types;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicUsize, Ordering};

use zrox::commands::Args;
use zrox::{Flow, Game, Mod, Model, ScriptHandle, Vec3, Vehicle, Weapon};

// The DLL supplies a panic handler. Rust's test harness already links one from std.
#[cfg(not(test))]
zrox::register!(register);

/// The loader's tick (`extern "C" fn()`), and the game as long as it runs.
static TICK: AtomicUsize = AtomicUsize::new(0);
static GAME: AtomicUsize = AtomicUsize::new(0);
/// The script camera `camera.look` shows, as the game's handle + 1 (0: none).
static CAMERA: AtomicUsize = AtomicUsize::new(0);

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

/// The cars of a recipe that were there before the last one was asked for (`vehicle_request`): not the new one.
struct There(UnsafeCell<Vec<[u64; 2]>>);
// SAFETY: as KEPT.
unsafe impl Sync for There {}
static THERE: There = There(UnsafeCell::new(Vec::new()));

/// The cars made from a recipe, with where they are.
fn of_recipe<'a>(g: &'a Game<'_>, recipe: u32) -> Vec<(ScriptHandle, Vec3, Vehicle<'a>)> {
    g.vehicles().into_iter().filter(|c| matches!(c.creation_config(), Ok(Some((of, _))) if of == recipe))
        .filter_map(|c| Some((c.entity().handle().ok()?, c.position().ok()?, c))).collect()
}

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

/// Any model by its hash or its name in the files.
fn any_model(v: &In<'_>, i: usize) -> Result<Model, String> {
    Ok(Model::from_hash(if v.at(i).kind == INT { v.at(i).a } else { name64(v.text(i)?) }))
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

/// Puts the outfit that is value `i` on somebody: its id as text or number.
fn wear(g: &Game<'_>, who: &zrox::Ped<'_>, v: &In<'_>, i: usize) -> Result<(), String> {
    let outfit = match v.at(i).kind {
        TEXT => u32::from_str_radix(v.text(i)?, 16).map_err(|_| "an outfit is given by its id, like 3ba7edf3".to_string())?,
        _ => v.int(i)? as u32,
    };
    // the game's list of ready-made outfits of this model, else its clothing commands
    if who.wear_outfit(outfit).map_err(e)? {
        return Ok(());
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
    look.apply_whole(g, who, move |_, r| Ok(zrox::log!("outfit {outfit:08x}: {r:?}"))).map_err(e)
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
        "player_outfit" => { wear(g, &*g.player().map_err(e)?, v, 0)?; return none }
        // the same for a person: entity, outfit; without one, a look of the game's own for that model (one that was just spawned has none)
        "ped_outfit" => {
            let who = g.ped_from_handle(v.entity(0)?).ok_or("that person is gone")?;
            if v.has(1) { wear(g, &who, v, 1)? } else { who.random_look().map_err(e)? }
            return none;
        }
        "player_wears" => {
            // the player, or a person
            let who = if v.has(0) { Some(g.ped_from_handle(v.entity(0)?).ok_or("that person is gone")?) } else { None };
            let me = if who.is_none() { Some(g.player().map_err(e)?) } else { None };
            let worn: &zrox::Ped<'_> = match (&who, &me) { (Some(p), _) => p, (_, Some(p)) => p, _ => return none };
            let look = zrox::appearance::Outfit::of(g, worn).map_err(e)?;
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
        // walks to the car and gets in, as a person does
        "player_walk_in" => {
            let car = vehicle(g, v, 0)?;
            let seat = zrox::Seat::from_script_index(if v.has(1) { v.int(1)? as i32 } else { -1 }).ok_or("a seat is -1 (the driver's) or 0 and up")?;
            let me = g.ped_from_handle(zrox::commands::player_ped(g)).ok_or("there is no player")?;
            me.enter_vehicle(&car, seat, zrox::Gait::Walk, None).map_err(e)?;
            return none;
        }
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
        // how to make a vehicle: one of its recipes (false: it has none) and where to, 6 m ahead of the player unless told.
        // An add-on car has its donor's recipes under names of its own
        "vehicle_plan" => {
            let model = vehicle_model(g, v, 0)?;
            let all: Vec<u32> = match v.has(1) {
                true => recipes::of(name64(v.text(1)?)).into_iter().map(|r| v.text(0).map(|n| recipes::on_add_on(n, r))).collect::<Result<_, _>>()?,
                false => recipes::of(model.hash()),
            };
            let me = g.player().map_err(e)?;
            let (at, heading) = if v.has(2) { (v.vec(2)?, if v.has(5) { v.num(5)? } else { 0.0 }) } else { (me.ahead(6.0).map_err(e)?, me.heading().map_err(e)?.to_degrees()) };
            // another one each time, as in the streets
            // SAFETY: every x64 processor has the counter.
            let turn = unsafe { core::arch::x86_64::_rdtsc() } >> 12;
            let recipe = if all.is_empty() { Out::Bool(false) } else { Out::Int(i64::from(all[turn as usize % all.len()])) };
            alloc::vec![recipe, Out::Num(at.x.into()), Out::Num(at.y.into()), Out::Num(at.z.into()), Out::Num(heading.into())]
        }
        // asks the game for a car of one of its recipes, as the cars in the streets are made: with its trim, lamps and colours.
        // It comes a moment later (`vehicle_made`); "busy" (false) while the model loads
        "vehicle_request" => {
            let model = vehicle_model(g, v, 0)?;
            let recipe = v.int(1)? as u32;
            let (at, heading) = (v.vec(2)?, if v.has(5) { v.num(5)?.to_radians() } else { 0.0 });
            let there = of_recipe(g, recipe).into_iter().map(|c| c.0.0).collect();
            alloc::vec![Out::Bool(match g.spawn_vehicle_configured(model, recipe, 0, at, heading) {
                Ok(_) => {
                    // SAFETY: inside the tick.
                    unsafe { *THERE.0.get() = there };
                    true
                }
                Err(zrox::Error::ModelStreaming) => false,
                Err(error) => return Err(e(error)),
            })]
        }
        // the car that was asked for: of that recipe, new, within 8 m of the place; or false
        "vehicle_made" => {
            let (recipe, at) = (v.int(0)? as u32, v.vec(1)?);
            // SAFETY: inside the tick.
            let there = unsafe { &*THERE.0.get() };
            let new = of_recipe(g, recipe).into_iter().filter(|c| !there.contains(&c.0.0) && c.1.distance(at) < 8.0);
            let best = new.min_by(|a, b| a.1.distance(at).total_cmp(&b.1.distance(at)));
            alloc::vec![best.map_or(Out::Bool(false), |c| Out::Entity(c.0))]
        }
        // the recipe a car was made from, or false
        "vehicle_recipe" => match vehicle(g, v, 0)?.creation_config().map_err(e)? {
            Some((recipe, _)) => alloc::vec![Out::Int(i64::from(recipe))],
            None => alloc::vec![Out::Bool(false)],
        },
        "vehicle_repair" => { vehicle(g, v, 0)?.repair().map_err(e)?; return none }
        "vehicle_flip" => { vehicle(g, v, 0)?.flip_upright().map_err(e)?; return none }
        "vehicle_boost" => { vehicle(g, v, 1)?.boost(v.num(0)?).map_err(e)?; return none }
        // how fast it goes, in metres a second
        "vehicle_speed" => alloc::vec![Out::Num(vehicle(g, v, 0)?.speed().map_err(e)?.into())],
        // how dirty it is, 0 clean to 1; with a number it becomes that
        "vehicle_dirt" => {
            let (car, to) = if v.at(0).kind == ENTITY { (vehicle(g, v, 0)?, 1) } else { (g.player().map_err(e)?.ped_vehicle(g)?, 0) };
            if v.has(to) {
                car.set_dirt(v.num(to)?.clamp(0.0, 1.0)).map_err(e)?;
                return none;
            }
            alloc::vec![Out::Num(car.dirt().map_err(e)?.into())]
        }
        // the engine on or off, at once
        "vehicle_engine" => {
            let (car, at) = if v.at(0).kind == ENTITY { (vehicle(g, v, 0)?, 1) } else { (g.player().map_err(e)?.ped_vehicle(g)?, 0) };
            car.set_engine_on(v.on(at), true, !v.on(at)).map_err(e)?;
            return none;
        }
        // headlights on or off, high beams on or off
        "vehicle_lights" => {
            let (car, at) = if v.at(0).kind == ENTITY { (vehicle(g, v, 0)?, 1) } else { (g.player().map_err(e)?.ped_vehicle(g)?, 0) };
            car.set_headlights(false, v.on(at)).map_err(e)?;
            if v.has(at + 1) {
                car.set_headlights(true, v.on(at + 1)).map_err(e)?;
            }
            return none;
        }
        // a door by its number: 0 and 1 the front ones, 2 and 3 the rear ones, 4 the hood, 5 the trunk
        "vehicle_door" => {
            let (car, at) = if v.at(0).kind == ENTITY { (vehicle(g, v, 0)?, 1) } else { (g.player().map_err(e)?.ped_vehicle(g)?, 0) };
            let all = [zrox::extra::Door::FrontLeft, zrox::extra::Door::FrontRight, zrox::extra::Door::RearLeft, zrox::extra::Door::RearRight, zrox::extra::Door::Hood, zrox::extra::Door::Trunk];
            let door = *all.get(v.int(at)? as usize).ok_or("a door is 0 to 5")?;
            car.door(door, v.on(at + 1), false).map_err(e)?;
            return none;
        }
        // the customisation items the vehicle may have (what its shops offer), a line each: "hash slot 1" (1: fitted)
        "vehicle_items" => {
            let items = vehicle(g, v, 0)?.custom_items().map_err(e)?;
            let lines: Vec<String> = items.iter().map(|i| format!("{:08x} {:08x} {}", i.hash, i.slot, u8::from(i.installed))).collect();
            alloc::vec![Out::Text(lines.join("\n"))]
        }
        // fits (true) or takes off (false) a customisation item, by its hash
        "vehicle_item" => {
            let car = vehicle(g, v, 0)?;
            let hash = v.int(1)? as u32;
            if v.on(2) { car.add_custom_item(hash) } else { car.remove_custom_item(hash) }.map_err(e)?;
            return none;
        }
        // a particle effect once on an entity: name or hash, entity, offset x y z, size, colour r g b (0 to 1; none: its own); true if it played
        "fx_play" | "fx_fire" => {
            let target = g.entity_from_handle(v.entity(1)?).map_err(e)?;
            let colour = if v.has(8) { Some([v.num(6)?, v.num(7)?, v.num(8)?, 1.0]) } else { None };
            let options = zrox::EffectOptions { scale: if v.has(5) { v.num(5)? } else { 1.0 }, colour, ..Default::default() };
            // by its name ("veh_exhaust_backfire") or its hash
            let effect = zrox::ParticleEffect::from_hash(if v.at(0).kind == INT { v.int(0)? as u32 } else { zrox::hash::joaat(&v.text(0)?.to_ascii_lowercase()) });
            // "fx_fire": the same, for an effect of the game's own lists (veh_core) that no script list has
            let played = if name == "fx_fire" { g.play_any_particle_effect_on(effect, &target, v.vec(2)?, options) } else { g.play_particle_effect_on(effect, &target, v.vec(2)?, options) };
            alloc::vec![Out::Bool(played.is_ok())]
        }
        // a person of a model (name or hash) at x y z, heading: the entity, or false while the model loads (ask again)
        "ped_spawn" => match g.spawn_ped(any_model(v, 0)?, v.vec(1)?, if v.has(4) { v.num(4)?.to_radians() } else { 0.0 }) {
            Ok(p) => alloc::vec![Out::Entity(p.entity().handle().map_err(e)?)],
            Err(zrox::Error::ModelStreaming) => alloc::vec![Out::Bool(false)],
            Err(error) => return Err(e(error)),
        },
        // a clip on a person: entity, clip dictionary and clip (names or hashes), again and again, arms and chest only, speed.
        // False while the dictionary loads (ask again). Without a dictionary the person stops what they do
        "ped_animation" => {
            let who = g.ped_from_handle(v.entity(0)?).ok_or("that person is gone")?;
            if !v.has(1) {
                who.stop_now().map_err(e)?;
                return none;
            }
            let hash = |i: usize| Ok::<u32, String>(if v.at(i).kind == INT { v.int(i)? as u32 } else { zrox::hash::joaat(&v.text(i)?.to_ascii_lowercase()) });
            let mut play = zrox::extra::PlayAnim::new(hash(1)?, hash(2)?, v.on(3), v.on(4), false);
            // seconds, not GTA V's weight a second: 8 faded in over 8 s (game run an0)
            (play.blend_in, play.blend_out, play.blend_out_alt) = (0.25, 0.25, 0.25);
            if v.has(5) {
                play.rate = v.num(5)?.clamp(0.05, 20.0);
            }
            alloc::vec![Out::Bool(who.play_anim(&play).map_err(e)?)]
        }
        // the mod shop's categories and options (engine, exhaust, turbo too): lines "item category fitted"; From VITrainer
        "vehicle_shop" => {
            let lines: Vec<String> = vehicle(g, v, 0)?.shop_items().map_err(e)?.iter().map(|i| format!("{:08x} {:08x} {}", i.hash, i.slot, i.installed as u8)).collect();
            alloc::vec![Out::Text(lines.join("\n"))]
        }
        // the particle effects that can play now, by hash, a line each
        "fx_list" => {
            let all: Vec<String> = g.particle_effects().iter().map(|f| format!("{:08x}", f.hash())).collect();
            alloc::vec![Out::Text(all.join("\n"))]
        }
        "vehicle_names" => {
            let names: Vec<String> = g.vehicle_models().iter().map(|m| m.label()).collect();
            alloc::vec![Out::Text(names.join("\n"))]
        }
        "weapon_names" => {
            let names: Vec<String> = g.weapons().iter().map(|m| m.label()).collect();
            alloc::vec![Out::Text(names.join("\n"))]
        }
        // ---- models and objects (props) ----
        // known (the game has the model), loaded (its data is in memory), kind
        "model_info" => {
            use zrox::__private::rt::engine;
            match engine::lookup_model(any_model(v, 0)?.hash()) {
                Some(m) => alloc::vec![Out::Bool(true), Out::Bool(engine::model_loaded(m.id)), Out::Int(m.kind.into())],
                None => alloc::vec![Out::Bool(false), Out::Bool(false), Out::Int(-1)],
            }
        }
        "object_spawn" => {
            let model = any_model(v, 0)?;
            match g.spawn_object(model, v.vec(1)?, if v.has(4) { v.num(4)?.to_radians() } else { 0.0 }) {
                Ok(o) => alloc::vec![Out::Entity(o.entity().handle().map_err(e)?)],
                Err(zrox::Error::ModelNotLoaded) => alloc::vec![Out::Bool(false)],
                Err(error) => return Err(e(error)),
            }
        }
        // a type file (.ztyp) of the game's store, by name without folder or extension: found, loaded, kept
        "types_info" => {
            let name = v.text(0)?;
            match types::find(name, name64(name)).map_err(|w| w.to_string())? {
                Some(s) => alloc::vec![Out::Bool(true), Out::Bool(s.loaded()), Out::Bool(s.flags().is_some_and(|f| f & 1 != 0))],
                None => alloc::vec![Out::Bool(false), Out::Bool(false), Out::Bool(false)],
            }
        }
        // asks for a type file to be loaded and kept, so that the game knows all its models; true if this asked
        "types_keep" => {
            let name = v.text(0)?;
            let slot = types::find(name, name64(name)).map_err(|w| w.to_string())?.ok_or_else(|| format!("the game has no type file {name}"))?;
            alloc::vec![Out::Bool(slot.keep().ok_or("the game refused the request")?)]
        }
        // what stands within a radius of a point, a line each: "object|building|vehicle model x y z drawn"
        // (drawn: whether it has its drawable)
        "object_near" => {
            let (at, r) = (v.vec(0)?, v.num(3)?);
            let mut lines = Vec::new();
            for (word, kind) in [("object", zrox::EntityKind::Object), ("building", zrox::EntityKind::Building), ("vehicle", zrox::EntityKind::Vehicle)] {
                for one in g.entities_near(kind, at, r).map_err(e)? {
                    let (Ok(m), Ok(p)) = (one.model(), one.position()) else { continue };
                    // SAFETY: `entities_near` lists live pool slots; the drawable pointer is a plain field.
                    let drawn = unsafe { *((one.address() + zrox::__private::rt::layout::game::ENTITY_DRAWABLE) as *const usize) } != 0;
                    lines.push(format!("{word} {:016x} {:.1} {:.1} {:.1} {}", m.hash(), p.x, p.y, p.z, drawn));
                }
            }
            alloc::vec![Out::Text(lines.join("\n"))]
        }
        // ---- a camera of the script's own ----
        "camera_look" => {
            let (from, to) = (v.vec(0)?, v.vec(3)?);
            let fov = if v.has(6) { v.num(6)? } else { 50.0 };
            let rotation = zrox::camera::look_at(from, to);
            let held = CAMERA.load(Ordering::Acquire);
            let cam = match held.checked_sub(1).map(|id| zrox::Camera::from_id(id as i32)).filter(|c| c.exists()) {
                Some(cam) => {
                    cam.set_view(zrox::CameraView { position: from, rotation, fov }).map_err(e)?;
                    cam.set_fov(fov).map_err(e)?; // the view's own fov did not take (game run wi9)
                    cam
                }
                None => {
                    let cam = g.create_camera(from, rotation, fov).map_err(e)?;
                    CAMERA.store(cam.id() as usize + 1, Ordering::Release);
                    cam
                }
            };
            g.keep_cameras_on_screen(true).map_err(e)?;
            g.render_cameras(&cam, 0).map_err(e)?;
            return none;
        }
        "camera_off" => {
            let _ = g.keep_cameras_on_screen(false);
            let stopped = g.stop_rendering_cameras(0);
            if let Some(id) = CAMERA.swap(0, Ordering::AcqRel).checked_sub(1) {
                zrox::Camera::from_id(id as i32).destroy();
            }
            stopped.map_err(e)?;
            return none;
        }
        // ---- anything placed ----
        "position" => three(g.entity_from_handle(v.entity(0)?).map_err(e)?.position().map_err(e)?),
        "move" => { g.entity_from_handle(v.entity(0)?).map_err(e)?.set_position(v.vec(1)?).map_err(e)?; return none }
        "turn" => { g.entity_from_handle(v.entity(0)?).map_err(e)?.set_heading(v.num(1)?.to_radians()).map_err(e)?; return none }
        "heading" => alloc::vec![Out::Num(f64::from(g.entity_from_handle(v.entity(0)?).map_err(e)?.heading().map_err(e)?).to_degrees())],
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
