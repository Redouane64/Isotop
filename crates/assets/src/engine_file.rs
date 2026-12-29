// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The files that source files are converted to: a header, then what
//! `Asset::encode` returned.

use sha2::{Digest, Sha256};

use crate::Asset;

/// Starts with a zero, as no text file does.
const MAGIC: &[u8] = b"\0isotope";
const HASH_BYTES: usize = 32;

pub fn is_engine_file(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub fn write<T: Asset>(encoded: &[u8]) -> Vec<u8> {
    let mut file = header::<T>();
    file.reserve(HASH_BYTES + encoded.len());
    file.extend_from_slice(&Sha256::digest(encoded));
    file.extend_from_slice(encoded);
    file
}

pub fn read<T: Asset>(file: &[u8]) -> Result<T, String> {
    let rest = file.strip_prefix(header::<T>().as_slice()).ok_or_else(|| {
        format!(
            "is not a {}, or was made by another version of Isotope",
            T::KIND
        )
    })?;
    match rest.split_at_checked(HASH_BYTES) {
        Some((hash, encoded)) if Sha256::digest(encoded)[..] == *hash => T::decode(encoded),
        _ => Err("is damaged".into()),
    }
}

fn header<T: Asset>() -> Vec<u8> {
    let kind = T::KIND.as_bytes();
    [MAGIC, &T::FORMAT.to_le_bytes(), &[kind.len() as u8], kind].concat()
}
