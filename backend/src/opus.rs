//! Opus as the game's banks have it: packets of 20 ms at 48 kHz, all of one size.

use anyhow::{Result, bail, ensure};
use unsafe_libopus::*;

/// Samples (a channel) of a packet.
pub const FRAME: usize = 960;
/// What an encoder puts ahead of the sound; the game leaves it out.
pub const AHEAD: usize = 312;

/// The samples of `packets`, channels side by side, from where the sound starts.
pub fn decode(packets: &[Vec<u8>], channels: u8) -> Result<Vec<f32>> {
    decode_after(packets, channels, AHEAD)
}

/// The same when it starts after `ahead` samples.
pub fn decode_after(packets: &[Vec<u8>], channels: u8, ahead: usize) -> Result<Vec<f32>> {
    let mut error = 0;
    let decoder = unsafe { opus_decoder_create(48_000, i32::from(channels), &mut error) };
    ensure!(error == 0 && !decoder.is_null(), "Opus does not start ({error})");
    let (mut out, mut buf) = (Vec::new(), vec![0f32; 5760 * usize::from(channels)]);
    let mut bad = None;
    for p in packets {
        // SAFETY: the packet and the buffer are as long as is said
        let n = unsafe { opus_decode_float(&mut *decoder, p.as_ptr(), p.len() as i32, buf.as_mut_ptr(), 5760, 0) };
        if n < 0 {
            bad = Some(n);
            break;
        }
        out.extend_from_slice(&buf[..n as usize * usize::from(channels)]);
    }
    unsafe { opus_decoder_destroy(decoder) };
    if let Some(n) = bad {
        bail!("a packet that isn't Opus ({n})");
    }
    out.drain(..(ahead * usize::from(channels)).min(out.len()));
    Ok(out)
}

/// Packets of `encode` as an Ogg Opus file (RFC 7845), as vicerpf takes one in the place of a recording: `frames` samples a channel.
pub fn ogg(packets: &[Vec<u8>], channels: u8, frames: usize) -> Vec<u8> {
    fn page(out: &mut Vec<u8>, kind: u8, at: u64, number: u32, packet: &[u8]) {
        let start = out.len();
        out.extend(b"OggS\0");
        out.push(kind);
        out.extend(at.to_le_bytes());
        out.extend(0x5643_5301u32.to_le_bytes());
        out.extend(number.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.push((packet.len() / 255 + 1) as u8);
        out.extend(std::iter::repeat_n(255u8, packet.len() / 255));
        out.push((packet.len() % 255) as u8);
        out.extend(packet);
        let crc = out[start..].iter().fold(0u32, |mut c, b| {
            c ^= u32::from(*b) << 24;
            for _ in 0..8 {
                c = c << 1 ^ if c >> 31 == 1 { 0x04C1_1DB7 } else { 0 };
            }
            c
        });
        out[start + 22..start + 26].copy_from_slice(&crc.to_le_bytes());
    }
    let mut out = Vec::new();
    let mut head = b"OpusHead\x01".to_vec();
    head.push(channels);
    head.extend((AHEAD as u16).to_le_bytes());
    head.extend(48_000u32.to_le_bytes());
    head.extend([0; 3]);
    page(&mut out, 2, 0, 0, &head);
    page(&mut out, 0, 0, 1, b"OpusTags\x03\0\0\0VCS\0\0\0\0");
    for (i, p) in packets.iter().enumerate() {
        let last = i + 1 == packets.len();
        // the end says how much of the last packet is heard
        let at = if last { (frames + AHEAD) as u64 } else { ((i + 1) * FRAME) as u64 };
        page(&mut out, if last { 4 } else { 0 }, at, i as u32 + 2, p);
    }
    out
}

/// Samples at 48 kHz (-1..1) in packets of `size` bytes.
pub fn encode(samples: &[f32], channels: u8, size: usize) -> Result<Vec<Vec<u8>>> {
    let c = usize::from(channels);
    let mut error = 0;
    let encoder = unsafe { opus_encoder_create(48_000, i32::from(channels), OPUS_APPLICATION_AUDIO, &mut error) };
    ensure!(error == 0 && !encoder.is_null(), "Opus does not start ({error})");
    unsafe {
        opus_encoder_ctl!(&mut *encoder, OPUS_SET_BITRATE_REQUEST, (size * 8 * 50) as i32);
        opus_encoder_ctl!(&mut *encoder, OPUS_SET_VBR_REQUEST, 0i32);
        opus_encoder_ctl!(&mut *encoder, OPUS_SET_COMPLEXITY_REQUEST, 10i32);
        opus_encoder_ctl!(&mut *encoder, OPUS_SET_SIGNAL_REQUEST, OPUS_SIGNAL_MUSIC);
        opus_encoder_ctl!(&mut *encoder, OPUS_SET_BANDWIDTH_REQUEST, OPUS_BANDWIDTH_FULLBAND);
    }
    let mut x = samples.to_vec();
    x.resize((samples.len() / c + AHEAD).div_ceil(FRAME) * FRAME * c, 0.0);
    let (mut out, mut buf) = (Vec::new(), vec![0u8; 1500]);
    let mut bad = None;
    for f in x.chunks_exact(FRAME * c) {
        // SAFETY: the samples and the buffer are as long as is said
        let n = unsafe { opus_encode_float(&mut *encoder, f.as_ptr(), FRAME as i32, buf.as_mut_ptr(), size as i32) };
        if n <= 0 {
            bad = Some(n);
            break;
        }
        out.push(buf[..n as usize].to_vec());
    }
    unsafe { opus_encoder_destroy(encoder) };
    match bad {
        Some(n) => bail!("Opus can't write it ({n})"),
        None => Ok(out),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_goes_in_comes_out() {
        for c in 1..=2u8 {
            let x: Vec<f32> = (0..48_000).flat_map(|i| std::iter::repeat_n((i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5, c.into())).collect();
            let p = encode(&x, c, 160 * usize::from(c)).unwrap();
            assert!(p.iter().all(|p| p.len() == 160 * usize::from(c)));
            let y = decode(&p, c).unwrap();
            let (mut signal, mut noise) = (0f64, 0f64);
            for (a, b) in x.iter().zip(&y).skip(4800) {
                signal += f64::from(*a).powi(2);
                noise += f64::from(a - b).powi(2);
            }
            let db = 10.0 * (signal / noise).log10();
            assert!(db > 20.0, "{db:.1} dB");
        }
    }
}
