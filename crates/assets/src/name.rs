// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt;

use crate::Error;

const MAX_BYTES: usize = 200;

/// Where an asset is, such as `textures/brick.png`: the path from the project
/// folder, written with `/` on every system. It can't lead out of the folder,
/// and every system can have a file with this name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Name(String);

impl Name {
    pub fn new(text: &str) -> Result<Self, Error> {
        if text.len() <= MAX_BYTES && text.split('/').all(is_portable_name) {
            return Ok(Self(text.into()));
        }
        let message = "is not a name for an asset: it must be like \"textures/brick.png\", \
            without special characters, with at most 64 characters \
            in each part and 200 bytes in all";
        Err(Error::Other(message.into()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The part after the last dot.
    pub fn ending(&self) -> &str {
        let file = self.0.rsplit('/').next().unwrap_or_default();
        file.rsplit_once('.').map_or("", |(_, ending)| ending)
    }
}

impl fmt::Display for Name {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Whether Windows, Linux and macOS all take this as the name of one file or
/// folder. It has at most 64 characters. The parent folder `..` is not one.
pub fn is_portable_name(name: &str) -> bool {
    let special = |c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c);
    (1..=64).contains(&name.chars().count())
        && !name.starts_with(['.', '-', ' '])
        && !name.ends_with(['.', ' '])
        && !name.contains(special)
        && !is_windows_device(name)
}

/// Windows takes these for devices, whatever ending they have.
fn is_windows_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let stem = stem.to_ascii_uppercase();
    let port = stem
        .strip_prefix("COM")
        .or_else(|| stem.strip_prefix("LPT"));
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || port
            .is_some_and(|n| n.chars().count() == 1 && n.contains(|c| "0123456789¹²³".contains(c)))
}
