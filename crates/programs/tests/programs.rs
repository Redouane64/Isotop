// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

mod samples;

use assets::Texture;
use programs::{File, Kind, Look, Marker, Processor, System, attach, inspect};
use project::{FolderName, Line, Version};
use samples::{LINUX, MACOS, WINDOWS, program, put, with_resources};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::process::Command;

/// This test is a program too, so it can carry content and start itself.
static PROGRAM: Marker = Marker::new(Kind::Game, "9.8.7");

fn icon(size: u32) -> Texture {
    let pixel = |i: u32| [(i % size) as u8, (i / size) as u8, 90, 255];
    let rgba = (0..size * size).flat_map(pixel).collect();
    Texture::new(size, size, rgba).unwrap()
}

fn export(program: &[u8], content: &[u8], icon: Option<&Texture>) -> Result<Vec<File>, String> {
    let line = |text| Line::new(text).unwrap();
    let look = Look {
        file: &FolderName::new("Böse & Co").unwrap(),
        title: &line("Böse <Eins>"),
        version: &Version::new("1.20.3").unwrap(),
        author: &line("A. Person"),
        icon,
    };
    attach(program, content, &look).map_err(|error| error.message)
}

fn u32_at(file: &[u8], at: usize) -> usize {
    u32::from_le_bytes(*file[at..].first_chunk().unwrap()) as usize
}

fn position(file: &[u8], part: &[u8]) -> Option<usize> {
    file.windows(part.len()).position(|window| window == part)
}

fn utf_16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn a_program_finds_what_was_attached_to_it() {
    let own = fs::read(std::env::current_exe().unwrap()).unwrap();
    let found = inspect(&own).unwrap();
    assert_eq!((found.kind, found.engine.as_str()), (Kind::Game, "9.8.7"));
    let system = match std::env::consts::OS {
        "windows" => System::Windows,
        "macos" => System::MacOs,
        _ => System::Linux,
    };
    assert_eq!(found.system, system);
    assert!(PROGRAM.attached().unwrap().is_none());

    let folder = std::env::temp_dir().join(format!("isotope-attach-{}", std::process::id()));
    let content: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    let files = export(&own, &content, Some(&icon(256))).unwrap();
    for file in &files {
        write(&folder, file);
    }
    let program = files.iter().find(|file| file.executable).unwrap();
    let output = folder.join("found");
    let run = Command::new(folder.join(&program.path))
        .args(["--exact", "started_by_the_other_test"])
        .env("ISOTOPE_TEST_OUTPUT", &output)
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
    assert!(fs::read(output).unwrap() == content);
    fs::remove_dir_all(folder).unwrap();
}

/// Copies the content of this program to a file, if it was asked to.
#[test]
fn started_by_the_other_test() {
    let Some(output) = std::env::var_os("ISOTOPE_TEST_OUTPUT") else {
        return;
    };
    let mut attached = PROGRAM.attached().unwrap().unwrap();
    let start = SeekFrom::Start(attached.start);
    attached.file.seek(start).unwrap();
    let mut content = Vec::new();
    let mut part = attached.file.take(attached.length);
    part.read_to_end(&mut content).unwrap();
    fs::write(output, content).unwrap();
}

fn write(folder: &Path, file: &File) {
    let path = folder.join(&file.path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(
        &mut options,
        if file.executable { 0o755 } else { 0o644 },
    );
    options.open(path).unwrap().write_all(&file.bytes).unwrap();
}

#[test]
fn tells_programs_apart() {
    for (kind, number) in [(Kind::Game, 1), (Kind::Server, 2)] {
        for (system, code) in [
            (System::Windows, WINDOWS),
            (System::Linux, LINUX),
            (System::MacOs, MACOS),
        ] {
            let found = inspect(&program(number, code)).unwrap();
            assert_eq!((found.kind, found.system), (kind, system));
            assert_eq!(found.processor, Processor::X86_64);
            assert_eq!(found.engine, "1.2.3");
        }
    }
}

#[test]
fn refuses_what_is_no_program() {
    let message = |file: &[u8]| inspect(file).unwrap_err().message;
    assert!(message(b"").contains("not a ready-made program"));
    assert!(message(&[0; 2000]).contains("not a ready-made program"));
    for system in [WINDOWS, LINUX, MACOS] {
        let whole = program(1, system);
        assert!(message(&whole[..1000]).contains("damaged"));
        assert!(message(&[whole.clone(), whole.clone()].concat()).contains("more than one"));
        let mut other = whole.clone();
        other[600 + 20] ^= 1;
        assert!(message(&other).contains("not a ready-made program"));
        let marker = whole[600..672].to_vec();
        let mut other = program(1, system % 3 + 1);
        other[600..672].copy_from_slice(&marker);
        assert!(message(&other).contains("damaged"));
    }
}

#[test]
fn the_same_input_gives_the_same_files() {
    for system in [WINDOWS, LINUX, MACOS] {
        let program = program(1, system);
        let export = || export(&program, b"content", Some(&icon(1024))).unwrap();
        assert_eq!(export(), export());
    }
}

#[test]
fn content_is_attached_only_once() {
    for system in [WINDOWS, LINUX] {
        let files = export(&program(1, system), b"content", None).unwrap();
        assert!(files[0].bytes.ends_with(b"content"));
        let error = inspect(&files[0].bytes).unwrap_err();
        assert!(error.message.contains("already"), "{error}");
    }
}

#[test]
fn linux_programs_only_become_longer() {
    let old = program(2, LINUX);
    let files = export(&old, b"content", Some(&icon(32))).unwrap();
    assert_eq!(files.len(), 1);
    assert_eq!(
        (files[0].path.as_str(), files[0].executable),
        ("Böse & Co", true)
    );
    assert_eq!(files[0].bytes[..600], old[..600]);
    assert_eq!(files[0].bytes[672..1024], old[672..]);
}

#[test]
fn windows_programs_get_an_icon_and_a_version() {
    for (kind, window) in [(1, 2), (2, 3)] {
        let old = program(kind, WINDOWS);
        let files = export(&old, b"content", Some(&icon(256))).unwrap();
        let file = &files[0].bytes;
        assert_eq!(files[0].path, "Böse & Co.exe");
        assert_eq!(u32_at(file, 88 + 68) & 0xFFFF, window);
        assert_eq!(file[70], 2, "sections");
        let (size, address) = (u32_at(file, 88 + 132), u32_at(file, 88 + 128));
        assert_eq!(address, 8192);
        assert_eq!(u32_at(file, 88 + 56), 8192 + size.next_multiple_of(4096));
        // The new section, as it is listed.
        let listed = [8, 12, 16, 20].map(|offset| u32_at(file, 368 + offset));
        assert_eq!(listed, [size, address, size.next_multiple_of(512), 1024]);
        let section = &file[1024..1024 + size];
        for text in ["Böse <Eins>", "A. Person", "1.20.3", "Böse & Co.exe"] {
            assert!(position(section, &utf_16(text)).is_some(), "{text}");
        }
        assert!(position(section, b"\x89PNG").is_some());
        assert_eq!(old[512..600], file[512..600]);
    }
}

#[test]
fn windows_programs_keep_their_other_resources() {
    let files = export(&with_resources(), b"", Some(&icon(32))).unwrap();
    let section = &files[0].bytes[1024..];
    assert!(position(section, b"keep!").is_some());
    assert!(position(section, b"old").is_none());
    let kinds = [section[12], section[14]];
    assert_eq!(
        kinds,
        [1, 3],
        "with a name, and icon, icon group and version"
    );
    let files = export(&with_resources(), b"", None).unwrap();
    assert!(position(&files[0].bytes[1024..], b"old").is_some());
}

#[test]
fn signed_or_full_windows_programs_are_refused() {
    let mut signed = program(1, WINDOWS);
    put(&mut signed, 88 + 144, &[1000, 24]);
    assert!(export(&signed, b"", None).unwrap_err().contains("signed"));
    let mut full = program(1, WINDOWS);
    full[368] = 1;
    assert!(export(&full, b"", None).unwrap_err().contains("no room"));
}

#[test]
fn macos_programs_stay_as_they_are_in_a_folder() {
    let old = program(1, MACOS);
    let files = export(&old, b"content", Some(&icon(1024))).unwrap();
    let file = |path: &str| {
        let path = format!("Böse & Co.app/Contents/{path}");
        files.iter().find(|file| file.path == path).unwrap()
    };
    let program = file("MacOS/Böse & Co");
    assert!(program.executable && program.bytes == old);
    assert!(file("Resources/content").bytes.ends_with(b"content"));
    let info = str::from_utf8(&file("Info.plist").bytes).unwrap();
    for part in [
        "<string>Böse &amp; Co</string>",
        "<string>Böse &lt;Eins&gt;</string>",
        "<string>A--Person.Buf6se---Co</string>",
        "<string>1.20.3</string>",
    ] {
        assert!(info.contains(part), "{part}\n{info}");
    }
    let icon = &file("Resources/icon.icns").bytes;
    let mut rest = &icon[8..];
    let mut names = Vec::new();
    while !rest.is_empty() {
        let length = u32::from_be_bytes(*rest[4..].first_chunk().unwrap()) as usize;
        assert!(rest[8..].starts_with(b"\x89PNG"));
        names.push(str::from_utf8(&rest[..4]).unwrap());
        rest = &rest[length..];
    }
    assert_eq!(names, ["ic10", "ic09", "ic08", "ic07", "ic12", "ic11"]);
}

#[test]
fn odd_icons_are_refused() {
    let wide = Texture::new(64, 32, vec![0; 64 * 32 * 4]).unwrap();
    for bad in [wide, icon(100), icon(16), icon(2048)] {
        let error = export(&program(1, WINDOWS), b"", Some(&bad)).unwrap_err();
        assert!(error.contains("has an icon of"), "{error}");
    }
}
