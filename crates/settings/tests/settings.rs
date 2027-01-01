// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use project::{FolderName, Line, NewProject, Project};
use settings::{GameSettings, Look, Refused, Setting, Settings, Value};

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let name = format!("isotope-settings-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn user(&self) -> PathBuf {
        self.0.join("user")
    }

    /// A project with this file.
    fn game(&self, name: &str, settings: &str) -> Project {
        let line = |text| Line::new(text).unwrap();
        let new = NewProject {
            folder: FolderName::new(name).unwrap(),
            name: line(name),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&self.0, &new).unwrap();
        let folder = self.0.join(name);
        fs::write(folder.join("settings.toml"), settings).unwrap();
        project::open(&folder, &[]).unwrap()
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.user().join(file)).unwrap()
    }

    fn write(&self, file: &str, text: &str) {
        fs::create_dir_all(self.user()).unwrap();
        fs::write(self.user().join(file), text).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const GAME: &str = "[subtitles]
label = 'Subtitles'
usual = true
[difficulty]
label = 'Difficulty'
usual = 'normal'
choices = { easy = 'Easy', normal = 'Normal', hard = 'Hard' }
[shake]
usual = 1
from = 0
to = 2
step = 0.1
[name]
usual = 'Nobody'
[mouse-sensitivity]
usual = 5
from = 2
to = 10
step = 0.5
";

fn text(text: &str) -> Value {
    Value::Text(text.into())
}

fn seconds(seconds: f32) -> Duration {
    Duration::from_secs_f32(seconds)
}

#[test]
fn a_game_adds_settings_and_changes_those_of_the_engine() {
    let settings = Settings::new(GameSettings::read(GAME.as_bytes()).unwrap());
    assert_eq!(settings.get("subtitles"), Some(Setting::Switch(true)));
    let choices = [("easy", "Easy"), ("normal", "Normal"), ("hard", "Hard")];
    let choice = Setting::Choice {
        value: "normal".into(),
        choices: choices.map(|(a, b)| (a.into(), b.into())).into(),
    };
    assert_eq!(settings.get("difficulty"), Some(choice));
    let number = |value, min, max, step| Setting::Number {
        value,
        min,
        max,
        step,
    };
    assert_eq!(settings.get("shake"), Some(number(1.0, 0.0, 2.0, 0.1)));
    let sensitivity = settings.get("mouse-sensitivity");
    assert_eq!(sensitivity, Some(number(5.0, 2.0, 10.0, 0.5)));
    assert_eq!(settings.get("nothing"), None);

    let labels: Vec<_> = settings.list().map(|listed| listed.label).collect();
    let own = &labels[labels.len() - 4..];
    assert_eq!(own, ["Subtitles", "Difficulty", "shake", "name"]);
    // The engine has no words for its own.
    assert!(labels.contains(&"mouse-sensitivity"));
}

#[test]
fn the_engine_is_as_usual_without_the_file() {
    let settings = Settings::default();
    assert_eq!(settings.number("mouse-sensitivity"), 3.0);
    assert_eq!(settings.number("volume-music"), 0.5);
    assert_eq!(settings.number("text-size"), 1.0);
    assert!(settings.is_on("use-hint") && !settings.is_on("full-screen"));
    assert_eq!(settings.renderer(), None);
}

#[test]
fn a_player_can_have_a_name_or_none() {
    let temp = Temp::new("player-name");
    let mut settings = Settings::open(Some(&temp.user()), None).unwrap();
    assert_eq!(settings.text("player-name"), "");
    settings.set("player-name", text("Ada L.")).unwrap();
    settings.save();
    assert!(
        temp.read("player.toml")
            .contains("player_name = \"Ada L.\"")
    );
    let mut settings = Settings::open(Some(&temp.user()), None).unwrap();
    assert_eq!(settings.text("player-name"), "Ada L.");
    settings.set("player-name", text("")).unwrap();
    settings.save();
    let settings = Settings::open(Some(&temp.user()), None).unwrap();
    assert_eq!(settings.text("player-name"), "");
    // It is no text.
    assert_eq!(settings.text("use-hint"), "");
}

#[test]
fn a_mistake_names_its_line_and_what_belongs_there() {
    for (file, line, words) in [
        ("[a]\nlabel = 'A'", 1, "usual"),
        ("[a]\nusual = 1", 2, "from and to"),
        ("[a]\nusual = 3\nfrom = 0\nto = 2", 2, "from 0 to 2"),
        ("[a]\nusual = 1\nfrom = 2\nto = 0", 4, "less than"),
        ("[a]\nusual = 1\nfrom = 0\nto = 2\nstep = 0", 5, "step"),
        ("[a]\nusual = 1\nfrom = 0\nto = nan", 4, "a number from"),
        ("[a]\nusual = true\nstep = 1", 3, "only for numbers"),
        ("[a]\nusual = 'b'\nchoices = {}", 3, "no choices"),
        ("[a]\nusual = 'b'\nchoices = { c = 'C' }", 2, "one of c"),
        (
            "[a]\nusual = true\nchoices = { c = 'C' }",
            3,
            "only for texts",
        ),
        ("[a]\nusual = [1]", 2, "true, false"),
        ("[a]\nusual = \"a\\nb\"", 2, "one line"),
        ("[a]\nusual = true\nmore = 1", 3, "unknown field"),
        ("[A]\nusual = true", 1, "small letters"),
        ("\n[text-size]\nto = 3", 3, "0.75 to 2"),
        ("[use-hint]\nusual = 1", 2, "true or false"),
        ("[renderer]\nusual = 'soft'", 2, "computer"),
        ("[language]\nchoices = { a = 'A' }", 2, "folder texts"),
        ("a = 1", 1, "a table"),
    ] {
        let error = GameSettings::read(file.as_bytes()).err();
        let error = error.unwrap_or_else(|| panic!("{file} is fine"));
        assert_eq!(error.line, Some(line), "{file}: {error}");
        assert!(error.message.contains(words), "{file}: {error}");
        assert!(error.fix.is_some() || words == "unknown field", "{file}");
    }
    let many = |count| -> String {
        (0..count)
            .map(|i| format!("[a{i}]\nusual = true\n"))
            .collect()
    };
    assert!(GameSettings::read(many(64).as_bytes()).is_ok());
    assert!(GameSettings::read(many(65).as_bytes()).is_err());
}

#[test]
fn each_setting_is_stored_where_it_belongs() {
    let temp = Temp::new("stored");
    let (one, two) = (
        temp.game("one", GAME),
        temp.game("two", "[shake]\nusual = false"),
    );
    temp.write("player.toml", "# Mine\nmouse_sensitivity = 4 # slow\n");
    let open = |project: &Project| Settings::open(Some(&temp.user()), Some(project)).unwrap();
    let mut settings = open(&one);
    assert_eq!(settings.number("mouse-sensitivity"), 4.0);
    for (name, value) in [
        ("mouse-sensitivity", Value::Number(2.5)),
        ("volume", Value::Number(0.1 + 0.2)),
        ("full-screen", Value::Switch(true)),
        ("shake", Value::Number(1.5)),
        ("difficulty", text("hard")),
    ] {
        settings.set(name, value).unwrap();
    }
    // It waits, so that a slider does not write a file for every pixel.
    settings.update(seconds(0.9));
    assert_eq!(temp.read("player.toml").lines().count(), 2);
    settings.update(seconds(1.0));
    assert_eq!(
        temp.read("player.toml"),
        "# Mine\nmouse_sensitivity = 2.5 # slow\n\n[volume]\nall = 0.3\n"
    );
    assert_eq!(temp.read("machine.toml"), "full_screen = true\n");

    let settings = open(&one);
    assert_eq!(settings.number("shake"), 1.5);
    assert_eq!(settings.value("difficulty"), Some(text("hard")));
    assert!(settings.is_on("full-screen"));
    // The other game has its own.
    let mut settings = open(&two);
    assert_eq!(settings.value("shake"), Some(Value::Switch(false)));
    assert_eq!(settings.number("mouse-sensitivity"), 2.5);
    assert_eq!(settings.value("difficulty"), None);

    settings.reset("mouse-sensitivity").unwrap();
    assert_eq!(settings.number("mouse-sensitivity"), 3.0);
    settings.save();
    assert_eq!(open(&one).number("mouse-sensitivity"), 5.0);
}

#[test]
fn another_game_can_allow_less() {
    let temp = Temp::new("less");
    let game = temp.game("one", GAME);
    let file = "mouse_sensitivity = 20\n";
    temp.write("player.toml", file);
    let mut settings = Settings::open(Some(&temp.user()), Some(&game)).unwrap();
    assert_eq!(settings.number("mouse-sensitivity"), 10.0);
    settings.set("use-hint", Value::Switch(true)).unwrap();
    settings.save();
    assert!(temp.read("player.toml").starts_with(file));
}

#[test]
fn wrong_values_change_nothing() {
    let temp = Temp::new("wrong");
    let game = temp.game("one", GAME);
    let mut settings = Settings::open(Some(&temp.user()), Some(&game)).unwrap();
    for (name, value) in [
        ("shake", Value::Number(2.1)),
        ("shake", Value::Number(f64::NAN)),
        ("shake", Value::Switch(true)),
        ("difficulty", text("impossible")),
        ("name", text(&"a".repeat(101))),
        ("name", text("a\nb")),
        ("renderer", text("soft")),
    ] {
        let before = settings.value(name);
        let refused = settings.set(name, value.clone()).unwrap_err();
        assert!(matches!(refused, Refused::Wrong(_)));
        assert!(settings.try_out(name, value, seconds(0.0)).is_err());
        assert_eq!(settings.value(name), before);
    }
    let unknown = settings.set("speed", Value::Number(1.0));
    assert_eq!(unknown, Err(Refused::Unknown));
    settings.save();
    assert!(!temp.user().exists());

    let own = project::game_folder(&temp.user(), &game.settings.name);
    fs::create_dir_all(&own).unwrap();
    let own = own.join("settings.toml");
    let open = || Settings::open(Some(&temp.user()), Some(&game)).unwrap();
    fs::write(&own, "shake = 9\ndifficulty = 'easy'\nold = [1]\n").unwrap();
    let mut settings = open();
    assert_eq!(settings.number("shake"), 1.0);
    assert_eq!(settings.value("difficulty"), Some(text("easy")));
    settings.set("subtitles", Value::Switch(false)).unwrap();
    settings.save();
    let stored = fs::read_to_string(&own).unwrap();
    assert!(stored.contains("shake = 9\n") && stored.contains("old = [1]\n"));

    // Nobody loses a file that has one mistake in it.
    fs::write(&own, "shake = \ndifficulty = 'easy'").unwrap();
    let mut settings = open();
    assert_eq!(settings.value("difficulty"), Some(text("normal")));
    settings.set("subtitles", Value::Switch(false)).unwrap();
    settings.save();
    assert!(!settings.is_on("subtitles"));
    assert!(fs::read_to_string(&own).unwrap().starts_with("shake = \n"));

    // For all games, a mistake is an error, as it has always been.
    temp.write("player.toml", "\nmouse_sensitivity = 21");
    let error = Settings::open(Some(&temp.user()), None).unwrap_err();
    assert_eq!((&*error.file, error.line), ("player.toml", Some(2)));
}

#[test]
fn a_trial_goes_back_unless_it_is_kept() {
    let temp = Temp::new("trial");
    let user: &Path = &temp.user();
    let open = || {
        let mut settings = Settings::open(Some(user), None).unwrap();
        settings.offer_renderers(["gl", "soft"]);
        settings
    };
    let mut settings = open();
    let large = || Value::Number(2.0);
    settings
        .change("text-size", large(), seconds(10.0))
        .unwrap();
    assert_eq!(settings.number("text-size"), 2.0);
    assert_eq!(settings.trial(), Some(15));
    settings.update(seconds(24.5));
    assert_eq!(settings.trial(), Some(1));
    // As after a crash.
    settings.save();
    assert_eq!(open().number("text-size"), 1.0);
    settings.update(seconds(25.0));
    assert_eq!(
        (settings.number("text-size"), settings.trial()),
        (1.0, None)
    );
    settings.keep();
    assert_eq!(settings.number("text-size"), 1.0);

    // A second one ends the first.
    settings
        .change("text-size", large(), seconds(30.0))
        .unwrap();
    settings
        .change("renderer", text("soft"), seconds(31.0))
        .unwrap();
    assert_eq!(settings.number("text-size"), 1.0);
    assert_eq!(settings.renderer().as_deref(), Some("soft"));
    settings.keep();
    settings.update(seconds(60.0));
    assert_eq!(settings.renderer().as_deref(), Some("soft"));
    assert_eq!(temp.read("machine.toml"), "renderer = \"soft\"\n");

    settings.set("renderer", text("automatic")).unwrap();
    settings.save();
    assert_eq!(temp.read("machine.toml"), "");
    // Others are not tried out.
    settings
        .change("use-hint", Value::Switch(false), seconds(61.0))
        .unwrap();
    assert_eq!(settings.trial(), None);
}

#[test]
fn everybody_sees_each_change_once() {
    let mut settings = Settings::default();
    let (mut one, mut two) = (Look::default(), Look::default());
    assert_eq!(settings.changed(&mut one).len(), settings.list().count());
    assert!(settings.changed(&mut one).is_empty());
    settings.set("volume", Value::Number(0.5)).unwrap();
    settings
        .try_out("text-size", Value::Number(2.0), seconds(0.0))
        .unwrap();
    assert_eq!(settings.changed(&mut one), ["volume", "text-size"]);
    settings.update(seconds(15.0));
    assert_eq!(settings.changed(&mut one), ["text-size"]);
    assert_eq!(settings.changed(&mut two).len(), settings.list().count());
}

/// Two games can run at once, and both write to the files for all games.
#[test]
fn two_programs_that_store_something_lose_nothing() {
    let temp = Temp::new("two-programs");
    temp.write("player.toml", "");
    let mut settings = Settings::open(Some(&temp.user()), None).unwrap();
    settings.set("volume", Value::Number(0.5)).unwrap();
    let other = project::lock_folder(&temp.user()).unwrap();
    let saving = std::thread::spawn(move || settings.save());
    // Until it waits for the other program.
    std::thread::sleep(Duration::from_millis(300));
    temp.write("player.toml", "invert_mouse = true\n");
    drop(other);
    saving.join().unwrap();
    let text = temp.read("player.toml");
    assert!(text.contains("invert_mouse = true"), "{text}");
    assert!(text.contains("0.5"), "{text}");
}

/// Some editors on Windows begin a file with this sign.
#[test]
fn a_file_with_a_byte_order_mark_stays_whole() {
    let temp = Temp::new("mark");
    temp.write("player.toml", "\u{feff}# mine\r\ninvert_mouse = true\r\n");
    let mut settings = Settings::open(Some(&temp.user()), None).unwrap();
    settings.set("invert-mouse", Value::Switch(false)).unwrap();
    settings.save();
    assert_eq!(
        temp.read("player.toml"),
        "\u{feff}# mine\r\ninvert_mouse = false\r\n"
    );
}

#[test]
fn the_choices_of_the_language_come_from_the_game() {
    let temp = Temp::new("language");
    temp.write("player.toml", "language = 'de'");
    let mut settings = Settings::open(Some(&temp.user()), None).unwrap();
    // This game has no German, but another one may.
    let original = Setting::Choice {
        value: "original".into(),
        choices: vec![("original".into(), "Original".into())],
    };
    assert_eq!(settings.get("language"), Some(original.clone()));
    settings.offer_languages(&texts::Texts::default());
    assert_eq!(settings.get("language"), Some(original));
    assert!(settings.set("language", text("de")).is_err());
    settings.set("volume", Value::Number(0.5)).unwrap();
    settings.save();
    assert!(temp.read("player.toml").starts_with("language = 'de'"));
}
