// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Values that are checked while a file is read, so that the parser knows the
//! line of a wrong one.

use std::fmt;
use std::marker::PhantomData;
use std::ops::Deref;

use serde::de::{Deserialize, Deserializer, Error, Unexpected, Visitor};

/// What a text must look like.
pub trait Rule {
    const EXPECTED: &str;
    fn allows(text: &str) -> bool;
}

/// Text that follows a rule.
#[derive(Clone, Debug, PartialEq)]
pub struct Checked<R>(String, PhantomData<R>);

impl<R: Rule> Checked<R> {
    pub const EXPECTED: &str = R::EXPECTED;

    /// `None` if the text breaks the rule.
    pub fn new(text: &str) -> Option<Self> {
        R::allows(text).then(|| Self(text.into(), PhantomData))
    }
}

impl<R> Deref for Checked<R> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<'de, R: Rule> Deserialize<'de> for Checked<R> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text<R>(PhantomData<R>);
        impl<R: Rule> Visitor<'_> for Text<R> {
            type Value = Checked<R>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(R::EXPECTED)
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<Checked<R>, E> {
                Checked::new(text).ok_or_else(|| E::invalid_value(Unexpected::Str(text), &self))
            }
        }
        deserializer.deserialize_str(Text(PhantomData))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRule;
/// A name for people to read.
pub type Line = Checked<LineRule>;

impl Rule for LineRule {
    const EXPECTED: &str = "one line of 1 to 100 characters without spaces around it";

    fn allows(text: &str) -> bool {
        (1..=100).contains(&text.chars().count())
            && text.trim() == text
            && !text.chars().any(char::is_control)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct VersionRule;
pub type Version = Checked<VersionRule>;

impl Rule for VersionRule {
    const EXPECTED: &str = "three numbers such as \"1.0.0\"";

    fn allows(text: &str) -> bool {
        let number = |part: &str| {
            part.bytes().all(|b| b.is_ascii_digit())
                && (part == "0" || !part.starts_with('0'))
                && part.parse::<u32>().is_ok()
        };
        text.split('.').count() == 3 && text.split('.').all(number)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FolderNameRule;
pub type FolderName = Checked<FolderNameRule>;

impl Rule for FolderNameRule {
    const EXPECTED: &str = "a name of up to 64 characters that works as a folder on every system: \
        no slashes or other special characters, and no . or - at the start";

    fn allows(text: &str) -> bool {
        is_portable_name(text)
    }
}

/// Bytes in the path of a map. Servers send it to players, in little space.
pub const MAX_MAP_PATH: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct MapPathRule;
pub type MapPath = Checked<MapPathRule>;

impl Rule for MapPathRule {
    const EXPECTED: &str =
        "a file in the maps folder, such as \"maps/start.map\", of at most 64 bytes";

    fn allows(text: &str) -> bool {
        text.len() <= MAX_MAP_PATH
            && text.starts_with("maps/")
            && text.split('/').all(is_portable_name)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewFilePathRule;
pub type NewFilePath = Checked<NewFilePathRule>;

impl Rule for NewFilePathRule {
    const EXPECTED: &str = "a path such as \"my-game/picture.png\" that works on every system, \
        without .. or special characters";

    fn allows(text: &str) -> bool {
        text.len() <= 200 && text.split('/').all(is_portable_name)
    }
}

/// Whether Windows, Linux and macOS all take this as the name of one file or
/// folder. The parent folder `..` is not one.
fn is_portable_name(name: &str) -> bool {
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

/// A whole number within limits.
#[derive(Clone, Copy, Debug)]
pub struct Number<const MIN: u32, const MAX: u32>(pub u32);

impl<'de, const MIN: u32, const MAX: u32> Deserialize<'de> for Number<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Whole<const MIN: u32, const MAX: u32>;
        impl<const MIN: u32, const MAX: u32> Visitor<'_> for Whole<MIN, MAX> {
            type Value = Number<MIN, MAX>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                match MIN == MAX {
                    true => write!(f, "{MIN}"),
                    false => write!(f, "a whole number from {MIN} to {MAX}"),
                }
            }

            fn visit_i64<E: Error>(self, n: i64) -> Result<Self::Value, E> {
                match u32::try_from(n) {
                    Ok(small) if (MIN..=MAX).contains(&small) => Ok(Number(small)),
                    _ => Err(E::invalid_value(Unexpected::Signed(n), &self)),
                }
            }
        }
        deserializer.deserialize_i64(Whole)
    }
}
