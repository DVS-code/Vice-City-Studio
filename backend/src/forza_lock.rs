//! Files in Forza Horizon 6's locked archives (zip method 22), as ForzaCryptoTool 4 opens them.
//!
//! 16 bytes IV, u32 how many zeros fill the last page, 16 bytes of checksum; then pages of 512 bytes, AES-256-CBC, each with
//! 16 bytes of checksum after it. What comes out is packed as in any zip (deflate). Each page has an IV of its own: HKDF-SHA256 of the one before, twice. `forza_keys.bin`:
//! "VCSF", the salt and the info of the HKDF (u8 length each), and the key of the archives.

use std::io::Read;

use aes::Aes256;
use aes::cipher::{BlockDecrypt, KeyInit, generic_array::GenericArray};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};

const KEYS: &[u8] = include_bytes!("forza_keys.bin");
const HEAD: usize = 0x24;
const PAGE: usize = 0x200;
const SUM: usize = 16;

struct Keys {
    salt: &'static [u8],
    info: &'static [u8],
    key: &'static [u8],
}

fn keys() -> Result<Keys> {
    let rest = KEYS.strip_prefix(b"VCSF").context("forza_keys.bin")?;
    let part = |d: &'static [u8]| -> Result<(&'static [u8], &'static [u8])> {
        let (n, d) = d.split_first().context("forza_keys.bin")?;
        d.split_at_checked(usize::from(*n)).context("forza_keys.bin")
    };
    let (salt, rest) = part(rest)?;
    let (info, key) = part(rest)?;
    ensure!(key.len() == 32 && salt.len() <= 64, "forza_keys.bin");
    Ok(Keys { salt, info, key })
}

/// HMAC-SHA256 with a key of 64 bytes at most.
fn hmac(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let pad = |with: u8| -> [u8; 64] { std::array::from_fn(|i| key.get(i).copied().unwrap_or(0) ^ with) };
    let mut inner = Sha256::new().chain_update(pad(0x36));
    parts.iter().for_each(|p| inner.update(p));
    Sha256::new().chain_update(pad(0x5c)).chain_update(inner.finalize()).finalize().into()
}

impl Keys {
    fn next(&self, iv: &[u8; 16]) -> [u8; 16] {
        let secret = hmac(self.salt, &[iv]);
        hmac(&secret, &[self.info, &[1]])[..16].try_into().unwrap()
    }
}

/// What is in a locked file. Whether it is right, the archive's own checksum tells.
pub fn open(d: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    flate2::read::DeflateDecoder::new(&unlock(d)?[..]).take(64 << 20).read_to_end(&mut out).context("the file isn't locked the way Forza does it")?;
    Ok(out)
}

fn unlock(d: &[u8]) -> Result<Vec<u8>> {
    ensure!(d.len() >= HEAD + PAGE + SUM && (d.len() - HEAD).is_multiple_of(PAGE + SUM), "the file isn't locked the way Forza does it");
    let keys = keys()?;
    let aes = Aes256::new_from_slice(keys.key).expect("32 bytes");
    let mut iv: [u8; 16] = d[..16].try_into().unwrap();
    let fill = u32::from_le_bytes(d[16..20].try_into().unwrap()) as usize;
    let mut out = Vec::with_capacity((d.len() - HEAD) / (PAGE + SUM) * PAGE);
    for page in d[HEAD..].chunks_exact(PAGE + SUM) {
        let mut before = iv;
        for block in page[..PAGE].chunks_exact(16) {
            let mut b = GenericArray::clone_from_slice(block);
            aes.decrypt_block(&mut b);
            out.extend(b.iter().zip(before).map(|(a, b)| a ^ b));
            before = block.try_into().unwrap();
        }
        iv = keys.next(&keys.next(&iv));
    }
    ensure!(fill <= out.len(), "the file isn't locked the way Forza does it");
    out.truncate(out.len() - fill);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::BlockEncrypt;

    #[test]
    fn hmac_is_the_standard_one() {
        // RFC 4231, test 2
        let h = hmac(b"Jefe", &[b"what do ya want ", b"for nothing?"]);
        assert_eq!(h[..8], [0x5b, 0xdc, 0xc1, 0x46, 0xbf, 0x60, 0x75, 0x4e]);
    }

    #[test]
    fn a_locked_file_opens() {
        let keys = keys().unwrap();
        let aes = Aes256::new_from_slice(keys.key).unwrap();
        let text: Vec<u8> = (0..1300u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut plain = text.clone();
        plain.resize(1536, 0);
        let mut iv = [9u8; 16];
        let mut d = [&iv[..], &236u32.to_le_bytes(), &[0; 16]].concat();
        for page in plain.chunks_exact(PAGE) {
            let mut before = iv;
            for block in page.chunks_exact(16) {
                let mut b = GenericArray::from(std::array::from_fn::<u8, 16, _>(|i| block[i] ^ before[i]));
                aes.encrypt_block(&mut b);
                d.extend_from_slice(&b);
                before = b.into();
            }
            d.extend([0; SUM]);
            iv = keys.next(&keys.next(&iv));
        }
        assert_eq!(unlock(&d).unwrap(), text);
        assert!(unlock(&d[..d.len() - 1]).is_err() && unlock(&[]).is_err());
    }
}
