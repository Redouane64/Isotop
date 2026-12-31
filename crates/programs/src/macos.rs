// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Programs for macOS: the format Mach-O, in a folder `.app`. The program has a
//! signature, without which it would not start on Apple's processors. So it stays
//! as it is, and the content is in a file beside it.

use crate::bytes::{has, u32_at, u64_at};
use crate::icon::Icon;
use crate::{File, Look, Processor, marker};
use assets::Mistake;

const SEGMENT: u32 = 0x19;

pub fn check(file: &[u8], processor: Processor) -> Result<(), Mistake> {
    match is_whole(file, processor) {
        Some(true) => Ok(()),
        _ => Err("is a damaged program for macOS, or one for several processors".into()),
    }
}

fn is_whole(file: &[u8], processor: Processor) -> Option<bool> {
    let machine = match processor {
        Processor::X86_64 => 0x0100_0007,
        Processor::Aarch64 => 0x0100_000C,
    };
    let is_program =
        u32_at(file, 0)? == 0xFEED_FACF && u32_at(file, 4)? == machine && u32_at(file, 12)? == 2;
    let mut at = 32;
    for _ in 0..u32_at(file, 16)? {
        let (kind, size) = (u32_at(file, at)?, u32_at(file, at + 4)?);
        if kind == SEGMENT && !has(file, u64_at(file, at + 40)?, u64_at(file, at + 48)?) {
            return Some(false);
        }
        // Each has at least these two numbers, which also ends the loop.
        at = at.checked_add(usize::try_from(size).ok().filter(|size| *size >= 8)?)?;
    }
    Some(is_program)
}

pub fn bundle(
    program: &[u8],
    content: &[u8],
    look: &Look,
    icons: &[Icon],
) -> Result<Vec<File>, Mistake> {
    let name = &**look.file;
    let file = |path: String, bytes| File {
        path: format!("{name}.app/Contents/{path}"),
        bytes,
        executable: false,
    };
    let mut attached = Vec::with_capacity(content.len() + 64);
    marker::append(&mut attached, content);
    let mut files = vec![
        file("Info.plist".into(), info(look).into_bytes()),
        File {
            executable: true,
            ..file(format!("MacOS/{name}"), program.to_vec())
        },
        file("Resources/content".into(), attached),
    ];
    if !icons.is_empty() {
        files.push(file("Resources/icon.icns".into(), icns(icons)?));
    }
    Ok(files)
}

fn info(look: &Look) -> String {
    let icon = match look.icon {
        Some(_) => "\t<key>CFBundleIconFile</key>\n\t<string>icon.icns</string>\n",
        None => "",
    };
    let file = escaped(look.file);
    let title = escaped(look.title);
    let version = &**look.version;
    let identifier = format!("{}.{}", identifier(look.author), identifier(look.file));
    // Without the last key, the picture would be blurred on most screens.
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleExecutable</key>
	<string>{file}</string>
	<key>CFBundleIdentifier</key>
	<string>{identifier}</string>
	<key>CFBundleName</key>
	<string>{title}</string>
	<key>CFBundleDisplayName</key>
	<string>{title}</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
{icon}	<key>LSApplicationCategoryType</key>
	<string>public.app-category.games</string>
	<key>NSHighResolutionCapable</key>
	<true/>
</dict>
</plist>
"#
    )
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Only letters and digits of English and `-` are allowed. Others become numbers,
/// so that two names never become the same because of them.
fn identifier(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            _ if c.is_ascii_alphanumeric() => c.into(),
            _ if c.is_ascii() => "-".into(),
            _ => format!("u{:x}", u32::from(c)),
        })
        .collect()
}

fn icns(icons: &[Icon]) -> Result<Vec<u8>, Mistake> {
    let mut parts = Vec::new();
    for icon in icons {
        // The smallest has no name for a PNG that every macOS reads.
        let name = match icon.size {
            32 => b"ic11",
            64 => b"ic12",
            128 => b"ic07",
            256 => b"ic08",
            512 => b"ic09",
            1024 => b"ic10",
            _ => continue,
        };
        let png = icon.png()?;
        parts.extend(name);
        parts.extend((png.len() as u32 + 8).to_be_bytes());
        parts.extend(png);
    }
    let size = (parts.len() as u32 + 8).to_be_bytes();
    Ok([b"icns", &size[..], &parts].concat())
}
