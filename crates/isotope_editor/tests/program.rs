// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses the real program as a coding agent would.

use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// An empty folder that is deleted afterwards, with the settings of nobody.
struct Agent(PathBuf);

impl Agent {
    fn new(test: &str) -> Self {
        let name = format!("isotope-editor-{}-{test}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir(&folder).unwrap();
        Self(folder)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_isotope-editor"));
        command.args(args).current_dir(&self.0);
        for variable in [
            "XDG_CONFIG_HOME",
            "XDG_CACHE_HOME",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
        ] {
            command.env(variable, self.0.join("settings"));
        }
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// The exit code, and the only thing on standard output.
    fn json(&self, args: &[&str]) -> (i32, Value) {
        let output = self.run(&[args, &["--json"]].concat());
        let text = String::from_utf8(output.stdout).unwrap();
        assert_eq!(text.lines().count(), 1, "{text}");
        let value = serde_json::from_str(&text).unwrap();
        (output.status.code().unwrap(), value)
    }

    fn done(&self, args: &[&str]) -> Value {
        let (code, value) = self.json(args);
        assert_eq!(code, 0, "{value}");
        value
    }

    fn create_game(&self) {
        self.done(&["create-project", "--folder", "game", "--author", "Ada"]);
    }

    fn picture(&self, file: &str) -> Vec<u8> {
        let file = BufReader::new(File::open(self.0.join(file)).unwrap());
        let mut reader = png::Decoder::new(file).read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        assert_eq!((info.width, info.height), (1280, 720));
        rgba
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn from_an_empty_folder_to_a_picture_of_a_compiled_map() {
    let agent = Agent::new("loop");
    let list = agent.done(&["list-commands"]);
    let names = list["commands"].as_array().unwrap().iter();
    let names: Vec<_> = names.map(|c| c["name"].as_str().unwrap()).collect();
    for name in [
        "create-project",
        "check-project",
        "compile-map",
        "run-game",
        "screenshot",
    ] {
        assert!(names.contains(&name), "{name} is not in {names:?}");
    }

    agent.create_game();
    let checked = agent.done(&["check-project", "--folder", "game"]);
    assert_eq!(checked["start_map"], "maps/start.map");
    let compiled = agent.done(&["compile-map", "--folder", "game"]);
    assert_eq!(compiled["warnings"], json!([]));
    assert!(compiled["triangles"].as_u64().unwrap() > 50, "{compiled}");

    let walk = r#"[{ "seconds": 1, "forward": 1 }, { "seconds": 0.1, "jump": true }]"#;
    let played = agent.done(&["run-game", "--folder", "game", "--moves", walk]);
    let x = |place: &Value| place["position"][0].as_f64().unwrap();
    assert!(
        x(&played["after"][0]) > x(&played["start"]) + 2.0,
        "{played}"
    );
    assert_eq!(played["after"][0]["on_ground"], true);
    assert_eq!(played["after"][1]["on_ground"], false);

    let shot = |output, more: &[&str]| {
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        let saved = agent.done(&[&args[..], &["--output", output], more].concat());
        assert_eq!(saved["renderer"], "soft");
        agent.picture(output)
    };
    let first = shot("game/first.png", &[]);
    let colors: HashSet<_> = first.as_chunks::<4>().0.iter().collect();
    assert!(colors.len() > 1000, "the picture is nearly blank");
    let above = shot(
        "above.png",
        &["--position", "[0, 0, 3.5]", "--pitch", "-89"],
    );
    assert!(first != above, "the camera did not move");

    // The picture shows the map as it is now.
    let map = agent.0.join("game/maps/start.map");
    let text = fs::read_to_string(&map).unwrap();
    fs::write(&map, text + "box min -1 -2 0 max 0 -1 2 texture metal\n").unwrap();
    assert!(
        first != shot("game/second.png", &[]),
        "the map is an old one"
    );
}

#[test]
fn errors_name_the_file_the_line_and_a_fix() {
    let agent = Agent::new("errors");
    agent.create_game();
    let map = agent.0.join("game/maps/bad.map");
    fs::write(&map, "isotope-map 1\nspawn at 0 0 0\n\nbax min 0 0 0\n").unwrap();
    let in_map = ["--folder", "game", "--map", "maps/bad.map"];
    for command in ["compile-map", "run-game"] {
        let error = agent.json(&[&[command], &in_map[..]].concat());
        let expected = json!({
            "error": "failed",
            "message": "unknown statement \"bax\"",
            "file": "game/maps/bad.map",
            "line": 4,
            "fix": "a statement is ambient, light, spawn, box, wedge or entity",
        });
        assert_eq!(error, (1, expected));
    }
    let output = agent.run(&[&["compile-map"], &in_map[..]].concat());
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: game/maps/bad.map, line 4: unknown statement \"bax\"\n\
         fix: a statement is ambient, light, spawn, box, wedge or entity\n"
    );

    // Mistakes that only stop a part of the map.
    let text = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1 max 1 1 0 texture lava\nentity ufo";
    fs::write(&map, text).unwrap();
    let compiled = agent.done(&[&["compile-map"], &in_map[..]].concat());
    assert_eq!(
        compiled["warnings"][0],
        json!({ "line": null, "message": "the texture textures/lava.png does not exist" })
    );
    assert_eq!(compiled["warnings"][1]["line"], 4);
    assert_eq!(compiled["entities"], 0);
}

#[test]
fn maps_show_the_textures_of_their_project() {
    let agent = Agent::new("textures");
    agent.create_game();
    let text = "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min 2 -50 -50 max 3 50 50 texture lava";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let shot = |output| {
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        agent.done(&[&args[..], &["--output", output]].concat());
        let picture = agent.picture(output);
        let colors: HashSet<_> = picture.as_chunks::<4>().0.iter().copied().collect();
        colors
    };
    let missing = shot("missing.png");
    assert!(missing.contains(&[255, 0, 255, 255]), "{missing:?}");

    let file = agent.0.join("game/textures/lava.png");
    let mut encoder = png::Encoder::new(File::create(&file).unwrap(), 1, 1);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[200, 80, 0]).unwrap();
    writer.finish().unwrap();
    assert_eq!(shot("found.png"), HashSet::from([[200, 80, 0, 255]]));
    let compile = || agent.done(&["compile-map", "--folder", "game"])["warnings"].clone();
    assert_eq!(compile(), json!([]));

    // 33 of the largest pictures, in small files.
    let mut picture = Vec::new();
    let mut encoder = png::Encoder::new(&mut picture, 2048, 2048);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::One);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![0; 2048 * 256]).unwrap();
    writer.finish().unwrap();
    let mut text = String::from("isotope-map 1\nspawn at 0 0 0\n");
    for i in 0..33 {
        fs::write(agent.0.join(format!("game/textures/big{i}.png")), &picture).unwrap();
        text += &format!("box min {i} 0 0 max {i}.5 1 1 texture big{i}\n");
    }
    fs::write(agent.0.join("game/maps/big.map"), text).unwrap();
    let big = ["--folder", "game", "--map", "maps/big.map"];
    for command in [
        &["compile-map"][..],
        &["screenshot", "--output", "big.png", "--renderer", "soft"],
    ] {
        let (code, error) = agent.json(&[command, &big].concat());
        assert_eq!(code, 1);
        assert!(
            error["message"].as_str().unwrap().contains("512 MiB"),
            "{error}"
        );
    }

    fs::write(&file, "not a picture").unwrap();
    let message = compile()[0]["message"].as_str().unwrap().to_string();
    assert!(message.starts_with("the texture textures/lava.png"));
}

#[test]
fn nothing_is_replaced_and_nothing_is_written_elsewhere() {
    let agent = Agent::new("output");
    fs::create_dir(agent.0.join("projects")).unwrap();
    let mine = agent.0.join("projects/mine.png");
    fs::write(&mine, "mine").unwrap();
    let shot = |output| {
        let args = ["screenshot", "--workspace", "projects", "--output", output];
        agent.json(&[&args[..], &["--renderer", "soft"]].concat())
    };
    let (code, error) = shot("mine.png");
    assert_eq!((code, &error["file"]), (1, &json!("mine.png")));
    assert_eq!(fs::read(&mine).unwrap(), b"mine");
    for output in ["../other.png", "/other.png", "other.txt", "gone/other.png"] {
        assert_ne!(shot(output).0, 0, "{output}");
    }
    assert!(!agent.0.join("other.png").exists());
    assert_eq!(shot("other.png").0, 0);
    assert!(agent.0.join("projects/other.png").exists());
}

#[test]
fn input_can_come_from_standard_input() {
    let agent = Agent::new("stdin");
    let run = |input: &[u8]| {
        let mut command = agent.command(&["create-project", "--json", "--input", "-"]);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        // It stops reading what is too long, so not all may arrive.
        let _ = child.stdin.take().unwrap().write_all(input);
        let output = child.wait_with_output().unwrap();
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        (output.status.code().unwrap(), value)
    };
    let (code, value) = run(br#"{ "folder": "game", "author": "--json" }"#);
    assert_eq!(code, 0, "{value}");
    let settings = fs::read_to_string(agent.0.join("game/isotope.toml")).unwrap();
    assert!(settings.contains("author = \"--json\""), "{settings}");
    assert_eq!(run(b"{").0, 2);
    let (code, value) = run(&vec![b' '; 3 << 20]);
    assert_eq!(code, 2);
    let message = value["message"].as_str().unwrap();
    assert!(message.contains("at most 1048576 bytes"), "{message}");
}

#[test]
fn a_machine_can_choose_its_renderer() {
    let agent = Agent::new("machine");
    // Where Linux, macOS and Windows keep it.
    for folder in ["isotope", "Library/Application Support/Isotope", "Isotope"] {
        let folder = agent.0.join("settings").join(folder);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("machine.toml"), "renderer = \"steam\"").unwrap();
    }
    let (code, error) = agent.json(&["screenshot", "--output", "a.png"]);
    assert_eq!(code, 1);
    assert!(
        error["fix"].as_str().unwrap().contains("soft"),
        "it names no other renderer: {error}"
    );
    agent.done(&["screenshot", "--output", "a.png", "--renderer", "soft"]);
}

/// The file is as large as its name says, but takes no space on the disk.
/// Windows would fill it with zeros.
#[cfg(unix)]
#[test]
fn a_map_larger_than_memory_is_refused() {
    let agent = Agent::new("terabyte");
    agent.create_game();
    let map = File::create(agent.0.join("game/maps/terabyte.map")).unwrap();
    map.set_len(1 << 40).unwrap();
    let args = ["compile-map", "--folder", "game"];
    let (code, error) = agent.json(&[&args[..], &["--map", "maps/terabyte.map"]].concat());
    assert_eq!(code, 1);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("larger than"), "{message}");
}
