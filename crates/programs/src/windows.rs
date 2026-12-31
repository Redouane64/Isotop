// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Programs for Windows: the format PE. The icon and the version go into a new
//! section with resources, and nothing that was there moves.
//! <https://learn.microsoft.com/windows/win32/debug/pe-format>

use crate::bytes::{has, put, u16_at, u32_at};
use crate::icon::Icon;
use crate::resources::{self, Resources};
use crate::{Kind, Look, Processor};
use assets::Mistake;

/// Sizes in the file.
const HEADER: usize = 24;
const SECTION: usize = 40;
/// Windows allows no more.
const MAX_SECTIONS: usize = 96;

// Places after the first header.
const INITIALIZED: usize = 8;
const SECTION_ALIGNMENT: usize = 32;
const FILE_ALIGNMENT: usize = 36;
const IMAGE_SIZE: usize = 56;
const HEADERS_SIZE: usize = 60;
const FILE_CHECKSUM: usize = 64;
const SUBSYSTEM: usize = 68;
const DIRECTORY_COUNT: usize = 108;
const RESOURCES: usize = 128;
const SIGNATURE: usize = 144;
const DIRECTORIES_END: usize = 152;

const WINDOW: u16 = 2;
const CONSOLE: u16 = 3;
/// Holds data that can be read.
const READABLE_DATA: u32 = 0x4000_0040;

struct Section {
    address: u32,
    memory: u32,
    start: u32,
    length: u32,
}

struct Pe<'a> {
    file: &'a [u8],
    /// Where the first header starts, after "PE".
    header: usize,
    optional: usize,
    section_table: usize,
    sections: Vec<Section>,
}

pub fn check(file: &[u8], processor: Processor) -> Result<(), Mistake> {
    read(file, processor).map(drop).ok_or_else(damaged)
}

fn damaged() -> Mistake {
    "is a damaged program for Windows".into()
}

fn read(file: &[u8], processor: Processor) -> Option<Pe<'_>> {
    let machine = match processor {
        Processor::X86_64 => 0x8664,
        Processor::Aarch64 => 0xAA64,
    };
    let pe = Pe::read(file)?;
    (u16_at(file, pe.header) == Some(machine)).then_some(pe)
}

impl<'a> Pe<'a> {
    fn read(file: &'a [u8]) -> Option<Self> {
        let start = usize::try_from(u32_at(file, 60)?).ok()?;
        if !file.starts_with(b"MZ") || !file.get(start..)?.starts_with(b"PE\0\0") {
            return None;
        }
        let header = start + 4;
        let optional = start + HEADER;
        let count = usize::from(u16_at(file, header + 2)?);
        let optional_size = usize::from(u16_at(file, header + 16)?);
        let is_64_bit = u16_at(file, optional)? == 0x20B;
        if !is_64_bit
            || optional_size < DIRECTORIES_END
            || u32_at(file, optional + DIRECTORY_COUNT)? < 5
            || !(1..=MAX_SECTIONS).contains(&count)
        {
            return None;
        }
        let section_table = optional + optional_size;
        let sections = (0..count).map(|i| {
            let at = section_table + i * SECTION;
            let number = |offset| u32_at(file, at + offset);
            let section = Section {
                memory: number(8)?,
                address: number(12)?,
                length: number(16)?,
                start: number(20)?,
            };
            let inside =
                section.length == 0 || has(file, section.start.into(), section.length.into());
            inside.then_some(section)
        });
        Some(Self {
            file,
            header,
            optional,
            section_table,
            sections: sections.collect::<Option<_>>()?,
        })
    }

    fn number(&self, place: usize) -> Option<u32> {
        u32_at(self.file, self.optional + place)
    }

    /// The bytes that are at this address when the program runs.
    fn at_address(&self, address: u32) -> Option<&'a [u8]> {
        self.sections.iter().find_map(|s| {
            let inside = address.checked_sub(s.address)?;
            let bytes = self
                .file
                .get(s.start as usize..)?
                .get(..s.length as usize)?;
            bytes.get(inside as usize..).filter(|rest| !rest.is_empty())
        })
    }

    /// The two powers of two that sections and their bytes in the file start at.
    fn alignments(&self) -> Option<(u32, u32)> {
        let section = self.number(SECTION_ALIGNMENT)?;
        let file = self.number(FILE_ALIGNMENT)?;
        let allowed = |n: u32| n.is_power_of_two() && (512..=1 << 16).contains(&n);
        (allowed(section) && allowed(file)).then_some((section, file))
    }

    /// Adds a section with these resources. Its content depends on its address.
    fn with_resources(&self, resources: &Resources) -> Option<Vec<u8>> {
        let (section_alignment, file_alignment) = self.alignments()?;
        let end = self.sections.iter().map(|s| {
            let size = s.memory.max(s.length);
            s.address.checked_add(size)
        });
        let end = end.collect::<Option<Vec<_>>>()?.into_iter().max()?;
        let address = end.checked_next_multiple_of(section_alignment)?;
        let data = resources::write(resources, address)?;
        let size = u32::try_from(data.len()).ok()?;
        let image = address
            .checked_add(size)?
            .checked_next_multiple_of(section_alignment)?;

        let mut file = Vec::with_capacity(self.file.len() + data.len() + 2 * (1 << 16));
        file.extend(self.file);
        let align = |file: &mut Vec<u8>| {
            file.resize(file.len().next_multiple_of(file_alignment as usize), 0);
        };
        align(&mut file);
        let start = file.len();
        file.extend(data);
        align(&mut file);
        let length = u32::try_from(file.len() - start).ok()?;
        let start = u32::try_from(start).ok()?;

        let entry = self.section_table + self.sections.len() * SECTION;
        put(&mut file, entry, b".rsrc\0\0\0");
        for (offset, number) in [
            (8, size),
            (12, address),
            (16, length),
            (20, start),
            (36, READABLE_DATA),
        ] {
            put(&mut file, entry + offset, &number.to_le_bytes());
        }
        let count = self.sections.len() as u16 + 1;
        put(&mut file, self.header + 2, &count.to_le_bytes());
        let initialized = self.number(INITIALIZED)?.wrapping_add(length);
        for (place, number) in [
            (INITIALIZED, initialized),
            (IMAGE_SIZE, image),
            (RESOURCES, address),
            (RESOURCES + 4, size),
            // Only drivers need one. Tools that sign a program write it anew.
            (FILE_CHECKSUM, 0),
        ] {
            put(&mut file, self.optional + place, &number.to_le_bytes());
        }
        Some(file)
    }

    /// Whether another section fits in the list, before the first one starts.
    fn has_room(&self) -> bool {
        let start = self.section_table + self.sections.len() * SECTION;
        let first = self.sections.iter().filter(|s| s.length > 0);
        let first = first.map(|s| s.start as usize).min();
        let headers = self.number(HEADERS_SIZE).unwrap_or(0) as usize;
        let free = self.file.get(start..start + SECTION);
        self.sections.len() < MAX_SECTIONS
            && start + SECTION <= first.unwrap_or(headers).min(headers)
            && free.is_some_and(|free| free.iter().all(|b| *b == 0))
    }
}

/// Gives a program its icon and version. A game gets no black window for text.
pub fn dress(file: &[u8], look: &Look, icons: &[Icon], kind: Kind) -> Result<Vec<u8>, Mistake> {
    let pe = Pe::read(file).ok_or_else(damaged)?;
    if pe.number(SIGNATURE) != Some(0) {
        return Err(Mistake::with_fix(
            "is signed already, and a change would break that",
            "use a program without a signature, and sign the exported one",
        ));
    }
    if !pe.has_room() {
        return Err("has no room for an icon and a version".into());
    }
    let mut resources = match pe.number(RESOURCES) {
        Some(0) | None => Resources::new(),
        Some(address) => {
            let old = pe.at_address(address).ok_or_else(damaged)?;
            let find = |address| pe.at_address(address);
            resources::read(old, find).ok_or_else(damaged)?
        }
    };
    if !icons.is_empty() {
        resources::set_icons(&mut resources, icons)?;
    }
    resources::set_version(&mut resources, look);
    let mut file = pe.with_resources(&resources).ok_or_else(damaged)?;
    let subsystem = match kind {
        Kind::Game => WINDOW,
        Kind::Server => CONSOLE,
    };
    put(&mut file, pe.optional + SUBSYSTEM, &subsystem.to_le_bytes());
    Ok(file)
}
