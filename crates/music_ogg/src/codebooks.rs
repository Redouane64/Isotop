// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Refuses files whose tables would need too much memory. The library that reads them
//! makes room for whatever size a few bytes of the file ask for.

/// Numbers in all tables of a file together. Usual files have less than a tenth.
const MAX_NUMBERS: u64 = 1 << 20;

/// Takes the lowest bits of each byte first.
struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut value = 0;
        for i in 0..count {
            let byte = self.bytes.get(self.at / 8)?;
            value |= u32::from(byte >> (self.at % 8) & 1) << i;
            self.at += 1;
        }
        Some(value)
    }

    fn skip(&mut self, count: u64) -> Option<()> {
        self.at = self.at.checked_add(count.try_into().ok()?)?;
        (self.at <= self.bytes.len() * 8).then_some(())
    }
}

/// Whether the tables at the start of the third packet are complete and small enough.
pub fn are_small(setup: &[u8]) -> bool {
    // The kind of the packet, and `vorbis`.
    let mut bits = Bits {
        bytes: setup.get(7..).unwrap_or_default(),
        at: 0,
    };
    let Some(books) = bits.take(8) else {
        return false;
    };
    let mut left = MAX_NUMBERS;
    (0..=books).all(|_| {
        let numbers = book(&mut bits, left);
        numbers.is_some_and(|numbers| match left.checked_sub(numbers) {
            Some(rest) => {
                left = rest;
                true
            }
            None => false,
        })
    })
}

/// How many numbers the next table has.
fn book(bits: &mut Bits, most: u64) -> Option<u64> {
    let begins = bits.take(24)? == 0x56_43_42;
    let (size, entries) = (bits.take(16)?, bits.take(24)?);
    let numbers = u64::from(entries) * u64::from(size.max(1));
    if !begins || size == 0 || numbers > most {
        return None;
    }
    if bits.take(1)? == 1 {
        bits.skip(5)?;
        let mut done = 0;
        while done < entries {
            done += bits.take(u32::BITS - (entries - done).leading_zeros())?;
        }
    } else {
        let has_gaps = bits.take(1)? == 1;
        for _ in 0..entries {
            if !has_gaps || bits.take(1)? == 1 {
                bits.skip(5)?;
            }
        }
    }
    let values = match bits.take(4)? {
        0 => return Some(numbers),
        // The largest whole number that, multiplied by itself this often, is not more.
        1 => (0u64..)
            .take_while(|n| {
                n.checked_pow(size)
                    .is_some_and(|all| all <= u64::from(entries))
            })
            .last()?,
        2 => numbers,
        _ => return None,
    };
    bits.skip(64)?;
    let width = bits.take(4)? + 1;
    bits.skip(1 + values * u64::from(width))?;
    Some(numbers)
}
