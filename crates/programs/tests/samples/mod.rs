// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Small programs for each system, which do nothing but have all that `programs`
//! looks at. The fuzz targets use them too.

pub const WINDOWS: u8 = 1;
pub const LINUX: u8 = 2;
pub const MACOS: u8 = 3;

/// As `programs::Marker` makes it, for any system.
fn marker(kind: u8, system: u8) -> Vec<u8> {
    let mut bytes = [b"\x7fIsotope\0program", &[1, kind, system, 1][..], b"1.2.3"].concat();
    bytes.resize(64, 0);
    let sum = bytes.iter().fold(0xCBF2_9CE4_8422_2325u64, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3)
    });
    bytes.extend(sum.to_le_bytes());
    bytes
}

pub fn put(file: &mut [u8], at: usize, numbers: &[u32]) {
    for (i, number) in numbers.iter().enumerate() {
        file[at + i * 4..][..4].copy_from_slice(&number.to_le_bytes());
    }
}

/// `kind` is 1 for a game and 2 for a server.
pub fn program(kind: u8, system: u8) -> Vec<u8> {
    let mut file = vec![0; 1024];
    match system {
        WINDOWS => {
            file[..2].copy_from_slice(b"MZ");
            put(&mut file, 60, &[64]);
            file[64..70].copy_from_slice(b"PE\0\0\x64\x86");
            file[70] = 1;
            // The size of the next header, and that it can be run.
            put(&mut file, 84, &[240 | 0x22 << 16]);
            put(&mut file, 88, &[0x20B]);
            put(&mut file, 88 + 32, &[4096, 512]);
            put(&mut file, 88 + 56, &[8192, 512]);
            // Text on a console, and 16 directories.
            put(&mut file, 88 + 68, &[3]);
            put(&mut file, 88 + 108, &[16]);
            file[328..334].copy_from_slice(b".rdata");
            put(&mut file, 328 + 8, &[512, 4096, 512, 512]);
            put(&mut file, 328 + 36, &[0x4000_0040]);
        }
        LINUX => {
            file[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
            put(&mut file, 16, &[2 | 62 << 16, 1]);
            // One entry of 64 bytes in the list of sections, at the end.
            put(&mut file, 40, &[960]);
            put(&mut file, 56, &[64 << 16, 1]);
        }
        _ => {
            // One command, of 72 bytes: a segment that is the whole file.
            put(&mut file, 0, &[0xFEED_FACF, 0x0100_0007, 3, 2, 1, 72]);
            put(&mut file, 32, &[0x19, 72]);
            put(&mut file, 80, &[1024]);
        }
    }
    file[600..672].copy_from_slice(&marker(kind, system));
    file
}

/// For Windows, with one resource of its own in place of the empty bytes, and an
/// icon that has to go.
pub fn with_resources() -> Vec<u8> {
    let mut file = program(1, WINDOWS);
    put(&mut file, 88 + 128, &[4096 + 256, 256]);
    // Two kinds: one with the name "A", and icons. Then come their two tables,
    // the tables of languages, the name and the places of the data.
    let table = |file: &mut Vec<u8>, at: usize, entries: &[u32]| {
        let named = u32::from(entries[0] >> 31 == 1);
        let count = entries.len() as u32 / 2;
        put(file, 768 + at + 12, &[named | (count - named) << 16]);
        put(file, 768 + at + 16, entries);
    };
    const HIGH: u32 = 1 << 31;
    table(&mut file, 0, &[HIGH | 128, HIGH | 32, 3, HIGH | 56]);
    table(&mut file, 32, &[7, HIGH | 80]);
    table(&mut file, 56, &[9, HIGH | 104]);
    table(&mut file, 80, &[1033, 136]);
    table(&mut file, 104, &[1033, 152]);
    file[768 + 128..][..4].copy_from_slice(b"\x01\0A\0");
    put(&mut file, 768 + 136, &[4096 + 256 + 168, 5, 1252, 0]);
    put(&mut file, 768 + 152, &[4096 + 256 + 176, 3, 0, 0]);
    file[768 + 168..][..5].copy_from_slice(b"keep!");
    file[768 + 176..][..3].copy_from_slice(b"old");
    file
}
