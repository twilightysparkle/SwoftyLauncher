//! Unreal Engine 5 containers: pak files, IoStore (utoc/ucas) containers, zen packages and localization resources, as
//! F1 Manager 2024 ships them.

pub mod cityhash;
pub mod iostore;
pub mod locres;
pub mod oodle;
pub mod pak;
pub mod zen;

mod archive;

use aes::Aes256;
use aes::cipher::{BlockCipherDecrypt, KeyInit};

use crate::{Error, Result};

/// The AES-256 key a game encrypts its paks and containers with (ECB, no IV).
#[derive(Clone)]
pub struct AesKey(Aes256);

impl std::fmt::Debug for AesKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AesKey(..)")
    }
}

impl AesKey {
    pub fn new(key: [u8; 32]) -> Self {
        Self(Aes256::new(&key.into()))
    }

    /// Parses 64 hex digits, with or without a leading `0x`.
    pub fn from_hex(text: &str) -> Result<Self> {
        let text = text.trim();
        let text = text
            .strip_prefix("0x")
            .or_else(|| text.strip_prefix("0X"))
            .unwrap_or(text);
        if text.len() != 64 {
            return Err(Error::Format(format!(
                "an AES-256 key is 64 hex digits, not {}",
                text.len()
            )));
        }
        let mut key = [0; 32];
        for (i, pair) in text.as_bytes().chunks_exact(2).enumerate() {
            let pair = std::str::from_utf8(pair).ok();
            key[i] = pair
                .and_then(|p| u8::from_str_radix(p, 16).ok())
                .ok_or_else(|| Error::Format("the AES key is not hex".into()))?;
        }
        Ok(Self::new(key))
    }

    pub(crate) fn decrypt(&self, data: &mut [u8]) -> Result<()> {
        if !data.len().is_multiple_of(16) {
            return Err(Error::Format(format!(
                "{} encrypted byte(s) are not whole AES blocks",
                data.len()
            )));
        }
        for block in data.chunks_exact_mut(16) {
            self.0.decrypt_block(block.try_into().expect("16 bytes"));
        }
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn encrypt(&self, data: &mut [u8]) -> Result<()> {
        use aes::cipher::BlockCipherEncrypt;
        if !data.len().is_multiple_of(16) {
            return Err(Error::Format(format!(
                "{} byte(s) are not whole AES blocks",
                data.len()
            )));
        }
        for block in data.chunks_exact_mut(16) {
            self.0.encrypt_block(block.try_into().expect("16 bytes"));
        }
        Ok(())
    }
}

/// How a block of a pak entry or a container is compressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compression {
    Zlib,
    Gzip,
    Oodle,
    Other(String),
}

impl Compression {
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "zlib" => Self::Zlib,
            "gzip" => Self::Gzip,
            "oodle" => Self::Oodle,
            _ => Self::Other(name.to_owned()),
        }
    }

    pub(crate) fn decompress(&self, src: &[u8], size: usize) -> Result<Vec<u8>> {
        use std::io::Read;
        let out = match self {
            Self::Zlib => {
                let mut out = Vec::with_capacity(size);
                flate2::read::ZlibDecoder::new(src).read_to_end(&mut out)?;
                out
            }
            Self::Gzip => {
                let mut out = Vec::with_capacity(size);
                flate2::read::GzDecoder::new(src).read_to_end(&mut out)?;
                out
            }
            Self::Oodle => oodle::decompress(src, size)?,
            Self::Other(name) => {
                return Err(Error::Format(format!(
                    "compression method {name} is not supported"
                )));
            }
        };
        if out.len() != size {
            return Err(Error::Format(format!(
                "a {self:?} block gave {} bytes, expected {size}",
                out.len()
            )));
        }
        Ok(out)
    }
}

/// The path with any leading `../` and `/` taken off, so `../../../F1Manager24/Content/a.js` and
/// `F1Manager24/Content/a.js` name the same file.
pub fn relative(path: &str) -> &str {
    let mut p = path;
    loop {
        if let Some(rest) = p.strip_prefix("../") {
            p = rest;
        } else if let Some(rest) = p.strip_prefix('/') {
            p = rest;
        } else {
            return p;
        }
    }
}

pub(crate) fn align16(n: usize) -> usize {
    n.div_ceil(16) * 16
}
