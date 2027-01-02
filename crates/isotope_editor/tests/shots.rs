// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The pictures that agents ask for through MCP.

mod agent;
mod connection;

use agent::Agent;
use base64::prelude::{BASE64_STANDARD, Engine};
use connection::Connection;
use serde_json::{Value, json};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Child, Stdio};

const MENU: &str = "[[panels]]
[[panels.parts]]
kind = 'button'
text = 'Go on'
does = 'close'
";

/// The program, while it lets agents connect to the project `game`.
struct Mcp {
    program: Child,
    connection: Connection,
}

impl Mcp {
    fn start(agent: &Agent) -> Self {
        let mut command = agent.command(&["--mcp", "game", "--json"]);
        let mut program = command.stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        let mut output = BufReader::new(program.stdout.take().unwrap());
        output.read_line(&mut line).unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        let text = |name: &str| value[name].as_str().unwrap().to_string();
        let connection = Connection {
            url: text("url"),
            secret: text("secret"),
        };
        Self {
            program,
            connection,
        }
    }

    /// The first text of the answer as JSON, and the pictures after it with their names.
    fn pictures(&self, command: &str, mut input: Value) -> (Value, Vec<(String, Picture)>) {
        input["renderer"] = json!("soft");
        let (result, text) = self.connection.call(command, input).expect("an answer");
        assert_eq!(result["isError"], false, "{command}: {text}");
        let content = result["content"].as_array().unwrap();
        let pictures = content[1..].chunks(2).map(|shown| {
            assert_eq!(shown[1]["mimeType"], "image/png");
            let png = BASE64_STANDARD.decode(shown[1]["data"].as_str().unwrap());
            (
                shown[0]["text"].as_str().unwrap().into(),
                decode(&png.unwrap()),
            )
        });
        (text, pictures.collect())
    }

    /// The only picture of an answer.
    fn picture(&self, command: &str, input: Value) -> (Value, Picture) {
        let (text, mut pictures) = self.pictures(command, input);
        assert_eq!(pictures.len(), 1, "{command}");
        (text, pictures.remove(0).1)
    }

    fn refused(&self, command: &str, mut input: Value) -> Value {
        input["renderer"] = json!("soft");
        let (result, error) = self.connection.call(command, input.clone()).unwrap();
        assert_eq!(result["isError"], true, "{command} {input}");
        error
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.program.kill();
        let _ = self.program.wait();
    }
}

struct Picture {
    size: [u32; 2],
    /// Red, green and blue of each pixel.
    pixels: Vec<[u8; 3]>,
}

fn decode(png: &[u8]) -> Picture {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut bytes).unwrap();
    Picture {
        size: [info.width, info.height],
        pixels: bytes.as_chunks::<3>().0.to_vec(),
    }
}

/// The PNG files in a folder and the folders inside it, from that folder.
fn files(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name().into_string().unwrap();
        if entry.path().is_dir() {
            let inside = files(&entry.path());
            found.extend(inside.iter().map(|file| format!("{name}/{file}")));
        } else if name.ends_with(".png") {
            found.push(name);
        }
    }
    found.sort();
    found
}

fn game(test: &str) -> (Agent, Mcp) {
    let agent = Agent::new(test);
    agent.create_game();
    let mcp = Mcp::start(&agent);
    (agent, mcp)
}

#[test]
fn a_picture_comes_back_without_a_file_or_goes_into_a_new_folder() {
    let (agent, mcp) = game("shots-files");
    let folder = agent.0.join("game");
    let before = files(&folder);

    let (saved, pictures) = mcp.pictures("screenshot", json!({ "folder": "game" }));
    assert_eq!(saved["output"], Value::Null);
    assert_eq!(pictures.len(), 1);
    assert_eq!(pictures[0].0, "picture");
    assert_eq!(pictures[0].1.size, [1280, 720]);
    assert_eq!(files(&folder), before);

    let output = "game/shots/new/room.png";
    let (saved, file) = mcp.picture("screenshot", json!({ "folder": "game", "output": output }));
    assert_eq!(saved["output"], output);
    let written = decode(&fs::read(agent.0.join(output)).unwrap());
    assert!(written.pixels == file.pixels && file.pixels == pictures[0].1.pixels);

    // Never outside the project, and nothing stays of a picture that is refused.
    fs::create_dir(agent.0.join("beside")).unwrap();
    for output in [
        "shots/a.png",
        "beside/a.png",
        "beside/new/a.png",
        "game/../beside/a.png",
        "game/shots/new/room.png",
        "game/more/a.txt",
    ] {
        mcp.refused("screenshot", json!({ "folder": "game", "output": output }));
    }
    assert!(!folder.join("more").exists());
    assert_eq!(fs::read_dir(agent.0.join("beside")).unwrap().count(), 0);
    let also = json!([{ "after": 0, "output": "game/deep/down/b.png" }]);
    let input = json!({ "folder": "game", "output": "game/shots/new/room.png", "also": also });
    mcp.refused("screenshot", input);
    assert!(!folder.join("deep").exists());

    // Where nothing shows pictures, one without a file would be lost.
    let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
    let (code, error) = agent.json(&args);
    assert_ne!(code, 0);
    assert!(error.to_string().contains("output"), "{error}");
    agent.done(&[&args[..], &["--output", "game/by/hand/a.png"]].concat());
    assert!(folder.join("by/hand/a.png").is_file());
}

#[test]
fn pictures_have_the_size_that_was_asked_for() {
    let (agent, mcp) = game("shots-size");
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::create_dir_all(agent.0.join("game/models")).unwrap();
    fs::write(agent.0.join("game/models/drum.glb"), drum).unwrap();
    fs::create_dir_all(agent.0.join("game/menus")).unwrap();
    fs::write(agent.0.join("game/menus/pause.toml"), MENU).unwrap();

    let small = json!([320, 200]);
    let input = json!({ "folder": "game", "size": small, "also": [{ "after": 0, "facing": 90 }] });
    let (saved, pictures) = mcp.pictures("screenshot", input);
    assert_eq!(
        (&saved["width"], &saved["height"]),
        (&json!(320), &json!(200))
    );
    assert_eq!(pictures.len(), 2);
    assert!(
        pictures
            .iter()
            .all(|(_, picture)| picture.size == [320, 200])
    );

    let input = json!({ "folder": "game", "model": "models/drum.glb", "size": small });
    let (saved, picture) = mcp.picture("screenshot-model", input);
    assert_eq!(
        (&saved["width"], &saved["height"]),
        (&json!(320), &json!(200))
    );
    assert_eq!(picture.size, [320, 200]);
    let input = json!({ "folder": "game", "menu": "pause", "size": small });
    assert_eq!(mcp.picture("screenshot-menu", input).1.size, [320, 200]);

    for size in [
        json!([99, 200]),
        json!([320, 4097]),
        json!([320]),
        json!(320),
    ] {
        for (command, name, value) in [
            ("screenshot", "map", "maps/start.map"),
            ("screenshot-model", "model", "models/drum.glb"),
            ("screenshot-menu", "menu", "pause"),
        ] {
            let error = mcp.refused(
                command,
                json!({ "folder": "game", name: value, "size": size }),
            );
            assert!(error.to_string().contains("size"), "{command}: {error}");
        }
    }
}

#[test]
fn the_pictures_of_a_call_are_bounded_together() {
    let (_agent, mcp) = game("shots-total");
    let also = |count: usize| vec![json!({ "after": 0, "facing": 90 }); count];

    // One picture can be as large as the sides allow, but not two.
    let input = json!({ "folder": "game", "size": [4096, 4096], "also": also(1) });
    let error = mcp.refused("screenshot", input).to_string();
    assert!(error.contains("size"), "{error}");
    assert!(error.contains("2 pictures of 4096 x 4096"), "{error}");
    let input = json!({ "folder": "game", "size": [2049, 2048], "also": also(3) });
    let error = mcp.refused("screenshot", input).to_string();
    assert!(error.contains("so 3 of this size"), "{error}");

    // Exactly the bound is allowed, and so is the usual size with every picture.
    let input =
        json!({ "folder": "game", "size": [4096, 1024], "also": also(3), "quality": "preview" });
    assert_eq!(mcp.pictures("screenshot", input).1.len(), 4);
    let input = json!({ "folder": "game", "also": also(8), "quality": "preview" });
    let (_, pictures) = mcp.pictures("screenshot", input);
    assert_eq!(pictures.len(), 9);
    assert!(pictures.iter().all(|(_, p)| p.size == [1280, 720]));
}

#[test]
fn every_picture_of_a_call_has_a_name_of_its_own() {
    let (agent, mcp) = game("shots-names");
    let also = json!([
        { "after": 0, "facing": 90 },
        { "after": 0, "facing": 180, "output": "game/side.png" },
        { "after": 0, "facing": 270 },
    ]);
    let (saved, pictures) = mcp.pictures("screenshot", json!({ "folder": "game", "also": also }));
    let names: Vec<_> = pictures.iter().map(|(name, _)| &**name).collect();
    let expected = [
        "picture",
        "also[0].picture",
        "game/side.png",
        "also[2].picture",
    ];
    assert_eq!(names, expected);
    assert_eq!(saved["also"][1]["output"], "game/side.png");
    assert_eq!(saved["also"][0]["output"], Value::Null);
    // So that a mix-up would have been noticed.
    for (i, (_, one)) in pictures.iter().enumerate() {
        let same = pictures[..i]
            .iter()
            .any(|(_, other)| other.pixels == one.pixels);
        assert!(!same, "{} is the same as another", names[i]);
    }
    assert_eq!(files(&agent.0.join("game")), ["side.png"]);

    // Two names for the same file, also where letters count as the same.
    for (first, second) in [("game/a.png", "game/a.png"), ("game/a.png", "game/A.png")] {
        let also = json!([{ "after": 0, "output": second }]);
        let input = json!({ "folder": "game", "output": first, "also": also });
        let error = mcp.refused("screenshot", input);
        assert_eq!(error["problems"][0]["field"], "output", "{error}");
    }
    assert_eq!(files(&agent.0.join("game")), ["side.png"]);
}

#[test]
fn a_menu_is_open_over_the_game() {
    let (agent, mcp) = game("shots-menu");
    fs::create_dir_all(agent.0.join("game/menus")).unwrap();
    fs::write(agent.0.join("game/menus/pause.toml"), MENU).unwrap();
    fs::write(agent.0.join("game/menus/bad.toml"), "[[panels]]\nkind = 1").unwrap();

    let moves = json!([{ "seconds": 0.2 }]);
    let also = json!([{ "after": 1 }]);
    let input = json!({ "folder": "game", "moves": moves, "menu": "pause", "also": also });
    let (_, pictures) = mcp.pictures("screenshot", input);
    let (with, without) = (&pictures[0].1.pixels, &pictures[1].1.pixels);
    let same = with.iter().zip(without).filter(|(a, b)| a == b).count();
    // The menu is there, and the game is around it.
    assert!(same < with.len(), "the menu is not in the picture");
    assert!(same > with.len() / 4, "only {same} pixels show the game");
    // Not the picture of the menu alone.
    let alone = mcp.picture(
        "screenshot-menu",
        json!({ "folder": "game", "menu": "pause" }),
    );
    assert!(alone.1.pixels != *with);

    // Over the map at rest too.
    let (_, rest) = mcp.pictures("screenshot", json!({ "folder": "game", "menu": "pause" }));
    let (_, bare) = mcp.pictures("screenshot", json!({ "folder": "game" }));
    assert!(rest[0].1.pixels != bare[0].1.pixels);

    // The scripts for the view know of the menu, as in the game, and can make room for it.
    let input = json!({ "folder": "game", "moves": [{ "seconds": 0.2 }], "menu": "pause" });
    let (_, plain) = mcp.pictures("screenshot", input.clone());
    fs::create_dir_all(agent.0.join("game/view-scripts")).unwrap();
    let script = "function draw()
        if open_menu() == 'pause' then draw_text('top right', 'PAUSE', 0, 0, 40) end
    end";
    fs::write(agent.0.join("game/view-scripts/sign.luau"), script).unwrap();
    let (_, told) = mcp.pictures("screenshot", input);
    assert!(told[0].1.pixels != plain[0].1.pixels);
    let moves = json!({ "folder": "game", "moves": [{ "seconds": 0.2 }] });
    let (_, unsigned) = mcp.pictures("screenshot", moves);
    assert!(unsigned[0].1.pixels == *without);

    let error = mcp.refused("screenshot", json!({ "folder": "game", "menu": "puase" }));
    assert_eq!(error["problems"][0]["field"], "menu", "{error}");
    assert!(error.to_string().contains("pause"), "{error}");
    let also = json!([{ "after": 0, "menu": "bad" }]);
    let error = mcp.refused("screenshot", json!({ "folder": "game", "also": also }));
    assert_eq!(error["file"], "game/menus/bad.toml", "{error}");
    let error = mcp.refused("screenshot", json!({ "menu": "pause" }));
    assert_eq!(error["problems"][0]["field"], "menu", "{error}");
}

/// How many pixels show the model, and how bright they are on average, from 0 to 255.
fn model_in(picture: &Picture) -> (usize, f32) {
    let background = picture.pixels[0];
    let model = picture.pixels.iter().filter(|pixel| **pixel != background);
    let light = |pixel: &[u8; 3]| pixel.iter().map(|&part| f32::from(part)).sum::<f32>() / 3.0;
    let (count, sum) = model.fold((0, 0.0), |(count, sum), pixel| {
        (count + 1, sum + light(pixel))
    });
    (count, sum / count as f32)
}

#[test]
fn a_model_comes_nearer_and_is_bright_on_every_side() {
    let (agent, mcp) = game("shots-model");
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::create_dir_all(agent.0.join("game/models")).unwrap();
    fs::write(agent.0.join("game/models/drum.glb"), drum).unwrap();
    let look = |more: Value| {
        let mut input = json!({ "folder": "game", "model": "models/drum.glb", "pitch": 0 });
        input
            .as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        mcp.picture("screenshot-model", input).1
    };

    // The light comes from the front, so the back has the least of it.
    let (whole, front) = model_in(&look(json!({ "facing": 90 })));
    let (_, back) = model_in(&look(json!({ "facing": -90 })));
    assert!(front > back, "{front} {back}");
    assert!(back > front * 0.7, "the back is dark: {back} of {front}");

    let (near, _) = model_in(&look(json!({ "facing": 90, "zoom": 1.5 })));
    let (far, _) = model_in(&look(json!({ "facing": 90, "zoom": 0.5 })));
    let grew = near as f32 / whole as f32;
    assert!((2.0..2.5).contains(&grew), "{grew} times the pixels");
    let shrank = far as f32 / whole as f32;
    assert!((0.2..0.3).contains(&shrank), "{shrank} times the pixels");
    for zoom in [json!(0), json!(0.05), json!(51), json!("near")] {
        let input = json!({ "folder": "game", "model": "models/drum.glb", "zoom": zoom });
        let error = mcp.refused("screenshot-model", input);
        assert!(error.to_string().contains("zoom"), "{error}");
    }
}
