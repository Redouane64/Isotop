// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Puts the content of a game into a ready-made program for Windows, Linux or
//! macOS, on any of them and without a compiler. The running program finds it again.
//!
//! What the content holds is not known here, and whoever reads it has to check it.
//!
//! ```
//! use programs::{Kind, Marker};
//!
//! static PROGRAM: Marker = Marker::new(Kind::Game, env!("CARGO_PKG_VERSION"));
//!
//! assert!(PROGRAM.attached().unwrap().is_none());
//! ```

mod bytes;
mod icon;
mod linux;
mod macos;
mod marker;
mod resources;
mod windows;

pub use marker::{Attached, Kind, Marker, Processor, Program, System};

use assets::{Mistake, Texture};
use project::{FolderName, Line, Version};

/// 2 GiB. Windows starts no program above 4 GiB.
pub const MAX_CONTENT_BYTES: usize = 2 << 30;
/// Far more than a program without content has.
pub const MAX_PROGRAM_BYTES: usize = 1 << 30;

/// What the system and its file manager show of a program.
pub struct Look<'a> {
    /// The name of the program's file, without an ending such as `.exe`.
    pub file: &'a FolderName,
    pub title: &'a Line,
    pub version: &'a Version,
    pub author: &'a Line,
    /// Square, with 32, 64, 128, 256, 512 or 1024 pixels on each side.
    pub icon: Option<&'a Texture>,
}

/// A file to write.
#[derive(Debug, PartialEq)]
pub struct File {
    /// Folders have `/` after them on every system.
    pub path: String,
    pub bytes: Vec<u8>,
    /// Whether Linux and macOS must be allowed to run it.
    pub executable: bool,
}

/// The width of an icon and its pixels, for the window of a game. That is smaller than
/// the picture, which is an error here if it can't be an icon.
pub fn window_icon(picture: &Texture) -> Result<(u32, Vec<u8>), Mistake> {
    let icons = icon::sizes(picture)?;
    let icon = icons.iter().find(|icon| icon.size <= 128);
    let icon = icon.ok_or("has an icon without small sizes")?;
    Ok((icon.size, icon.rgba.to_vec()))
}

/// Says what a ready-made program is, or that the file is none.
pub fn inspect(program: &[u8]) -> Result<Program, Mistake> {
    find(program).map(|(_, program)| program)
}

/// Also returns where the marker starts.
fn find(file: &[u8]) -> Result<(usize, Program), Mistake> {
    if file.len() > MAX_PROGRAM_BYTES {
        return Err(format!("is larger than {MAX_PROGRAM_BYTES} bytes").into());
    }
    let (at, program) = marker::find(file)?;
    match program.system {
        System::Windows => windows::check(file, program.processor),
        System::Linux => linux::check(file, program.processor),
        System::MacOs => macos::check(file, program.processor),
    }?;
    Ok((at, program))
}

/// Makes a program with this content: one file, or a folder `.app` for macOS. The
/// same input gives the same bytes on every computer.
pub fn attach(program: &[u8], content: &[u8], look: &Look) -> Result<Vec<File>, Mistake> {
    let (marker, found) = find(program)?;
    if content.len() > MAX_CONTENT_BYTES {
        return Err(format!("would get more than {MAX_CONTENT_BYTES} bytes of content").into());
    }
    let icons = look.icon.map(icon::sizes).transpose()?.unwrap_or_default();
    let (path, mut bytes) = match found.system {
        System::MacOs => return macos::bundle(program, content, look, &icons),
        System::Windows => (
            format!("{}.exe", &**look.file),
            windows::dress(program, look, &icons, found.kind)?,
        ),
        System::Linux => (look.file.to_string(), program.to_vec()),
    };
    if !marker::is_same(program, &bytes, marker) {
        return Err("is a damaged program: its marker is among its headers".into());
    }
    bytes.reserve_exact(content.len() + 64);
    bytes.resize(bytes.len().next_multiple_of(16), 0);
    marker::point_to(&mut bytes, marker, content.len());
    marker::append(&mut bytes, content);
    Ok(vec![File {
        path,
        bytes,
        executable: true,
    }])
}
