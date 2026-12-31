// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::path::PathBuf;

use controls::{Controls, Does, Effect, Key, PlayerControls, Refused};
use project::ShortName;

const FILE: &str = r#"
[jump]
label = "Jump"
keys = ["Space", "Up", "controller south"]
does = "jump"

[flare]
label = "Throw a flare"
keys = ["G", "mouse right"]

[bell]

[quick-save]
keys = ["F5"]
request = "save quick"

[help]
keys = ["F1"]
request = "open help"
changeable = false
"#;

fn read(file: &str) -> Controls {
    Controls::read(file.as_bytes()).unwrap()
}

fn name(name: &str) -> ShortName {
    ShortName::new(name).unwrap()
}

fn key(name: &str) -> Key {
    Key::new(name).unwrap()
}

/// The names of the keys of an action.
fn keys(controls: &Controls, action: &str) -> Vec<&'static str> {
    let action = controls.get(&name(action)).unwrap();
    action.keys.iter().map(|key| key.name()).collect()
}

/// A folder that is gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let name = format!("isotope-controls-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }

    fn open(&self, file: &str, name: Option<&str>) -> PlayerControls {
        let name = name.map(|text| ShortName::new(text).unwrap());
        PlayerControls::new(read(file), name, Some(self.0.clone()))
    }

    fn file(&self) -> PathBuf {
        self.0.join("controls.toml")
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_says_what_each_action_does() {
    let controls = read(FILE);
    let effect = |action: &str| controls.get(&name(action)).unwrap().effect.clone();
    assert_eq!(effect("jump"), Effect::Engine(Does::Jump));
    let save = "save quick".parse().unwrap();
    assert_eq!(effect("quick-save"), Effect::Asks(save));
    // By name, whatever the order in the file.
    assert_eq!(effect("bell"), Effect::Own(0));
    assert_eq!(effect("flare"), Effect::Own(1));
    let own: Vec<_> = controls.own().map(|name| &**name).collect();
    assert_eq!(own, ["bell", "flare"]);

    assert_eq!(controls.get(&name("bell")).unwrap().label, "bell");
    assert_eq!(controls.key_that(Does::Jump), Some(key("Space")));
    // The file is the whole truth.
    assert_eq!(controls.key_that(Does::Forward), None);
    let (found, _) = controls.with_key(key("mouse right")).unwrap();
    assert_eq!(&**found, "flare");
}

#[test]
fn the_page_about_controls_has_those_of_the_engine() {
    let page = include_str!("../../../docs/controls.md");
    let file: String = page
        .lines()
        .skip_while(|line| !line.starts_with("## The keys of the engine"))
        .filter_map(|line| line.strip_prefix("    "))
        .flat_map(|line| [line, "\n"])
        .collect();
    assert_eq!(read(&file), Controls::default());
}

#[test]
fn mistakes_are_refused_with_their_reason() {
    let many =
        |count, text: &str| -> String { (0..count).map(|n| format!("[a{n}]\n{text}\n")).collect() };
    for (file, line, reason) in [
        (
            "[a]\nkeys = ['Escape']",
            Some(2),
            "Escape, F3 and F11 are taken",
        ),
        ("[a]\nkeys = ['g']", Some(2), "can't be used"),
        ("[a]\ndoes = 'fly'", Some(2), "unknown variant"),
        ("[a]\ndoes = 'fire'", Some(2), "unknown variant"),
        ("[a]\ndoes = 'reload'", Some(2), "unknown variant"),
        ("[a]\nrequest = 'save'", Some(2), "expected `open MENU`"),
        (
            "[a]\nrequest = 'press a'",
            Some(1),
            "can't press another action",
        ),
        (
            "[a]\ndoes = 'jump'\nrequest = 'quit'",
            Some(1),
            "can't do two things",
        ),
        ("[a]\nkey = 'G'", Some(2), "unknown field"),
        ("[A]", Some(1), "small letters"),
        ("a = 1", Some(1), "a table for an action"),
        (
            "[a]\nkeys = ['G']\n[b]\nkeys = ['G']",
            None,
            "the key `G` is there twice, for `a` and `b`",
        ),
        (&many(65, "does = 'use'"), None, "64 actions"),
        (&many(17, ""), None, "17 actions have neither"),
    ] {
        let error = Controls::read(file.as_bytes()).unwrap_err();
        assert!(error.message.contains(reason), "{file}: {error}");
        assert_eq!(error.line, line, "{file}: {error}");
    }
    read(&many(64, "does = 'use'"));
    assert_eq!(read(&many(16, "")).own().count(), 16);
}

#[test]
fn a_new_key_is_taken_from_another_action_and_kept() {
    let temp = Temp::new("kept");
    let mut controls = temp.open(FILE, Some("usual"));
    let had = controls.change_key(&name("jump"), key("G"));
    assert_eq!(had, Ok(Some(name("flare"))));
    // Its key on the controller stays.
    assert_eq!(keys(controls.now(), "jump"), ["G", "controller south"]);
    assert_eq!(keys(controls.now(), "flare"), ["mouse right"]);
    let had = controls.change_key(&name("bell"), key("controller east"));
    assert_eq!(had, Ok(None));
    assert_eq!(controls.change_key(&name("bell"), key("B")), Ok(None));
    assert_eq!(keys(controls.now(), "bell"), ["B", "controller east"]);

    assert_eq!(temp.open(FILE, Some("usual")).now(), controls.now());
    // Other controls of the same game have their own.
    let mut other = temp.open(FILE, None);
    assert_eq!(other.now(), &read(FILE));
    other.change_key(&name("jump"), key("J")).unwrap();
    assert_eq!(temp.open(FILE, Some("usual")).now(), controls.now());
    assert_eq!(temp.open(FILE, None).now(), other.now());

    // Only what is different is there, so that updates of the game reach the rest.
    let text = fs::read_to_string(temp.file()).unwrap();
    assert!(text.contains("jump") && !text.contains("quick-save"));

    controls.reset();
    assert_eq!(controls.now(), &read(FILE));
    assert_eq!(temp.open(FILE, Some("usual")).now(), &read(FILE));
    assert_eq!(temp.open(FILE, None).now(), other.now());
    let mut left: Vec<_> = fs::read_dir(&temp.0).unwrap().collect();
    left.retain(|file| file.as_ref().unwrap().file_name() != ".lock");
    assert_eq!(left.len(), 1);
}

#[test]
fn some_keys_stay_with_their_action() {
    let mut controls = PlayerControls::new(read(FILE), None, None);
    let help = Err(Refused::Fixed(name("help")));
    assert_eq!(controls.change_key(&name("help"), key("H")), help);
    assert_eq!(controls.change_key(&name("jump"), key("F1")), help);
    let missing = controls.change_key(&name("fly"), key("H"));
    assert_eq!(missing, Err(Refused::NoAction));
    assert_eq!(controls.now(), &read(FILE));
}

#[test]
fn what_no_longer_fits_the_game_is_ignored() {
    let change = |changes: &str| {
        let changes = format!("[usual]\n{changes}");
        read(FILE).with_changes(Some(&name("usual")), changes.as_bytes())
    };
    for nothing in [
        "fly = ['H']",
        "JUMP = ['H']",
        "jump = 'H'",
        "jump = ['Escape', 7]",
        "jump = ['F1']",
        "help = ['H']",
        "jump = ['H'",
        "jump = { a = 1 }",
    ] {
        assert_eq!(change(nothing), read(FILE), "{nothing}");
    }
    assert_eq!(
        read(FILE).with_changes(Some(&name("usual")), b"usual = 1"),
        read(FILE)
    );
    assert_eq!(read(FILE).with_changes(None, b"\xff"), read(FILE));

    let some = change("fly = ['H']\njump = ['Foo', 'H']\nflare = []");
    assert_eq!(keys(&some, "jump"), ["H"]);
    assert_eq!(keys(&some, "flare"), [""; 0]);
    // An update of the game gave a key to `flare` that the player had chosen before.
    let taken = change("jump = ['G']");
    assert_eq!(keys(&taken, "flare"), ["mouse right"]);
    let twice = change("jump = ['H']\nflare = ['H', 'J']");
    assert_eq!(keys(&twice, "jump"), ["H"]);
    assert_eq!(keys(&twice, "flare"), ["J"]);
}

#[test]
fn a_damaged_file_does_not_keep_players_from_changing_keys() {
    let temp = Temp::new("damaged");
    fs::create_dir_all(&temp.0).unwrap();
    fs::write(temp.file(), "[usual\njump =").unwrap();
    let mut controls = temp.open(FILE, Some("usual"));
    assert_eq!(controls.now(), &read(FILE));
    controls.change_key(&name("jump"), key("J")).unwrap();
    assert_eq!(temp.open(FILE, Some("usual")).now(), controls.now());
    // Whoever made the mistake can still repair it.
    let old = temp.file().with_file_name("controls-damaged.toml");
    assert_eq!(fs::read_to_string(old).unwrap(), "[usual\njump =");
}

#[test]
fn keys_for_another_version_of_the_game_stay_in_the_file() {
    let temp = Temp::new("versions");
    fs::create_dir_all(&temp.0).unwrap();
    fs::write(
        temp.file(),
        "[usual]\n# mine\nglide = ['K']\njump = ['H']\n",
    )
    .unwrap();
    let mut controls = temp.open(FILE, Some("usual"));
    controls.change_key(&name("jump"), key("J")).unwrap();
    let text = fs::read_to_string(temp.file()).unwrap();
    assert!(text.contains("# mine\nglide = ['K']"), "{text}");
    assert!(!text.contains('H'), "{text}");
}
