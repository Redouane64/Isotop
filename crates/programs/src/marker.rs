// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The marker inside every program: what it is, and where its content starts.
//!
//! Finding the content through the marker, and not from the end of the file, lets
//! a signature follow the content.

use crate::bytes::{array, u64_at};
use assets::Mistake;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::PathBuf;

const MAGIC: [u8; 16] = *b"\x7fIsotope\0program";
/// Raised when the rest of the marker changes. Its size and checksum must stay.
const FORMAT: u8 = 1;
const KIND: usize = 17;
const SYSTEM: usize = 18;
const PROCESSOR: usize = 19;
const VERSION: usize = 20;
const VERSION_END: usize = 48;
const START: usize = 48;
const LENGTH: usize = 56;
const CHECKSUM: usize = 64;
const SIZE: usize = 72;

/// In front of the content: this, its length, and a checksum of both.
const CONTENT_MAGIC: [u8; 8] = *b"\x7fcontent";
const CONTENT_HEADER: usize = 24;

/// Where the content is in the folder `.app` of macOS, from the program's folder.
const MACOS_CONTENT: &str = "../Resources/content";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Kind {
    Game = 1,
    /// The dedicated server.
    Server,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum System {
    Windows = 1,
    Linux,
    MacOs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Processor {
    X86_64 = 1,
    Aarch64,
}

/// What a ready-made program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    pub kind: Kind,
    /// Of the engine that it was built from.
    pub engine: String,
    pub system: System,
    pub processor: Processor,
}

/// A program has one of these in a `static`, and asks it for the content.
pub struct Marker([u8; SIZE]);

/// Where the content is. It was not read yet, and may be damaged.
#[derive(Debug)]
pub struct Attached {
    pub file: std::fs::File,
    pub start: u64,
    pub length: u64,
}

impl Marker {
    /// `engine` is the version of the engine, of up to 28 bytes.
    pub const fn new(kind: Kind, engine: &str) -> Self {
        let mut bytes = [0; SIZE];
        let mut i = 0;
        while i < MAGIC.len() {
            bytes[i] = MAGIC[i];
            i += 1;
        }
        bytes[MAGIC.len()] = FORMAT;
        bytes[KIND] = kind as u8;
        // A program for anything else runs, but nobody can export with it.
        bytes[SYSTEM] = match () {
            _ if cfg!(windows) => System::Windows as u8,
            _ if cfg!(target_os = "linux") => System::Linux as u8,
            _ if cfg!(target_os = "macos") => System::MacOs as u8,
            _ => 0,
        };
        bytes[PROCESSOR] = match () {
            _ if cfg!(target_arch = "x86_64") => Processor::X86_64 as u8,
            _ if cfg!(target_arch = "aarch64") => Processor::Aarch64 as u8,
            _ => 0,
        };
        assert!(engine.len() <= VERSION_END - VERSION);
        i = 0;
        while i < engine.len() {
            bytes[VERSION + i] = engine.as_bytes()[i];
            i += 1;
        }
        let sum = checksum(&bytes, CHECKSUM).to_le_bytes();
        i = 0;
        while i < sum.len() {
            bytes[CHECKSUM + i] = sum[i];
            i += 1;
        }
        Self(bytes)
    }

    /// The content that was attached to the running program, if any. An error means
    /// that the file is damaged, or can't be read.
    pub fn attached(&'static self) -> Result<Option<Attached>, Mistake> {
        // SAFETY: a reference can be read. The compiler must not use the value that
        // it knows, because the one in the file was changed since.
        let marker = unsafe { std::ptr::read_volatile(&self.0) };
        let program = std::env::current_exe().and_then(|path| path.canonicalize());
        open(&marker, program, cfg!(target_os = "macos"))
    }
}

/// `program` is the file of the running program.
fn open(
    marker: &[u8; SIZE],
    program: io::Result<PathBuf>,
    macos: bool,
) -> Result<Option<Attached>, Mistake> {
    if !is_valid(marker) {
        return Err(damaged());
    }
    let unreadable = |error| Mistake::from(format!("can't read its content: {error}"));
    let place = u64_at(marker, START).zip(u64_at(marker, LENGTH));
    let place = place.filter(|(start, _)| *start > 0);
    let (path, start) = match place {
        Some((start, _)) => (program.map_err(unreadable)?, start),
        None if macos => {
            let path = program.map_err(unreadable)?.with_file_name(MACOS_CONTENT);
            if !path.try_exists().map_err(unreadable)? {
                return Ok(None);
            }
            (path, 0)
        }
        None => return Ok(None),
    };
    let mut file = std::fs::File::open(path).map_err(unreadable)?;
    let size = file.metadata().map_err(unreadable)?.len();
    let mut header = Vec::new();
    file.seek(SeekFrom::Start(start)).map_err(unreadable)?;
    let mut part = (&mut file).take(CONTENT_HEADER as u64);
    part.read_to_end(&mut header).map_err(unreadable)?;
    let length = read_header(&header).ok_or_else(damaged)?;
    if place.is_some_and(|(_, expected)| expected != length) {
        return Err(damaged());
    }
    let start = start + CONTENT_HEADER as u64;
    match start.checked_add(length).is_some_and(|end| end <= size) {
        true => Ok(Some(Attached {
            file,
            start,
            length,
        })),
        false => Err(damaged()),
    }
}

fn damaged() -> Mistake {
    Mistake::with_fix(
        "is damaged, or a part of it is missing",
        "copy or download it again",
    )
}

/// FNV-1a, because it can run while compiling. It is against damage, not attacks.
const fn checksum(bytes: &[u8], length: usize) -> u64 {
    let mut sum = 0xCBF2_9CE4_8422_2325;
    let mut i = 0;
    while i < length {
        sum = (sum ^ bytes[i] as u64).wrapping_mul(0x100_0000_01B3);
        i += 1;
    }
    sum
}

fn is_valid(marker: &[u8; SIZE]) -> bool {
    marker.starts_with(&MAGIC) && u64_at(marker, CHECKSUM) == Some(checksum(marker, CHECKSUM))
}

/// Looks for the only marker of a program without content.
pub fn find(program: &[u8]) -> Result<(usize, Program), Mistake> {
    // The code that compares has the magic too, but no valid marker around it.
    let mut found = (0..program.len().saturating_sub(SIZE - 1)).filter_map(|at| {
        (program[at..].starts_with(&MAGIC))
            .then(|| array::<SIZE>(program, at))?
            .filter(is_valid)
            .map(|marker| (at, marker))
    });
    let Some((at, marker)) = found.next() else {
        return Err(Mistake::with_fix(
            "is not a ready-made program of Isotope",
            "use an isotope-game or isotope-server that came with it",
        ));
    };
    if found.next().is_some() {
        return Err("holds more than one program".into());
    }
    if marker[MAGIC.len()] != FORMAT {
        return Err("comes from another version of Isotope".into());
    }
    if u64_at(&marker, START) != Some(0) {
        return Err(Mistake::with_fix(
            "already has the content of a game",
            "use the ready-made program that came with Isotope",
        ));
    }
    let engine = marker[VERSION..VERSION_END]
        .split(|b| *b == 0)
        .next()
        .and_then(|text| str::from_utf8(text).ok())
        .filter(|text| !text.contains(char::is_control));
    let kind = [Kind::Game, Kind::Server]
        .into_iter()
        .find(|kind| *kind as u8 == marker[KIND]);
    let system = [System::Windows, System::Linux, System::MacOs]
        .into_iter()
        .find(|system| *system as u8 == marker[SYSTEM]);
    let processor = [Processor::X86_64, Processor::Aarch64]
        .into_iter()
        .find(|processor| *processor as u8 == marker[PROCESSOR]);
    let (Some(kind), Some(engine), Some(system), Some(processor)) =
        (kind, engine, system, processor)
    else {
        return Err("is for a system that games can't be exported to".into());
    };
    let program = Program {
        kind,
        engine: engine.into(),
        system,
        processor,
    };
    Ok((at, program))
}

/// Whether the marker at this place is the same in both.
pub fn is_same(old: &[u8], new: &[u8], at: usize) -> bool {
    old.get(at..at + SIZE) == new.get(at..at + SIZE)
}

/// Writes into the marker that content of this length follows the file.
pub fn point_to(file: &mut [u8], marker: usize, length: usize) {
    let start = file.len() as u64;
    let marker = &mut file[marker..marker + SIZE];
    marker[START..LENGTH].copy_from_slice(&start.to_le_bytes());
    marker[LENGTH..CHECKSUM].copy_from_slice(&(length as u64).to_le_bytes());
    let sum = checksum(marker, CHECKSUM);
    marker[CHECKSUM..].copy_from_slice(&sum.to_le_bytes());
}

pub fn append(file: &mut Vec<u8>, content: &[u8]) {
    let length = (content.len() as u64).to_le_bytes();
    let header = [CONTENT_MAGIC, length].concat();
    file.extend(&header);
    file.extend(checksum(&header, header.len()).to_le_bytes());
    file.extend(content);
}

/// The length of the content after it.
fn read_header(header: &[u8]) -> Option<u64> {
    let valid = header.starts_with(&CONTENT_MAGIC)
        && u64_at(header, 16)? == checksum(header, CONTENT_HEADER - 8);
    valid.then(|| u64_at(header, 8))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn read(attached: Attached) -> Vec<u8> {
        let mut file = attached.file;
        file.seek(SeekFrom::Start(attached.start)).unwrap();
        let mut content = Vec::new();
        file.take(attached.length)
            .read_to_end(&mut content)
            .unwrap();
        content
    }

    #[test]
    fn finds_content_and_notices_damage() {
        let path = std::env::temp_dir().join(format!("isotope-marker-{}", std::process::id()));
        let marker = Marker::new(Kind::Game, "1.2.3").0;
        let mut file = [&[7; 5][..], &marker].concat();
        fs::write(&path, &file).unwrap();
        assert!(open(&marker, Ok(path.clone()), false).unwrap().is_none());

        point_to(&mut file, 5, 6);
        append(&mut file, b"abcdef");
        // Such as a signature.
        file.extend(b"more");
        let marker = array(&file, 5).unwrap();
        fs::write(&path, &file).unwrap();
        assert_eq!(
            read(open(&marker, Ok(path.clone()), false).unwrap().unwrap()),
            b"abcdef"
        );

        let start = 5 + SIZE;
        for (at, cut) in [
            (start, false),
            (start + 8, false),
            (start + 20, false),
            (file.len() - 5, true),
            (start + 3, true),
            (3, true),
        ] {
            let mut bad = file.clone();
            match cut {
                true => bad.truncate(at),
                false => bad[at] ^= 1,
            }
            fs::write(&path, &bad).unwrap();
            assert!(
                open(&marker, Ok(path.clone()), false).is_err(),
                "{at} {cut}"
            );
        }
        for at in [0, 20, START, LENGTH, CHECKSUM] {
            let mut bad = marker;
            bad[at] ^= 1;
            assert!(open(&bad, Ok(path.clone()), false).is_err(), "{at}");
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn finds_content_beside_a_program_on_macos() {
        let folder = std::env::temp_dir().join(format!("isotope-app-{}", std::process::id()));
        let contents = folder.join("Contents");
        fs::create_dir_all(contents.join("MacOS")).unwrap();
        fs::create_dir_all(contents.join("Resources")).unwrap();
        let marker = Marker::new(Kind::Game, "1.2.3").0;
        let program = contents.join("MacOS/game");
        assert!(open(&marker, Ok(program.clone()), true).unwrap().is_none());

        let mut content = Vec::new();
        append(&mut content, b"abc");
        fs::write(contents.join("Resources/content"), &content).unwrap();
        assert_eq!(
            read(open(&marker, Ok(program.clone()), true).unwrap().unwrap()),
            b"abc"
        );
        assert!(open(&marker, Ok(program.clone()), false).unwrap().is_none());
        fs::write(contents.join("Resources/content"), &content[..25]).unwrap();
        assert!(open(&marker, Ok(program.clone()), true).is_err());
        fs::remove_dir_all(folder).unwrap();
    }
}
