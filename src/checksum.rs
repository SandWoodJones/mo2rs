use std::{io, path::Path, str::FromStr};

use color_eyre::eyre;
use crc_fast::{CrcAlgorithm, Digest};
use hex::FromHex;
use serde_with::{DeserializeFromStr, SerializeDisplay};
use sha2::Digest as _;

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't a checksum in hex")]
pub struct ChecksumError(pub String);

/// A file's CRC32, as `7z` lists it and manifests record it.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    SerializeDisplay,
    DeserializeFromStr,
    derive_more::From,
    derive_more::Display,
)]
#[display("{_0:08X}")] // Writes 8 uppercase hex digits, keeping leading zeros.
pub struct Crc32(u32);

impl Crc32 {
    /// Computes the CRC32 of every byte read from `reader`.
    pub fn of(mut reader: impl io::Read) -> eyre::Result<Self> {
        let mut digest = Digest::new(CrcAlgorithm::Crc32IsoHdlc); // Same algorithm used by zip and `7z`.
        io::copy(&mut reader, &mut digest)?;
        Ok(Self(u32::try_from(digest.finalize())?))
    }
}

impl FromStr for Crc32 {
    type Err = ChecksumError;

    fn from_str(hex: &str) -> Result<Self, Self::Err> {
        <[u8; 4]>::from_hex(hex) // Rejects anything but exactly 8 hex digits, upper or lower case.
            .map(|bytes| Self(u32::from_be_bytes(bytes))) // Reads the first two digits as the highest byte.
            .map_err(|_| ChecksumError(hex.to_owned()))
    }
}

/// A file's SHA-256, used as the file name of its kept copy in the blob store.
#[derive(
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    SerializeDisplay,
    DeserializeFromStr,
    derive_more::Display,
)]
#[display("{}", hex::encode(_0))] // Writes 64 lowercase hex digits.
pub struct Sha256([u8; 32]);

impl Sha256 {
    /// Computes the SHA-256 of every byte read from `reader`.
    pub fn of(mut reader: impl io::Read) -> io::Result<Self> {
        let mut digest = sha2::Sha256::new();
        io::copy(&mut reader, &mut digest)?;
        Ok(Self(digest.finalize().into())) // Converts the digest's `GenericArray` into a plain array.
    }

    /// Computes the SHA-256 of the file at `path`, or `None` if `path` doesn't exist.
    pub fn of_file(path: &Path) -> io::Result<Option<Self>> {
        match fs_err::File::open(path) {
            Ok(file) => Self::of(file).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl FromStr for Sha256 {
    type Err = ChecksumError;

    fn from_str(hex: &str) -> Result<Self, Self::Err> {
        <[u8; 32]>::from_hex(hex) // Rejects anything but exactly 64 hex digits, upper or lower case.
            .map(Self)
            .map_err(|_| ChecksumError(hex.to_owned()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_crc32_matches_the_published_one_for_the_same_bytes() {
        let crc = Crc32::of(&b"The quick brown fox jumps over the lazy dog"[..]).unwrap();

        assert_eq!(crc, "414Fa339".parse().unwrap());
    }

    #[test]
    fn a_checksum_needs_every_hex_digit() {
        assert!("334C355".parse::<Crc32>().is_err());
        assert_eq!("0334c355".parse::<Crc32>().unwrap().to_string(), "0334C355");
    }
}
