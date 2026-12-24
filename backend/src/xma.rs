//! XMA2, one channel: the sound of the game's engine recordings (codec 5 of an audio bank).
//!
//! XMA2 is WMA Pro with frames of 512 samples in packets of 2 KiB. The decoder follows FFmpeg's
//! libavcodec/wmaprodec.c (n7.1; Copyright (c) 2007 Baptiste Coudurier, Benjamin Larsson, Ulion; Copyright (c)
//! 2008 - 2011 Sascha Sommer, Benjamin Larsson; LGPL 2.1 or later). The encoder is ours: it writes what that decoder
//! reads, in the form the game's own files have:
//!
//! - every packet stands alone (no frame goes on in the next), so the game can begin at any of them;
//! - every frame is in four blocks of 128 samples, which settle sooner than one of 512;
//! - the bits left over are ones.

use std::f32::consts::PI;
use std::sync::OnceLock;

use anyhow::{Context, Result, bail, ensure};
use rayon::prelude::*;

use crate::xma_tables::*;

pub const PACKET: usize = 2048;
pub const FRAME: usize = 512;
/// A block of 128 samples, the shortest.
const SHORT: usize = 128;
/// The rates that have bands of their own.
const RATES: [u32; 4] = [24_000, 32_000, 44_100, 48_000];
/// The one of them that is written here.
pub const RATE: u32 = RATES[WRITTEN];
const WRITTEN: usize = 1;
/// 90 dB: where the step of the quantizer is counted from, for 16 bits.
const STEP_BASE: i32 = 90;

// ---------- bits ----------

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
    end: usize,
}

impl Reader<'_> {
    fn bit(&mut self) -> Result<u32> {
        ensure!(self.at < self.end, "the sound ends in the middle of a frame");
        let b = self.data[self.at >> 3] >> (7 - (self.at & 7)) & 1;
        self.at += 1;
        Ok(u32::from(b))
    }

    fn bits(&mut self, n: u32) -> Result<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = v << 1 | self.bit()?;
        }
        Ok(v)
    }
}

#[derive(Default, Clone)]
struct Writer {
    data: Vec<u8>,
    len: usize,
}

impl Writer {
    fn put(&mut self, n: u32, v: u32) {
        for i in (0..n).rev() {
            if self.len & 7 == 0 {
                self.data.push(0);
            }
            *self.data.last_mut().unwrap() |= ((v >> i & 1) as u8) << (7 - (self.len & 7));
            self.len += 1;
        }
    }

    fn join(&mut self, other: &Writer) {
        for i in 0..other.len {
            self.put(1, u32::from(other.data[i >> 3] >> (7 - (i & 7)) & 1));
        }
    }
}

// ---------- codes ----------

/// A prefix code: the codes go up in the order of its table.
struct Code {
    /// Per symbol: the code and its length; length 0 where there is no such symbol.
    codes: Vec<(u32, u8)>,
    /// Per length, the codes (sorted) and their symbols.
    by_len: Vec<Vec<(u32, u16)>>,
}

impl Code {
    fn new(table: impl Iterator<Item = (u16, u8)>) -> Self {
        let (mut codes, mut by_len) = (Vec::new(), vec![Vec::new(); 33]);
        let mut next = 0u64;
        for (symbol, len) in table {
            let code = (next >> (32 - len)) as u32;
            next += 1u64 << (32 - len);
            if codes.len() <= symbol as usize {
                codes.resize(symbol as usize + 1, (0, 0));
            }
            codes[symbol as usize] = (code, len);
            by_len[len as usize].push((code, symbol));
        }
        Self { codes, by_len }
    }

    fn read(&self, r: &mut Reader) -> Result<usize> {
        let mut code = 0;
        for list in &self.by_len[1..] {
            code = code << 1 | r.bit()?;
            if let Ok(i) = list.binary_search_by_key(&code, |c| c.0) {
                return Ok(list[i].1 as usize);
            }
        }
        bail!("a code that XMA has not");
    }

    fn write(&self, w: &mut Writer, symbol: usize) {
        let (code, len) = self.codes[symbol];
        debug_assert!(len > 0);
        w.put(u32::from(len), code);
    }

    /// The length of a symbol's code; None where it has none.
    fn len(&self, symbol: usize) -> Option<u32> {
        self.codes.get(symbol).filter(|c| c.1 > 0).map(|c| u32::from(c.1))
    }
}

struct Tables {
    scale: Code,
    scale_run: Code,
    vec4: Code,
    vec2: Code,
    vec1: Code,
    /// Both tables for runs of zeros, with the run and the level of each symbol.
    coef: [(Code, &'static [u16], &'static [u16]); 2],
    /// Per table, the symbol of (run, level).
    pairs: [std::collections::HashMap<(u16, u16), u16>; 2],
    /// Edges of the bands of a block of 512 >> i, for sounds up to each of `RATES`.
    bands: [[Vec<usize>; 3]; 4],
    /// cos(pi / n * (i + n + 1/2) * (k + 1/2)), by i * n + k, for the same blocks.
    cosines: [Vec<f32>; 3],
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let pairs = |run: &[u16], level: &[u16]| (2..run.len()).map(|i| ((run[i], level[i]), i as u16)).collect();
        let of = |t: &[(u8, u8)]| Code::new(t.iter().map(|&(s, l)| (u16::from(s), l)).collect::<Vec<_>>().into_iter());
        let bands = |rate: usize, i: u32| {
            let len = FRAME >> i;
            let mut out = vec![0usize];
            for f in CRITICAL_FREQ {
                let at = (len * 2 * f as usize / rate + 2) & !3;
                if at > *out.last().unwrap() {
                    out.push(at);
                }
                if at >= len {
                    break;
                }
            }
            *out.last_mut().unwrap() = len;
            out
        };
        Tables {
            scale: of(&SCALE_TABLE),
            scale_run: of(&SCALE_RL_TABLE),
            vec4: Code::new(VEC4_SYMS.iter().copied().zip(VEC4_LENS)),
            vec2: of(&VEC2_TABLE),
            vec1: of(&VEC1_TABLE),
            coef: [(Code::new(COEF0_SYMS.iter().copied().zip(COEF0_LENS)), &COEF0_RUN, &COEF0_LEVEL), (of(&COEF1_TABLE), &COEF1_RUN, &COEF1_LEVEL)],
            pairs: [pairs(&COEF0_RUN, &COEF0_LEVEL), pairs(&COEF1_RUN, &COEF1_LEVEL)],
            bands: RATES.map(|r| [bands(r as usize, 0), bands(r as usize, 1), bands(r as usize, 2)]),
            cosines: [cosines(FRAME), cosines(256), cosines(SHORT)],
        }
    })
}

fn large(r: &mut Reader) -> Result<u32> {
    let mut n = 8;
    for more in [8, 8, 7] {
        if r.bit()? == 0 {
            break;
        }
        n += more;
    }
    r.bits(n)
}

fn put_large(w: &mut Writer, v: u32) {
    match v {
        0..=0xFF => w.put(9, v),
        0x100..=0xFFFF => {
            w.put(2, 0b10);
            w.put(16, v);
        }
        _ => {
            w.put(3, 0b110);
            w.put(24, v.min(0xFF_FFFF));
        }
    }
}

const fn large_len(v: u32) -> u32 {
    match v {
        0..=0xFF => 9,
        0x100..=0xFFFF => 18,
        _ => 27,
    }
}

fn cosines(n: usize) -> Vec<f32> {
    (0..n * n).map(|x| (PI as f64 / n as f64 * ((x / n + n) as f64 + 0.5) * ((x % n) as f64 + 0.5)).cos() as f32).collect()
}

fn with_cosines<R>(n: usize, f: impl FnOnce(&[f32]) -> R) -> R {
    f(&tables().cosines[(FRAME / n).ilog2() as usize])
}

// ---------- decoding ----------

struct Decoder {
    bands: &'static [Vec<usize>; 3],
    /// Half a frame that waits for what it overlaps with, then the frame being read and half a frame after it.
    out: Vec<f32>,
    last_block: usize,
}

/// What one frame says of itself.
#[derive(Default, Debug, Clone, PartialEq)]
pub struct FrameInfo {
    pub blocks: Vec<usize>,
    pub trim_start: u32,
    pub trim_end: u32,
    pub bits: u32,
    pub drc: u32,
}

impl Decoder {
    fn new(rate: u32) -> Self {
        let bands = &tables().bands[RATES.iter().position(|r| rate <= *r).unwrap_or(3)];
        Self { bands, out: vec![0.0; FRAME * 2], last_block: FRAME }
    }

    /// A frame from `r`; true when more follow in the packet.
    fn frame(&mut self, r: &mut Reader, out: &mut Vec<f32>) -> Result<(bool, FrameInfo)> {
        let start = r.at;
        let len = r.bits(15)? as usize;
        ensure!(len > 16 && start + len <= r.end, "a frame longer than its packet");
        let mut info = FrameInfo { bits: len as u32, ..Default::default() };
        r.bit()?; // all channels in the same blocks
        let mut at = 0;
        while at < FRAME {
            let n = if at == FRAME - SHORT || r.bit()? == 0 { if at == FRAME - SHORT { SHORT } else { FRAME } } else { FRAME >> (1 + r.bit()?) };
            at += n;
            ensure!(at <= FRAME, "blocks longer than their frame");
            info.blocks.push(n);
        }
        info.drc = r.bits(8)?;
        if r.bit()? == 1 {
            if r.bit()? == 1 {
                info.trim_start = r.bits(10)?;
            }
            if r.bit()? == 1 {
                info.trim_end = r.bits(10)?;
            }
        }
        let mut scales = Scales::default();
        let mut at = 0;
        for &n in &info.blocks {
            let coefs = block(r, self.bands, n, at == 0, &mut scales)?;
            let from = FRAME / 2 + at;
            match coefs {
                Some(c) => transform_back(&c, &mut self.out[from..from + n]),
                None => self.out[from..from + n].fill(0.0),
            }
            overlap(&mut self.out, from, self.last_block.min(n));
            self.last_block = n;
            at += n;
        }
        out.extend_from_slice(&self.out[..FRAME]);
        self.out.copy_within(FRAME..FRAME + FRAME / 2, 0);
        ensure!(r.at + 2 <= start + len, "a frame longer than it says");
        r.at = start + len - 1;
        Ok((r.bit()? == 1, info))
    }
}

#[derive(Default, Clone)]
struct Scales {
    values: Vec<i32>,
    step: i32,
    block: usize,
}

/// The bands of one block size seen from another: which of `from`'s bands covers the middle of each of `to`'s.
fn same_band(bands: &[Vec<usize>; 3], from: usize, to: usize) -> Vec<usize> {
    let (a, b) = (&bands[(FRAME / from).ilog2() as usize], &bands[(FRAME / to).ilog2() as usize]);
    let (sa, sb) = ((FRAME / from).ilog2(), (FRAME / to).ilog2());
    (0..b.len() - 1)
        .map(|i| {
            let middle = ((b[i] + b[i + 1] - 1) << sb) >> 1;
            let mut v = 0;
            while a[v + 1] << sa < middle {
                v += 1;
            }
            v
        })
        .collect()
}

/// A block's coefficients, scaled; None for silence.
fn block(r: &mut Reader, all: &[Vec<usize>; 3], n: usize, first: bool, scales: &mut Scales) -> Result<Option<Vec<f32>>> {
    let t = tables();
    let bands = &all[(FRAME / n).ilog2() as usize];
    if r.bit()? == 1 {
        // filler
        let mut skip = r.bits(2)?;
        if skip == 0 {
            let len = r.bits(4)?;
            skip = r.bits(len)? + 1;
        }
        r.at += skip as usize;
    }
    ensure!(r.bit()? == 0, "a bit of XMA that nobody knows is set");
    if r.bit()? == 0 {
        return Ok(None);
    }
    let vectors = r.bit()? == 1;
    let coded = if vectors { (r.bits(n.div_ceil(4).ilog2() + 1)? as usize) * 4 } else { n };
    ensure!(coded <= n, "more coefficients than the block has");
    let mut step = r.bits(6)? as i32;
    if step > 31 {
        step -= 64;
    }
    let mut quant = STEP_BASE + step;
    if step == -32 || step == 31 {
        let mut more = 0;
        loop {
            let s = r.bits(5)? as i32;
            more += s;
            if s != 31 {
                break;
            }
        }
        quant += if step == 31 { more } else { -more };
    }
    // sent in full once a frame, then as what changed; a block's own are kept for the blocks after it only if sent
    let mut now: Vec<i32> = if scales.block == 0 { vec![0; bands.len() - 1] } else { same_band(all, scales.block, n).iter().map(|&b| scales.values[b]).collect() };
    if first || r.bit()? == 1 {
        if scales.block == 0 {
            scales.step = r.bits(2)? as i32 + 1;
            let mut v = 45 / scales.step;
            for s in &mut now {
                v += t.scale.read(r)? as i32 - 60;
                *s = v;
            }
        } else {
            let mut i = 0;
            while i < now.len() {
                let (skip, level, plus);
                match t.scale_run.read(r)? {
                    0 => {
                        let code = r.bits(14)?;
                        (skip, level, plus) = ((code & 0x3F) >> 1, code as i32 >> 6, code & 1);
                    }
                    1 => break,
                    s => {
                        (skip, level) = (u32::from(SCALE_RL_RUN[s]), i32::from(SCALE_RL_LEVEL[s]));
                        plus = r.bit()?;
                    }
                }
                i += skip as usize;
                ensure!(i < now.len(), "a scale for a band the block has not");
                now[i] += if plus == 1 { level } else { -level };
                i += 1;
            }
        }
        scales.values = now.clone();
        scales.block = n;
    }
    let q = coefficients(r, n, coded, vectors)?;
    let top = *now.iter().max().unwrap();
    let mut out = vec![0f32; n];
    for (b, w) in bands.windows(2).enumerate() {
        let by = 10f32.powf((quant - (top - now[b]) * scales.step) as f32 / 20.0);
        for i in w[0]..w[1] {
            out[i] = q[i] as f32 * by;
        }
    }
    Ok(Some(out))
}

fn coefficients(r: &mut Reader, n: usize, coded: usize, vectors: bool) -> Result<Vec<i32>> {
    let t = tables();
    let (code, runs, levels) = &t.coef[r.bit()? as usize];
    let mut q = vec![0i32; n];
    let (mut at, mut zeros, mut run_mode) = (0, 0, false);
    while (vectors || !run_mode) && at + 3 < coded {
        let mut v = [0u32; 4];
        let s = t.vec4.read(r)?;
        if s == 0 {
            for pair in v.chunks_mut(2) {
                match t.vec2.read(r)? {
                    0 => {
                        for x in pair {
                            *x = t.vec1.read(r)? as u32;
                            if *x == 100 {
                                *x += large(r)?;
                            }
                        }
                    }
                    s => (pair[0], pair[1]) = ((s as u32 - 1) >> 4, (s as u32 - 1) & 15),
                }
            }
        } else {
            let s = s as u32 - 1;
            v = [s >> 12, s >> 8 & 15, s >> 4 & 15, s & 15];
        }
        for x in v {
            if x == 0 {
                zeros += 1;
                run_mode |= zeros > n >> 8;
            } else {
                q[at] = if r.bit()? == 1 { x as i32 } else { -(x as i32) };
                zeros = 0;
            }
            at += 1;
        }
    }
    while at < n {
        let level;
        match code.read(r)? {
            0 => {
                level = large(r)?;
                if r.bit()? == 1 {
                    at += if r.bit()? == 0 {
                        r.bits(2)? as usize + 1
                    } else {
                        ensure!(r.bit()? == 0, "a run that is broken");
                        r.bits((n - 1).ilog2() + 1)? as usize + 4
                    };
                }
            }
            1 => break,
            s => {
                at += runs[s] as usize;
                level = u32::from(levels[s]);
            }
        }
        ensure!(at < n, "a run past the end of the block");
        q[at] = if r.bit()? == 1 { level as i32 } else { -(level as i32) };
        at += 1;
    }
    Ok(q)
}

/// The middle half of the inverse transform of a block.
fn transform_back(coefs: &[f32], out: &mut [f32]) {
    let n = coefs.len();
    let scale = 2.0 / n as f32 / 32768.0;
    with_cosines(n, |cos| {
        for (i, o) in out.iter_mut().enumerate() {
            let row = &cos[i * n..(i + 1) * n];
            *o = -scale * coefs.iter().zip(row).map(|(a, b)| a * b).sum::<f32>();
        }
    });
}

/// Joins the halves on both sides of `at` over `len` samples with a sine window.
fn overlap(out: &mut [f32], at: usize, len: usize) {
    let half = len / 2;
    let window = |i: usize| ((i as f32 + 0.5) * PI / (2 * len) as f32).sin();
    for i in 0..half {
        let j = len - 1 - i;
        let (a, b) = (out[at - half + i], out[at + half - 1 - i]);
        let (wi, wj) = (window(i), window(j));
        out[at - half + i] = a * wj - b * wi;
        out[at + half - 1 - i] = a * wi + b * wj;
    }
}

/// The samples of an XMA2 stream, as they come out of the decoder, and what its frames are like. The first frame is
/// among them: it only starts the overlap, and says itself that it is to be cut off (`trim_start`).
pub fn decode(data: &[u8], rate: u32) -> Result<(Vec<f32>, Vec<Vec<FrameInfo>>)> {
    let (mut out, mut packets) = (Vec::new(), Vec::new());
    let mut d = Decoder::new(rate);
    for packet in data.chunks_exact(PACKET) {
        let mut r = Reader { data: packet, at: 0, end: PACKET * 8 };
        let frames = r.bits(6)?;
        ensure!(r.bits(15)? == 0, "a frame that began in the packet before");
        r.bits(11)?;
        let mut infos = Vec::new();
        for _ in 0..frames {
            let (more, info) = d.frame(&mut r, &mut out).with_context(|| format!("packet {}, frame {}", packets.len(), infos.len()))?;
            infos.push(info);
            if !more {
                break;
            }
        }
        packets.push(infos);
    }
    Ok((out, packets))
}

// ---------- encoding ----------

/// Turns the samples under a block, folded at its edges, into its coefficients.
fn transform(x: &[f32]) -> Vec<f32> {
    let n = x.len();
    let mut out = vec![0f32; n];
    with_cosines(n, |cos| {
        for (i, v) in x.iter().enumerate() {
            for (o, c) in out.iter_mut().zip(&cos[i * n..]) {
                *o -= v * 32768.0 * c;
            }
        }
    });
    out
}

/// The transpose of `overlap`: what the halves on both sides must be for it to give the samples back.
fn fold(x: &mut [f32], at: usize, len: usize) {
    let half = len / 2;
    let window = |i: usize| ((i as f32 + 0.5) * PI / (2 * len) as f32).sin();
    for i in 0..half {
        let j = len - 1 - i;
        let (a, b) = (x[at - half + i], x[at + half - 1 - i]);
        let (wi, wj) = (window(i), window(j));
        x[at - half + i] = a * wj + b * wi;
        x[at + half - 1 - i] = b * wj - a * wi;
    }
}

/// The cost in bits of `level` after `run` zeros, sign included, and the symbol (0: spelled out).
fn run_cost(table: usize, run: usize, level: u32, n: usize) -> (u32, usize) {
    let t = tables();
    if let Some(&s) = t.pairs[table].get(&(run as u16, level.min(0xFFFF) as u16)).filter(|_| level < 0xFFFF && run < 0xFFFF) {
        return (t.coef[table].0.len(s as usize).unwrap() + 1, s as usize);
    }
    let gap = match run {
        0 => 1,
        1..=4 => 4,
        _ => 3 + (n as u32 - 1).ilog2() + 1,
    };
    (t.coef[table].0.len(0).unwrap() + large_len(level) + gap + 1, 0)
}

/// Writes the quantized coefficients in the shortest of the ways there are.
fn put_coefficients(w: &mut Writer, q: &[i32]) -> usize {
    let t = tables();
    let n = q.len();
    let vector_cost = |v: &[i32]| -> u32 {
        let a: Vec<u32> = v.iter().map(|x| x.unsigned_abs()).collect();
        let signs = a.iter().filter(|x| **x > 0).count() as u32;
        let quad = a.iter().all(|x| *x < 16).then(|| t.vec4.len((a[0] << 12 | a[1] << 8 | a[2] << 4 | a[3]) as usize + 1)).flatten();
        signs
            + quad.unwrap_or_else(|| {
                t.vec4.len(0).unwrap()
                    + a.chunks(2)
                        .map(|p| {
                            let pair = p.iter().all(|x| *x < 16).then(|| t.vec2.len((p[0] << 4 | p[1]) as usize + 1)).flatten();
                            pair.unwrap_or_else(|| t.vec2.len(0).unwrap() + p.iter().map(|&x| if x < 100 { t.vec1.len(x as usize).unwrap() } else { t.vec1.len(100).unwrap() + large_len(x - 100) }).sum::<u32>())
                        })
                        .sum::<u32>()
            })
    };
    let mut before = vec![0u32; n / 4 + 1];
    for i in 0..n / 4 {
        before[i + 1] = before[i] + vector_cost(&q[i * 4..i * 4 + 4]);
    }
    // what the rest costs as runs, from each coefficient on
    let mut best = (u32::MAX, 0, 0);
    for table in 0..2 {
        let end = t.coef[table].0.len(1).unwrap();
        let mut rest = vec![0u32; n + 1];
        let mut next = None;
        for i in (0..n).rev() {
            if q[i] != 0 {
                next = Some(i);
            }
            rest[i] = match next {
                Some(j) => run_cost(table, j - i, q[j].unsigned_abs(), n).0 + rest[j + 1],
                None => end,
            };
        }
        for (i, b) in before.iter().enumerate() {
            if b + rest[i * 4] < best.0 {
                best = (b + rest[i * 4], table, i * 4);
            }
        }
    }
    let (_, table, coded) = best;
    w.put(1, table as u32);
    for v in q[..coded].chunks(4) {
        let a: Vec<u32> = v.iter().map(|x| x.unsigned_abs()).collect();
        let quad = (a[0] << 12 | a[1] << 8 | a[2] << 4 | a[3]) as usize + 1;
        if a.iter().all(|x| *x < 16) && t.vec4.len(quad).is_some() {
            t.vec4.write(w, quad);
        } else {
            t.vec4.write(w, 0);
            for p in a.chunks(2) {
                let pair = (p[0] << 4 | (p[1] & 15)) as usize + 1;
                if p.iter().all(|x| *x < 16) && t.vec2.len(pair).is_some() {
                    t.vec2.write(w, pair);
                } else {
                    t.vec2.write(w, 0);
                    for &x in p {
                        t.vec1.write(w, x.min(100) as usize);
                        if x >= 100 {
                            put_large(w, x - 100);
                        }
                    }
                }
            }
        }
        for x in v.iter().filter(|x| **x != 0) {
            w.put(1, u32::from(*x > 0));
        }
    }
    let mut at = coded;
    while at < n {
        let Some(gap) = q[at..].iter().position(|x| *x != 0) else {
            t.coef[table].0.write(w, 1);
            break;
        };
        let level = q[at + gap].unsigned_abs();
        let (_, s) = run_cost(table, gap, level, n);
        t.coef[table].0.write(w, s);
        if s == 0 {
            put_large(w, level);
            match gap {
                0 => w.put(1, 0),
                1..=4 => {
                    w.put(2, 0b10);
                    w.put(2, gap as u32 - 1);
                }
                _ => {
                    w.put(3, 0b110);
                    w.put((n as u32 - 1).ilog2() + 1, gap as u32 - 4);
                }
            }
        }
        w.put(1, u32::from(q[at + gap] > 0));
        at += gap + 1;
    }
    coded
}

/// Writes one frame in four blocks, with noise as loud as `loud` says (dB).
fn put_frame(plan: &[Vec<f32>], loud: i32, first: bool, last_in_packet: bool) -> Writer {
    let t = tables();
    let mut w = Writer::default();
    w.put(15, 0);
    w.put(1, 1);
    for _ in 0..3 {
        w.put(2, 0b11);
    }
    w.put(8, 0);
    if first {
        w.put(2, 0b11);
        w.put(10, FRAME as u32);
        w.put(1, 0);
    } else {
        w.put(1, 0);
    }

    // how much noise each band may have: more where the sound is louder, but not as much more
    let bands = &t.bands[WRITTEN][2];
    const STEP: i32 = 2;
    let mut scales: Vec<i32> = bands
        .windows(2)
        .map(|b| {
            let power: f64 = plan.iter().map(|p| p[b[0]..b[1]].iter().map(|x| f64::from(*x).powi(2)).sum::<f64>()).sum::<f64>() / (plan.len() * (b[1] - b[0])) as f64;
            let level = 10.0 * (power + 1.0).log10();
            // quiet ones get finer steps down to what can be heard at all. 0.45 of the level: against 0.55, Forza's Integra
            // (exhaust and engine, accel) came 3 dB clearer in its loud low bands and within 1 dB in the quiet high ones
            (0.45 * level / f64::from(STEP)).round() as i32
        })
        .collect();
    // the code takes steps of any size, but the first is counted from 45 dB
    for i in 0..scales.len() {
        let from = if i == 0 { 45 / STEP } else { scales[i - 1] };
        scales[i] = scales[i].clamp(from - 60, from + 60);
    }
    let top = *scales.iter().max().unwrap();

    let mut sent = false;
    for (k, coefs) in plan.iter().enumerate() {
        let quant = loud + top * STEP;
        let mut q = vec![0i32; SHORT];
        for (b, r) in bands.windows(2).enumerate() {
            let by = 10f32.powf(-((quant - (top - scales[b]) * STEP) as f32) / 20.0);
            for i in r[0]..r[1] {
                let x = coefs[i] * by;
                // rounding a little towards nothing costs less than it loses
                q[i] = ((x.abs() + 0.4) as i32).min(0xFF_FFFF) * if x < 0.0 { -1 } else { 1 };
            }
        }
        w.put(2, 0);
        if q.iter().all(|x| *x == 0) {
            w.put(1, 0);
        } else {
            put_block(&mut w, &q, quant, k == 0, (!sent).then_some(&scales), STEP);
            sent = true;
        }
    }
    w.put(1, 0);
    w.put(1, u32::from(!last_in_packet));
    let len = w.len as u32;
    w.data[0] = (len >> 7) as u8;
    w.data[1] = w.data[1] & 1 | (len << 1) as u8;
    w
}

/// The rest of a block that isn't silent: from the bit that says so.
/// `scales`: None when the frame has them already
fn put_block(w: &mut Writer, q: &[i32], quant: i32, first: bool, scales: Option<&Vec<i32>>, step: i32) {
    let t = tables();
    let n = q.len();
    w.put(1, 1);
    let mut body = Writer::default();
    let coded = put_coefficients(&mut body, q);
    w.put(1, 1);
    w.put(n.div_ceil(4).ilog2() + 1, coded as u32 / 4);
    let off = quant - STEP_BASE;
    if (-31..31).contains(&off) {
        w.put(6, (off & 63) as u32);
    } else {
        w.put(6, if off > 0 { 31 } else { (-32i32 & 63) as u32 });
        let mut more = if off > 0 { off - 31 } else { -32 - off };
        while more >= 31 {
            w.put(5, 31);
            more -= 31;
        }
        w.put(5, more as u32);
    }
    if !first {
        w.put(1, u32::from(scales.is_some()));
    }
    if let Some(scales) = scales {
        w.put(2, step as u32 - 1);
        let mut v = 45 / step;
        for s in scales {
            t.scale.write(w, (s - v + 60) as usize);
            v = *s;
        }
    }
    w.join(&body);
}

/// What came of `encode`.
pub struct Encoded {
    pub data: Vec<u8>,
    /// The first sample of each packet, as the bank's table of them has it.
    pub starts: Vec<u32>,
    /// How many samples it plays: a whole number of frames.
    pub samples: usize,
}

/// Samples (-1..1, at 32 kHz) as XMA2, at about `bits` bits a frame.
pub fn encode(samples: &[f32], bits: usize) -> Result<Encoded> {
    ensure!(!samples.is_empty(), "there is no sound in it");
    ensure!(bits >= 200, "too few bits");
    let frames = samples.len().div_ceil(FRAME);
    // the decoder cuts the first frame off: it only starts the overlap
    let all = frames + 1;
    let mut x = vec![0f32; FRAME];
    x.extend(samples.iter().map(|v| if v.is_finite() { v.clamp(-1.0, 1.0) } else { 0.0 }));
    x.resize(all * FRAME, 0.0);

    // each frame by itself, all of them at once: nearly all of the work
    let fitted: Vec<(Vec<Vec<f32>>, i32, usize)> = (0..all)
        .into_par_iter()
        .map(|f| {
            let plan = plan(&x, f);
            let (loud, len) = fit(&plan, bits, f == 0);
            (plan, loud, len)
        })
        .collect();
    let (mut data, mut starts) = (Vec::with_capacity(all * bits / 7), Vec::new());
    let mut at = 0;
    while at < all {
        let mut used = 0;
        let n = fitted[at..].iter().take(63).take_while(|f| { used += f.2; used <= PACKET * 8 - 32 }).count();
        let frames = &fitted[at..at + n];
        ensure!(!frames.is_empty(), "a frame does not fit a packet");
        let mut w = Writer::default();
        w.put(6, frames.len() as u32);
        w.put(15, 0);
        w.put(3, 1);
        w.put(8, 0);
        for (i, (plan, loud, _)) in frames.iter().enumerate() {
            w.join(&put_frame(plan, *loud, at + i == 0, i + 1 == frames.len()));
        }
        while w.len < PACKET * 8 {
            w.put(1, 1);
        }
        data.extend_from_slice(&w.data);
        starts.push((at * FRAME) as u32);
        at += frames.len();
    }
    Ok(Encoded { data, starts, samples: all * FRAME })
}

/// The coefficients of frame `f` of `x`, a block at a time. The decoder is half a frame behind.
fn plan(x: &[f32], f: usize) -> Vec<Vec<f32>> {
    const EDGE: usize = SHORT / 2;
    let from = f * FRAME + FRAME / 2;
    let mut y: Vec<f32> = (0..FRAME + SHORT).map(|i| (from + i).checked_sub(EDGE).and_then(|j| x.get(j)).copied().unwrap_or(0.0)).collect();
    for i in 0..=FRAME / SHORT {
        fold(&mut y, EDGE + i * SHORT, SHORT);
    }
    (0..FRAME / SHORT).map(|i| transform(&y[EDGE + i * SHORT..][..SHORT])).collect()
}

/// The least noise with which a frame has no more than `bits` bits, and the bits it then has.
fn fit(plan: &[Vec<f32>], bits: usize, first: bool) -> (i32, usize) {
    let len = |loud: i32| put_frame(plan, loud, first, false).len;
    // at -30 dB nothing is lost that 16 bits could hold
    let (mut low, mut high) = (-30, 110);
    let least = len(low);
    if least <= bits {
        return (low, least);
    }
    let mut size = len(high);
    while high - low > 1 {
        let middle = (low + high) / 2;
        let l = len(middle);
        if l <= bits {
            (high, size) = (middle, l);
        } else {
            low = middle;
        }
    }
    (high, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize) -> Vec<f32> {
        // an engine, roughly: a saw that goes up, with noise
        let (mut phase, mut seed) = (0f32, 1u32);
        (0..n)
            .map(|i| {
                phase = (phase + (40.0 + 160.0 * i as f32 / n as f32) / 32000.0).fract();
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (phase - 0.5) * 0.6 + (seed >> 16) as f32 / 65536.0 * 0.02
            })
            .collect()
    }

    #[test]
    fn what_goes_in_comes_out() {
        let x = tone(40_000);
        let e = encode(&x, 1300).unwrap();
        assert_eq!(e.data.len() % PACKET, 0);
        assert_eq!(e.starts.len() * PACKET, e.data.len());
        let (y, packets) = decode(&e.data, 32_000).unwrap();
        assert!(packets.iter().all(|p| p.iter().all(|f| f.blocks == [SHORT; 4])));
        // what is cut off at the start
        let y = &y[packets[0][0].trim_start as usize..];
        let (mut signal, mut noise) = (0f64, 0f64);
        for (a, b) in x.iter().zip(y) {
            signal += f64::from(*a).powi(2);
            noise += f64::from(a - b).powi(2);
        }
        let db = 10.0 * (signal / noise).log10();
        assert!(db > 20.0, "{db:.1} dB");
    }

    #[test]
    fn silence_and_one_sample() {
        for x in [vec![0.0; 3000], vec![0.5]] {
            let e = encode(&x, 1300).unwrap();
            decode(&e.data, 32_000).unwrap();
        }
    }
}
