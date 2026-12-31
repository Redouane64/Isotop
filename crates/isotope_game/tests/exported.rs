// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Exports a project with the real game program, and looks at the result as far as that
//! goes without a screen.

use assets::Assets;
use commands::Call;
use content::Maps;
use game_client::loading::Contents;
use isotope_game::MODULES;
use map_build::{Quality, Settings};
use packages::Content;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(workspace: &Path, command: &str, input: Value) -> Result<Value, commands::Error> {
    let mut registry = modules::assemble(isotope_editor::MODULES).unwrap();
    let commands = isotope_editor::commands(&mut registry).unwrap();
    let mut context = isotope_editor::context(workspace.into());
    let call = Call {
        command,
        input,
        confirmed: false,
    };
    commands.run(&mut context, call)
}

/// Whether the map can be loaded without calculating its light.
fn has_light(maps: &Maps) -> bool {
    let mut registry = modules::assemble(MODULES).unwrap();
    let (format, physics) = (registry.take().unwrap(), registry.take().unwrap());
    let (map, _) = maps.load(format, physics, maps.start()).unwrap();
    let files = maps.project.as_ref().unwrap().files().clone();
    let assets = Assets::new(vec![Box::new(files)], registry.take().unwrap(), None);
    // The first fifth is for the textures.
    let settings = Settings::new(Quality::Full);
    Contents::load(&map, &assets, settings, |share| share <= 0.2).is_ok()
}

#[test]
fn an_exported_game_has_its_name_its_icon_and_its_light() {
    let name = format!("isotope-exported-game-{}", std::process::id());
    let temp = Temp(std::env::temp_dir().join(name));
    fs::create_dir_all(temp.0.join("programs")).unwrap();
    let program = env!("CARGO_BIN_EXE_isotope-game");
    fs::copy(program, temp.0.join("programs/a")).unwrap();
    let new = json!({ "folder": "game", "author": "Zoë", "name": "Über Game", "license": "CC0" });
    run(&temp.0, "create-project", new).unwrap();
    let settings = temp.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, format!("icon = \"icon.png\"\n{text}")).unwrap();
    let save_icon = |size: u32| {
        let file = fs::File::create(temp.0.join("game/icon.png")).unwrap();
        let mut encoder = png::Encoder::new(file, size, size);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        let pixels = vec![200; (size * size * 4) as usize];
        writer.write_image_data(&pixels).unwrap();
    };

    let input = json!({ "folder": "game", "output": "out", "programs": "programs" });
    let export = || run(&temp.0, "export-game", input.clone());
    for wrong in ["a missing file", "a wrong size"] {
        let error = format!("{:?}", export().unwrap_err());
        assert!(error.contains("icon"), "{wrong}: {error}");
        assert!(!temp.0.join("out").exists());
        save_icon(48);
    }
    save_icon(64);
    let made = export().unwrap();
    assert_eq!(made["left_out"], json!([]));

    let (program, content) = match () {
        _ if cfg!(windows) => ("out/Über Game.exe", "out/Über Game.exe"),
        _ if cfg!(target_os = "macos") => (
            "out/Über Game.app/Contents/MacOS/Über Game",
            "out/Über Game.app/Contents/Resources/content",
        ),
        _ => ("out/Über Game", "out/Über Game"),
    };
    let print = |argument| {
        let mut command = Command::new(temp.0.join(program));
        let output = command.current_dir(&temp.0).arg(argument).output().unwrap();
        String::from_utf8([output.stdout, output.stderr].concat()).unwrap()
    };
    // A game has no console on Windows, but whoever asks still gets the text.
    let help = print("--help");
    assert!(help.starts_with("Über Game 0.1.0"), "{help}");
    assert!(!help.contains("--project") && !help.contains("isotope"));
    let licenses = print("--licenses");
    for text in [
        "Redhouane Sobaihi",
        "Über Game 0.1.0",
        "By Zoë\nLicense: CC0",
    ] {
        assert!(licenses.contains(text), "{text}");
    }
    assert!(!temp.0.join("logs").exists());

    let bytes = fs::read(temp.0.join(content)).unwrap();
    assert!(!bytes.windows(23).any(|b| b == b"io.modelcontextprotocol"));
    // What `programs` puts in front of the content.
    let start = bytes.windows(8).rposition(|b| b == b"\x7fcontent").unwrap() + 24;
    let content = Content::from_bytes(Arc::from(&bytes[start..]), &["luau"]).unwrap();
    assert!(content.files().any(|(name, _)| name.as_str() == "icon.png"));
    let names = modules::names(MODULES);
    let exported = Maps {
        project: Some(content.project(&names).unwrap()),
    };
    assert!(has_light(&exported));
    let project = Maps {
        project: Some(project::open(&temp.0.join("game"), &names).unwrap()),
    };
    assert!(!has_light(&project));
}
