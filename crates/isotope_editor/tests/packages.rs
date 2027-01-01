// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Builds and inspects packages with the real program.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// Made by `build-package` on Linux from [`FILES`]. Packages that people already
/// have must stay usable, so replace it only when the format changes.
const FROM_LINUX: &[u8] = include_bytes!("packages/small.package");
const SETTINGS: &str = r#"format = 1
name = "Small things"
version = "1.2.0"
author = "Zoë"
license = "CC-BY-4.0"
engine = "0.1.0"
start_map = "maps/start.map"

[packages]
"wood textures" = "2.0.1"
"#;
const MAP: &str = "isotope-map 1
ambient 255 255 255
spawn at 0 0 0
box min -4 -4 -1  max 4 4 0  texture orange
";
const SCRIPT: &str = "entity_type(\"lantern\", \"Does nothing yet\")\n";
/// One orange pixel.
const PICTURE: &[u8] =
    b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\0\x01\0\0\0\x01\x08\x02\0\0\0\x90wS\xde\
    \0\0\0\x0fIDAT\x78\x01\x01\x04\0\xfb\xff\0\xff\x80\0\x04\x01\x01\x80\xe3\xc2J\xc3\
    \0\0\0\0IEND\xaeB`\x82";
const FILES: &[(&str, &[u8])] = &[
    ("isotope.toml", SETTINGS.as_bytes()),
    ("maps/B.map", MAP.as_bytes()),
    ("maps/start.map", MAP.as_bytes()),
    ("maps/town/é.map", MAP.as_bytes()),
    ("scripts/lamp.luau", SCRIPT.as_bytes()),
    ("textures/orange.png", PICTURE),
];

fn write(folder: &Path, name: &str, bytes: &[u8]) {
    let path = folder.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

/// With the project of [`FILES`] in the folder `small`.
fn agent(test: &str) -> Agent {
    let agent = Agent::new(&format!("packages-{test}"));
    for (name, bytes) in FILES {
        write(&agent.0.join("small"), name, bytes);
    }
    // The package that it needs.
    let wood = agent.0.join("wood");
    let settings = SETTINGS.split("[packages]").next().unwrap();
    let settings = settings.replace("Small things", "wood textures");
    write(
        &wood,
        "isotope.toml",
        settings.replace("1.2.0", "2.0.1").as_bytes(),
    );
    write(&wood, "maps/start.map", MAP.as_bytes());
    let package = packages::build(&wood, &[]).unwrap().bytes;
    fs::write(agent.0.join("wood.package"), package).unwrap();
    agent.done(&[
        "install-package",
        "--folder",
        "small",
        "--package",
        "wood.package",
    ]);
    agent
}

const BUILD: [&str; 5] = [
    "build-package",
    "--folder",
    "small",
    "--output",
    "new.package",
];

fn inspect(agent: &Agent, package: &str) -> (i32, Value) {
    agent.json(&["inspect-package", "--package", package])
}

/// CI runs this on Linux, Windows and macOS.
#[test]
fn a_package_is_the_same_on_every_system() {
    let agent = agent("same");
    let built = agent.done(&BUILD);
    let bytes = fs::read(agent.0.join("new.package")).unwrap();
    assert!(bytes == FROM_LINUX, "another system builds other bytes");
    assert_eq!(built["bytes"], json!(FROM_LINUX.len()));
    assert_eq!(built["left_out"], json!([]));

    fs::write(agent.0.join("linux.package"), FROM_LINUX).unwrap();
    let (code, found) = inspect(&agent, "linux.package");
    let files = FILES.iter();
    let files = files.map(|(name, bytes)| json!({ "name": name, "bytes": bytes.len() }));
    let files: Vec<_> = files.collect();
    assert_eq!(built["files"], json!(files));
    let expected = json!({
        "name": "Small things",
        "version": "1.2.0",
        "author": "Zoë",
        "license": "CC-BY-4.0",
        "engine": "0.1.0",
        "needs": [{ "name": "wood textures", "version": "2.0.1" }],
        "files": files,
        "problems": [],
    });
    assert_eq!((code, found), (0, expected));
}

#[test]
fn a_new_project_can_be_packed() {
    let agent = Agent::new("packages-new");
    agent.create_game();
    // One with a model in its map, which can be in a folder.
    let game = agent.0.join("game");
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    write(&game, "models/yard/drum.glb", drum);
    let map = fs::read_to_string(game.join("maps/start.map")).unwrap();
    let map = map + "\nmodel yard/drum at 2 2 0\n";
    write(&game, "maps/start.map", map.as_bytes());
    let built = agent.done(&[
        "build-package",
        "--folder",
        "game",
        "--output",
        "game.package",
    ]);
    let (_, found) = inspect(&agent, "game.package");
    assert_eq!(found["problems"], json!([]));
    assert_eq!(found["files"], built["files"]);
    let model = json!({ "name": "models/yard/drum.glb", "bytes": drum.len() });
    let files = found["files"].as_array().unwrap();
    assert!(files.contains(&model), "{files:?}");
}

/// As docs/menus.md describes it.
#[test]
fn another_game_can_use_the_menus_of_the_example_as_a_package() {
    let agent = Agent::new("packages-menus");
    agent.create_game();
    let projects = Path::new(env!("CARGO_MANIFEST_DIR")).join("../isotope_game/tests/projects");
    copy(&projects.join("menus"), &agent.0.join("menus"));
    let package = ["--output", "menus.package"];
    agent.done(&[&["build-package", "--folder", "menus"], &package[..]].concat());
    let package = ["--package", "menus.package"];
    agent.done(&[&["install-package", "--folder", "game"], &package[..]].concat());

    let settings = agent.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let play = "[play]\npause_menu = \"pause\"\nloading_menu = \"loading\"\ncontrols = \"usual\"\n";
    fs::write(settings, format!("start_menu = \"main\"\n{text}\n{play}")).unwrap();
    fs::copy(
        agent.0.join("menus/settings.toml"),
        agent.0.join("game/settings.toml"),
    )
    .unwrap();
    // Its own menu takes the place of the one in the package, and still has its look.
    let own = "like = \"main\"\n[[panels]]\nparts = [{ kind = \"button\", text = \"Back\", does = \"back\" }]\n";
    write(&agent.0.join("game"), "menus/credits.toml", own.as_bytes());
    let checked = agent.done(&["check-project", "--folder", "game"]);
    assert_eq!(checked["warnings"], json!([]));

    let game = packages::open(&agent.0.join("game"), &[], &["luau"]).unwrap();
    let (menus, mistakes) = menus::load(Some(&game));
    assert!(mistakes.is_empty(), "{mistakes:?}");
    let (name, controls, mistake) = controls::load(Some(&game), Some("maps/start.map"));
    assert!(mistake.is_none(), "{mistake:?}");
    assert_eq!(name.as_deref(), Some("usual"));
    let own = settings::GameSettings::of(&game).unwrap();
    let settings = settings::Settings::new(own);
    let missing = menus::check(&menus, |needed| match needed {
        menus::Needed::Setting(name) => settings.get(name).is_some(),
        menus::Needed::Action(name) => controls.actions().any(|(own, _)| &**own == name),
        _ => false,
    });
    assert!(missing.is_empty(), "{missing:?}");
    let credits = &menus["credits"];
    assert_eq!(credits.needs().len(), 1, "it is the game's own");
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to),
            false => fs::copy(entry.path(), to).map(drop).unwrap(),
        }
    }
}

#[test]
fn a_project_that_would_not_work_for_others_is_not_packed() {
    let agent = agent("refused");
    let small = agent.0.join("small");
    let refused = || {
        let (code, error) = agent.json(&BUILD);
        assert_eq!(code, 1, "{error}");
        assert!(!agent.0.join("new.package").exists());
        error
    };
    for (line, setting) in [
        ("author = \"Zoë\"\n", "author"),
        ("license = \"CC-BY-4.0\"\n", "license"),
        ("engine = \"0.1.0\"\n", "engine"),
    ] {
        write(
            &small,
            "isotope.toml",
            SETTINGS.replace(line, "").as_bytes(),
        );
        let error = refused();
        assert_eq!(error["file"], "small/isotope.toml");
        let fix = error["fix"].as_str().unwrap();
        assert!(fix.starts_with(&format!("add {setting}")), "{fix}");
    }
    let newer = SETTINGS.replace("0.1.0", "0.10.0");
    write(&small, "isotope.toml", newer.as_bytes());
    let message = refused()["message"].to_string();
    assert!(message.contains("needs Isotope 0.10.0"), "{message}");
    write(&small, "isotope.toml", SETTINGS.as_bytes());

    for (file, bytes, line) in [
        ("maps/bad.map", &b"isotope-map 1\nbax"[..], json!(2)),
        (
            "groups/bad.group",
            b"isotope-group 1\nsky top 1 2 3",
            json!(2),
        ),
        ("materials/bad.toml", b"color = 1\n\nshiny", json!(3)),
        ("models/bad.glb", b"glTF", Value::Null),
        ("scripts/bad.luau", b"\nfunction (", json!(2)),
        ("item-scripts/bad.luau", b"\nfunction (", json!(2)),
        ("textures/bad.png", b"no picture", Value::Null),
        ("view-scripts/bad.luau", b"\nfunction (", json!(2)),
    ] {
        write(&small, file, bytes);
        let error = refused();
        assert_eq!(error["file"], format!("small/{file}"), "{error}");
        assert_eq!(error["line"], line, "{error}");
        fs::remove_file(small.join(file)).unwrap();
    }

    // Not files that the engine reads, so they are not packed and no mistake.
    write(&small, "models/chair.blend", b"for Blender");
    write(&small, "scripts/notes.txt", b"to do");
    let left_out = json!(["models/chair.blend", "scripts/notes.txt"]);
    assert_eq!(agent.done(&BUILD)["left_out"], left_out);
    let first = fs::read(agent.0.join("new.package")).unwrap();
    let (code, error) = agent.json(&BUILD);
    assert_eq!((code, &error["file"]), (1, &json!("new.package")));
    assert_eq!(fs::read(agent.0.join("new.package")).unwrap(), first);
    let zip = ["--folder", "small", "--output", "new.zip"];
    assert_eq!(agent.json(&[&["build-package"], &zip[..]].concat()).0, 2);
}

#[test]
fn damaged_and_hostile_packages_are_refused() {
    let agent = agent("hostile");
    let inspect = |bytes: &[u8]| {
        fs::write(agent.0.join("strange.package"), bytes).unwrap();
        inspect(&agent, "strange.package")
    };
    let half = &FROM_LINUX[..FROM_LINUX.len() / 2];
    let program = [b"\x7fELF", FROM_LINUX].concat();
    for bytes in [b"", half, &program, &[FROM_LINUX, b"more"].concat()] {
        let (code, error) = inspect(bytes);
        assert_eq!(code, 1, "{error}");
        assert_eq!(
            error["file"].as_str().unwrap().find("strange.package"),
            Some(0)
        );
    }

    // Damage inside a file, with the list as it was.
    let mut damaged = FROM_LINUX.to_vec();
    let middle = damaged.windows(4).position(|at| at == b"IDAT").unwrap();
    damaged[middle] ^= 1;
    let (code, found) = inspect(&damaged);
    assert_eq!(code, 0, "{found}");
    let problems = found["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 1, "{found}");
    assert_eq!(problems[0]["file"], "textures/orange.png");
    let message = problems[0]["message"].as_str().unwrap();
    assert!(message.contains("damaged"), "{message}");

    // A sound package whose files do not work, as only another program builds it.
    let small = agent.0.join("small");
    write(&small, "maps/town/é.map", b"isotope-map 1\nbax");
    write(&small, "models/bad.glb", b"glTF\x02\0\0\0\xff\xff\xff\xff");
    // The last one, because it leaves no time for others.
    write(&small, "scripts/z-endless.luau", b"while true do end");
    let bytes = packages::build(&small, &["luau"]).unwrap().bytes;
    let (code, found) = inspect(&bytes);
    assert_eq!(code, 0, "{found}");
    let problems = found["problems"].as_array().unwrap().iter();
    let files: Vec<_> = problems.map(|p| p["file"].as_str().unwrap()).collect();
    assert_eq!(
        files,
        [
            "maps/town/é.map",
            "models/bad.glb",
            "scripts/z-endless.luau"
        ]
    );
}
