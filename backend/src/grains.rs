//! The turns of an engine in a recording (two rounds of its shaft, in which each cylinder fires once).
//!
//! The game plays an engine from recordings in which it goes through its speeds: it jumps to the turn whose speed is the
//! one the car has now. So a recording that takes the place of one needs its turns found: how fast the engine goes at each
//! moment (`follow`), and from there where each turn starts (`cut`).

use anyhow::{Result, ensure};
use rayon::prelude::*;

use crate::audio_file;
use crate::bank::{Grain, Grains};

const RATE: f32 = 32_000.0;
/// What the speed is looked for in: every fourth sample is enough.
const LESS: usize = 4;
/// Samples at `RATE` between two moments at which the speed is looked for.
const HOP: usize = 640;
/// How many speeds an octave are tried.
const FINE: f32 = 60.0;

/// How fast an engine goes in a recording, in turns a second (a turn is two rounds: 120 rounds a minute).
#[derive(Clone, Copy, Debug)]
pub struct Speeds {
    pub from: f32,
    pub to: f32,
}

impl Speeds {
    /// Where the speed should be at a part of the way through.
    fn at(self, part: f32) -> f32 {
        self.from * (self.to / self.from).powf(part)
    }
}

fn likeness(a: &[f32], b: &[f32]) -> f32 {
    let (mut ab, mut aa, mut bb) = (0f32, 1e-6f32, 1e-6f32);
    for (x, y) in a.iter().zip(b) {
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    ab / (aa * bb).sqrt()
}

/// The speed at every `HOP` samples. It is about what `speeds` says, and changes without jumps.
fn follow(x: &[f32], speeds: Speeds) -> Vec<f32> {
    let small: Vec<f32> = x.chunks(LESS).map(|c| c.iter().sum::<f32>() / c.len() as f32).collect();
    let rate = RATE / LESS as f32;
    let moments = x.len().div_ceil(HOP).max(1);
    let (low, high) = (speeds.from.min(speeds.to) / 1.25, speeds.from.max(speeds.to) * 1.25);
    let count = ((high / low).log2() * FINE).ceil() as usize + 1;
    let speed = |i: usize| low * 2f32.powf(i as f32 / FINE);
    // how alike two turns side by side are, around each moment, at each speed
    let alike: Vec<Vec<f32>> = (0..moments)
        .into_par_iter()
        .map(|m| {
            let middle = m * HOP / LESS;
            (0..count)
                .map(|i| {
                    let turn = (rate / speed(i)).round() as usize;
                    let from = middle.saturating_sub(turn).min(small.len().saturating_sub(2 * turn));
                    if from + 2 * turn > small.len() {
                        return -0.5;
                    }
                    likeness(&small[from..from + turn], &small[from + turn..from + 2 * turn])
                })
                .collect()
        })
        .collect();
    // An engine can do most of its way early or late: the way that fits best is the one.
    let bends: &[f32] = if (speeds.to / speeds.from).log2().abs() < 0.5 { &[1.0] } else { &[0.35, 0.5, 0.7, 1.0, 1.4, 2.0, 2.8] };
    let reach = 4usize;
    let way = |bend: f32| -> (f32, Vec<f32>) {
        let mut best = vec![0f32; count];
        let mut back: Vec<Vec<u16>> = Vec::with_capacity(moments);
        for m in 0..moments {
            let expected = speeds.at((m as f32 / moments as f32).powf(bend));
            let mut now = vec![0f32; count];
            let mut from = vec![0u16; count];
            for i in 0..count {
                let (j, v) = (i.saturating_sub(reach)..(i + reach + 1).min(count))
                    .map(|j| (j, best[j] - 0.03 * (i as f32 - j as f32).powi(2)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                let off = (speed(i) / expected).log2();
                (now[i], from[i]) = (v + alike[m][i] - 1.5 * off * off, j as u16);
            }
            best = now;
            back.push(from);
        }
        let mut at = (0..count).max_by(|a, b| best[*a].total_cmp(&best[*b])).unwrap();
        let fits = best[at];
        let mut path = vec![0f32; moments];
        for m in (0..moments).rev() {
            path[m] = speed(at);
            at = back[m][at] as usize;
        }
        (fits, path)
    };
    let path = bends.par_iter().map(|b| way(*b)).max_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
    // the steps between the speeds that were tried go away
    (0..moments)
        .map(|m| {
            let (a, b) = (m.saturating_sub(4), (m + 5).min(moments));
            path[a..b].iter().sum::<f32>() / (b - a) as f32
        })
        .collect()
}

fn between(speeds: &[f32], place: usize) -> f32 {
    let at = place as f32 / HOP as f32;
    let i = (at as usize).min(speeds.len() - 1);
    let next = speeds[(i + 1).min(speeds.len() - 1)];
    speeds[i] + (next - speeds[i]) * (at - i as f32).min(1.0)
}

/// The turns, each starting where it looks most like the one before.
fn cut(x: &[f32], speeds: &[f32]) -> Vec<Grain> {
    let mut out: Vec<Grain> = Vec::new();
    let mut at = 256.min(x.len() / 4);
    loop {
        let pitch = between(speeds, at);
        let turn = (RATE / pitch) as usize;
        if at + turn > x.len() {
            break;
        }
        let peak = x[at..at + turn].iter().fold(0f32, |a, b| a.max(b.abs()));
        out.push(Grain { at: at as u32, pitch, peak, around: peak });
        let slack = turn / 14;
        let this = &x[at..at + turn];
        let like = |d: usize| x.get(at + d..at + d + turn).map_or(-9.0, |b| likeness(this, b) - 0.3 * ((d as f32 - turn as f32) / turn as f32).abs());
        // coarse, then fine
        let coarse = (turn - slack..=turn + slack).step_by(6).max_by(|a, b| like(*a).total_cmp(&like(*b))).unwrap_or(turn);
        at += (coarse.saturating_sub(5)..=coarse + 5).max_by(|a, b| like(*a).total_cmp(&like(*b))).filter(|d| like(*d) > -8.0).unwrap_or(turn).max(64);
    }
    around(&mut out);
    out
}

/// Each turn's peak measured again from `x`, as after its loudest moments were brought down.
pub fn remeasure(grains: &mut Grains, x: &[f32]) {
    let ends: Vec<usize> = grains.grains.iter().skip(1).map(|g| g.at as usize).chain([x.len()]).collect();
    for (g, end) in grains.grains.iter_mut().zip(ends) {
        let (from, to) = ((g.at as usize).min(x.len()), end.min(x.len()));
        g.peak = x[from..to.max(from)].iter().fold(0f32, |a, b| a.max(b.abs()));
    }
    around(&mut grains.grains);
}

fn around(all: &mut [Grain]) {
    let peaks: Vec<f32> = all.iter().map(|g| g.peak).collect();
    for (i, g) in all.iter_mut().enumerate() {
        let part = &peaks[i.saturating_sub(7)..(i + 8).min(peaks.len())];
        g.around = part.iter().sum::<f32>() / part.len() as f32;
    }
}

/// The same runs of turns as `was` has, at the same speeds as far as there are such.
fn loops(new: &[Grain], was: &Grains) -> Vec<Vec<u32>> {
    let ends = |g: &[Grain]| (g[0].pitch.ln(), g[g.len() - 1].pitch.ln());
    let part = |g: &[Grain], i: usize| {
        let (a, b) = ends(g);
        if (b - a).abs() < 0.05 { i as f32 / g.len() as f32 } else { ((g[i].pitch.ln() - a) / (b - a)).clamp(0.0, 1.0) }
    };
    was.loops
        .iter()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let want = part(&was.grains, (l[l.len() / 2] as usize).min(was.grains.len() - 1));
            let middle = (0..new.len()).min_by(|a, b| (part(new, *a) - want).abs().total_cmp(&(part(new, *b) - want).abs())).unwrap();
            let count = l.len().min(new.len());
            let from = middle.saturating_sub(count / 2).min(new.len() - count);
            (from as u32..(from + count) as u32).collect()
        })
        .collect()
}

fn finish(x: &[f32], speeds: &[f32], was: &Grains) -> Result<Grains> {
    let grains = cut(x, speeds);
    ensure!(grains.len() >= 4, "the recording is too short for an engine: it needs some seconds");
    let loops = loops(&grains, was);
    Ok(Grains { grains, loops })
}

/// The turns of a recording (32 kHz) when they are known: where each starts, and turns a second.
pub fn known(x: &[f32], turns: &[(u32, f32)], was: &Grains) -> Result<Grains> {
    let mut grains: Vec<Grain> = turns
        .iter()
        .filter_map(|(at, pitch)| {
            let part = x.get(*at as usize..*at as usize + (RATE / pitch) as usize)?;
            let peak = part.iter().fold(0f32, |a, b| a.max(b.abs()));
            Some(Grain { at: *at, pitch: *pitch, peak, around: peak })
        })
        .collect();
    ensure!(grains.len() >= 4, "the recording is too short for an engine: it needs some seconds");
    around(&mut grains);
    let loops = loops(&grains, was);
    Ok(Grains { grains, loops })
}

/// The turns in a recording (32 kHz) of an engine that goes through its speeds, about `speeds`.
pub fn find(x: &[f32], speeds: Speeds, was: &Grains) -> Result<Grains> {
    ensure!(x.len() > RATE as usize / 2, "the recording is too short for an engine: it needs some seconds");
    finish(x, &follow(x, speeds), was)
}

/// A recording and its turns with only as many of them, evenly picked, as `seconds` hold: the same engine through the same speeds,
/// sooner. Each turn that follows one it didn't is faded in from what did (3 ms at most). None: it is no longer than that, or
/// would have too few left.
pub fn thin(x: &[f32], g: &Grains, seconds: f32) -> Option<(Vec<f32>, Grains)> {
    let n = g.grains.len();
    let keep = (n as f32 * seconds * RATE / x.len().max(1) as f32) as usize;
    if keep >= n || keep < 8 {
        return None;
    }
    let start = |i: usize| (g.grains[i].at as usize).min(x.len());
    // the last turn stays: what comes after it is its end
    let picked: Vec<usize> = (0..keep).map(|k| k * (n - 1) / (keep - 1)).collect();
    let mut out: Vec<f32> = x[..start(picked[0])].to_vec();
    let mut turns = Vec::with_capacity(keep);
    for (k, &i) in picked.iter().enumerate() {
        let (from, to) = (start(i), if i + 1 < n { start(i + 1) } else { x.len() });
        turns.push((out.len() as u32, g.grains[i].pitch));
        out.extend_from_slice(&x[from..to]);
        let Some(before) = k.checked_sub(1).map(|k| picked[k] + 1).filter(|b| *b != i) else { continue };
        let (was, len) = (start(before), (to - from).min(4 * 96) / 4);
        let at = out.len() - (to - from);
        for m in 0..len {
            let w = (m + 1) as f32 / (len + 1) as f32;
            out[at + m] = out[at + m] * w + x.get(was + m).copied().unwrap_or(0.0) * (1.0 - w);
        }
    }
    let grains = known(&out, &turns, g).ok()?;
    Some((out, grains))
}

/// The speed of a recording that stays at one: `found`, or one next to the `said` when that fits about as well. Cylinders that all
/// sound the same fit as well with one of them too many or too few in a turn, and the engine would be a quarter too fast.
fn near(x: &[f32], said: f32, found: f32) -> f32 {
    if (found / said).log2().abs() < 0.085 {
        return found;
    }
    let fits = |speed: f32| {
        let turn = (RATE / speed).round() as usize;
        let from: Vec<usize> = (0..12).map(|i| x.len().saturating_sub(2 * turn) * i / 11).filter(|f| f + 2 * turn <= x.len()).collect();
        from.iter().map(|f| likeness(&x[*f..f + turn], &x[f + turn..f + 2 * turn])).sum::<f32>() / from.len().max(1) as f32
    };
    let best = |middle: f32| (-60..=60).into_par_iter().map(|i| middle * (1.0 + i as f32 * 0.001)).map(|v| (v, fits(v))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let (here, there) = (best(said), best(found));
    if here.1 > there.1 - 0.03 { here.0 } else { found }
}

/// Makes a recording that goes through `speeds` in `seconds` from one that stays at `steady`.
pub fn sweep(x: &[f32], steady: f32, speeds: Speeds, seconds: f32, was: &Grains) -> Result<(Vec<f32>, Grains)> {
    ensure!(x.len() > RATE as usize / 2, "the recording is too short for an engine: it needs half a second at least");
    // its true speed, near what was said
    let mut found = follow(x, Speeds { from: steady, to: steady });
    found.sort_by(f32::total_cmp);
    let steady = near(x, steady, found[found.len() / 2]);
    // whole turns, with the end faded into the start, to go round in
    let turn = RATE / steady;
    let fade = (turn as usize).min(x.len() / 4);
    let turns = ((x.len() - fade) as f32 / turn).floor().max(1.0);
    let round = ((turns * turn) as usize).min(x.len() - fade);
    let mut ring = x[..round].to_vec();
    for i in 0..fade {
        let k = i as f32 / fade as f32;
        ring[i] = x[i] * k.sqrt() + x[round + i] * (1.0 - k).sqrt();
    }
    let long: Vec<f32> = ring.iter().chain(&ring).copied().collect();
    let n = (seconds * RATE) as usize;
    let mut out = Vec::with_capacity(n);
    let mut place = 0f64;
    for i in 0..n {
        let step = f64::from(speeds.at(i as f32 / n as f32) / steady);
        out.push(audio_file::at(&long, place + if place < 64.0 { round as f64 } else { 0.0 }, step));
        place = (place + step) % round as f64;
    }
    let curve: Vec<f32> = (0..n.div_ceil(HOP)).map(|m| speeds.at((m * HOP) as f32 / n as f32)).collect();
    let grains = finish(&out, &curve, was)?;
    Ok((out, grains))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thinned_engine_goes_through_the_same_speeds() {
        let turns: Vec<(u32, f32)> = (0..400).map(|i| (i * 1000, 10.0 + i as f32 * 0.1)).collect();
        let x: Vec<f32> = (0..404_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let g = Grains { grains: turns.iter().map(|t| Grain { at: t.0, pitch: t.1, peak: 0.5, around: 0.5 }).collect(), loops: vec![vec![0, 1]] };
        let (y, h) = thin(&x, &g, 5.0).unwrap();
        assert!((y.len() as f32 / RATE - 5.0).abs() < 0.3, "{} s", y.len() as f32 / RATE);
        assert!((h.grains[0].pitch, h.grains[h.grains.len() - 1].pitch) == (10.0, turns[399].1) && h.grains.windows(2).all(|w| w[0].at < w[1].at && w[0].pitch < w[1].pitch));
        assert!(h.loops.len() == 1 && thin(&x, &g, 60.0).is_none());
    }

    /// Eight cylinders, none quite like the next, through a pipe.
    fn engine(seconds: f32, from: f32, to: f32) -> (Vec<f32>, Vec<f32>) {
        let n = (seconds * RATE) as usize;
        let (mut x, mut speed) = (vec![0f32; n], vec![0f32; n]);
        let mut phase = 0f32;
        let mut fired = 0;
        for i in 0..n {
            let v = from * (to / from).powf(i as f32 / n as f32);
            speed[i] = v;
            phase += v / RATE;
            while phase * 8.0 >= fired as f32 {
                let loud = [1.0, 0.8, 0.95, 0.7, 1.1, 0.85, 0.9, 0.75][fired % 8];
                for k in 0..600.min(n - i) {
                    let t = k as f32 / RATE;
                    x[i + k] += loud * 0.3 * (-t * 250.0).exp() * (t * 2.0 * std::f32::consts::PI * 180.0).sin();
                }
                fired += 1;
            }
        }
        (x, speed)
    }

    fn original() -> Grains {
        Grains { grains: (0..200).map(|i| Grain { at: i * 900, pitch: 8.0 + i as f32 * 0.25, peak: 0.5, around: 0.5 }).collect(), loops: vec![vec![0, 1, 2], (90..110).collect(), (180..200).collect()] }
    }

    #[test]
    fn an_engine_that_speeds_up() {
        let (x, speed) = engine(8.0, 9.0, 60.0);
        // told a little wrong
        let g = find(&x, Speeds { from: 8.5, to: 64.0 }, &original()).unwrap();
        let off: Vec<f32> = g.grains.iter().map(|g| (g.pitch / speed[g.at as usize] - 1.0).abs()).collect();
        let mean = off.iter().sum::<f32>() / off.len() as f32;
        assert!(mean < 0.02, "{mean}");
        // they follow one another
        let turns: f32 = speed.iter().sum::<f32>() / RATE;
        assert!((g.grains.len() as f32 - turns).abs() < turns * 0.02, "{} of {turns}", g.grains.len());
        assert_eq!(g.loops.len(), 3);
        assert!(g.loops.iter().all(|l| l.iter().all(|i| (*i as usize) < g.grains.len())));
        assert!(g.loops[0][0] < g.loops[1][0] && g.loops[1][0] < g.loops[2][0]);
    }

    #[test]
    fn cylinders_that_sound_the_same_keep_the_speed_that_was_said() {
        // four of them at 900 rpm, 30 firings a second, with a tone over them
        let x: Vec<f32> = (0..192_000)
            .map(|i| {
                let t = i as f32 / RATE;
                let p = (t * 30.0).fract();
                (-9.0 * p).exp() * (p * 71.2).sin() * 0.6 + 0.15 * ((t * 6000.0).fract() * std::f32::consts::TAU).sin()
            })
            .collect();
        for said in [7.5, 7.3, 7.7] {
            assert!((near(&x, said, 6.0) / 7.5 - 1.0).abs() < 0.01);
        }
        let (y, g) = sweep(&x, 7.5, Speeds { from: 8.43, to: 8.43 }, 4.0, &original()).unwrap();
        let turn = (RATE / 8.43 / 4.0).round() as usize;
        assert!(likeness(&y[30_000..40_000], &y[30_000 + turn..40_000 + turn]) > 0.8);
        assert!(g.grains.iter().all(|g| (g.pitch / 8.43 - 1.0).abs() < 0.02));
        // one whose cylinders differ, and that was told wrong by more than a tenth, is still found
        let x: Vec<f32> = (0..64_000)
            .map(|i| {
                let p = (i as f32 / RATE * 25.0).fract() * 4.0;
                [1.0, 0.1, 0.6, 0.2][p as usize % 4] * (-6.0 * p.fract()).exp() * (p.fract() * 20.0).sin()
            })
            .collect();
        assert!((near(&x, 22.0, 25.0) / 25.0 - 1.0).abs() < 0.01);
    }

    #[test]
    fn one_speed_becomes_all() {
        let (x, _) = engine(1.5, 25.0, 25.0);
        let (y, g) = sweep(&x, 24.0, Speeds { from: 9.0, to: 60.0 }, 6.0, &original()).unwrap();
        assert_eq!(y.len(), 192_000);
        assert!(g.grains[0].pitch < 10.0 && g.grains.last().unwrap().pitch > 55.0);
        let k = g.grains.windows(2).map(|w| ((w[1].at - w[0].at) as f32 * w[0].pitch / RATE - 1.0).abs()).sum::<f32>() / g.grains.len() as f32;
        assert!(k < 0.04, "{k}");
    }
}
