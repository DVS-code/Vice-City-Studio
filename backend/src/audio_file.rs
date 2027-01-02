//! Audio files from outside the game (WAV, MP3, FLAC, OGG, Opus, M4A, AIFF), and WAV files of what is in it.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_OPUS, CodecParameters, DecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::FormatReader;
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::probe::Hint;

/// Longer files are a mistake more often than not.
const MINUTES: usize = 10;

pub struct Sound {
    pub rate: u32,
    pub channels: usize,
    /// -1..1, channels side by side.
    pub samples: Vec<f32>,
}

impl Sound {
    pub fn read(path: &Path) -> Result<Self> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // which the reader below doesn't know
        if path.extension().is_some_and(|e| ["wav", "wave"].iter().any(|w| e.eq_ignore_ascii_case(w))) {
            let d = std::fs::read(path).with_context(|| format!("{name} can't be opened"))?;
            if chunk(&d, b"fmt ").is_some_and(|f| f.starts_with(&[2, 0])) {
                return Self::of_wav(&d).with_context(|| name.clone());
            }
        }
        let file = std::fs::File::open(path).with_context(|| format!("{name} can't be opened"))?;
        let mut hint = Hint::new();
        if let Some(e) = path.extension() {
            hint.with_extension(&e.to_string_lossy());
        }
        let stream = MediaSourceStream::new(Box::new(file), MediaSourceStreamOptions::default());
        let probed = symphonia::default::get_probe().format(&hint, stream, &Default::default(), &Default::default()).with_context(|| format!("{name} is no sound that can be read: save it as WAV"))?;
        let mut format = probed.format;
        let track = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).with_context(|| format!("there is no sound in {name}"))?;
        let (id, params) = (track.id, track.codec_params.clone());
        if params.codec == CODEC_TYPE_OPUS {
            return Self::of_opus(format.as_mut(), id, &params).with_context(|| name.clone());
        }
        let mut decoder = symphonia::default::get_codecs().make(&params, &DecoderOptions::default()).with_context(|| format!("the sound in {name} is of a kind that can't be read: save it as WAV"))?;
        let mut out = Self { rate: 0, channels: 0, samples: Vec::new() };
        loop {
            let packet = match format.next_packet() {
                Ok(p) => p,
                Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(Error::ResetRequired) => break,
                Err(e) => return Err(e).with_context(|| format!("reading {name}")),
            };
            if packet.track_id() != id {
                continue;
            }
            match decoder.decode(&packet) {
                Ok(d) => {
                    let spec = *d.spec();
                    if out.rate == 0 {
                        (out.rate, out.channels) = (spec.rate, spec.channels.count());
                    }
                    ensure!((out.rate, out.channels) == (spec.rate, spec.channels.count()), "{name} changes its form in the middle: save it as WAV");
                    let mut b = SampleBuffer::<f32>::new(d.capacity() as u64, spec);
                    b.copy_interleaved_ref(d);
                    out.samples.extend_from_slice(b.samples());
                    ensure!(out.samples.len() / out.channels <= out.rate as usize * 60 * MINUTES, "{name} is longer than {MINUTES} minutes");
                }
                // a damaged packet is left out
                Err(Error::DecodeError(_)) => {}
                Err(e) => return Err(e).with_context(|| format!("reading {name}")),
            }
        }
        if out.samples.is_empty() {
            bail!("there is no sound in {name}");
        }
        out.samples.iter_mut().filter(|v| !v.is_finite()).for_each(|v| *v = 0.0);
        Ok(out)
    }

    /// Opus, which the reader takes out of its file but can't decode.
    fn of_opus(format: &mut dyn FormatReader, id: u32, params: &CodecParameters) -> Result<Self> {
        let head = params.extra_data.as_deref().filter(|h| h.len() >= 12);
        let channels = head.map_or(params.channels.map_or(1, |c| c.count()), |h| usize::from(h[9]));
        ensure!((1..=2).contains(&channels), "a sound with {channels} channels: save it as WAV");
        let ahead = head.map_or(crate::opus::AHEAD, |h| usize::from(u16::from_le_bytes([h[10], h[11]])));
        let mut packets = Vec::new();
        // a packet is 2.5 to 120 ms
        while let Ok(p) = format.next_packet() {
            if p.track_id() == id {
                packets.push(p.data.to_vec());
            }
            ensure!(packets.len() <= 400 * 60 * MINUTES, "it is longer than {MINUTES} minutes");
        }
        let samples = crate::opus::decode_after(&packets, channels as u8, ahead)?;
        ensure!(!samples.is_empty(), "there is no sound in it");
        ensure!(samples.len() / channels <= 48_000 * 60 * MINUTES, "it is longer than {MINUTES} minutes");
        Ok(Self { rate: 48_000, channels, samples })
    }

    /// A WAV file that is in memory: 16 bits, or the four bits of Microsoft's ADPCM.
    pub fn of_wav(d: &[u8]) -> Result<Self> {
        let f = chunk(d, b"fmt ").filter(|f| f.len() >= 16).context("this isn't a WAV file")?;
        let data = chunk(d, b"data").context("there is no sound in the file")?;
        let u16_at = |o: usize| u16::from_le_bytes([f[o], f[o + 1]]);
        let (kind, channels, rate, block, bits) = (u16_at(0), usize::from(u16_at(2)), u32::from_le_bytes(f[4..8].try_into()?), usize::from(u16_at(12)), u16_at(14));
        ensure!((1..=2).contains(&channels) && (8000..=192_000).contains(&rate), "a WAV file of an unknown kind");
        let samples: Vec<f32> = match (kind, bits) {
            (1, 16) => data.chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect(),
            (2, 4) => {
                let pairs: Vec<(i32, i32)> = f.get(22..).unwrap_or(&[]).chunks_exact(4).map(|b| (i32::from(i16::from_le_bytes([b[0], b[1]])), i32::from(i16::from_le_bytes([b[2], b[3]])))).collect();
                ensure!(block > 7 * channels, "a WAV file of an unknown kind");
                data.chunks(block).filter(|b| b.len() > 7 * channels).map(|b| adpcm(b, channels, if pairs.len() >= 7 { &pairs } else { &ADPCM })).collect::<Result<Vec<_>>>()?.concat()
            }
            _ => bail!("a WAV file of an unknown kind ({kind}, {bits} bits)"),
        };
        ensure!(samples.len() >= channels, "there is no sound in the file");
        Ok(Self { rate, channels, samples })
    }

    /// With this many channels, at this rate, from one second to another.
    pub fn to(&self, channels: usize, rate: u32, from: f64, to: Option<f64>) -> Result<Vec<f32>> {
        let frames = self.samples.len() / self.channels;
        let at = |s: f64| ((s.max(0.0) * f64::from(self.rate)) as usize).min(frames);
        let (a, b) = (at(from), to.map_or(frames, at));
        ensure!(b > a, "nothing is left of the sound: it ends before it starts");
        let part = &self.samples[a * self.channels..b * self.channels];
        let mix = |c: usize| -> Vec<f32> {
            let frames = part.chunks_exact(self.channels);
            if channels == 1 { frames.map(|f| f.iter().sum::<f32>() / self.channels as f32).collect() } else { frames.map(|f| f[c.min(self.channels - 1)]).collect() }
        };
        let each: Vec<Vec<f32>> = (0..channels).map(|c| resample(&mix(c), f64::from(self.rate) / f64::from(rate))).collect();
        Ok((0..each[0].len()).flat_map(|i| each.iter().map(move |c| c[i])).collect())
    }
}

/// A part of a WAV file.
pub fn chunk<'a>(d: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    if d.get(..4)? != b"RIFF" || d.get(8..12)? != b"WAVE" {
        return None;
    }
    let mut o = 12;
    loop {
        let size = u32::from_le_bytes(d.get(o + 4..o + 8)?.try_into().ok()?) as usize;
        let end = (o + 8).saturating_add(size).min(d.len());
        if &d[o..o + 4] == name {
            return Some(&d[o + 8..end]);
        }
        o = end + size % 2;
    }
}

/// What the next sample is guessed from, in Microsoft's ADPCM, unless the file has its own.
const ADPCM: [(i32, i32); 7] = [(256, 0), (512, -256), (0, 0), (192, 64), (240, 0), (460, -208), (392, -232)];

fn adpcm(b: &[u8], channels: usize, pairs: &[(i32, i32)]) -> Result<Vec<f32>> {
    const STEPS: [i32; 16] = [230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230];
    let i16_at = |o: usize| i32::from(i16::from_le_bytes([b[o], b[o + 1]]));
    let mut state = (0..channels)
        .map(|c| {
            let pair = *pairs.get(usize::from(b[c])).context("the sound is damaged")?;
            Ok((pair, i16_at(channels + 2 * c), i16_at(3 * channels + 2 * c), i16_at(5 * channels + 2 * c)))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut out: Vec<i32> = state.iter().map(|s| s.3).collect();
    out.extend(state.iter().map(|s| s.2));
    for (i, n) in b[7 * channels..].iter().flat_map(|v| [v >> 4, v & 15]).enumerate() {
        let (pair, delta, last, before) = &mut state[i % channels];
        let by = if n > 7 { i32::from(n) - 16 } else { i32::from(n) };
        let v = (((*last * pair.0 + *before * pair.1) >> 8) + by * *delta).clamp(-32768, 32767);
        (*before, *last) = (*last, v);
        *delta = ((STEPS[usize::from(n)] * *delta) >> 8).clamp(16, i32::MAX / 768);
        out.push(v);
    }
    Ok(out.into_iter().map(|v| v as f32 / 32768.0).collect())
}

/// The part of a WAV file of ours with the turns of the engine in it: where each starts, in samples, and turns a second.
const TURNS: &[u8; 4] = b"VCSt";

/// A WAV file with the turns of an engine, which a place of its kind takes as they are.
pub fn engine_wav(samples: &[f32], rate: u32, turns: &[(u32, f32)]) -> Vec<u8> {
    let mut w = wav(samples, 1, rate);
    w.extend_from_slice(TURNS);
    w.extend_from_slice(&(turns.len() as u32 * 8).to_le_bytes());
    w.extend(turns.iter().flat_map(|t| t.0.to_le_bytes().into_iter().chain(t.1.to_le_bytes())));
    let size = w.len() as u32 - 8;
    w[4..8].copy_from_slice(&size.to_le_bytes());
    w
}

/// The turns in such a file, with the rate they count in. None: any other file.
pub fn turns(path: &Path) -> Option<(u32, Vec<(u32, f32)>)> {
    if !path.extension()?.eq_ignore_ascii_case("wav") {
        return None;
    }
    let d = std::fs::read(path).ok()?;
    let rate = u32::from_le_bytes(chunk(&d, b"fmt ")?.get(4..8)?.try_into().ok()?);
    let four = |b: &[u8]| -> [u8; 4] { b.try_into().unwrap() };
    let all: Vec<(u32, f32)> = chunk(&d, TURNS)?.chunks_exact(8).map(|b| (u32::from_le_bytes(four(&b[..4])), f32::from_le_bytes(four(&b[4..])))).collect();
    (all.len() >= 4 && all.windows(2).all(|w| w[0].0 < w[1].0) && all.iter().all(|t| (1.0..=400.0).contains(&t.1))).then_some((rate, all))
}

/// `x` at another rate: each sample that comes out is `step` of those that go in further on.
pub fn resample(x: &[f32], step: f64) -> Vec<f32> {
    if (step - 1.0).abs() < 1e-9 {
        return x.to_vec();
    }
    let n = (x.len() as f64 / step).floor().max(1.0) as usize;
    (0..n).map(|i| at(x, i as f64 * step, step)).collect()
}

/// The value of `x` between its samples, without what would not fit in when only every `step`th is taken.
pub fn at(x: &[f32], place: f64, step: f64) -> f32 {
    const HALF: f64 = 16.0;
    let cut = (1.0 / step).min(1.0);
    let half = HALF / cut;
    let (a, b) = (((place - half).ceil() as i64).max(0), ((place + half).floor() as i64).min(x.len() as i64 - 1));
    let mut sum = 0.0;
    for i in a..=b {
        let d = place - i as f64;
        let s = std::f64::consts::PI * d * cut;
        let sinc = if s.abs() < 1e-9 { 1.0 } else { s.sin() / s };
        let w = 0.5 + 0.5 * (std::f64::consts::PI * d / half).cos();
        sum += f64::from(x[i as usize]) * sinc * w;
    }
    (sum * cut) as f32
}

/// A WAV file, 16 bits.
pub fn wav(samples: &[f32], channels: u16, rate: u32) -> Vec<u8> {
    let size = samples.len() as u32 * 2;
    let mut w = Vec::with_capacity(44 + samples.len() * 2);
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + size).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0");
    w.extend_from_slice(&channels.to_le_bytes());
    w.extend_from_slice(&rate.to_le_bytes());
    w.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    w.extend_from_slice(&(channels * 2).to_le_bytes());
    w.extend_from_slice(b"\x10\0data");
    w.extend_from_slice(&size.to_le_bytes());
    w.extend(samples.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i16).to_le_bytes()));
    w
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Four bits a sample, as a file has them: each is the nearest to what it should be.
    fn packed(x: &[f32], per_block: usize) -> Vec<u8> {
        let mut data = Vec::new();
        for b in x.chunks_exact(per_block) {
            let v: Vec<i32> = b.iter().map(|v| (v * 32767.0) as i32).collect();
            let (mut before, mut last, mut delta) = (v[0], v[1], 16 + (v[2] - v[1]).abs() / 4);
            data.push(1);
            for w in [delta, last, before] {
                data.extend_from_slice(&(w as i16).to_le_bytes());
            }
            let mut nibbles = Vec::new();
            for want in &v[2..] {
                let guess = (last * 512 - before * 256) >> 8;
                let by = ((want - guess) as f32 / delta as f32).round().clamp(-8.0, 7.0) as i32;
                let got = (guess + by * delta).clamp(-32768, 32767);
                (before, last) = (last, got);
                let n = (by & 15) as usize;
                delta = (([230, 230, 230, 230, 307, 409, 512, 614, 768, 614, 512, 409, 307, 230, 230, 230][n] * delta) >> 8).max(16);
                nibbles.push(n as u8);
            }
            data.extend(nibbles.chunks_exact(2).map(|n| n[0] << 4 | n[1]));
        }
        let block = (7 + (per_block - 2) / 2) as u16;
        let mut w = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x02\0\x01\0".to_vec();
        w.extend_from_slice(&48_000u32.to_le_bytes());
        w.extend_from_slice(&26_250u32.to_le_bytes());
        w.extend_from_slice(&block.to_le_bytes());
        w.extend_from_slice(b"\x04\0data");
        w.extend_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend(data);
        w
    }

    #[test]
    fn the_four_bits_of_microsoft_s_adpcm() {
        let x: Vec<f32> = (0..12_800).map(|i| (i as f32 * 300.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.6).collect();
        let s = Sound::of_wav(&packed(&x, 128)).unwrap();
        assert_eq!((s.rate, s.channels, s.samples.len()), (48_000, 1, 12_800));
        let off = x.iter().zip(&s.samples).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(off < 0.01, "{off}");
    }

    #[test]
    fn a_wav_can_say_where_the_turns_are() {
        let list: Vec<(u32, f32)> = (0..9).map(|i| (i * 1000, 10.0 + i as f32)).collect();
        let f = std::env::temp_dir().join(format!("vcs-turns-{}.wav", std::process::id()));
        std::fs::write(&f, engine_wav(&vec![0.25; 9999], 32_000, &list)).unwrap();
        let (found, sound) = (turns(&f), Sound::read(&f).unwrap());
        std::fs::write(&f, wav(&[0.25; 99], 1, 32_000)).unwrap();
        let none = turns(&f);
        std::fs::remove_file(&f).unwrap();
        assert_eq!(found, Some((32_000, list)));
        assert_eq!(sound.samples.len(), 9999);
        assert!(none.is_none());
    }

    #[test]
    fn a_wav_comes_back_at_another_rate() {
        let tone = |rate: f32, n: usize| (0..n).map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / rate).sin() * 0.5).collect::<Vec<_>>();
        let x: Vec<f32> = tone(44_100.0, 44_100).into_iter().flat_map(|v| [v, v]).collect();
        let f = std::env::temp_dir().join(format!("vcs-tone-{}.wav", std::process::id()));
        std::fs::write(&f, wav(&x, 2, 44_100)).unwrap();
        let s = Sound::read(&f).unwrap();
        std::fs::remove_file(&f).unwrap();
        assert_eq!((s.rate, s.channels, s.samples.len()), (44_100, 2, 88_200));
        let y = s.to(1, 32_000, 0.0, Some(0.5)).unwrap();
        assert!((15_998..=16_000).contains(&y.len()));
        let off = y.iter().zip(tone(32_000.0, 16_000)).skip(50).take(15_800).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        assert!(off < 0.002, "{off}");
    }
}
