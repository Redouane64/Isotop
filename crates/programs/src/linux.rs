// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Programs for Linux: the format ELF. It has no place for an icon.

use crate::Processor;
use crate::bytes::{has, u16_at, u64_at};
use assets::Mistake;

pub fn check(file: &[u8], processor: Processor) -> Result<(), Mistake> {
    let machine = match processor {
        Processor::X86_64 => 62,
        Processor::Aarch64 => 183,
    };
    // 64 bits, little end first.
    let whole = file.starts_with(b"\x7fELF\x02\x01")
        && u16_at(file, 18) == Some(machine)
        // The list of sections is at the very end.
        && (|| {
            let list = u64::from(u16_at(file, 58)?) * u64::from(u16_at(file, 60)?);
            Some(has(file, u64_at(file, 40)?, list))
        })() == Some(true);
    match whole {
        true => Ok(()),
        false => Err("is a damaged program for Linux".into()),
    }
}
