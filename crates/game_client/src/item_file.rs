// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The text file about something to hold.

use assets::Assets;
use glam::Vec3;
use project::{Error, SettingsFile, number_within};
use serde::{Deserialize, Deserializer};

/// Far more than the file needs.
const MAX_FILE_BYTES: usize = 4 * 1024;

/// Where the model is in first person, seen from the eyes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemPlace {
    /// Where its origin is: to the right, ahead and up, in metres.
    pub place: Vec3,
    /// To the left, in degrees. At 0, its front points ahead.
    pub turn: f32,
}

impl Default for ItemPlace {
    fn default() -> Self {
        Self {
            place: Vec3::new(0.28, 0.5, -0.33),
            turn: 35.0,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItemFile {
    place: Option<(Aside, Ahead, Aside)>,
    turn: Option<Turn>,
}

impl SettingsFile for ItemFile {
    const FILE: &str = "item";
}

macro_rules! number {
    ($name:ident, $range:expr) => {
        struct $name(f32);

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                number_within(deserializer, $range).map(|number| Self(number as f32))
            }
        }
    };
}

number!(Aside, -1.0..=1.0);
number!(Ahead, 0.1..=1.0);
number!(Turn, -180.0..=180.0);

impl ItemPlace {
    pub fn parse(file: &[u8]) -> Result<Self, Error> {
        let ItemFile { place, turn } = project::parse(file)?;
        let usual = Self::default();
        Ok(Self {
            place: place.map_or(usual.place, |(right, ahead, up)| {
                Vec3::new(right.0, ahead.0, up.0)
            }),
            turn: turn.map_or(usual.turn, |turn| turn.0),
        })
    }

    /// For the item with this name. What is wrong with its file is in the log.
    pub(crate) fn load(item: &str, assets: &Assets) -> Self {
        let file = format!("models/{item}.item.toml");
        let result = match assets.read(&file, MAX_FILE_BYTES) {
            Err(assets::Error::Missing) => return Self::default(),
            Err(error) => Err(error.to_string()),
            Ok(bytes) => Self::parse(&bytes).map_err(|error| error.to_string()),
        };
        result.unwrap_or_else(|error| {
            tracing::warn!(file, error, "the item is shown as without it");
            Self::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_changes_only_what_it_names() {
        let usual = ItemPlace::default();
        let parse = |file: &str| ItemPlace::parse(file.as_bytes()).unwrap();
        assert_eq!(parse(""), usual);
        assert_eq!(
            parse("turn = -20"),
            ItemPlace {
                turn: -20.0,
                ..usual
            }
        );
        let place = Vec3::new(0.0, 0.5, -1.0);
        assert_eq!(parse("place = [0, 0.5, -1]"), ItemPlace { place, ..usual });
    }

    #[test]
    fn mistakes_are_explained() {
        for (file, expected) in [
            ("place = [2, 0.5, 0]", "from -1 to 1"),
            ("place = [0, 0, 0]", "from 0.1 to 1"),
            ("place = [0, nan, 0]", "from 0.1 to 1"),
            ("place = [0, 0.5]", "3"),
            ("turn = 200", "from -180 to 180"),
            ("size = 2", "size"),
        ] {
            let error = ItemPlace::parse(file.as_bytes()).unwrap_err().to_string();
            assert!(error.contains(expected), "{file}: {error}");
        }
    }
}
