//! The `.ld` container.
//!
//! ```text
//! offset size  field
//! 0      4     magic "LDMN"
//! 4      1     format version (1)
//! 5      1     level (1..=3)
//! 6      4     model configuration hash (u32 LE)
//! 10     8     original length (u64 LE)
//! 18     4     CRC-32 of the original (u32 LE)
//! 22     ..    arithmetic-coded payload
//! ```

use alloc::vec::Vec;
use core::fmt;

use crate::codec;
use crate::crc::crc32;
use crate::model::Config;

/// File magic.
pub const MAGIC: &[u8; 4] = b"LDMN";
/// Current format version.
pub const VERSION: u8 = 1;
/// Header size in bytes.
pub const HEADER_LEN: usize = 22;

/// Why a container could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// Shorter than a header.
    Truncated,
    /// The magic bytes are not `LDMN`.
    BadMagic,
    /// A format version this build does not read.
    UnsupportedVersion(u8),
    /// A level outside `1..=3`.
    BadLevel(u8),
    /// The model configuration differs from this build's (the file needs another version).
    ConfigMismatch {
        /// Hash stored in the file.
        stored: u32,
        /// Hash this build computes for the stored level.
        expected: u32,
    },
    /// The declared original length exceeds the caller's limit.
    TooLarge {
        /// Declared length.
        declared: u64,
        /// Caller's limit.
        limit: u64,
    },
    /// The payload ran out long before the declared length was decoded.
    Corrupt,
    /// The decoded bytes do not match the stored CRC-32.
    CrcMismatch,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Truncated => write!(f, "file is too short to be a .ld container"),
            Error::BadMagic => write!(f, "not a .ld file (bad magic)"),
            Error::UnsupportedVersion(v) => write!(f, "unsupported .ld format version {v}"),
            Error::BadLevel(l) => write!(f, "invalid level {l}"),
            Error::ConfigMismatch { stored, expected } => write!(
                f,
                "model configuration mismatch (file {stored:08x}, this build {expected:08x})"
            ),
            Error::TooLarge { declared, limit } => {
                write!(f, "declared size {declared} exceeds the limit {limit}")
            }
            Error::Corrupt => write!(f, "payload is truncated or corrupt"),
            Error::CrcMismatch => write!(f, "CRC-32 mismatch: the data is corrupt"),
        }
    }
}

impl core::error::Error for Error {}

/// Hash identifying the model configuration: every model change must change this string.
pub fn config_hash(cfg: Config) -> u32 {
    const DESCRIPTOR: &[u8] = b"laplace-daemon/model-v1;bits=msb-first;counters=u16(p12,n4);\
models=o0,o1,o2,o3,o4,o6,word,column;buckets=nibble16+check16;\
mixer=logistic16.16,sets=c0,shift=12;apm=c0,c0c1;final=(m+a0+2a1)/4;level=";
    let mut h: u32 = 0x811C_9DC5;
    for &b in DESCRIPTOR
        .iter()
        .chain(&[b'0' + cfg.level, b'0' + cfg.table_bits() as u8])
    {
        h = (h ^ u32::from(b)).wrapping_mul(0x0100_0193);
    }
    h
}

/// Parsed container header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    /// Model configuration.
    pub config: Config,
    /// Original length in bytes.
    pub len: u64,
    /// CRC-32 of the original.
    pub crc: u32,
}

/// Compress `data` into a `.ld` container.
pub fn compress(data: &[u8], cfg: Config) -> Vec<u8> {
    let payload = codec::encode(data, cfg);
    let mut out = Vec::with_capacity(HEADER_LEN + payload.len());
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(cfg.level);
    out.extend_from_slice(&config_hash(cfg).to_le_bytes());
    out.extend_from_slice(&(data.len() as u64).to_le_bytes());
    out.extend_from_slice(&crc32(data).to_le_bytes());
    out.extend_from_slice(&payload);
    out
}

fn le<const N: usize>(b: &[u8], at: usize) -> [u8; N] {
    let mut a = [0u8; N];
    a.copy_from_slice(&b[at..at + N]);
    a
}

/// Parse and validate the header of a `.ld` container.
pub fn header(file: &[u8]) -> Result<Header, Error> {
    if file.len() < HEADER_LEN {
        return Err(Error::Truncated);
    }
    if &file[0..4] != MAGIC {
        return Err(Error::BadMagic);
    }
    if file[4] != VERSION {
        return Err(Error::UnsupportedVersion(file[4]));
    }
    let level = file[5];
    if !(1..=3).contains(&level) {
        return Err(Error::BadLevel(level));
    }
    let config = Config::new(level);
    let stored = u32::from_le_bytes(le(file, 6));
    let expected = config_hash(config);
    if stored != expected {
        return Err(Error::ConfigMismatch { stored, expected });
    }
    Ok(Header {
        config,
        len: u64::from_le_bytes(le(file, 10)),
        crc: u32::from_le_bytes(le(file, 18)),
    })
}

/// Decompress a `.ld` container, refusing declared sizes above `limit` bytes, and verify
/// the CRC-32.
pub fn decompress(file: &[u8], limit: u64) -> Result<Vec<u8>, Error> {
    let h = header(file)?;
    if h.len > limit {
        return Err(Error::TooLarge {
            declared: h.len,
            limit,
        });
    }
    let len = usize::try_from(h.len).map_err(|_| Error::TooLarge {
        declared: h.len,
        limit,
    })?;
    let out = codec::decode(&file[HEADER_LEN..], len, h.config).ok_or(Error::Corrupt)?;
    if crc32(&out) != h.crc {
        return Err(Error::CrcMismatch);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_header() {
        let data = b"hello hello hello, daemon";
        let ld = compress(data, Config::new(1));
        assert_eq!(&ld[..4], MAGIC);
        let h = header(&ld).unwrap();
        assert_eq!(h.len, data.len() as u64);
        assert_eq!(decompress(&ld, 1 << 20).unwrap(), data);
    }

    #[test]
    fn rejects_damage() {
        let ld = compress(b"some text that is long enough to matter", Config::new(1));
        assert_eq!(decompress(&ld[..10], 100), Err(Error::Truncated));
        let mut bad = ld.clone();
        bad[0] = b'X';
        assert_eq!(decompress(&bad, 100), Err(Error::BadMagic));
        let mut bad = ld.clone();
        bad[4] = 9;
        assert_eq!(decompress(&bad, 100), Err(Error::UnsupportedVersion(9)));
        let mut bad = ld.clone();
        bad[6] ^= 1;
        assert!(matches!(
            decompress(&bad, 100),
            Err(Error::ConfigMismatch { .. })
        ));
        assert!(matches!(decompress(&ld, 5), Err(Error::TooLarge { .. })));
        let mut bad = ld.clone();
        let last = bad.len() - 3;
        bad[last] ^= 0x55;
        assert!(decompress(&bad, 100).is_err());
        let mut bad = ld;
        bad[10..18].copy_from_slice(&(1u64 << 40).to_le_bytes());
        assert_eq!(decompress(&bad, u64::MAX), Err(Error::Corrupt));
    }
}
