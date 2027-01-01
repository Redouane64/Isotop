// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Exports a project with the real server program, starts the result and joins it.

mod running;

use commands::Call;
use content::Maps;
use game_client::session::Session;
use physics_api::Command as Input;
use running::{command, connect, start};
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const EXAMPLE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../isotope_game/tests/projects/range"
);
const SECRET: &str = "a secret of the author";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        match entry.file_type().unwrap().is_dir() {
            true => copy(&entry.path(), &to),
            false => drop(fs::copy(entry.path(), to).unwrap()),
        }
    }
}

fn export(workspace: &Path, output: &str) -> Result<Value, commands::Error> {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let mut context = isotope_editor::context(workspace.into());
    let input =
        json!({ "folder": "game", "output": output, "server": true, "programs": "programs" });
    let call = Call {
        command: "export-game",
        input,
        confirmed: false,
    };
    commands.run(&mut context, call)
}

fn has(bytes: &[u8], text: &str) -> bool {
    bytes
        .windows(text.len())
        .any(|part| part == text.as_bytes())
}

#[test]
fn an_exported_server_runs_and_players_join_it() {
    let temp = Temp(std::env::temp_dir().join(format!("isotope-exported-{}", std::process::id())));
    let game = temp.0.join("game");
    copy(EXAMPLE.as_ref(), &game);
    for secret in [
        ".env",
        ".git/config",
        ".isotope/a",
        "plan.txt",
        "maps/b.txt",
    ] {
        let path = game.join(secret);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, SECRET).unwrap();
    }
    // Only players need music.
    let music = game.join("music/a.ogg");
    fs::create_dir(music.parent().unwrap()).unwrap();
    fs::write(music, include_bytes!("../../music_ogg/tests/beep.ogg")).unwrap();
    // Players bump into it, so the server has to know its shape.
    let map = game.join("maps/start.map");
    let text = fs::read_to_string(&map).unwrap();
    fs::write(&map, format!("{text}\nmodel drum at -2 4 0\n")).unwrap();
    fs::create_dir_all(game.join("models")).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(game.join("models/drum.glb"), drum).unwrap();
    // What a player has.
    let players = temp.0.join("players");
    copy(&game, &players);
    let programs = temp.0.join("programs");
    fs::create_dir(&programs).unwrap();
    fs::write(programs.join("notes.txt"), "nothing to run").unwrap();
    let error = export(&temp.0, "a").unwrap_err().to_string();
    assert!(error.contains("no isotope-server for"), "{error}");
    fs::copy(
        env!("CARGO_BIN_EXE_isotope-server"),
        programs.join("another name"),
    )
    .unwrap();

    let made = export(&temp.0, "a").unwrap();
    assert!(export(&temp.0, "a").is_err());
    export(&temp.0, "b").unwrap();
    let mut bytes = 0;
    for file in made["files"].as_array().unwrap() {
        let name = file["name"].as_str().unwrap();
        let [first, second] = ["a", "b"].map(|output| fs::read(temp.0.join(output).join(name)));
        let first = first.unwrap();
        assert!(first == second.unwrap(), "{name}");
        assert_eq!(file["bytes"], first.len());
        // The editor has this, and nothing else may.
        assert!(!has(&first, "io.modelcontextprotocol"));
        assert!(!has(&first, SECRET));
        bytes += first.len();
    }
    assert!(bytes > 0);
    let left_out = made["left_out"].as_array().unwrap();
    assert!(left_out.contains(&json!("maps/b.txt")), "{left_out:?}");
    let content = made["content"].as_array().unwrap().iter();
    let content: Vec<_> = content.map(|file| file["name"].as_str().unwrap()).collect();
    assert!(content.contains(&"maps/start.map") && content.contains(&"item-scripts/pistol.luau"));
    assert!(content.contains(&"models/drum.glb"));
    // Scripts there hear of the game's own actions, whose names are in this file.
    assert!(content.contains(&"controls/usual.toml"));
    for folder in ["music", "textures", "derived", "view-scripts"] {
        assert!(!content.iter().any(|name| name.starts_with(folder)));
    }

    // Nobody needs the project any more.
    let project = project::open(&players, &modules::names(isotope_editor::MODULES));
    fs::remove_dir_all(&game).unwrap();
    let program = match () {
        _ if cfg!(windows) => "a/Range server.exe",
        _ if cfg!(target_os = "macos") => "a/Range server.app/Contents/MacOS/Range server",
        _ => "a/Range server",
    };
    let program = temp.0.join(program);
    let folder = temp.0.join("elsewhere");
    fs::create_dir(&folder).unwrap();
    let print = |argument| {
        let output = command(&program, &folder).arg(argument).output().unwrap();
        (
            output.status.success(),
            String::from_utf8([output.stdout, output.stderr].concat()).unwrap(),
        )
    };
    let (_, help) = print("--help");
    assert!(help.starts_with("Server of Range 0.1.0"), "{help}");
    assert!(!help.contains("--project") && !help.contains("Isotope"));
    assert!(help.contains("--cheats"));
    let (is_done, refusal) = print("--project");
    assert!(!is_done && refusal.contains("unknown option"), "{refusal}");
    let (_, licenses) = print("--licenses");
    assert!(licenses.contains("Redhouane Sobaihi") && licenses.contains("The Isotope project"));
    let beside = fs::read_to_string(temp.0.join("a/LICENSES.txt")).unwrap();
    assert_eq!(licenses.trim_end(), beside.trim_end());

    let (server, address) = start(&program, &folder, &[]);
    let user = if cfg!(target_os = "macos") {
        "settings/Library/Application Support/Isotope/games"
    } else if cfg!(windows) {
        "settings/Isotope/games"
    } else {
        "settings/isotope/games"
    };
    let mut games = fs::read_dir(folder.join(user)).unwrap();
    let game = games.next().unwrap().unwrap().path();
    let maps = Maps {
        project: Some(project.unwrap()),
    };
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let assets = maps.assets(registry.take().unwrap());
    // The player only gets in if both agree on what the model stops.
    let load_map = move |name: &str| {
        let loaded = maps.load(map_text::FORMAT, physics_classic::BACKEND, &assets, name)?;
        assert_eq!(loaded.map.models[0].brushes.len(), 1);
        Ok((loaded.map, loaded.checksum))
    };
    let mut player = Session::new(
        connect(&game, address),
        address,
        physics_classic::BACKEND,
        Box::new(load_map),
    )
    .unwrap();
    let start = Instant::now();
    while player.player().is_none() {
        assert!(start.elapsed() < Duration::from_secs(60), "nobody joined");
        player.update(start.elapsed(), Input::default()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(server);
    // The log and the key are where a player may write, not where the program was started.
    assert!(!folder.join("logs").exists() && !folder.join("server.key").exists());
    assert!(fs::read_dir(game.join("logs")).unwrap().next().is_some());
}
