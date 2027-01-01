// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The settings and the lock file of a project, which can come from a stranger, and those of a
//! person, a computer and a window of the editor, which use the same reader.

use crate::{Shape, Target};
use packages::Lock;
use project::{
    Budget, Error, HARD_LIMIT, LastView, MachineSettings, PlayerSettings, ProjectSettings,
    SettingsFile, WindowLayout, WindowPart, parse,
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
engine = "0.1.0"
packages = { "city props" = "1.2.0" }

[models.small_prop]
triangles = 2000
texture_size = 256
bones = 0
[models.character]
triangles = 50_000
[models.held_item]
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

const LAST_VIEW: &str = r#"map = "maps/a"
x = -2.5
y = 4
z = 1_0
yaw = 3.1
pitch = -1.5
"#;

const LOCK: &str = r#"format = 1
[packages]
"a b" = { version = "1.0.0", sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef" }
b = { version = "1.0.0", sha256 = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef", from = "ssh://a@b:2/c%20#d/e" }
"#;

const WINDOW_LAYOUT: &str = r#"closed = ["a"]
window = { row = [
{ size = 0.2 , part = { column = [
{ size = 0.5 , part = { tabs = { open = "a" , panels = ["a", "b"] } } },
{ size = 1.0 , part = { tabs = { open = "c" , panels = ["c"] } } } ] } },
{ size = 0.8 , part = "map" } ] }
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
        "\"held_item\"",
        "[a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a]",
        "a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.a.",
        "[[[[[[[[[[[[[[[[",
        "{a={a={a={a={a={a=",
        "start_map",
        "cameras",
        "triangles",
        "\"map\"",
        "row",
        "tabs",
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
            "mouse_sensitivity = 5\ncontroller_sensitivity = 2\ntext_size = 2\nlanguage = \"de\"\n[volume]\nall = 0.5\n".into(),
            "renderer = \"soft\"\n".into(),
            LAST_VIEW.into(),
            LOCK.into(),
            WINDOW_LAYOUT.into(),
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
        assert!((0.1..=10.0).contains(&settings.controller_sensitivity));
    }
    let machine = read::<MachineSettings>(input);
    if let Some(renderer) = machine.as_ref().and_then(|m| m.renderer.as_ref()) {
        check_line(renderer);
    }
    if let Some(program) = machine.as_ref().and_then(|m| m.blender.as_ref()) {
        assert!(std::path::Path::new(&**program).is_absolute());
    }
    let view = read::<LastView>(input);
    if let Some(LastView {
        map,
        x,
        y,
        z,
        yaw,
        pitch,
    }) = &view
    {
        check_map(map);
        assert!([x, y, z].iter().all(|n| n.abs() <= 100_000.0));
        assert!([yaw, pitch].iter().all(|n| n.abs() <= 10.0));
    }
    let lock = read::<Lock>(input);
    for (name, locked) in lock.iter().flat_map(|lock| &lock.packages) {
        assert!(!name.starts_with('.') && !name.contains(['/', '\\', ':', '"']));
        assert_eq!(locked.version.split('.').count(), 3);
        assert!(locked.sha256.len() == 64 && locked.sha256.is_ascii());
        if let Some(from) = &locked.from {
            assert!(from.starts_with("https://") || from.starts_with("ssh://"));
            assert!(from.len() <= 300 && !from.contains(['"', '\\', ' ', '?']));
            assert!(
                from.folder()
                    .is_none_or(|folder| !folder.starts_with(['/', '-']))
            );
        }
    }
    let layout = read::<WindowLayout>(input);
    if let Some(WindowLayout {
        closed: _,
        has_2d_views: _,
        hides_marks: _,
        hidden_marks: _,
        open_files: _,
        window,
    }) = &layout
    {
        let mut found = (0, Vec::new());
        check_part(window, &mut found);
        let (maps, mut panels) = found;
        let count = panels.len();
        panels.sort_unstable();
        panels.dedup();
        assert_eq!((maps, panels.len()), (1, count));
    }
    lock.is_some()
        || project.is_some()
        || player.is_some()
        || machine.is_some()
        || view.is_some()
        || layout.is_some()
}

/// Adds the maps and the panels in it.
fn check_part<'a>(part: &'a WindowPart, found: &mut (usize, Vec<&'a str>)) {
    match part {
        WindowPart::Map => found.0 += 1,
        WindowPart::Tabs { open: _, panels } => found.1.extend(panels.iter().map(|p| &**p)),
        WindowPart::Row(parts) | WindowPart::Column(parts) => {
            for part in parts {
                assert!(part.size > 0.0 && part.size <= 1.0);
                check_part(&part.part, found);
            }
        }
    }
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

fn check_map(name: &str) {
    let map = name.strip_prefix("maps/").unwrap();
    assert!(!map.contains(['\\', ':']) && !map.contains(char::is_control));
    for name in map.split('/') {
        assert!(!name.is_empty() && !name.starts_with('.') && !name.ends_with(['.', ' ']));
    }
}

fn check_project(settings: &ProjectSettings) {
    for text in [&settings.name, &settings.author, &settings.license] {
        check_line(text);
    }
    let modules = settings.modules.iter();
    modules.for_each(|module| check_line(module.get_ref()));
    assert_eq!(settings.version.split('.').count(), 3);

    for (name, version) in &settings.packages {
        assert!(!name.starts_with('.') && !name.contains(['/', '\\', ':']));
        assert_eq!(version.split('.').count(), 3);
    }
    check_map(settings.start_map.get_ref());

    assert!((1..=HARD_LIMIT.texture_size).contains(&settings.texture_size()));

    let models = settings.models;
    for budget in [
        models.small_prop,
        models.character,
        models.held_item,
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
