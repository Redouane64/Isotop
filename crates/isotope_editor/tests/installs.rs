// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Installs and removes packages with the real program.

mod agent;

use agent::Agent;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

/// The lantern of the package `props`, which plays its own sound.
const LAMP: &str = "entity_type(\"lantern\", \"Theirs\")\n\nfunction used(self)\n    play_sound(\"click\", self)\nend\n";

fn write(agent: &Agent, name: &str, text: impl AsRef<[u8]>) {
    let path = agent.0.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

/// The default player, with a marker in an animation that the text file
/// doesn't name.
fn player_with_a_marker(name: &str) -> Vec<u8> {
    let player = include_bytes!("../../../test-files/models/player.glb");
    let mut importers = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let mut model = model_gltf::import(player, &importers.take().unwrap()).unwrap();
    let animations = &mut model.skeleton.as_mut().unwrap().animations;
    let walk = animations.iter_mut().find(|a| a.name == "walk").unwrap();
    walk.events = vec![assets::Event {
        at: 0.0,
        name: name.into(),
    }];
    model_gltf::write(&model, None)
}

/// Writes `NAME.package`, with the start map of a new project and these files.
fn package(agent: &Agent, name: &str, version: &str, files: &[(&str, &str)]) {
    let folder = format!("{name}-{version}");
    let create = ["create-project", "--folder", &folder, "--author", "Zoë"];
    agent.done(&[&create[..], &["--name", name]].concat());
    let settings = format!("{folder}/isotope.toml");
    let text = fs::read_to_string(agent.0.join(&settings)).unwrap();
    assert!(text.contains("version = \"0.1.0\""));
    let version = format!("version = \"{version}\"");
    write(
        agent,
        &settings,
        text.replace("version = \"0.1.0\"", &version),
    );
    for (file, text) in files {
        write(agent, &format!("{folder}/{file}"), text);
    }
    // Without the checks of `build-package`, as a stranger can.
    let bytes = packages::build(&agent.0.join(folder), &["luau"])
        .unwrap()
        .bytes;
    fs::write(agent.0.join(format!("{name}.package")), bytes).unwrap();
}

const PROPS: &[(&str, &str)] = &[
    ("materials/bark.toml", "texture = \"crate\"\n"),
    ("scripts/lamp.luau", LAMP),
    ("sounds/click.wav", "never read here"),
];

fn install(agent: &Agent, name: &str) -> (i32, Value) {
    let file = format!("{name}.package");
    agent.json(&["install-package", "--folder", "game", "--package", &file])
}

fn list(agent: &Agent, folder: &str) -> Value {
    agent.done(&["list-packages", "--folder", folder])["packages"].take()
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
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
fn item_scripts_of_packages_are_found_and_checked() {
    let agent = Agent::new("installs-items");
    agent.create_game();
    let torch = ("item-scripts/torch.luau", "function step(now) end");
    package(&agent, "tools", "1.0.0", &[torch]);
    assert_eq!(install(&agent, "tools").0, 0);
    let remove = ["remove-package", "--folder", "game", "--package", "tools"];
    let give = "entity_type(\"chest\", \"Gives a torch\")\nlocal ITEM = \"torch\"\n";
    write(&agent, "game/scripts/chest.luau", give);
    let (code, error) = agent.json(&remove);
    assert_eq!(code, 3, "{error}");
    let used = "scripts/chest.luau, line 2: item-scripts/torch.luau";
    assert!(error["message"].as_str().unwrap().contains(used), "{error}");

    let broken = ("item-scripts/lamp.luau", "\nfunction (");
    package(&agent, "broken", "1.0.0", &[broken]);
    let (code, error) = install(&agent, "broken");
    assert_eq!((code, &error["line"]), (1, &json!(2)), "{error}");
    assert!(
        error["file"].as_str().unwrap().ends_with(broken.0),
        "{error}"
    );
}

/// The type `name` in the project, by its description.
fn entity_type(agent: &Agent, folder: &str, name: &str) -> Option<String> {
    let found = agent.done(&["list-entity-types", "--folder", folder]);
    assert_eq!(found["mistakes"], json!([]));
    let mut types = found["types"].as_array().unwrap().iter();
    let found = types.find(|found| found["name"] == name)?;
    Some(found["description"].as_str().unwrap().into())
}

const MAP: &str = "isotope-map 1
ambient 255 255 255
spawn at 0 0 0
box min -4 -4 -1  max 4 4 0  texture bark
entity lantern  name one
";

#[test]
fn a_colleague_gets_the_same_packages_and_a_changed_one_is_refused() {
    let agent = Agent::new("installs-colleague");
    agent.create_game();
    package(&agent, "props", "1.2.0", PROPS);
    let (code, installed) = install(&agent, "props");
    let expected = json!({
        "name": "props",
        "version": "1.2.0",
        "replaced": null,
        "author": "Zoë",
        "license": "All rights reserved",
        "from": null,
        "file": "game/packages/props.package",
        "also_installed": [],
    });
    assert_eq!((code, installed), (0, expected));
    write(&agent, "game/maps/start.map", MAP);
    let warnings = |folder| {
        agent.done(&["compile-map", "--folder", folder, "--quality", "preview"])["warnings"].take()
    };
    assert_eq!(warnings("game"), json!([]));

    // What Git would bring to someone else.
    copy(&agent.0.join("game"), &agent.0.join("theirs"));
    let _ = fs::remove_dir_all(agent.0.join("theirs/.isotope"));
    assert_eq!(list(&agent, "theirs"), list(&agent, "game"));
    let listed = list(&agent, "theirs");
    assert_eq!(listed[0]["version"], "1.2.0");
    assert_eq!(listed[0]["problem"], Value::Null);
    assert_eq!(warnings("theirs"), json!([]));

    package(&agent, "other", "1.0.0", &[]);
    fs::copy(
        agent.0.join("other.package"),
        agent.0.join("theirs/packages/props.package"),
    )
    .unwrap();
    for command in ["check-project", "compile-map"] {
        let (code, error) = agent.json(&[command, "--folder", "theirs"]);
        assert_eq!(
            (code, &error["file"]),
            (1, &json!("theirs/packages/props.package"))
        );
        let message = error["message"].as_str().unwrap();
        assert!(
            message.contains("not the file that was installed"),
            "{message}"
        );
    }
    let problem = &list(&agent, "theirs")[0]["problem"];
    assert_eq!(problem["file"], "theirs/packages/props.package");
}

#[test]
fn removing_lists_what_uses_the_package() {
    let agent = Agent::new("installs-remove");
    agent.create_game();
    let remove = ["remove-package", "--folder", "game", "--package", "props"];
    package(&agent, "props", "1.0.0", PROPS);
    assert_eq!(install(&agent, "props").0, 0);
    assert_eq!(agent.done(&remove), json!({ "used_by": [] }));
    assert_eq!(agent.json(&remove).0, 1);

    assert_eq!(install(&agent, "props").0, 0);
    write(&agent, "game/maps/start.map", MAP);
    let script = "entity_type(\"bell\", \"Rings\")\n\nfunction used(self)\n    \
        play_sound('click', self)\nend\n";
    write(&agent, "game/scripts/bell.luau", script);
    let (code, error) = agent.json(&remove);
    assert_eq!(
        (code, &error["error"]),
        (3, &json!("needs_confirmation")),
        "{error}"
    );
    let message = error["message"].as_str().unwrap();
    let users = [
        "maps/start.map, line 4: materials/bark.toml",
        "maps/start.map, line 5: the entity type lantern",
        "scripts/bell.luau, line 4: sounds/click.wav",
    ];
    assert!(message.ends_with(&users.join("; ")), "{message}");
    assert_eq!(list(&agent, "game").as_array().unwrap().len(), 1);
    // A group is a part of a map that can be placed again.
    let group = "isotope-group 1\nentity lantern\nentity bell  sound click\n";
    write(&agent, "game/groups/lights.group", group);
    let (_, error) = agent.json(&remove);
    let message = error["message"].as_str().unwrap();
    for user in ["2: the entity type lantern", "3: sounds/click.wav"] {
        let user = format!("groups/lights.group, line {user}");
        assert!(message.contains(&user), "{message}");
    }
    // More than anything lists. That must not keep the package in the project.
    for i in 0..1000 {
        write(&agent, &format!("game/groups/{i}.group"), group);
    }
    let (code, error) = agent.json(&remove);
    assert_eq!(code, 3, "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("groups: something unknown"), "{message}");
    fs::remove_dir_all(agent.0.join("game/groups")).unwrap();
    write(&agent, "game/maps/broken.map", "isotope-map 1\nbax");
    let (_, error) = agent.json(&remove);
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("maps/broken.map, line 2: something unknown"),
        "{message}"
    );
    fs::remove_file(agent.0.join("game/maps/broken.map")).unwrap();

    let removed = agent.done(&[&remove[..], &["--confirm"]].concat());
    assert_eq!(removed["used_by"].as_array().unwrap().len(), users.len());
    assert_eq!(list(&agent, "game"), json!([]));
    assert!(!agent.0.join("game/packages").exists());
    agent.done(&["check-project", "--folder", "game"]);

    // One that does not open can be repaired in this way too.
    write(&agent, "game/maps/start.map", MAP);
    assert_eq!(install(&agent, "props").0, 0);
    fs::remove_file(agent.0.join("game/packages/props.package")).unwrap();
    let (code, error) = agent.json(&remove);
    assert_eq!(code, 3, "{error}");
    assert!(
        error["message"].as_str().unwrap().contains("is missing"),
        "{error}"
    );
    agent.done(&[&remove[..], &["--confirm"]].concat());
    agent.done(&["check-project", "--folder", "game"]);
}

#[test]
fn the_project_wins_and_packages_that_do_not_fit_are_refused() {
    let agent = Agent::new("installs-wins");
    agent.create_game();
    // Its name comes last, so that only the rule can make it win.
    let own = LAMP.replace("Theirs", "Own");
    write(&agent, "game/scripts/z.luau", &own);
    package(&agent, "props", "1.0.0", PROPS);
    assert_eq!(install(&agent, "props").0, 0);
    assert_eq!(
        entity_type(&agent, "game", "lantern").as_deref(),
        Some("Own")
    );
    fs::remove_file(agent.0.join("game/scripts/z.luau")).unwrap();
    assert_eq!(
        entity_type(&agent, "game", "lantern").as_deref(),
        Some("Theirs")
    );

    let settings = fs::read(agent.0.join("game/isotope.toml")).unwrap();
    let refused = |name: &str| {
        let (code, error) = install(&agent, name);
        assert_eq!(code, 1, "{error}");
        assert_eq!(
            fs::read(agent.0.join("game/isotope.toml")).unwrap(),
            settings
        );
        assert_eq!(list(&agent, "game").as_array().unwrap().len(), 1);
        error
    };
    // The same type in another file. Either could come first.
    for name in ["lamps", "zoo"] {
        package(&agent, name, "1.0.0", &[("scripts/other.luau", LAMP)]);
        let error = refused(name);
        let text = format!("{} {}", error["file"], error["message"]);
        for package in ["props", name] {
            assert!(
                text.contains(&format!("packages/{package}.package/scripts/")),
                "{text}"
            );
        }
    }
    package(
        &agent,
        "endless",
        "1.0.0",
        &[("scripts/x.luau", "while true do end")],
    );
    assert_eq!(refused("endless")["file"], "endless.package/scripts/x.luau");
    // Too many for the lists of the editor.
    let many: Vec<_> = (0..=1000).map(|i| format!("groups/{i}.group")).collect();
    let many = many
        .iter()
        .map(|name| (&**name, "isotope-group 1\nentity lantern\n"));
    package(&agent, "many", "1.0.0", &many.collect::<Vec<_>>());
    assert_eq!(refused("many")["file"], "game/packages/many.package/groups");
    // Walls with the project's own picture would suddenly look different.
    write(&agent, "game/textures/moss.png", "never read here");
    let material = ("materials/moss.toml", "texture = \"crate\"\n");
    package(&agent, "moss", "1.0.0", &[material]);
    let error = refused("moss");
    assert_eq!(error["file"], "moss.package/materials/moss.toml");
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("textures/moss.png")
    );
    fs::write(agent.0.join("text.package"), "not a package").unwrap();
    assert_eq!(refused("text")["file"], "text.package");
    // With a material of its own, the project wins as usual.
    write(&agent, "game/materials/moss.toml", "texture = \"moss\"\n");
    assert_eq!(install(&agent, "moss").0, 0);
    // Another name, also on Windows, which finds this file by the name `fern.png`.
    write(&agent, "game/textures/Fern.png", "never read here");
    let material = ("materials/fern.toml", "texture = \"crate\"\n");
    package(&agent, "fern", "1.0.0", &[material]);
    assert_eq!(install(&agent, "fern").0, 0);
}

#[test]
fn a_package_names_the_packages_of_its_project_and_does_not_contain_them() {
    let agent = Agent::new("installs-nested");
    agent.create_game();
    package(&agent, "props", "1.0.0", PROPS);
    assert_eq!(install(&agent, "props").0, 0);
    write(&agent, "game/maps/start.map", MAP);
    let build = [
        "build-package",
        "--folder",
        "game",
        "--output",
        "game.package",
    ];
    let built = agent.done(&build);
    let files: Vec<_> = built["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| &f["name"])
        .collect();
    assert_eq!(files, ["isotope.toml", "maps/start.map"]);
    let found = agent.done(&["inspect-package", "--package", "game.package"]);
    assert_eq!(
        found["needs"],
        json!([{ "name": "props", "version": "1.0.0" }])
    );

    // Whoever uses it needs the other one first.
    agent.done(&["create-project", "--folder", "new", "--author", "Bob"]);
    let install = |file| agent.json(&["install-package", "--folder", "new", "--package", file]);
    let (code, error) = install("game.package");
    // The other one is there too, so it can be installed with it.
    assert_eq!(code, 3, "{error}");
    fs::rename(
        agent.0.join("props.package"),
        agent.0.join("game/props.package"),
    )
    .unwrap();
    let (code, error) = install("game.package");
    assert_eq!(code, 1);
    assert_eq!(error["fix"], "install \"props\" 1.0.0 first");
    assert_eq!(install("game/props.package").0, 0);
    let (code, installed) = install("game.package");
    assert_eq!(code, 0, "{installed}");
}

#[test]
fn a_map_of_a_package_is_only_changed_in_a_copy() {
    let agent = Agent::new("installs-maps");
    agent.create_game();
    package(&agent, "arena", "1.0.0", &[("maps/arena.map", MAP)]);
    assert_eq!(install(&agent, "arena").0, 0);
    let arena = ["--folder", "game", "--map", "maps/arena.map"];
    let edit = || {
        let found = agent.done(&[&["read-map"], &arena[..]].concat());
        let revision = found["revision"].as_str().unwrap();
        let edits = r#"[{ "line": 2, "remove": 1 }]"#;
        let edit = [
            &["edit-map"],
            &arena[..],
            &["--revision", revision, "--edits", edits],
        ];
        agent.json(&edit.concat())
    };
    let (code, error) = edit();
    assert_eq!(code, 1, "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(
        message.contains("belongs to the package \"arena\""),
        "{message}"
    );
    let lines = json!(MAP.lines().collect::<Vec<_>>()).to_string();
    agent.done(&[&["create-map"], &arena[..], &["--lines", &lines]].concat());
    assert_eq!(edit().0, 0);
}

#[test]
fn assets_are_listed_with_where_they_come_from_and_whether_they_are_used() {
    let agent = Agent::new("installs-assets");
    agent.create_game();
    package(&agent, "props", "1.0.0", PROPS);
    assert_eq!(install(&agent, "props").0, 0);
    let map = format!(
        "{MAP}box min 0 0 5  max 1 1 6  texture gone\n\
         box min 0 0 7  max 1 1 8  texture gone\nentity music  track Theme\n"
    );
    write(&agent, "game/maps/start.map", &map);
    write(&agent, "game/materials/ice.toml", "texture = \"frost\"\n");
    write(&agent, "game/materials/bricks.toml", "texture = \"wall\"\n");
    write(&agent, "game/textures/wall.png", "never read here");
    write(&agent, "game/textures/notes.txt", "not a texture");
    write(&agent, "game/sounds/bell.wav", "never read here");
    write(&agent, "game/sounds/button.wav", "never read here");
    write(&agent, "game/sounds/hum.wav", "never read here");
    write(&agent, "game/scripts/bell.luau", "play_sound('bell')\n");
    let animations = "[moves.run]\nevents = [{ at = 0, sound = \"steps\" }]\n";
    write(&agent, "game/models/player.animations.toml", animations);
    write(&agent, "game/sounds/chime.wav", "never read here");
    write(&agent, "game/sounds/clang.wav", "never read here");
    let surface = "[sounds]\nhit = \"clang\"\nstep = \"creak\"\n";
    write(&agent, "game/surfaces/wood.toml", surface);
    write(
        &agent,
        "game/models/player.glb",
        player_with_a_marker("chime"),
    );

    let list = |more: &[&str]| agent.done(&[&["list-assets", "--folder", "game"], more].concat());
    let all = list(&[]);
    let found = |kind: &str, name: &str| {
        let mut assets = all["assets"].as_array().unwrap().iter();
        let asset = assets.find(|asset| asset["kind"] == kind && asset["name"] == name);
        let asset = asset.unwrap_or_else(|| panic!("no {kind} {name} in {all}"));
        let text = |field: &str| asset[field].as_str().map(String::from);
        (
            text("file"),
            text("package"),
            asset["used"].as_bool().unwrap(),
        )
    };
    let own = |file: &str, used| (Some(file.to_owned()), None, used);
    let theirs = |file: &str, used| (Some(file.to_owned()), Some("props".to_owned()), used);
    assert_eq!(
        found("material", "bark"),
        theirs("materials/bark.toml", true)
    );
    assert_eq!(found("material", "ice"), own("materials/ice.toml", false));
    assert_eq!(found("texture", "wall"), own("textures/wall.png", true));
    // By the material in the package.
    assert_eq!(found("texture", "crate"), (None, None, true));
    assert_eq!(found("texture", "metal"), (None, None, false));
    // The package has the script that plays it.
    assert_eq!(found("sound", "click"), theirs("sounds/click.wav", true));
    assert_eq!(found("sound", "bell"), own("sounds/bell.wav", true));
    // The game plays this one by itself.
    assert_eq!(found("sound", "button"), own("sounds/button.wav", true));
    // A marker of the model.
    assert_eq!(found("sound", "chime"), own("sounds/chime.wav", true));
    // Only a surface names it.
    assert_eq!(found("sound", "clang"), own("sounds/clang.wav", true));
    assert_eq!(found("sound", "hum"), own("sounds/hum.wav", false));
    assert_eq!(all["count"], all["assets"].as_array().unwrap().len());
    assert!(!all.to_string().contains("notes"), "{all}");

    let missing = json!([
        { "kind": "music", "file": "music/Theme.ogg", "used_by": "maps/start.map", "line": 8 },
        { "kind": "sound", "file": "sounds/creak.wav",
          "used_by": "surfaces/wood.toml", "line": null },
        { "kind": "sound", "file": "sounds/steps.wav",
          "used_by": "models/player.animations.toml", "line": null },
        { "kind": "texture", "file": "textures/frost.png",
          "used_by": "materials/ice.toml", "line": null },
        { "kind": "texture", "file": "textures/gone.png", "used_by": "maps/start.map", "line": 6 },
    ]);
    assert_eq!(all["missing"], missing);
    assert_eq!(all["mistakes"], json!([]));

    let some = list(&["--kind", "sound", "--contains", "B", "--skip", "1"]);
    assert_eq!(some["count"], 2);
    let names = some["assets"].as_array().unwrap().iter();
    assert_eq!(names.map(|a| &a["name"]).collect::<Vec<_>>(), ["button"]);
    assert_eq!(some["missing"], json!([]));

    write(&agent, "game/maps/broken.map", "isotope-map 1\nbax");
    let mistake = &list(&[])["mistakes"][0];
    assert_eq!(mistake["file"], "game/maps/broken.map");
    assert_eq!(mistake["line"], 2);

    for i in 0..1001 {
        write(&agent, &format!("game/sounds/{i}.wav"), "");
    }
    let many = list(&["--kind", "sound"]);
    assert_eq!(many["count"], 1007);
    assert_eq!(many["assets"].as_array().unwrap().len(), 1000);
    let (code, error) = agent.json(&["list-assets", "--folder", "gone"]);
    assert_eq!((code, &error["error"]), (1, &json!("failed")), "{error}");
}

#[test]
fn files_that_cannot_be_read_are_mistakes_and_hide_nothing_else() {
    let agent = Agent::new("installs-unreadable");
    agent.create_game();
    package(&agent, "props", "1.0.0", PROPS);
    assert_eq!(install(&agent, "props").0, 0);
    let broken = |name: &str| {
        let path = agent.0.join("game").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"play_sound(\"click\") -- \xff").unwrap();
    };
    broken("scripts/bell.luau");
    broken("item-scripts/bell.luau");
    broken("view-scripts/bell.luau");
    // Longer than a map may be.
    let map = fs::File::create(agent.0.join("game/maps/long.map")).unwrap();
    map.set_len(1 << 30).unwrap();

    let expected = [
        "maps/long.map",
        "scripts/bell.luau",
        "item-scripts/bell.luau",
        "view-scripts/bell.luau",
    ];
    let mistakes = agent.done(&["list-assets", "--folder", "game"])["mistakes"].take();
    let files = mistakes
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["file"].as_str().unwrap());
    let in_game = expected.map(|file| format!("game/{file}"));
    assert_eq!(files.collect::<Vec<_>>(), in_game);

    let (_, error) = agent.json(&["remove-package", "--folder", "game", "--package", "props"]);
    assert_eq!(error["error"], "needs_confirmation", "{error}");
    let error = error.to_string();
    assert!(expected.iter().all(|file| error.contains(file)), "{error}");
}
