// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lets Luau stop a script between any two slow steps.
//!
//! Luau asks whether a script may go on only at calls and loops. Other steps can
//! take milliseconds each: comparing or joining long texts, reading a number from
//! one, or making room in a large table. A script could have thousands of them in a
//! row. So this adds the instruction `JUMPBACK` to compiled code, wherever too many
//! could follow each other. It jumps to the next instruction, and asks like any loop.
//!
//! `luau/Common/include/Luau/Bytecode.h` in the crate `luau0-src` describes
//! compiled code, and `loadProto` in `luau/VM/src/lvmload.cpp` reads it.

use std::collections::BTreeSet;

/// The versions of compiled code and of its types that this understands. Read the
/// two files above again before changing them.
const VERSION: u8 = 14;
const TYPES_VERSION: u8 = 3;

/// Slow steps between two checks. One takes 2 milliseconds at most.
const MAX_SLOW: u32 = 4;

/// Compiled code that is not as expected.
#[derive(Debug, PartialEq)]
pub enum Refused {
    /// A jump is too far for an instruction.
    TooLong,
    /// Luau's compiler writes something that this does not know.
    Unknown,
}

type Result<T> = std::result::Result<T, Refused>;

/// `code` comes from Luau's compiler, never from outside.
pub fn add(code: &[u8]) -> Result<Vec<u8>> {
    let mut input = Reader(code);
    if input.byte()? != VERSION || input.byte()? != TYPES_VERSION {
        return Err(Refused::Unknown);
    }
    for _ in 0..input.number()? {
        let length = input.number()?;
        input.take(length)?;
    }
    // Names of types that the engine would add. It has none.
    if input.byte()? != 0 {
        return Err(Refused::Unknown);
    }
    let functions = input.number()?;
    let mut output = code[..code.len() - input.0.len()].to_vec();
    for _ in 0..functions {
        let length = input.number()?;
        let function = function(input.take(length)?)?;
        write_number(&mut output, function.len());
        output.extend(function);
    }
    // The place of the main function.
    output.extend(input.0);
    Ok(output)
}

fn function(code: &[u8]) -> Result<Vec<u8>> {
    let mut input = Reader(code);
    // Sizes and flags.
    let mut output = input.take(5)?.to_vec();
    // Types only help to make machine code, and name places in the instructions.
    let types = input.number()?;
    input.take(types)?;
    write_number(&mut output, 0);

    let length = input.number()?;
    let words: Vec<u32> = input.words(length)?;
    let Rewritten {
        words,
        came_from,
        moved_to,
    } = rewrite(&words)?;
    write_number(&mut output, words.len());
    output.extend(words.iter().flat_map(|word| word.to_le_bytes()));

    let rest = input.0;
    for _ in 0..input.number()? {
        constant(&mut input)?;
    }
    // Functions inside this one, its first line and its name.
    for _ in 0..input.number()? {
        input.number()?;
    }
    input.number()?;
    input.number()?;
    output.extend(&rest[..rest.len() - input.0.len()]);

    let has_lines = input.byte()?;
    output.push(has_lines);
    if has_lines != 0 {
        let lines = read_lines(&mut input, length)?;
        let lines: Vec<i32> = came_from.iter().map(|&i| lines[i]).collect();
        write_lines(&mut output, &lines);
    }

    let rest = input.0;
    if input.byte()? != 0 {
        // Names of variables come with places in the instructions, but are off.
        if input.number()? != 0 {
            return Err(Refused::Unknown);
        }
        for _ in 0..input.number()? {
            input.number()?;
        }
    }
    output.extend(&rest[..rest.len() - input.0.len()]);

    // Calls that Luau may count, by their places.
    let calls = input.number()?;
    write_number(&mut output, calls);
    for _ in 0..calls {
        if input.byte()? != 0 {
            return Err(Refused::Unknown);
        }
        output.push(0);
        let place = moved_to.get(input.number()?).ok_or(Refused::Unknown)?;
        write_number(&mut output, *place);
    }
    output.extend(input.0);
    Ok(output)
}

fn constant(input: &mut Reader) -> Result<()> {
    match input.byte()? {
        // Nothing, yes or no, number, text, import, and vector.
        0 => {}
        1 => _ = input.byte()?,
        2 => _ = input.take(8)?,
        3 => _ = input.number()?,
        4 => _ = input.take(4)?,
        7 => _ = input.take(16)?,
        11 => _ = input.take(32)?,
        // A table with names only, and one with values.
        5 => {
            for _ in 0..input.number()? {
                input.number()?;
            }
        }
        8 => {
            for _ in 0..input.number()? {
                input.number()?;
                input.take(4)?;
            }
        }
        // A function.
        6 => _ = input.number()?,
        _ => return Err(Refused::Unknown),
    }
    Ok(())
}

struct Rewritten {
    words: Vec<u32>,
    /// The old place of each new word.
    came_from: Vec<usize>,
    /// Where jumps to each old instruction go now. `usize::MAX` for other words.
    moved_to: Vec<usize>,
}

/// Adds the checks.
fn rewrite(words: &[u32]) -> Result<Rewritten> {
    // Few functions have a jump that gets too far for its instruction.
    let mut far = BTreeSet::new();
    loop {
        let known = far.len();
        let rewritten = rewrite_with(words, &mut far)?;
        if far.len() == known {
            return Ok(rewritten);
        }
    }
}

/// Jumps at the places in `far` go to a JUMPX before them, which jumps on. Finds
/// others that need this.
fn rewrite_with(words: &[u32], far: &mut BTreeSet<usize>) -> Result<Rewritten> {
    // The most slow steps since the last check when a jump arrives.
    let mut arriving = vec![0; words.len() + 1];
    let mut place = 0;
    while let Some(&word) = words.get(place) {
        // Only for debuggers, machine code, objects of the engine, and optimizations
        // and experiments that are off.
        if matches!(op(word), 1 | 62 | 69 | 83..=86 | 88 | 90..) {
            return Err(Refused::Unknown);
        }
        if let Some(target) = target(word, place) {
            let target = usize::try_from(target).map_err(|_| Refused::Unknown)?;
            if target <= place {
                // A loop asks each time, and `next` may be slow after that. The others
                // reach a JUMPX, because they could not jump far enough themselves.
                let on = words[target];
                if !asks(op(word)) && op(on) != JUMPX {
                    return Err(Refused::Unknown);
                }
                arriving[target] = 1;
            } else if target > words.len() {
                return Err(Refused::Unknown);
            }
        }
        place += length(op(word));
    }

    let mut output = Vec::with_capacity(words.len() + words.len() / 8);
    let mut came_from = Vec::with_capacity(output.capacity());
    let mut moved_to = vec![usize::MAX; words.len() + 1];
    // New place, old place and old target.
    let mut jumps = Vec::new();
    let mut slow = 0;
    let mut place = 0;
    while let Some(&word) = words.get(place) {
        let op = op(word);
        slow = arriving[place].max(slow);
        // Jumps arrive before the check.
        moved_to[place] = output.len();
        if asks(op) {
            slow = 1;
        } else if !is_quick(op) {
            if slow == MAX_SLOW {
                output.push(u32::from(JUMPBACK));
                came_from.push(place);
                slow = 0;
            }
            slow += 1;
        }
        let mut word = word;
        if let Some(target) = target(word, place).map(|target| target as usize) {
            if target > place {
                arriving[target] = slow.max(arriving[target]);
            }
            if far.contains(&place) {
                // Skips the next one.
                output.push(u32::from(JUMP) | 1 << 16);
                jumps.push((output.len(), place, target));
                output.push(u32::from(JUMPX));
                came_from.extend([place; 2]);
                word = aim(word, -1)?;
            } else {
                jumps.push((output.len(), place, target));
            }
        }
        let end = place + length(op);
        output.push(word);
        output.extend(words.get(place + 1..end).ok_or(Refused::Unknown)?);
        came_from.extend(place..end);
        place = end;
    }
    moved_to[place] = output.len();

    for (new, old, target) in jumps {
        let target = moved_to[target];
        if target == usize::MAX {
            return Err(Refused::Unknown);
        }
        match aim(output[new], target as i64 - new as i64) {
            Ok(word) => output[new] = word,
            Err(_) if jumps_far(op(output[new])) => _ = far.insert(old),
            Err(refused) => return Err(refused),
        }
    }
    Ok(Rewritten {
        words: output,
        came_from,
        moved_to,
    })
}

const LOADB: u8 = 3;
const JUMP: u8 = 23;
const JUMPBACK: u8 = 24;
const JUMPX: u8 = 67;

fn op(word: u32) -> u8 {
    word as u8
}

/// In words.
fn length(op: u8) -> usize {
    match op {
        // Names of globals and fields.
        7 | 8 | 12 | 15 | 16 | 20 => 2,
        // Comparisons.
        27..=32 | 77..=80 => 2,
        // NEWTABLE, SETLIST, FORGLOOP, FASTCALL3, LOADKX, FASTCALL2, FASTCALL2K and CALLFB.
        53 | 55 | 58 | 60 | 66 | 74 | 75 | 87 => 2,
        _ => 1,
    }
}

/// Whether Luau asks at this instruction if the script may go on: CALL, RETURN,
/// JUMPBACK, FORNLOOP, FORGLOOP, JUMPX and CALLFB.
fn asks(op: u8) -> bool {
    matches!(op, 21 | 22 | JUMPBACK | 57 | 58 | JUMPX | 87)
}

/// Whether an instruction takes the same short time whatever values it gets, or a
/// longer one that the length of the script limits.
fn is_quick(op: u8) -> bool {
    match op {
        // NOP, and loading, moving and capturing values. SETGLOBAL can make room in
        // a large table.
        0 | 2..=7 | 9..=12 | 19 | 64 | 66 | 70 => true,
        // JUMP, JUMPIF and JUMPIFNOT.
        23 | 25 | 26 => true,
        // AND, OR, ANDK, ORK and NOT.
        45..=48 | 50 => true,
        // NEWTABLE, DUPTABLE and PREPVARARGS.
        53 | 54 | 65 => true,
        // FORGPREP_INEXT and FORGPREP_NEXT.
        59 | 61 => true,
        // Comparing with something in the script.
        77..=80 => true,
        _ => false,
    }
}

/// Where an instruction may go other than the next one.
fn target(word: u32, place: usize) -> Option<i64> {
    let distance = match op(word) {
        LOADB if word >> 24 == 0 => return None,
        LOADB => i64::from(word >> 24),
        // The end of a call that a FASTCALL replaces.
        60 | 68 | 73..=75 | 89 => i64::from(word >> 24) + 1,
        JUMPX => i64::from(word as i32 >> 8),
        op if jumps_far(op) => i64::from(word as i32 >> 16),
        _ => return None,
    };
    Some(place as i64 + 1 + distance)
}

/// Whether the upper half of an instruction is the distance of a jump.
fn jumps_far(op: u8) -> bool {
    matches!(op, 23..=32 | 56..=59 | 61 | 76..=80)
}

/// Changes the distance of a jump to `distance` words from its own place.
fn aim(word: u32, distance: i64) -> Result<u32> {
    let too_long = |_| Refused::TooLong;
    let after = distance - 1;
    Ok(match op(word) {
        LOADB => word & 0xff_ffff | u32::from(u8::try_from(after).map_err(too_long)?) << 24,
        60 | 68 | 73..=75 | 89 => {
            let skipped = u8::try_from(after - 1).map_err(too_long)?;
            word & 0xff_ffff | u32::from(skipped) << 24
        }
        JUMPX => {
            if !(-(1 << 23)..1 << 23).contains(&after) {
                return Err(Refused::TooLong);
            }
            word & 0xff | (after as i32 as u32) << 8
        }
        _ => {
            let after = i16::try_from(after).map_err(too_long)?;
            word & 0xffff | u32::from(after as u16) << 16
        }
    })
}

/// One line for each word.
fn read_lines(input: &mut Reader, length: usize) -> Result<Vec<i32>> {
    let shift = u32::from(input.byte()?);
    let offsets = input.take(length)?;
    let last = length.checked_sub(1).ok_or(Refused::Unknown)?;
    let spans = last.checked_shr(shift).ok_or(Refused::Unknown)? + 1;
    let mut line = 0i32;
    let starts = input.words(spans)?.into_iter().map(|step| {
        line = line.wrapping_add(step as i32);
        line
    });
    let starts: Vec<i32> = starts.collect();
    let mut offset = 0u8;
    let lines = offsets.iter().enumerate().map(|(i, step)| {
        offset = offset.wrapping_add(*step);
        starts[i >> shift].wrapping_add(offset.into())
    });
    Ok(lines.collect())
}

fn write_lines(output: &mut Vec<u8>, lines: &[i32]) {
    // Within a span, the lines must fit into a byte.
    let fits = |span: &[i32]| {
        let (least, most) = (span.iter().min(), span.iter().max());
        least.zip(most).is_none_or(|(a, b)| b - a <= 255)
    };
    let mut shift = 24;
    while !lines.chunks(1 << shift).all(fits) {
        shift -= 1;
    }
    output.push(shift);
    let spans = lines.chunks(1 << shift);
    let starts: Vec<i32> = spans
        .filter_map(|span| span.iter().min().copied())
        .collect();
    let mut last = 0u8;
    for (i, line) in lines.iter().enumerate() {
        let offset = (line - starts[i >> shift]) as u8;
        output.push(offset.wrapping_sub(last));
        last = offset;
    }
    let mut last = 0;
    for start in starts {
        output.extend((start - last).to_le_bytes());
        last = start;
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length).ok_or(Refused::Unknown)?;
        self.0 = rest;
        Ok(taken)
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn words(&mut self, count: usize) -> Result<Vec<u32>> {
        let bytes = self.take(count.checked_mul(4).ok_or(Refused::Unknown)?)?;
        let words = bytes.as_chunks().0;
        Ok(words.iter().map(|word| u32::from_le_bytes(*word)).collect())
    }

    /// Seven bits in each byte, and whether more follow.
    fn number(&mut self) -> Result<usize> {
        let mut number = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.byte()?;
            number |= usize::from(byte & 127) << shift;
            if byte < 128 {
                return Ok(number);
            }
        }
        Err(Refused::Unknown)
    }
}

fn write_number(output: &mut Vec<u8>, mut number: usize) {
    while number > 127 {
        output.push(number as u8 | 128);
        number >>= 7;
    }
    output.push(number as u8);
}
