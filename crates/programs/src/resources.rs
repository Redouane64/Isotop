// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The resources of a program for Windows, such as its icon and version. They are
//! a tree with three levels: what kind it is, its name, and its language.
//! <https://learn.microsoft.com/windows/win32/debug/pe-format#the-rsrc-section>

use crate::Look;
use crate::bytes::{put, u16_at, u32_at};
use crate::icon::Icon;
use assets::Mistake;
use std::collections::BTreeMap;

const ICON: u32 = 3;
const ICON_GROUP: u32 = 14;
const VERSION: u32 = 16;
const ENGLISH: u32 = 0x409;
/// Text in the version is UTF-16.
const UTF_16: u32 = 1200;
/// More than any program has.
const MAX_ENTRIES: usize = 4096;
/// A bit that says that a place is a name, or another table.
const HIGH: u32 = 1 << 31;

/// Windows wants the names before the numbers, each in order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Id {
    Name(Vec<u16>),
    Number(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Resource {
    code_page: u32,
    data: Vec<u8>,
}

type Table<T> = BTreeMap<Id, T>;
pub type Resources = Table<Table<Table<Resource>>>;

/// `find` returns what follows an address.
pub fn read<'a>(tree: &[u8], find: impl Fn(u32) -> Option<&'a [u8]>) -> Option<Resources> {
    // Damaged tables can share data, and so ask for much more memory than the file.
    let mut entries = MAX_ENTRIES;
    let mut bytes = tree.len();
    let mut resources = Resources::new();
    for (kind, names) in table(tree, 0, &mut entries)? {
        for (name, languages) in table(tree, names.checked_sub(HIGH)?, &mut entries)? {
            for (language, place) in table(tree, languages.checked_sub(HIGH)?, &mut entries)? {
                let place = place as usize;
                let length = u32_at(tree, place.checked_add(4)?)? as usize;
                bytes = bytes.checked_sub(length)?;
                let data = match length {
                    0 => &[],
                    _ => find(u32_at(tree, place)?)?.get(..length)?,
                };
                let resource = Resource {
                    code_page: u32_at(tree, place + 8)?,
                    data: data.into(),
                };
                let names = resources.entry(kind.clone()).or_default();
                let languages = names.entry(name.clone()).or_default();
                languages.insert(language, resource);
            }
        }
    }
    Some(resources)
}

fn table(tree: &[u8], at: u32, left: &mut usize) -> Option<Vec<(Id, u32)>> {
    let at = at as usize;
    let count = usize::from(u16_at(tree, at + 12)?) + usize::from(u16_at(tree, at + 14)?);
    *left = left.checked_sub(count)?;
    let entry = |i| {
        let at = at + 16 + i * 8;
        let id = u32_at(tree, at)?;
        let id = match id.checked_sub(HIGH) {
            None => Id::Number(id),
            Some(place) => {
                let place = place as usize;
                let length = usize::from(u16_at(tree, place)?);
                let text = tree.get(place + 2..)?.get(..length * 2)?;
                let units = text.as_chunks().0.iter();
                Id::Name(units.map(|unit| u16::from_le_bytes(*unit)).collect())
            }
        };
        Some((id, u32_at(tree, at + 4)?))
    };
    (0..count).map(entry).collect()
}

/// Makes the section, for this address. `None` if it would be too large.
pub fn write(resources: &Resources, address: u32) -> Option<Vec<u8>> {
    let names = || resources.values().flat_map(|names| names.values());
    let tables = 1 + resources.len() + names().count();
    let entries = resources.len()
        + resources.values().map(BTreeMap::len).sum::<usize>()
        + names().map(BTreeMap::len).sum::<usize>();
    let mut writer = Writer {
        bytes: vec![0; tables * 16 + entries * 8],
        next_table: 0,
        address,
    };
    writer.table(resources, |writer, names| {
        writer.table(names, |writer, languages| {
            writer.table(languages, Writer::resource)
        })
    })?;
    Some(writer.bytes)
}

struct Writer {
    /// All tables, with names and data after them.
    bytes: Vec<u8>,
    next_table: usize,
    address: u32,
}

impl Writer {
    /// Returns where the table is, marked as a table.
    fn table<T>(
        &mut self,
        entries: &Table<T>,
        mut write: impl FnMut(&mut Self, &T) -> Option<u32>,
    ) -> Option<u32> {
        let start = self.next_table;
        self.next_table += 16 + entries.len() * 8;
        let named = entries.keys().filter(|id| matches!(id, Id::Name(_)));
        let named = named.count();
        for (at, count) in [(12, named), (14, entries.len() - named)] {
            let count = u16::try_from(count).ok()?.to_le_bytes();
            put(&mut self.bytes, start + at, &count);
        }
        for (i, (id, entry)) in entries.iter().enumerate() {
            let id = match id {
                Id::Number(number) => *number,
                Id::Name(name) => {
                    let at = self.end()?;
                    let length = u16::try_from(name.len()).ok()?;
                    let units = std::iter::once(&length).chain(name);
                    self.bytes.extend(units.flat_map(|unit| unit.to_le_bytes()));
                    at | HIGH
                }
            };
            let place = write(self, entry)?;
            let entry = [id, place].map(u32::to_le_bytes).concat();
            put(&mut self.bytes, start + 16 + i * 8, &entry);
        }
        Some(start as u32 | HIGH)
    }

    fn resource(&mut self, resource: &Resource) -> Option<u32> {
        let place = self.end()?;
        let data = self.address.checked_add(place)?.checked_add(16)?;
        let length = u32::try_from(resource.data.len()).ok()?;
        let entry = [data, length, resource.code_page, 0];
        self.bytes
            .extend(entry.map(u32::to_le_bytes).as_flattened());
        self.bytes.extend(&resource.data);
        Some(place)
    }

    /// Where the next part starts.
    fn end(&mut self) -> Option<u32> {
        self.bytes.resize(self.bytes.len().next_multiple_of(8), 0);
        u32::try_from(self.bytes.len())
            .ok()
            .filter(|end| *end < HIGH)
    }
}

fn set(resources: &mut Resources, kind: u32, name: u32, data: Vec<u8>) {
    let code_page = 0;
    let resource = Resource { code_page, data };
    let languages = Table::from([(Id::Number(ENGLISH), resource)]);
    let names = resources.entry(Id::Number(kind)).or_default();
    names.insert(Id::Number(name), languages);
}

/// Replaces all icons.
pub fn set_icons(resources: &mut Resources, icons: &[Icon]) -> Result<(), Mistake> {
    resources.remove(&Id::Number(ICON));
    resources.remove(&Id::Number(ICON_GROUP));
    let icons = icons.iter().filter(|icon| icon.size <= 256);
    let mut group = Vec::new();
    let mut count = 0u16;
    for icon in icons {
        let data = match icon.size {
            256 => icon.png()?,
            _ => icon.bitmap(),
        };
        count += 1;
        // 256 is written as 0. Then come no palette, 1 plane and 32 bits.
        let size = icon.size as u8;
        group.extend([size, size, 0, 0, 1, 0, 32, 0]);
        group.extend((data.len() as u32).to_le_bytes());
        group.extend(count.to_le_bytes());
        set(resources, ICON, count.into(), data);
    }
    let header = [0, 1, count].map(u16::to_le_bytes).concat();
    set(resources, ICON_GROUP, 1, [header, group].concat());
    Ok(())
}

/// Replaces what the file's properties show in Windows.
/// <https://learn.microsoft.com/windows/win32/menurc/versioninfo-resource>
pub fn set_version(resources: &mut Resources, look: &Look) {
    let mut parts = look.version.split('.').map(|part| {
        // Windows has less room than we do.
        part.parse().unwrap_or(u16::MAX)
    });
    let [major, minor, patch] = [(); 3].map(|()| u32::from(parts.next().unwrap_or(0)));
    let version = [major << 16 | minor, patch << 16];
    let fixed = [
        0xFEEF_04BD,
        0x1_0000,
        version[0],
        version[1],
        version[0],
        version[1],
        // No flags, for Windows, a program.
        0x3F,
        0,
        0x4_0004,
        1,
        0,
        0,
        0,
    ];
    let text = |name, value: &str| {
        let value = utf_16(value);
        let units = value.len() / 2;
        block(name, 1, units, &value, &[])
    };
    let file = format!("{}.exe", &**look.file);
    let texts = [
        text("CompanyName", look.author),
        text("FileDescription", look.title),
        text("FileVersion", look.version),
        text("InternalName", look.file),
        text("OriginalFilename", &file),
        text("ProductName", look.title),
        text("ProductVersion", look.version),
    ];
    let language = format!("{ENGLISH:04X}{UTF_16:04X}");
    let texts = block(&language, 1, 0, &[], &texts);
    let translation = (ENGLISH | UTF_16 << 16).to_le_bytes();
    let parts = [
        block("StringFileInfo", 1, 0, &[], &[texts]),
        block(
            "VarFileInfo",
            1,
            0,
            &[],
            &[block("Translation", 0, 4, &translation, &[])],
        ),
    ];
    let fixed = fixed.map(u32::to_le_bytes).concat();
    let info = block("VS_VERSION_INFO", 0, fixed.len(), &fixed, &parts);
    resources.remove(&Id::Number(VERSION));
    set(resources, VERSION, 1, info);
}

/// With a zero at the end.
fn utf_16(text: &str) -> Vec<u8> {
    let units = text.encode_utf16().chain([0]);
    units.flat_map(u16::to_le_bytes).collect()
}

/// A part of the version. `is_text` is 1 or 0, and `length` counts bytes, or units
/// of text. The texts are short enough for 16 bits: 100 characters at most.
fn block(name: &str, is_text: u16, length: usize, value: &[u8], parts: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = [0, length as u16, is_text].map(u16::to_le_bytes).concat();
    bytes.extend(utf_16(name));
    for part in std::iter::once(value).chain(parts.iter().map(Vec::as_slice)) {
        bytes.resize(bytes.len().next_multiple_of(4), 0);
        bytes.extend(part);
    }
    let size = bytes.len() as u16;
    put(&mut bytes, 0, &size.to_le_bytes());
    bytes
}
