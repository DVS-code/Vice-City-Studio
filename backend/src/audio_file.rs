//! Audio files from outside the game (WAV, MP3, FLAC, OGG, M4A, AIFF), and WAV files of what is in it.

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error;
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
