// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::Embedded;
use map_build::{Quality, Settings};
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};

use commands::{Call, Commands, Context};
use physics_api::{Command, PlayerState};
use project::{
    Error, FileKind, FolderName, HARD_LIMIT, Line, MachineSettings, ModelType, NewFile,
    PlayerSettings, ProjectSettings, Step, UsedPackage, Workspace, load, open, open_from, parse,
    revision,
};
use serde_json::{Value, json};

/// An empty folder that is deleted afterwards.
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let name = format!("isotope-project-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }
}

impl Deref for Temp {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(folder: &Path, command: &str, input: Value) -> Result<Value, commands::Error> {
    let mut commands = Commands::default();
    for command in project::commands() {
        commands.register(command).unwrap();
    }
    let mut context = Context::default();
    context.insert(Workspace::new(folder.into(), vec!["doors"]));
    let call = Call {
        command,
        input,
        confirmed: false,
    };
    commands.run(&mut context, call)
}

/// A new project called `game`, with this line of its settings replaced.
fn game_with(parent: &Path, old: &str, new: &str) -> PathBuf {
    run(
        parent,
        "create-project",
        json!({ "folder": "game", "author": "Ada" }),
    )
    .unwrap();
    let folder = parent.join("game");
    let file = folder.join("isotope.toml");
    let text = fs::read_to_string(&file).unwrap();
    assert!(text.contains(old), "{old}");
    fs::write(file, text.replace(old, new)).unwrap();
    folder
}

const VALID: &str = r#"format = 1
name = "Game"
version = "1.0.0"
author = "Ada"
license = "MIT"
start_map = "maps/start.map"
"#;

fn error_with(more: &str) -> Error {
    parse::<ProjectSettings>(format!("{VALID}{more}").as_bytes()).unwrap_err()
}

#[test]
fn a_new_project_can_be_played() {
    let temp = Temp::new("new");
    let input = json!({ "folder": "my-game", "author": "Ada \"A\" # Lovelace", "license": "MIT" });
    let created = run(&temp, "create-project", input).unwrap();
    assert_eq!(created["license"], "MIT");
    let folder = temp.join("my-game");
    for file in created["files"].as_array().unwrap() {
        fs::read_to_string(folder.join(file.as_str().unwrap())).expect("a text file");
    }
    let settings = fs::read_to_string(folder.join("isotope.toml")).unwrap();
    assert!(
        settings.contains("# The map that opens first."),
        "{settings}"
    );

    assert_eq!(
        run(&temp, "check-project", json!({ "folder": "my-game" })).unwrap(),
        json!({
            "name": "my-game",
            "version": "0.1.0",
            "author": "Ada \"A\" # Lovelace",
            "license": "MIT",
            "start_map": "maps/start.map",
            "warnings": [],
        })
    );

    let project = open(&folder, &[]).unwrap();
    let map = map_text::parse(&project.read_start_map().unwrap()).unwrap();
    map_build::build(&map, &[], Settings::new(Quality::Preview)).unwrap();
    let no_files = assets::Assets::new(vec![], Default::default(), None);
    for name in &map.textures {
        let texture = content::texture(&no_files, content::material(&no_files, name).get());
        assert!(texture.problem().is_none(), "{name}");
    }
    let physics = (physics_classic::BACKEND.create)(&map);
    for spawn in &map.spawns {
        let mut player = PlayerState::at(spawn.position);
        let walk = Command {
            forward: 127,
            yaw: spawn.yaw,
            ..Command::default()
        };
        for _ in 0..50 {
            physics.move_player(&mut player, &walk, &[], 0.01);
        }
        let moved = player.position - spawn.position;
        assert!(moved.truncate().length() > 1.0, "stuck at {spawn:?}");
        assert!(moved.z.abs() < 0.1, "not on the floor at {spawn:?}");
    }
}

#[test]
fn creating_never_touches_what_exists() {
    let temp = Temp::new("exists");
    fs::create_dir(temp.join("empty")).unwrap();
    fs::write(temp.join("file"), "mine").unwrap();
    for folder in ["empty", "file"] {
        let input = json!({ "folder": folder, "author": "Ada" });
        let error = run(&temp, "create-project", input).unwrap_err();
        assert!(error.to_string().contains("already exists"), "{error}");
    }
    assert_eq!(fs::read_dir(temp.join("empty")).unwrap().count(), 0);
    assert_eq!(fs::read_to_string(temp.join("file")).unwrap(), "mine");
}

#[test]
fn creating_refuses_unsafe_names() {
    let temp = Temp::new("names");
    let long = "x".repeat(65);
    let names = [
        "", ".", "..", "../game", "a/b", "a\\b", "/game", "C:game", ".git", "-rf", " a", "a ",
        "a.", "a\nb", "a\0b", "con", "Aux.txt", "com1", "LPT¹", "nul .x", &long,
    ];
    for name in names {
        let input = json!({ "folder": name, "author": "Ada" });
        let error = run(&temp, "create-project", input).unwrap_err();
        assert!(
            error.to_string().starts_with("folder: expected"),
            "{name:?}: {error}"
        );
    }
    for (field, value) in [
        ("author", ""),
        ("author", " "),
        ("license", ""),
        ("name", "a\nb"),
    ] {
        let mut input = json!({ "folder": "game", "author": "Ada" });
        input[field] = value.into();
        let error = run(&temp, "create-project", input).unwrap_err();
        assert!(error.to_string().starts_with(field), "{error}");
    }
    let error = run(&temp, "create-project", json!({ "folder": "game" })).unwrap_err();
    assert!(error.to_string().starts_with("author: expected"), "{error}");
    assert_eq!(fs::read_dir(&*temp).unwrap().count(), 0);

    for name in ["console", "com10", "Spiel für zwei", "v1.2"] {
        run(
            &temp,
            "create-project",
            json!({ "folder": name, "author": "Ada" }),
        )
        .unwrap();
    }
}

#[test]
fn a_license_nobody_chose_allows_nothing() {
    let temp = Temp::new("license");
    let input = json!({ "folder": "game", "author": "Ada" });
    let created = run(&temp, "create-project", input).unwrap();
    assert_eq!(created["license"], "All rights reserved");
}

#[test]
fn errors_name_the_line_and_what_belongs_there() {
    let number = "expected a whole number from 1 to 50000";
    for (more, line, parts) in [
        ("colour = 1", 7, vec!["unknown field `colour`", "`license`"]),
        (
            "\n[models.tree]",
            8,
            vec!["unknown field `tree`", "`small_prop`"],
        ),
        (
            "[models.held_weapon]",
            7,
            vec!["unknown field `held_weapon`", "`held_item`"],
        ),
        (
            "[models.character]\n\nbone = 1",
            9,
            vec!["unknown field `bone`", "`bones`"],
        ),
        (
            "[models.character]\ntriangles = 50_001",
            8,
            vec!["`50001`", number],
        ),
        (
            "[models.character]\ntriangles = -1",
            8,
            vec!["`-1`", number],
        ),
        (
            "[models.character]\ntriangles = 4294967297",
            8,
            vec![number],
        ),
        (
            "[models.character]\ntriangles = \"many\"",
            8,
            vec!["\"many\"", number],
        ),
        ("[models.character]\nbones = 129", 8, vec!["from 0 to 128"]),
        (
            "[models.character]\ntexture_size = 4096",
            8,
            vec!["from 1 to 2048"],
        ),
        ("models = 3", 7, vec!["integer `3`", "expected a table"]),
        (
            "modules = \"doors\"",
            7,
            vec!["\"doors\"", "expected a sequence"],
        ),
        (
            "modules = [\n\"a\",\n5]",
            9,
            vec!["integer `5`", "expected one line"],
        ),
        ("modules = [", 7, vec![]),
        ("name = \"Again\"", 7, vec!["duplicate key"]),
    ] {
        let error = error_with(more);
        assert_eq!(
            (&*error.file, error.line),
            ("isotope.toml", Some(line)),
            "{error}"
        );
        for part in parts {
            assert!(error.message.contains(part), "{part:?} is not in {error}");
        }
    }
    assert_eq!(
        error_with("[models.character]\r\nbones = 1.5").to_string(),
        "isotope.toml, line 8: invalid type: floating point `1.5`, \
         expected a whole number from 0 to 128"
    );
}

#[test]
fn each_field_is_checked() {
    let edit = |old, new| {
        assert!(VALID.contains(old));
        parse::<ProjectSettings>(VALID.replacen(old, new, 1).as_bytes())
    };
    for (line, old, new) in [
        (1, "format = 1", "format = 2"),
        (1, "format = 1", "format = 2\nnew = 1"),
        (2, "\"Game\"", "7"),
        (2, "\"Game\"", "\"\""),
        (2, "\"Game\"", "\"a\\u001Bb\""),
        (3, "1.0.0", "1.0"),
        (3, "1.0.0", "1.0.x"),
        (3, "1.0.0", "1.0.+1"),
        (3, "1.0.0", "1.0.01"),
        (3, "1.0.0", "1.0."),
        (3, "1.0.0", "1.0.9999999999"),
        (4, "Ada", " "),
        (5, "\"MIT\"", "true"),
        (6, "maps/start.map", "start.map"),
        (6, "maps/start.map", "/maps/start.map"),
        (6, "maps/start.map", "maps/../../secret"),
        (6, "maps/start.map", "maps//start.map"),
        (6, "maps/start.map", "maps/C:start.map"),
        (6, "maps/start.map", "maps\\\\start.map"),
    ] {
        let error = edit(old, new).unwrap_err();
        assert_eq!(error.line, Some(line), "{new}: {error}");
        assert!(error.message.contains("expected"), "{error}");
    }
    for name in [
        "format",
        "name",
        "version",
        "author",
        "license",
        "start_map",
    ] {
        let without: String = VALID
            .lines()
            .filter(|l| !l.starts_with(name))
            .map(|l| format!("{l}\n"))
            .collect();
        let error = parse::<ProjectSettings>(without.as_bytes()).unwrap_err();
        assert!(
            error
                .message
                .contains(&format!("missing field `{name}`, expected ")),
            "{error}"
        );
    }
    assert!(edit("maps/start.map", "maps/town/start.map").is_ok());
    assert!(parse::<ProjectSettings>(format!("\u{feff}{VALID}").as_bytes()).is_ok());
}

#[test]
fn hostile_text_gives_short_errors_on_one_line() {
    let error = parse::<ProjectSettings>(b"name = \"a\"\n\xff").unwrap_err();
    assert_eq!(error.line, Some(2));
    for text in [
        "x".repeat(60_000),
        "x".repeat(70_000),
        "[".repeat(60_000),
        format!("x = {}", "[".repeat(60_000)),
        format!("{}x = 1", "a.".repeat(30_000)),
        "\"\\u001B]0;\\n\" = 1".into(),
    ] {
        let message = parse::<ProjectSettings>(text.as_bytes())
            .unwrap_err()
            .message;
        assert!(message.chars().count() <= 500);
        assert!(!message.contains(char::is_control), "{message:?}");
    }
}

#[test]
fn a_project_changes_only_the_budgets_it_names() {
    let text = format!("{VALID}[models.character]\ntriangles = 50_000\nbones = 0");
    let changed = parse::<ProjectSettings>(text.as_bytes()).unwrap().models;
    let engine = parse::<ProjectSettings>(VALID.as_bytes()).unwrap().models;
    let numbers = |b: project::Budget| [b.triangles, b.texture_size, b.bones];
    assert_eq!(numbers(changed.character), [50_000, 1024, 0]);
    let others = |m: project::ModelBudgets| [m.small_prop, m.held_item, m.large_object];
    assert_eq!(others(changed), others(engine));
}

/// The numbers in a row of a table, without what separates thousands. Of
/// "512 × 512", only one.
fn row(document: &str, start: &str) -> [u32; 3] {
    let row = document.lines().find(|line| line.starts_with(start));
    let row = row.unwrap_or_else(|| panic!("no row starts with {start}"));
    let cells = row[start.len()..].split('|').filter_map(|cell| {
        let number = cell.split('×').next()?.trim().replace(',', "");
        number.parse().ok()
    });
    cells.collect::<Vec<_>>().try_into().unwrap()
}

#[test]
fn the_documents_give_the_limits_of_the_code() {
    let design = include_str!("../../../docs/architecture.md");
    let settings = include_str!("../../../docs/projects.md");
    let budgets = parse::<ProjectSettings>(VALID.as_bytes()).unwrap().models;
    for (in_design, in_settings, budget) in [
        ("| Small prop |", "small_prop", budgets.small_prop),
        ("| Character |", "character", budgets.character),
        (
            "| Item in the player’s hands |",
            "held_item",
            budgets.held_item,
        ),
        (
            "| Large object or vehicle |",
            "large_object",
            budgets.large_object,
        ),
        ("| Hard limit for any model |", "", HARD_LIMIT),
    ] {
        let limits = [budget.triangles, budget.texture_size, budget.bones];
        assert_eq!(row(design, in_design), limits, "{in_design}");
        let in_settings = match in_settings {
            "" => "| Hard limit |".into(),
            name => format!("| `[models.{name}]` |"),
        };
        assert_eq!(row(settings, &in_settings), limits, "{in_settings}");
    }
}

#[test]
fn a_project_says_what_its_models_are_for() {
    let types = "[model_types]\n\"models/guard.glb\" = ";
    let text = format!("{VALID}{types}\"character\"\n\"models/a/car.glb\" = \"large_object\"");
    let settings = parse::<ProjectSettings>(text.as_bytes()).unwrap();
    let character = Some(ModelType::Character);
    assert_eq!(settings.model_type("models/guard.glb"), character);
    let car = settings.model_type("models/a/car.glb");
    assert_eq!(car, Some(ModelType::LargeObject));
    assert_eq!(settings.model_type("models/player.glb"), character);
    assert_eq!(settings.model_type("models/chair.glb"), None);
    let budget = settings.models.of(ModelType::LargeObject);
    assert_eq!(budget, settings.models.large_object);

    let line = VALID.lines().count() + 2;
    for (text, expected) in [
        (format!("{types}\"tree\""), "`small_prop`"),
        (
            "[model_types]\n\"guard.glb\" = \"character\"".into(),
            "models/chair.glb",
        ),
    ] {
        let error = parse::<ProjectSettings>(format!("{VALID}{text}").as_bytes()).unwrap_err();
        assert_eq!(error.line, Some(line), "{error}");
        assert!(error.message.contains(expected), "{error}");
    }
}

#[test]
fn a_program_without_a_needed_module_says_so() {
    let temp = Temp::new("modules");
    let folder = game_with(
        &temp,
        "modules = []",
        "modules = [\n  \"doors\",\n  \"lifts\",\n]",
    );
    assert!(open(&folder, &["doors", "lifts"]).is_ok());
    let error = open(&folder, &["doors"]).unwrap_err();
    let text = fs::read_to_string(folder.join("isotope.toml")).unwrap();
    let line = 1 + text.lines().position(|l| l.contains("lifts")).unwrap();
    assert_eq!(error.line, Some(line));
    assert!(error.message.contains("\"lifts\""), "{error}");
}

#[test]
fn a_project_names_the_cameras_that_players_can_choose() {
    let known = ["first_person", "follow", "shoulder"];
    let opened = |setting: &str| {
        let temp = Temp::new("cameras");
        let folder = game_with(&temp, "modules = []", &format!("modules = []\n{setting}"));
        let text = fs::read_to_string(folder.join("isotope.toml")).unwrap();
        let first = 1 + text.lines().position(|l| l == "modules = []").unwrap();
        let project = open(&folder, &[]).map_err(|e| (e.line.map(|l| l - first), e.to_string()))?;
        match project.cameras(&known) {
            Ok(names) => {
                Ok(names.map(|names| names.into_iter().map(String::from).collect::<Vec<_>>()))
            }
            Err(error) => Err((error.line.map(|l| l - first), error.to_string())),
        }
    };
    assert_eq!(opened(""), Ok(None));
    for names in [
        vec!["first_person"],
        vec!["follow"],
        vec!["shoulder", "follow"],
        vec!["first_person", "follow", "shoulder"],
    ] {
        let setting = format!("cameras = {names:?}");
        let names = names.into_iter().map(String::from).collect();
        assert_eq!(opened(&setting), Ok(Some(names)));
    }
    for (setting, line, expected) in [
        ("cameras = []", 1, "the game has no camera"),
        (
            "cameras = [\n\"follow\",\n\"follow\"]",
            3,
            "\"follow\" is there twice",
        ),
        ("cameras = [\n\"folow\"]", 2, "no camera \"folow\""),
        ("cameras = \"follow\"", 1, "expected a sequence"),
        ("cameras = [1]", 1, "expected one line"),
    ] {
        let (at, message) = opened(setting).unwrap_err();
        assert_eq!(at, Some(line), "{message}");
        assert!(message.contains(expected), "{message}");
    }
}

#[test]
fn a_project_that_is_not_complete_is_refused() {
    let temp = Temp::new("incomplete");
    let check = || {
        let error = run(&temp, "check-project", json!({ "folder": "game" })).unwrap_err();
        error.to_string()
    };
    assert!(check().contains("folder does not exist"));
    let folder = game_with(&temp, "maps/start.map", "maps/gone.map");
    assert!(
        check().contains("line 14: \"maps/gone.map\": does not exist"),
        "{}",
        check()
    );

    let map = folder.join("maps/gone.map");
    fs::create_dir(&map).unwrap();
    assert!(check().contains("is not a file"));
    fs::remove_dir(&map).unwrap();
    fs::write(&map, vec![b'#'; map_api::MAX_FILE_BYTES + 1]).unwrap();
    assert!(check().contains("larger"), "{}", check());
    fs::write(&map, "").unwrap();
    // Git does not keep empty folders.
    fs::remove_dir(folder.join("sounds")).unwrap();
    run(&temp, "check-project", json!({ "folder": "game" })).unwrap();

    fs::write(folder.join("sounds"), "").unwrap();
    assert_eq!(check(), "game/sounds: is not a folder");
    fs::remove_file(folder.join("isotope.toml")).unwrap();
    assert_eq!(check(), "game/isotope.toml: does not exist");
}

#[test]
fn a_project_without_its_engine_gets_a_warning() {
    let temp = Temp::new("engine");
    let engine = format!("engine = \"{}\"\n", env!("CARGO_PKG_VERSION"));
    let folder = game_with(&temp, &engine, "");
    let check = || run(&temp, "check-project", json!({ "folder": "game" })).unwrap();
    let warnings = check()["warnings"].clone();
    assert_eq!(warnings.as_array().unwrap().len(), 1, "{warnings}");
    assert_eq!(warnings[0]["file"], "game/isotope.toml");
    let message = warnings[0]["message"].as_str().unwrap();
    assert!(message.contains("which version of Isotope"), "{message}");

    // What it says to add helps.
    let fix = warnings[0]["fix"].as_str().unwrap();
    let line = fix.strip_prefix("add ").unwrap();
    let line = line.strip_suffix(" above the first [table]").unwrap();
    let file = folder.join("isotope.toml");
    let text = fs::read_to_string(&file).unwrap();
    fs::write(file, format!("{line}\n{text}")).unwrap();
    assert_eq!(check()["warnings"], json!([]));
}

#[test]
fn a_name_in_the_settings_needs_the_case_of_the_file() {
    let temp = Temp::new("case");
    let folder = game_with(&temp, "maps/start.map", "maps/Start.map");
    let check = || run(&temp, "check-project", json!({ "folder": "game" }));
    let Err(commands::Error::Failed { fix, .. }) = check() else {
        panic!("a start map with a wrong name was found");
    };
    let fix = fix.unwrap();
    assert!(fix.contains("called \"maps/start.map\""), "{fix}");

    let settings = folder.join("isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let types = "\n[model_types]\n\"models/guard.glb\" = \"character\"\n\
        \"models/chair.glb\" = \"small_prop\"\n\"models/gone.glb\" = \"small_prop\"\n";
    let text = text.replace("Start.map", "start.map") + types;
    fs::write(settings, text).unwrap();
    for model in ["Guard.glb", "chair.glb"] {
        fs::write(folder.join("models").join(model), "").unwrap();
    }
    assert_eq!(
        check().unwrap()["warnings"],
        json!([{
            "file": "game/isotope.toml",
            "line": null,
            "message": "names \"models/guard.glb\", but the file is called \"models/Guard.glb\"",
            "fix": "use the same upper and lower case in both",
        }])
    );
}

#[test]
fn errors_say_how_to_fix_the_mistake() {
    let temp = Temp::new("fix");
    let run = |command, input| match run(&temp, command, input) {
        Err(commands::Error::Failed {
            file, line, fix, ..
        }) => (file.unwrap(), line, fix.unwrap_or_default()),
        other => panic!("{other:?}"),
    };
    let check = || run("check-project", json!({ "folder": "game" }));
    let (file, line, fix) = check();
    assert_eq!((&*file, line), ("game/isotope.toml", None));
    assert!(fix.contains("create-project"), "{fix}");

    let settings =
        game_with(&temp, "version = \"0.1.0\"", "version = \"0.1\"").join("isotope.toml");
    let (file, line, fix) = check();
    assert_eq!((&*file, line), ("game/isotope.toml", Some(6)));
    assert_eq!(fix, "write three numbers such as \"1.0.0\"");
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, text.replace("version = \"0.1\"", "")).unwrap();
    assert_eq!(check().2, "add version: three numbers such as \"1.0.0\"");
    let text = text.replace("\"0.1\"", "\"0.1.0\"");
    fs::write(&settings, text.replace("[]", "[\"lifts\"]")).unwrap();
    assert_eq!(check().2, "remove it, or use one of doors");

    let (file, _, fix) = run(
        "create-project",
        json!({ "folder": "game", "author": "Ada" }),
    );
    assert_eq!(
        (&*file, &*fix),
        ("game", "choose another name for the folder")
    );
}

#[test]
fn any_map_of_a_project_can_be_read_but_nothing_else() {
    let temp = Temp::new("maps");
    let folder = game_with(&temp, "[]", "[]");
    fs::write(folder.join("maps/other.map"), "other").unwrap();
    let project = open(&folder, &[]).unwrap();
    assert_eq!(project.read_map("maps/other.map").unwrap(), b"other");
    let long = format!("maps/{}", "x".repeat(60));
    for name in [
        "",
        "other.map",
        "isotope.toml",
        "maps/../isotope.toml",
        "/etc/passwd",
        "maps/\u{1b}[2J",
        &long,
        "maps/gone.map",
    ] {
        let error = project.read_map(name).unwrap_err();
        assert!(!error.to_string().contains(char::is_control), "{error}");
    }
}

#[test]
fn a_project_can_be_in_memory_and_its_files_win_over_packages() {
    let settings: &'static [u8] = VALID.as_bytes();
    let own: &'static [(&str, &[u8])] = vec![
        ("isotope.toml", settings),
        ("maps/start.map", &b"own"[..]),
        ("maps/deep/cave.map", b"cave"),
        ("scripts/b.luau", b"own b"),
        ("item-scripts/key.luau", b"own key"),
    ]
    .leak();
    let other = Embedded(&[
        ("isotope.toml", b"not even settings"),
        ("maps/start.map", b"other"),
        ("scripts/a.luau", b"other a"),
        ("scripts/b.luau", b"other b"),
        ("item-scripts/key.luau", b"other key"),
        ("item-scripts/torch.luau", b"other torch"),
    ]);
    let project = open_from(Box::new(Embedded(own)), vec![package("extra", other)], &[]).unwrap();
    assert_eq!(project.read_start_map().unwrap(), b"own");
    let maps = project.map_names().unwrap();
    assert_eq!(maps, ["maps/deep/cave.map", "maps/start.map"]);
    assert_eq!(project.read_map(&maps[0]).unwrap(), b"cave");
    let (scripts, errors) = project.read_scripts(100);
    // Its own come first, whatever the order of the names.
    let expected = [
        ("scripts/b.luau", "own b"),
        ("packages/extra.package/scripts/a.luau", "other a"),
    ];
    assert_eq!(scripts, expected.map(|(a, b)| (a.into(), b.into())));
    assert!(errors.is_empty());
    let (scripts, errors) = project.read_item_scripts(100);
    let expected = [
        ("item-scripts/key.luau", "own key"),
        (
            "packages/extra.package/item-scripts/torch.luau",
            "other torch",
        ),
    ];
    assert_eq!(scripts, expected.map(|(a, b)| (a.into(), b.into())));
    assert!(errors.is_empty());
    let package_of = |name| project.package_of(name).map(|package| &**package);
    assert_eq!(package_of("scripts/a.luau"), Some("extra"));
    for name in ["scripts/b.luau", "maps/start.map", "scripts/none.luau"] {
        assert_eq!(package_of(name), None, "{name}");
    }

    let without_map = Embedded(&own[..1]);
    let error = open_from(Box::new(without_map), vec![], &[]).unwrap_err();
    assert_eq!((&*error.file, error.line), ("isotope.toml", Some(6)));
}

#[test]
fn the_name_of_a_file_tells_its_package() {
    let checks = [
        ("scripts/a.luau", None, "scripts/a.luau"),
        (
            "packages/City props.package/scripts/a.luau",
            Some("City props"),
            "scripts/a.luau",
        ),
        ("packages/lock.toml", None, "packages/lock.toml"),
        ("packages/a/b", None, "packages/a/b"),
    ];
    for (file, package, name) in checks {
        assert_eq!(project::split_package(file), (package, name));
    }
}

fn package(name: &str, files: Embedded) -> UsedPackage {
    UsedPackage {
        name: FolderName::new(name).unwrap(),
        modules: Vec::new(),
        files: Box::new(files),
    }
}

/// So many scripts, from this number on.
fn scripts(numbers: std::ops::Range<usize>) -> Vec<(&'static str, &'static [u8])> {
    let name = |i| &*format!("scripts/{i:03}.luau").leak();
    numbers.map(|i| (name(i), &b""[..])).collect()
}

#[test]
fn a_package_with_too_many_files_does_not_stop_those_of_the_project() {
    let settings: &[(&str, &[u8])] = &[("isotope.toml", VALID.as_bytes()), ("maps/start.map", b"")];
    let with = |own, packages: Vec<(&str, Vec<_>)>| {
        let own = [settings, &scripts(own)].concat().leak();
        let packages = packages.into_iter();
        let packages = packages.map(|(name, files)| package(name, Embedded(files.leak())));
        open_from(Box::new(Embedded(own)), packages.collect(), &[]).unwrap()
    };
    // Those with the name of an own one don't count, because they are not used.
    let packages = vec![
        ("a", scripts(200..327)),
        ("b", scripts(1..129)),
        ("c", scripts(300..500)),
        ("d", scripts(500..501)),
    ];
    let (files, errors) = with(0..127, packages).read_scripts(100);
    let last: Vec<_> = files[127..].iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(files[0].0, "scripts/000.luau");
    assert_eq!(last, ["packages/d.package/scripts/500.luau"]);
    let errors: Vec<_> = errors.iter().map(|error| &*error.file).collect();
    let expected = ["a", "b", "c"].map(|name| format!("packages/{name}.package/scripts"));
    assert_eq!(errors, expected);
    // Without its own, a package could take the place of one that is missing.
    let (files, errors) = with(0..129, vec![("a", scripts(200..201))]).read_scripts(100);
    assert_eq!((files.len(), errors.len()), (0, 1));

    let maps: Vec<(&str, &[u8])> = (0..1001)
        .map(|i| (&*format!("maps/{i}.map").leak(), &b""[..]))
        .collect();
    assert_eq!(
        with(0..1, vec![("a", maps[1..].to_vec())])
            .map_names()
            .unwrap()
            .len(),
        1001
    );
    let error = with(0..1, vec![("a", maps)]).map_names().unwrap_err();
    assert_eq!(error.file, "packages/a.package/maps");
}

#[test]
fn a_program_must_have_what_the_packages_need() {
    let own = || {
        let files: &'static [(&str, &[u8])] = vec![
            ("isotope.toml", VALID.as_bytes()),
            ("maps/start.map", &b""[..]),
        ]
        .leak();
        Box::new(Embedded(files))
    };
    let open_with = |modules: &[&str]| {
        let mut package = package("props", Embedded(&[]));
        package.modules = vec![Line::new("doors").unwrap()];
        open_from(own(), vec![package], modules)
    };
    open_with(&["doors"]).unwrap();
    let error = open_with(&["lifts"]).unwrap_err();
    assert_eq!(error.file, "packages/props.package");
    assert!(error.message.contains("\"doors\""), "{error}");

    // A program that can't read packages says so instead of playing without them.
    let temp = Temp::new("no-packages");
    let new = "modules = []\npackages = { props = \"1.0.0\" }";
    let folder = game_with(&temp, "modules = []", new);
    let error = open(&folder, &[]).unwrap_err();
    assert!(
        error.message.contains("needs the package \"props\""),
        "{error}"
    );
}

fn new_file(path: &str) -> NewFile {
    NewFile {
        input: "output".into(),
        path: path.into(),
        bytes: b"new".into(),
    }
}

#[test]
fn a_command_writes_only_new_files_in_the_workspace() {
    let temp = Temp::new("output");
    let workspace = Workspace::new(temp.join("projects"), vec![]);
    fs::create_dir_all(temp.join("projects/game")).unwrap();
    let write = |path: &str| workspace.write_new(&[new_file(path)]);
    write("a.png").unwrap();
    write("game/a.png").unwrap();
    assert_eq!(fs::read(temp.join("projects/game/a.png")).unwrap(), b"new");

    fs::write(temp.join("projects/mine.png"), "mine").unwrap();
    let error = write("mine.png").unwrap_err().to_string();
    assert!(error.contains("already exists"), "{error}");
    workspace
        .write_new(&["first.png", "mine.png"].map(new_file))
        .unwrap_err();
    assert!(!temp.join("projects/first.png").exists());
    assert_eq!(fs::read(temp.join("projects/mine.png")).unwrap(), b"mine");
    let absolute = temp.join("b.png");
    for path in [
        "",
        "../b.png",
        "game/../../b.png",
        "gone/b.png",
        "game\\b.png",
        ".git/b.png",
        "con.png",
        "game",
        "a.png/b.png",
        absolute.to_str().unwrap(),
    ] {
        write(path).unwrap_err();
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(&*temp, temp.join("projects/out")).unwrap();
        symlink(&absolute, temp.join("projects/link.png")).unwrap();
        for path in ["out/b.png", "link.png"] {
            write(path).unwrap_err();
        }
    }
    assert!(!absolute.exists());
}

#[test]
fn missing_folders_are_made_only_inside_a_project() {
    let temp = Temp::new("folders");
    let mut workspace = Workspace::new(temp.to_path_buf(), vec![]);
    fs::create_dir_all(temp.join("game")).unwrap();
    let write = |workspace: &Workspace, paths: &[&str]| {
        let files: Vec<_> = paths.iter().map(|path| new_file(path)).collect();
        workspace.write_new_in_folders(&files)
    };
    write(&workspace, &["game/shots/new/a.png", "game/b.png"]).unwrap();
    assert_eq!(fs::read(temp.join("game/shots/new/a.png")).unwrap(), b"new");

    // Nothing stays of a call that fails, and no folder appears beside the projects.
    let error = write(&workspace, &["game/more/deep/c.png", "game/b.png"]).unwrap_err();
    assert!(error.to_string().contains("already exists"), "{error}");
    assert!(!temp.join("game/more").exists());
    write(&workspace, &["other/c.png"]).unwrap_err();
    write(&workspace, &["game/../other/c.png"]).unwrap_err();
    write(&workspace, &["game/b.png/c.png"]).unwrap_err();
    assert!(!temp.join("other").exists());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&*temp, temp.join("game/out")).unwrap();
        write(&workspace, &["game/out/escaped/c.png"]).unwrap_err();
        assert!(!temp.join("escaped").exists());
    }

    fs::write(temp.join("game/isotope.toml"), "").unwrap();
    workspace.limit_to("game").unwrap();
    write(&workspace, &["game/shots/later/d.png"]).unwrap();
    assert!(temp.join("game/shots/later/d.png").is_file());
    write(&workspace, &["elsewhere/d.png"]).unwrap_err();
    assert!(!temp.join("elsewhere").exists());
}

#[test]
fn a_limited_workspace_reaches_only_one_project() {
    let temp = Temp::new("limited");
    for folder in ["game", "other"] {
        run(
            &temp,
            "create-project",
            json!({ "folder": folder, "author": "Ada" }),
        )
        .unwrap();
    }
    fs::write(temp.join("file"), "").unwrap();
    fs::create_dir(temp.join("pictures")).unwrap();
    let list = run(&temp, "list-projects", json!({})).unwrap();
    assert_eq!(list, json!({ "projects": ["game", "other"] }));
    let mut workspace = Workspace::new(temp.to_path_buf(), vec![]);
    for wrong in ["gone", "file", "", ".", "..", "game/maps"] {
        workspace.limit_to(wrong).unwrap_err();
    }
    workspace.open("other").unwrap();
    workspace.limit_to("game").unwrap();
    assert_eq!(workspace.projects().unwrap(), ["game"]);
    workspace.open("game").unwrap();
    let error = workspace.open("other").unwrap_err().to_string();
    assert_eq!(error, "other: is outside the open project");

    let write = |path: &str| workspace.write_new(&[new_file(path)]);
    write("game/a.png").unwrap();
    write("game/maps/a.png").unwrap();
    for path in ["a.png", "other/a.png", "game2/a.png", "game"] {
        write(path).unwrap_err();
    }
    assert!(!temp.join("other/a.png").exists());
}

#[test]
fn a_damaged_layout_is_left_out() {
    let temp = Temp::new("layout");
    let folder = game_with(&temp, "maps/start.map", "maps/start.map");
    let workspace = Workspace::new(temp.to_path_buf(), Vec::new());
    fs::create_dir(folder.join(".isotope")).unwrap();
    let kept = |text: &str| {
        fs::write(folder.join(".isotope/window-layout.toml"), text).unwrap();
        workspace.window_layout("game")
    };
    kept("closed = []\nwindow = \"map\"").unwrap();
    let nested = |depth: usize| {
        let (start, end) = ("{ row = [{ size = 1, part = ", " }] }");
        let (start, end) = (start.repeat(depth), end.repeat(depth));
        format!("closed = []\nwindow = {start}\"map\"{end}")
    };
    kept(&nested(3)).unwrap();
    let deep = format!("closed = []\n[window{}]\n", ".row".repeat(10_000));
    for text in [&nested(1500), &deep, "closed = []\nwindow = { row = [] }"] {
        assert_eq!(kept(text), None);
    }
}

#[cfg(unix)]
#[test]
fn links_cannot_lead_out_of_a_project() {
    use std::os::unix::fs::symlink;
    let temp = Temp::new("links");
    let folder = game_with(&temp, "maps/start.map", "maps/link.map");
    let secret = temp.join("secret");
    fs::write(&secret, VALID).unwrap();
    let check = |name: &str| run(&temp, "check-project", json!({ "folder": name }));
    let refused = |name| {
        let error = check(name).unwrap_err().to_string();
        assert!(error.contains("link"), "{error}");
        assert!(
            !error.contains("secret") && !error.contains("Ada"),
            "{error}"
        );
    };

    let link = folder.join("maps/link.map");
    symlink("start.map", &link).unwrap();
    check("game").unwrap();
    let project = open(&folder, &[]).unwrap();
    fs::remove_file(&link).unwrap();
    symlink(&secret, &link).unwrap();
    refused("game");
    assert!(project.read_start_map().is_err());
    fs::remove_file(&link).unwrap();
    symlink("start.map", &link).unwrap();

    let elsewhere = temp.join("elsewhere");
    fs::rename(folder.join("maps"), &elsewhere).unwrap();
    symlink(&elsewhere, folder.join("maps")).unwrap();
    refused("game");
    fs::remove_file(folder.join("maps")).unwrap();
    fs::rename(&elsewhere, folder.join("maps")).unwrap();
    check("game").unwrap();

    fs::remove_dir(folder.join("models")).unwrap();
    symlink(&*temp, folder.join("models")).unwrap();
    refused("game");
    fs::remove_file(folder.join("models")).unwrap();

    fs::remove_file(folder.join("isotope.toml")).unwrap();
    symlink(&secret, folder.join("isotope.toml")).unwrap();
    refused("game");

    symlink(&folder, temp.join("other")).unwrap();
    refused("other");
    symlink(temp.join("nowhere"), temp.join("dangling")).unwrap();
    let input = json!({ "folder": "dangling", "author": "Ada" });
    run(&temp, "create-project", input).unwrap_err();
    assert!(!temp.join("nowhere").exists());
}

#[cfg(unix)]
#[test]
fn a_pipe_is_refused_without_waiting_for_it() {
    let temp = Temp::new("pipe");
    let folder = game_with(&temp, "maps/start.map", "maps/pipe.map");
    for file in ["maps/pipe.map", "isotope.toml"] {
        let _ = fs::remove_file(folder.join(file));
        let mut mkfifo = std::process::Command::new("mkfifo");
        assert!(mkfifo.arg(folder.join(file)).status().unwrap().success());
        let error = open(&folder, &[]).unwrap_err().to_string();
        assert!(
            error.contains(file) && error.contains("not a file"),
            "{error}"
        );
    }
}

/// Unlike other links on Windows, anyone can make a junction.
#[cfg(windows)]
#[test]
fn junctions_cannot_lead_out_of_a_project() {
    let temp = Temp::new("junctions");
    let folder = game_with(&temp, "[models", "[models");
    let elsewhere = temp.join("elsewhere");
    fs::rename(folder.join("maps"), &elsewhere).unwrap();
    let junction = |link: &Path, target: &Path| {
        let mut mklink = std::process::Command::new("cmd");
        mklink.args(["/C", "mklink", "/J"]).arg(link).arg(target);
        assert!(mklink.output().unwrap().status.success());
    };
    let refused = |name: &str| {
        let error = run(&temp, "check-project", json!({ "folder": name })).unwrap_err();
        assert!(error.to_string().contains("link"), "{error}");
    };
    junction(&folder.join("maps"), &elsewhere);
    refused("game");
    fs::remove_dir(folder.join("maps")).unwrap();
    fs::rename(&elsewhere, folder.join("maps")).unwrap();
    run(&temp, "check-project", json!({ "folder": "game" })).unwrap();
    junction(&temp.join("other"), &folder);
    refused("other");
}

#[test]
fn player_and_machine_settings_have_their_own_files() {
    let temp = Temp::new("user");
    let load_both = || {
        (
            load::<PlayerSettings>(&temp).unwrap(),
            load::<MachineSettings>(&temp).unwrap(),
        )
    };
    assert_eq!(load_both(), Default::default());

    fs::write(
        temp.join("player.toml"),
        "mouse_sensitivity = 5\nuse_hint = false\n[volume]\nmusic = 0",
    )
    .unwrap();
    let program = if cfg!(windows) {
        r"C:\blender.exe"
    } else {
        "/opt/blender"
    };
    let text = format!("renderer = \"soft\"\nblender = '{program}'");
    fs::write(temp.join("machine.toml"), text).unwrap();
    let (player, machine) = load_both();
    assert_eq!((player.mouse_sensitivity, player.use_hint), (5.0, false));
    assert_eq!((player.volume.music, player.volume.effects), (0.0, 1.0));
    assert!(PlayerSettings::default().use_hint);
    assert_eq!(machine.renderer.as_deref(), Some("soft"));
    assert_eq!(machine.blender.as_deref(), Some(program));
    // It could be a program in the folder of a stranger's project.
    for path in ["blender", "./blender", "../blender", ""] {
        fs::write(temp.join("machine.toml"), format!("blender = '{path}'")).unwrap();
        let error = load::<MachineSettings>(&temp).unwrap_err();
        assert!(error.message.contains("expected a full path"), "{error}");
    }

    for value in ["0", "21", "nan", "inf", "\"fast\""] {
        let text = format!("\nmouse_sensitivity = {value}");
        fs::write(temp.join("player.toml"), text).unwrap();
        let error = load::<PlayerSettings>(&temp).unwrap_err();
        assert_eq!(error.line, Some(2));
        assert!(
            error.message.contains("expected a number from 0.1 to 20"),
            "{error}"
        );
    }
    // Neither may come with a project.
    for text in [
        "renderer = \"soft\"",
        "blender = \"/opt/blender\"",
        "mouse_sensitivity = 5",
    ] {
        assert!(error_with(text).message.contains("unknown field"));
    }
}

#[test]
fn changes_of_a_map_are_undone_one_by_one() {
    let temp = Temp::new("steps");
    let folder = game_with(&temp, "maps/start.map", "maps/start.map");
    let workspace = Workspace::new(temp.to_path_buf(), Vec::new());
    let map = "maps/start.map";
    let text = |i: usize| format!("version {i}").into_bytes();
    let now = || fs::read(folder.join(map)).unwrap();
    let change = |to: &[u8]| {
        let old = revision(&now());
        workspace
            .change(FileKind::Map, "game", map, &old, to)
            .unwrap();
    };
    let step = |step| workspace.step(FileKind::Map, "game", map, step);
    for i in 0..=105 {
        change(&text(i));
    }
    // The same text is no change.
    change(&text(105));
    assert_eq!(
        workspace.steps(FileKind::Map, "game", map).unwrap(),
        (100, 0)
    );
    for i in (5..105).rev() {
        assert_eq!(step(Step::Undo).unwrap(), text(i));
        assert_eq!(now(), text(i));
    }
    step(Step::Undo).unwrap_err();
    assert_eq!(step(Step::Redo).unwrap(), text(6));
    // What was undone can't be made again after another change.
    change(b"other");
    step(Step::Redo).unwrap_err();
    assert_eq!(step(Step::Undo).unwrap(), text(6));

    let wrong = workspace.change(FileKind::Map, "game", map, "0123456789abcdef", b"x");
    wrong.unwrap_err();
    assert_eq!(now(), text(6));
}

#[test]
fn a_change_that_was_cut_off_does_not_stop_undo() {
    let temp = Temp::new("cut-off");
    let folder = game_with(&temp, "maps/start.map", "maps/start.map");
    let workspace = Workspace::new(temp.to_path_buf(), Vec::new());
    let map = "maps/start.map";
    let change = |old: &[u8], to: &[u8]| {
        workspace
            .change(FileKind::Map, "game", map, &revision(old), to)
            .unwrap();
    };
    let step = |step| workspace.step(FileKind::Map, "game", map, step);
    let steps = || workspace.steps(FileKind::Map, "game", map).unwrap();
    let history = folder.join(".isotope/history/maps%2Fstart.map");
    let keep = |name: &str, follows: &[u8], old: &[u8]| {
        fs::write(history.join(format!("{name}-{}", revision(follows))), old).unwrap();
    };
    let start = fs::read(folder.join(map)).unwrap();
    change(&start, b"one");

    // Stopped before the change itself, and in the middle of a file.
    keep("undo/000002", b"two", b"one");
    fs::write(folder.join(".isotope/new"), "tw").unwrap();
    assert_eq!(steps(), (1, 0));
    assert_eq!(step(Step::Undo).unwrap(), start);
    assert_eq!(steps(), (0, 1));

    // Stopped after undoing, before the version that was used is gone.
    keep("undo/000001", b"one", &start);
    assert_eq!(steps(), (0, 1));
    let error = step(Step::Undo).unwrap_err().to_string();
    assert!(error.contains("nothing to undo"), "{error}");
    assert_eq!(step(Step::Redo).unwrap(), b"one");
    assert_eq!(step(Step::Undo).unwrap(), start);
    assert_eq!(steps(), (0, 1));
    assert_eq!(step(Step::Redo).unwrap(), b"one");

    // Stopped after a change, before what was undone earlier is gone.
    keep("redo/000001", b"earlier", b"other");
    assert_eq!(steps().1, 0);
    let error = step(Step::Redo).unwrap_err().to_string();
    assert!(error.contains("nothing to redo"), "{error}");

    // Someone else's change is still a reason to refuse.
    fs::write(folder.join(map), "by hand").unwrap();
    let error = step(Step::Undo).unwrap_err().to_string();
    assert!(error.contains("another way"), "{error}");
}

#[cfg(unix)]
#[test]
fn old_versions_of_maps_cannot_lead_out_of_a_project() {
    use std::os::unix::fs::symlink;
    let temp = Temp::new("history-links");
    let folder = game_with(&temp, "maps/start.map", "maps/start.map");
    let workspace = Workspace::new(temp.to_path_buf(), Vec::new());
    let map = "maps/start.map";
    let outside = temp.join("outside");
    fs::create_dir(&outside).unwrap();
    let old = fs::read(folder.join(map)).unwrap();
    let private = folder.join(".isotope");

    symlink(&outside, &private).unwrap();
    let changed = workspace.change(FileKind::Map, "game", map, &revision(&old), b"new");
    changed.unwrap_err();
    assert_eq!(fs::read(folder.join(map)).unwrap(), old);
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    fs::remove_file(&private).unwrap();
    fs::create_dir(&private).unwrap();
    symlink(outside.join("made"), private.join("lock")).unwrap();
    let changed = workspace.change(FileKind::Map, "game", map, &revision(&old), b"new");
    changed.unwrap_err();
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 0);

    fs::remove_file(private.join("lock")).unwrap();
    let secret = temp.join("secret");
    fs::write(&secret, "secret").unwrap();
    let undo = private.join("history/maps%2Fstart.map/undo");
    fs::create_dir_all(&undo).unwrap();
    symlink(&secret, undo.join(format!("000001-{}", revision(&old)))).unwrap();
    workspace
        .step(FileKind::Map, "game", map, Step::Undo)
        .unwrap_err();
    assert_eq!(fs::read(folder.join(map)).unwrap(), old);
}
