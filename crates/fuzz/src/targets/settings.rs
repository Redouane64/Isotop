// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The settings of a project, which can come from a stranger, and those of a
//! person and a computer, which use the same reader.

use crate::{Shape, Target};
use project::{
    Budget, Error, HARD_LIMIT, MachineSettings, PlayerSettings, ProjectSettings, SettingsFile,
    parse,
};
use std::time::Duration;

const PROJECT: &str = r#"# The settings of this project.
format = 1
name = "My game"
version = "0.1.0"
author = "Ada \"A\" Lovelace"
license = 'MIT'
start_map = "maps/town/start.map"
modules = [ "doors" , "lifts" ]
cameras = [ "first_person" , "follow" ]
texture_size = 1_024

[models.small_prop]
triangles = 2000
texture_size = 256
bones = 0
[models.character]
triangles = 50_000
[models.held_weapon]
bones = 128
[models]
large_object = { triangles = 1 , texture_size = 2048 }
[model_types]
"models/guard.glb" = "character"
"models/town/car.glb" = "large_object"
"#;

/// So short that every value is damaged often. The `_` in a number lets the
/// words below take its place, and not only other numbers.
const SMALL: &str = r#"format = 1
name = "a"
version = "1.0.0"
author = "b"
license = "c"
start_map = "maps/a"
[models.character]
triangles = 5_000
texture_size = 1_024
bones = 6_4
[model_types]
"models/a" = "small_prop"
"#;

pub const SETTINGS: Target = Target {
    name: "settings",
    readers: &["project::settings::parse"],
    shape: Shape::Text(&[
        "=",
        "[",
        "]",
        "{",
        "}",
        ",",
        ".",
        "[models]",
        "[models.character]",
        "[models.tree]",
        "[model_types]",
        "\"models/../a\"",
        "\"held_weapon\"",
        "[a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a]",
        "a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.",
        "[[[[[[[[[[[[[[[[",
        "{a={a={a={a={a={a=",
        "start_map",
        "cameras",
        "triangles",
        "mouse_sensitivity",
        "renderer",
        "\"maps/../../secret\"",
        "\"maps/C:start.map\"",
        "\"maps\\\\start.map\"",
        "\"maps/con.map\"",
        "\"/maps/start.map\"",
        "\"\\u001B\\n\\u0000\"",
        "\"é\"",
        "\"\"\"",
        "'''",
        "true",
        "50_001",
        "2_049",
        "1_29",
        "9_999_999",
        "4294967297",
        "9223372036854775808",
        "#",
    ]),
    seeds: || {
        vec![
            PROJECT.into(),
            SMALL.into(),
            "mouse_sensitivity = 5\n".into(),
            "renderer = \"soft\"\n".into(),
        ]
    },
    // The largest file that is read, and some that are not.
    max_len: (64 << 10) + 100,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn run(input: &[u8]) -> bool {
    let project = read::<ProjectSettings>(input);
    if let Some(settings) = &project {
        check_project(settings);
    }
    let player = read::<PlayerSettings>(input);
    if let Some(settings) = &player {
        assert!((0.1..=20.0).contains(&settings.mouse_sensitivity));
    }
    let machine = read::<MachineSettings>(input);
    if let Some(renderer) = machine.as_ref().and_then(|m| m.renderer.as_ref()) {
        check_line(renderer);
    }
    project.is_some() || player.is_some() || machine.is_some()
}

fn read<S: SettingsFile>(input: &[u8]) -> Option<S> {
    let Error {
        file,
        line,
        message,
        fix,
    } = match parse(input) {
        Ok(settings) => return Some(settings),
        Err(error) => error,
    };
    assert_eq!(file, S::FILE);
    let lines = input.split(|b| *b == b'\n').count();
    assert!(line.is_none_or(|line| (1..=lines).contains(&line)));
    assert!(!message.is_empty() && message.chars().count() <= 700);
    let fix = fix.unwrap_or_default();
    assert!(fix.chars().count() <= 700);
    assert!(!message.contains(char::is_control) && !fix.contains(char::is_control));
    None
}

fn check_line(text: &str) {
    assert!((1..=100).contains(&text.chars().count()) && !text.contains(char::is_control));
}

fn check_project(settings: &ProjectSettings) {
    for text in [&settings.name, &settings.author, &settings.license] {
        check_line(text);
    }
    let modules = settings.modules.iter();
    modules.for_each(|module| check_line(module.get_ref()));
    assert_eq!(settings.version.split('.').count(), 3);

    let map = settings.start_map.get_ref().strip_prefix("maps/").unwrap();
    assert!(!map.contains(['\\', ':']) && !map.contains(char::is_control));
    for name in map.split('/') {
        assert!(!name.is_empty() && !name.starts_with('.') && !name.ends_with(['.', ' ']));
    }

    assert!((1..=HARD_LIMIT.texture_size).contains(&settings.texture_size()));

    let models = settings.models;
    for budget in [
        models.small_prop,
        models.character,
        models.held_weapon,
        models.large_object,
    ] {
        let Budget {
            triangles,
            texture_size,
            bones,
        } = budget;
        assert!((1..=HARD_LIMIT.triangles).contains(&triangles));
        assert!((1..=HARD_LIMIT.texture_size).contains(&texture_size));
        assert!(bones <= HARD_LIMIT.bones);
    }
}
