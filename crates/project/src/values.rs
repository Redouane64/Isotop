// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Values that are checked while a file is read, so that the parser knows the
//! line of a wrong one.

use std::fmt;
use std::marker::PhantomData;
use std::ops::{Deref, RangeInclusive};
use std::path::Path;

use assets::{Name, is_portable_name};
use serde::de::{Deserialize, Deserializer, Error, Unexpected, Visitor};

/// What a text must look like.
pub trait Rule {
    const EXPECTED: &str;
    fn allows(text: &str) -> bool;
}

/// Text that follows a rule.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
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

/// Whether nobody can see anything of this character. Some letters need such characters
/// between them, but a name of nothing else looks as if there were none.
fn is_invisible(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c,
            // Those that Unicode calls "default ignorable".
            '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}' | '\u{1160}' | '\u{17b4}' | '\u{17b5}'
            | '\u{180b}'..='\u{180f}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}' | '\u{3164}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}'
            | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}'
            // Braille without any dots.
            | '\u{2800}')
}

#[derive(Clone, Debug, PartialEq)]
pub struct LineRule;
/// A name for people to read.
pub type Line = Checked<LineRule>;

impl Rule for LineRule {
    const EXPECTED: &str =
        "one line of 1 to 100 characters without spaces around it, and not only invisible ones";

    fn allows(text: &str) -> bool {
        (1..=100).contains(&text.chars().count())
            && text.trim() == text
            && !text.chars().any(char::is_control)
            && !text.chars().all(is_invisible)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShortTextRule;
/// What a player types into a setting. It can be empty, and a space can be where the
/// next word follows. Other invisible characters need one that people can see.
pub type ShortText = Checked<ShortTextRule>;

impl ShortText {
    pub const MAX_CHARS: usize = 100;
}

impl Rule for ShortTextRule {
    const EXPECTED: &str = "one line of up to 100 characters, and not only invisible ones";

    fn allows(text: &str) -> bool {
        let is_seen = || !text.chars().all(is_invisible);
        text.chars().count() <= ShortText::MAX_CHARS
            && !text.chars().any(char::is_control)
            && (text.chars().all(char::is_whitespace) || is_seen())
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

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FolderNameRule;
pub type FolderName = Checked<FolderNameRule>;

impl Rule for FolderNameRule {
    const EXPECTED: &str = "a name of up to 64 characters that works as a folder on every system: \
        no slashes or other special characters, and no . or - at the start";

    fn allows(text: &str) -> bool {
        is_portable_name(text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ShortNameRule;
/// What a game calls one of its menus, actions, settings or saved games.
pub type ShortName = Checked<ShortNameRule>;

impl Rule for ShortNameRule {
    const EXPECTED: &str =
        "a name of up to 32 small letters, digits, - and _, that starts with a letter or digit";

    fn allows(text: &str) -> bool {
        // Windows can't have a file called `aux`, for example.
        is_portable_name(text)
            && text.len() <= 32
            && !text.starts_with(['-', '_'])
            && text
                .bytes()
                .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'))
    }
}

/// Bytes in the path of a map. Servers send it to players, in little space.
pub const MAX_MAP_PATH: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct MapPathRule;
pub type MapPath = Checked<MapPathRule>;

impl Rule for MapPathRule {
    const EXPECTED: &str =
        "a file in the maps folder, such as \"maps/start.map\", of at most 64 bytes";

    fn allows(text: &str) -> bool {
        text.len() <= MAX_MAP_PATH && text.starts_with("maps/") && Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilePathRule;
/// A text of a project besides its maps and groups, where the game looks for it.
pub type FilePath = Checked<FilePathRule>;

impl Rule for FilePathRule {
    const EXPECTED: &str = "isotope.toml, settings.toml, a file such as \"menus/main.toml\" in \
        the folder menus, controls, texts, materials or surfaces, or a file in the folder \
        scripts, item-scripts or view-scripts";

    fn allows(text: &str) -> bool {
        let is_known = match text.split_once('/') {
            None => ["isotope.toml", "settings.toml"].contains(&text),
            Some((_, name)) if name.contains('/') => false,
            Some(("scripts" | "item-scripts" | "view-scripts", _)) => true,
            Some(("menus" | "controls" | "texts" | "materials" | "surfaces", name)) => {
                name.ends_with(".toml")
            }
            Some(_) => false,
        };
        is_known && Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupPathRule;
pub type GroupPath = Checked<GroupPathRule>;

impl Rule for GroupPathRule {
    const EXPECTED: &str = "a file in the groups folder, such as \"groups/table.group\"";

    fn allows(text: &str) -> bool {
        let inside = text.strip_prefix("groups/");
        inside.is_some_and(|name| name.ends_with(".group")) && Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModelPathRule;
pub type ModelPath = Checked<ModelPathRule>;

impl Rule for ModelPathRule {
    const EXPECTED: &str = "a file in the models folder, such as \"models/chair.glb\"";

    fn allows(text: &str) -> bool {
        text.starts_with("models/") && Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PicturePathRule;
pub type PicturePath = Checked<PicturePathRule>;

impl Rule for PicturePathRule {
    const EXPECTED: &str = "a PNG file of the project, such as \"icon.png\"";

    fn allows(text: &str) -> bool {
        text.ends_with(".png") && Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewFilePathRule;
pub type NewFilePath = Checked<NewFilePathRule>;

impl Rule for NewFilePathRule {
    const EXPECTED: &str = "a path such as \"my-game/picture.png\" that works on every system, \
        without .. or special characters";

    fn allows(text: &str) -> bool {
        Name::new(text).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProgramPathRule;
/// Where a program is on this computer.
pub type ProgramPath = Checked<ProgramPathRule>;

impl Rule for ProgramPathRule {
    /// Any other path would depend on the current folder, which can be a stranger's.
    const EXPECTED: &str = "a full path, which starts at the root or at a drive";

    fn allows(text: &str) -> bool {
        text.len() <= 1000 && Path::new(text).is_absolute() && !text.chars().any(char::is_control)
    }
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

/// A number with or without decimals.
pub fn number_within<'de, D: Deserializer<'de>>(
    deserializer: D,
    range: RangeInclusive<f64>,
) -> Result<f64, D::Error> {
    struct Within(RangeInclusive<f64>);
    impl Visitor<'_> for Within {
        type Value = f64;

        fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
            write!(f, "a number from {} to {}", self.0.start(), self.0.end())
        }

        fn visit_i64<E: Error>(self, n: i64) -> Result<f64, E> {
            self.visit_f64(n as f64)
        }

        fn visit_f64<E: Error>(self, n: f64) -> Result<f64, E> {
            match self.0.contains(&n) {
                true => Ok(n),
                false => Err(E::invalid_value(Unexpected::Float(n), &self)),
            }
        }
    }
    deserializer.deserialize_f64(Within(range))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_have_something_to_see() {
        for name in [
            "\u{200b}",
            "\u{3164}\u{3164}",
            "\u{200d} \u{feff}",
            "\u{2800}",
        ] {
            assert!(Line::new(name).is_none(), "{name:?}");
            assert!(ShortText::new(name).is_none(), "{name:?}");
        }
        // An emoji of several, and Persian, need them.
        for name in ["\u{1f468}\u{200d}\u{1f469}", "می\u{200c}خواهم", "漢"] {
            assert!(Line::new(name).is_some() && ShortText::new(name).is_some());
        }
        // The first word may follow.
        assert!(ShortText::new("").is_some() && ShortText::new(" ").is_some());
    }
}
