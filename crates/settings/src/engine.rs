// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use project::PlayerSettings;
use texts::{ORIGINAL, ORIGINAL_NAME};

use crate::Value;
use crate::known::{Home, Kind, Known};

/// The names of the engine's own settings.
pub mod name {
    pub const MOUSE_SENSITIVITY: &str = "mouse-sensitivity";
    pub const INVERT_MOUSE: &str = "invert-mouse";
    pub const CONTROLLER_SENSITIVITY: &str = "controller-sensitivity";
    pub const INVERT_CONTROLLER: &str = "invert-controller";
    /// Everything that is heard.
    pub const VOLUME: &str = "volume";
    pub const VOLUME_EFFECTS: &str = "volume-effects";
    pub const VOLUME_MUSIC: &str = "volume-music";
    pub const VOLUME_INTERFACE: &str = "volume-interface";
    pub const USE_HINT: &str = "use-hint";
    pub const TEXT_SIZE: &str = "text-size";
    pub const FIELD_OF_VIEW: &str = "field-of-view";
    pub const LANGUAGE: &str = "language";
    /// What others should call the player. Empty for one that the server chooses.
    pub const PLAYER_NAME: &str = "player-name";
    pub const FULL_SCREEN: &str = "full-screen";
    pub const RENDERER: &str = "renderer";
}

/// The renderer that stands for the first one that works.
pub const AUTOMATIC: &str = "automatic";
/// What people read for it.
pub const AUTOMATIC_NAME: &str = "Automatic";

/// [`PlayerSettings`] has the same limits, and a test compares them.
pub fn settings() -> Vec<Known> {
    use Home::{Machine, Player};
    use name::*;
    let usual = PlayerSettings::default();
    let number = |min, max, step| Kind::Number { min, max, step };
    let volume = |name, usual, key| {
        let kind = number(0.0, 1.0, 0.05);
        Known::new(name, kind, Value::Number(usual), Player, &["volume", key])
    };
    let player = |name, kind, usual, key| Known::new(name, kind, usual, Player, &[key]);
    vec![
        player(
            MOUSE_SENSITIVITY,
            number(0.1, 20.0, 0.1),
            Value::Number(usual.mouse_sensitivity),
            "mouse_sensitivity",
        ),
        player(
            INVERT_MOUSE,
            Kind::Switch,
            Value::Switch(usual.invert_mouse),
            "invert_mouse",
        ),
        player(
            CONTROLLER_SENSITIVITY,
            number(0.1, 10.0, 0.1),
            Value::Number(usual.controller_sensitivity),
            "controller_sensitivity",
        ),
        player(
            INVERT_CONTROLLER,
            Kind::Switch,
            Value::Switch(usual.invert_controller),
            "invert_controller",
        ),
        volume(VOLUME, usual.volume.all, "all"),
        volume(VOLUME_EFFECTS, usual.volume.effects, "effects"),
        volume(VOLUME_MUSIC, usual.volume.music, "music"),
        volume(VOLUME_INTERFACE, usual.volume.interface, "interface"),
        player(
            USE_HINT,
            Kind::Switch,
            Value::Switch(usual.use_hint),
            "use_hint",
        ),
        player(
            TEXT_SIZE,
            number(0.75, 2.0, 0.05),
            Value::Number(usual.text_size),
            "text_size",
        ),
        player(
            FIELD_OF_VIEW,
            number(50.0, 90.0, 1.0),
            Value::Number(usual.field_of_view),
            "field_of_view",
        ),
        player(
            LANGUAGE,
            Kind::Choice(vec![(ORIGINAL.into(), ORIGINAL_NAME.into())]),
            Value::Text(ORIGINAL.into()),
            "language",
        ),
        player(
            PLAYER_NAME,
            Kind::Text,
            Value::Text(usual.player_name.to_string()),
            "player_name",
        ),
        Known::new(
            FULL_SCREEN,
            Kind::Switch,
            Value::Switch(false),
            Machine,
            &["full_screen"],
        ),
        Known::new(
            RENDERER,
            Kind::Choice(vec![(AUTOMATIC.into(), AUTOMATIC_NAME.into())]),
            Value::Text(AUTOMATIC.into()),
            Machine,
            &["renderer"],
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::edit;
    use project::MachineSettings;

    /// Otherwise a menu could store what stops the program at its next start.
    #[test]
    fn the_files_take_what_the_settings_allow_and_no_more() {
        let reads = |known: &Known, value: Value| {
            let file = edit("", &known.path, Some(&value)).unwrap();
            match known.home {
                Home::Player => project::parse::<PlayerSettings>(file.as_bytes()).is_ok(),
                Home::Machine => project::parse::<MachineSettings>(file.as_bytes()).is_ok(),
                Home::Game => unreachable!(),
            }
        };
        for known in settings() {
            assert!(known.kind.allows(&known.usual), "{}", known.name);
            assert!(reads(&known, known.usual.clone()), "{}", known.name);
            match known.kind {
                Kind::Number { min, max, .. } => {
                    for (n, is_allowed) in [
                        (min, true),
                        (max, true),
                        (min - 0.01, false),
                        (max + 0.01, false),
                    ] {
                        assert_eq!(
                            reads(&known, Value::Number(n)),
                            is_allowed,
                            "{}",
                            known.name
                        );
                    }
                }
                _ => assert!(!reads(&known, Value::Number(1.0)), "{}", known.name),
            }
        }
    }
}
