// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Uses the real program as a coding agent would.

mod agent;
mod connection;
#[path = "../../model_reduce/tests/heavier/mod.rs"]
mod heavier;

use agent::Agent;
use connection::Connection;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

impl Agent {
    fn picture(&self, file: &str) -> Vec<u8> {
        let file = BufReader::new(File::open(self.0.join(file)).unwrap());
        let mut decoder = png::Decoder::new(file);
        decoder.set_transformations(png::Transformations::ALPHA);
        let mut reader = decoder.read_info().unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgba).unwrap();
        assert_eq!((info.width, info.height), (1280, 720));
        rgba
    }

    fn log_folder(&self) -> PathBuf {
        let user = match () {
            _ if cfg!(target_os = "macos") => "settings/Library/Application Support/Isotope",
            _ if cfg!(windows) => r"settings\Isotope",
            _ => "settings/isotope",
        };
        self.0.join(user).join("logs")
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
        "screenshot-model",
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
    let eyes = shot("eyes.png", &["--camera", "first_person"]);
    let follow = shot("follow.png", &["--camera", "follow"]);
    let shoulder = shot("shoulder.png", &["--camera", "shoulder"]);
    assert!(eyes != follow && follow != shoulder);
    for more in [
        &["--camera", "from_above"][..],
        &["--camera", "follow", "--position", "[0, 0, 3]"],
    ] {
        let args = ["screenshot", "--folder", "game", "--output", "no.png"];
        let (code, error) = agent.json(&[&args[..], more].concat());
        assert_ne!(code, 0);
        assert!(error.to_string().contains("camera"), "{error}");
    }

    // The picture shows the map as it is now.
    let map = agent.0.join("game/maps/start.map");
    let text = fs::read_to_string(&map).unwrap();
    fs::write(&map, text + "box min -1 -2 0 max 0 -1 2 texture metal\n").unwrap();
    assert!(
        first != shot("game/second.png", &[]),
        "the map is an old one"
    );
}

/// Only what connects to other computers is missing, also for their scripts, and on Linux what a server has no library for.
#[test]
fn the_editor_plays_with_the_modules_of_the_game() {
    let editor = modules::names(isotope_editor::MODULES);
    let missing = modules::names(isotope_game::MODULES);
    let mut missing: Vec<_> = missing.iter().filter(|n| !editor.contains(n)).collect();
    if cfg!(target_os = "linux") {
        missing.retain(|name| **name != "audio_device");
    }
    assert_eq!(missing, [&"net_noise", &"script_process"]);
}

#[test]
fn a_game_starts_where_it_is_told_to() {
    let agent = Agent::new("place");
    agent.create_game();
    let play = |start: &str| {
        let moves = r#"[{ "seconds": 0.5, "forward": 1 }]"#;
        let args = ["run-game", "--folder", "game", "--moves", moves];
        let played = agent.done(&[&args[..], &["--start", start]].concat());
        [&played["start"], &played["after"][0]]
            .map(|place| [0, 1].map(|axis| place["position"][axis].as_f64().unwrap()))
    };
    let [start, after] = play(r#"{ "position": [0, 1, 1.7], "facing": 90 }"#);
    assert_eq!(start, [0.0, 1.0]);
    assert!(after[0].abs() < 0.1 && after[1] > 1.5, "{after:?}");
    // The spawn of a new project, because there is no room.
    let [start, _] = play(r#"{ "position": [500, 0, 1.7] }"#);
    assert_eq!(start[0], -3.5);
}

#[test]
fn moves_can_hold_the_actions_of_a_game() {
    let agent = Agent::new("own-actions");
    agent.create_game();
    let write = |file: &str, text: &str| {
        let file = agent.0.join("game").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let settings = fs::read_to_string(agent.0.join("game/isotope.toml")).unwrap();
    let settings = format!("{settings}\n[play]\ncontrols = \"usual\"\n");
    write("isotope.toml", &settings);
    write(
        "controls/usual.toml",
        "[boost]\n[flare]\n[jump]\ndoes = \"jump\"",
    );
    let script = "entity_type('flares', 'x')
        function tick(self)
            for _, player in players() do
                if was_pressed(player, 'flare') then push(player, vector.create(0, 0, 9)) end
            end
        end";
    write("scripts/flares.luau", script);
    let map = "isotope-map 1\nspawn at 0 0 0\nentity flares name flares
        box min -9 -9 -1 max 9 9 0 texture a";
    write("maps/start.map", map);
    let play = |action: &str| {
        let moves = format!(r#"[{{ "seconds": 0.2, "actions": ["{action}"] }}]"#);
        agent.json(&["run-game", "--folder", "game", "--moves", &moves])
    };
    let height = |action| play(action).1["after"][0]["position"][2].as_f64().unwrap();
    assert_eq!(height("boost"), 0.0);
    assert!(height("flare") > 0.5);
    let (_, error) = play("jump");
    let error = error.to_string();
    assert!(
        error.contains("moves[0].actions") && error.contains("boost or flare"),
        "{error}"
    );
}

#[test]
fn moves_can_use_an_item_that_a_script_brought() {
    let agent = Agent::new("own-items");
    agent.create_game();
    let write = |file: &str, text: &str| {
        let file = agent.0.join("game").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let settings = fs::read_to_string(agent.0.join("game/isotope.toml")).unwrap();
    let settings = format!("{settings}\n[play]\ncontrols = \"usual\"\n");
    write("isotope.toml", &settings);
    write("controls/usual.toml", "[bark]\n[cast]\n");
    let wand = "state('charges', 1)
        function step()
            if pressed('cast') and get('charges') > 0 then
                set('charges', get('charges') - 1)
                tell('cast', 9)
            end
        end";
    write("item-scripts/wand.luau", wand);
    let script = "entity_type('host', '')
        function tick(self)
            for _, player in players() do
                if player_holds(player) == nil then player_hold(player, 'wand') end
            end
        end
        function told(self, message, player, speed)
            if message == 'cast' then push(player, vector.create(0, 0, speed)) end
        end";
    write("scripts/host.luau", script);
    let map = "isotope-map 1\nspawn at 0 0 0\nentity host
        box min -9 -9 -1 max 9 9 0 texture a";
    write("maps/start.map", map);
    let moves = r#"[{ "seconds": 0.2 }, { "seconds": 0.2, "actions": ["bark"] },
        { "seconds": 0.2, "actions": ["cast"] }, { "seconds": 2 },
        { "seconds": 0.2, "actions": ["cast"] }]"#;
    let played = agent.done(&["run-game", "--folder", "game", "--moves", moves]);
    let after = played["after"].as_array().unwrap().iter();
    let in_air: Vec<_> = after.map(|place| place["on_ground"] == false).collect();
    // The second time, the wand has no charge.
    assert_eq!(in_air, [false, false, true, false, false], "{played}");
}

/// Before it opens a window, which tests may not have.
#[test]
fn a_map_that_cannot_be_played_is_reported() {
    let agent = Agent::new("play");
    agent.create_game();
    let play = |input: &[&str]| {
        let args = ["play-map", "--folder", "game"];
        agent.json(&[&args[..], input].concat())
    };
    let (code, error) = play(&["--map", "maps/gone.map"]);
    assert!(
        code == 1 && error.to_string().contains("maps/gone.map"),
        "{error}"
    );
    let (code, error) = play(&["--start", r#"{ "facing": 90 }"#]);
    assert_eq!((code, &error["error"]), (2, &json!("invalid_input")));
    // The server of several players has a thread of its own.
    let (code, error) = play(&["--map", "maps/gone.map", "--players", "2"]);
    assert!(
        code == 1 && error.to_string().contains("maps/gone.map"),
        "{error}"
    );
    for input in [["--players", "5"], ["--delay", "5000"], ["--loss", "100"]] {
        let (code, error) = play(&input);
        assert_eq!((code, &error["error"]), (2, &json!("invalid_input")));
        let field = &error["problems"][0]["field"];
        assert_eq!(field, input[0].trim_start_matches('-'));
    }
}

/// Four rooms in a row, whose doorways are at opposite sides. The last room has a
/// hole in its ceiling.
const ROOMS: &str = "isotope-map 1
ambient 90 90 90
spawn at 2 2 0
box min -0.5 -0.5 -0.5 max 18 4.5 0 texture tiles
box min -0.5 -0.5 3 max 16 4.5 3.5 texture concrete
box min 16 -0.5 3 max 18 3 3.5 texture concrete
box min -0.5 -0.5 0 max 0 4.5 3 texture bricks
box min 17.5 -0.5 0 max 18 4.5 3 texture bricks
box min 0 -0.5 0 max 17.5 0 3 texture bricks
box min 0 4 0 max 17.5 4.5 3 texture bricks
box min 4 0 0 max 4.5 3 3 texture metal
box min 8.5 1 0 max 9 4 3 texture metal
box min 13 0 0 max 13.5 3 3 texture metal
box min 15 1 0 max 16 2 1 texture crate";

#[test]
fn the_licenses_of_what_the_program_contains_are_shown() {
    let agent = Agent::new("licenses");
    let output = agent.run(&["show-licenses"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for part in [
        "Copyright (c) 2026 Redhouane Sobaihi\n",
        "SIL OPEN FONT LICENSE",
        "\nmeshopt-pure\n",
        "Lua.org, PUC-Rio",
    ] {
        assert!(text.contains(part), "{part}");
    }
    assert_eq!(agent.done(&["show-licenses"])["text"], text);
}

#[test]
fn crash_reports_are_listed() {
    let agent = Agent::new("crash-reports");
    let folder = agent.log_folder();
    let shown = |reports: &[&str]| json!({ "folder": folder, "reports": reports });
    assert_eq!(agent.done(&["show-crash-reports"]), shown(&[]));
    let (old, new) = ("isotope-editor-crash-1.txt", "isotope-editor-crash-2.txt");
    for file in [old, new, "isotope-game-crash-3.txt"] {
        fs::write(folder.join(file), "it crashed").unwrap();
    }
    assert_eq!(agent.done(&["show-crash-reports"]), shown(&[new, old]));
}

#[test]
fn hidden_rooms_are_not_drawn_and_leaks_are_reported() {
    let agent = Agent::new("hidden");
    agent.create_game();
    fs::write(agent.0.join("game/maps/start.map"), ROOMS).unwrap();
    let compiled = agent.done(&["compile-map", "--folder", "game"]);
    assert_eq!(compiled["areas"], 4);
    let warning = &compiled["warnings"][0];
    assert_eq!(warning["file"], "game/maps/start.map");
    let message = warning["message"].as_str().unwrap();
    let place = message.strip_prefix("the map is open to the outside at ");
    let place: Vec<f32> = (place.unwrap().split(' ').map(|n| n.parse().unwrap())).collect();
    assert!(
        place[0] > 16.0 && place[1] > 3.0 && place[2] > 2.5,
        "{message}"
    );

    let shot = |output, more: &[&str]| {
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        agent.done(&[&args[..], &["--output", output], more].concat())
    };
    // Towards the other rooms, of which the last one is hidden.
    let first = shot("first.png", &[]);
    assert_eq!([&first["areas"], &first["visible_areas"]], [4, 3]);
    let drawn = |shot: &Value| shot["drawn_triangles"].as_u64().unwrap();
    assert!(drawn(&first) < compiled["triangles"].as_u64().unwrap());
    // Away from them.
    let back = shot("back.png", &["--facing", "180"]);
    assert_eq!(back["visible_areas"], 3);
    assert!(drawn(&back) < drawn(&first));
    // From outside, any of them could be visible.
    let above = shot("above.png", &["--position", "[9, 2, 30]", "--pitch", "-89"]);
    assert_eq!(above["visible_areas"], 4);
    assert_eq!(above["drawn_triangles"], compiled["triangles"]);
}

#[test]
fn shapes_that_flicker_are_reported_with_their_lines() {
    let agent = Agent::new("flicker");
    agent.create_game();
    let mut map = String::from(
        "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a\n\
         box min 0 0 -0.5 max 3 2 0 texture b\n",
    );
    let warnings = |map: &str| {
        fs::write(agent.0.join("game/maps/start.map"), map).unwrap();
        let compiled = agent.done(&["compile-map", "--folder", "game", "--quality", "preview"]);
        let all = compiled["warnings"].as_array().unwrap().clone();
        let is_flicker = |w: &Value| w["message"].as_str().unwrap().contains("flicker");
        all.into_iter().filter(is_flicker).collect::<Vec<_>>()
    };
    let found = warnings(&map);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0]["file"], "game/maps/start.map");
    assert_eq!(found[0]["line"], 4);
    let message = found[0]["message"].as_str().unwrap();
    let expected = "the shapes on lines 3 and 4 flicker at 1.5 1 0: 6.0 m\u{b2}";
    assert!(message.starts_with(expected), "{message}");
    // Only the worst are listed.
    for y in 0..24 {
        map += &format!("box min -5 {y}e-1 -0.5 max -4 {y}.5e-1 0 texture b\n");
    }
    let found = warnings(&map);
    assert_eq!(found.len(), 21);
    assert_eq!(found[20]["message"], "5 more pairs of shapes flicker");
}

#[test]
fn water_needs_no_material_but_a_project_can_bring_its_own() {
    let agent = Agent::new("own-water");
    agent.create_game();
    let map = "isotope-map 1\nspawn at 0 0 1\nbox min -9 -9 -3 max 9 9 -2 texture tiles\n\
               water min -9 -9 -2 max 9 9 0 texture water\n\
               water min 20 0 -2 max 24 4 0 texture pond\n";
    fs::write(agent.0.join("game/maps/start.map"), map).unwrap();
    let about = |name: &str| {
        let compiled = agent.done(&["compile-map", "--folder", "game", "--quality", "preview"]);
        let all = compiled["warnings"].as_array().unwrap().clone();
        let lines = all.iter().filter(|w| w.to_string().contains(name));
        lines.count()
    };
    // Only the engine has none called pond.
    assert_eq!((about("water"), about("pond")), (0, 1));
    let listed = |name: &str| {
        let assets = agent.done(&["list-assets", "--folder", "game"]).to_string();
        assets.contains(name)
    };
    assert!(!listed("materials/water.toml"));

    // Its own material counts, and a mistake in it is found.
    fs::create_dir_all(agent.0.join("game/materials")).unwrap();
    let material = agent.0.join("game/materials/water.toml");
    fs::write(&material, "texture = \"tiles\"\nscroll = [0.1, 0]\n").unwrap();
    assert_eq!(about("water"), 0);
    assert!(listed("materials/water.toml"));
    fs::write(&material, "texture = \"nothing\"\n").unwrap();
    assert_eq!(about("nothing"), 1);

    // The sun shines through a box of the engine's water onto the floor below. A picture of
    // the project with that name is as solid as any other, until its material says otherwise.
    fs::remove_file(&material).unwrap();
    let map = "isotope-map 1\nsun direction 0 0 -1\nspawn at 8 8 1\n\
               box min -9 -9 -1 max 9 9 0 texture tiles\n\
               box min -3 -3 1 max 3 3 2 texture water\n";
    fs::write(agent.0.join("game/maps/slab.map"), map).unwrap();
    let light_below = || {
        let file = agent.0.join("game/below.png");
        let shot = ["screenshot", "--folder", "game", "--map", "maps/slab.map"];
        let from = [
            "--position",
            "[1, 0, 0.8]",
            "--facing",
            "180",
            "--pitch",
            "-45",
        ];
        let to = ["--renderer", "soft", "--output", "game/below.png"];
        agent.done(&[&shot[..], &from, &to].concat());
        let decoder = png::Decoder::new(BufReader::new(File::open(&file).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut bytes).unwrap();
        fs::remove_file(file).unwrap();
        bytes.iter().map(|&byte| u64::from(byte)).sum::<u64>()
    };
    let through_own = light_below();
    let mut picture = Vec::new();
    let mut encoder = png::Encoder::new(&mut picture, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&[40, 100, 130, 255].repeat(4))
        .unwrap();
    writer.finish().unwrap();
    fs::create_dir_all(agent.0.join("game/textures")).unwrap();
    fs::write(agent.0.join("game/textures/water.png"), picture).unwrap();
    let under_picture = light_below();
    assert!(
        under_picture * 2 < through_own,
        "{under_picture} {through_own}"
    );
    let blended = "texture = \"water\"\ntransparency = \"blended\"\n";
    fs::write(&material, blended).unwrap();
    assert_eq!(about("water"), 0);
    // Now the light gets the color of the picture, as with glass.
    let tinted = light_below();
    assert!(tinted > under_picture, "{tinted} {under_picture}");
}

#[test]
fn errors_name_the_file_the_line_and_a_fix() {
    let agent = Agent::new("errors");
    agent.create_game();
    let map = agent.0.join("game/maps/bad.map");
    fs::write(&map, "isotope-map 1\nspawn at 0 0 0\n\nbax min 0 0 0\n").unwrap();
    let in_map = ["--folder", "game", "--map", "maps/bad.map"];
    for command in ["compile-map", "run-game", "measure-game"] {
        let error = agent.json(&[&[command], &in_map[..]].concat());
        let expected = json!({
            "error": "failed",
            "message": "unknown statement \"bax\"",
            "file": "game/maps/bad.map",
            "line": 4,
            "fix": "a statement is ambient, light, sky, sun, spawn, box, wedge, cylinder, arch, sphere, hull, model, sprite, mark, ladder, water, force, path, sweep, repeat, repeat-model or entity",
        });
        assert_eq!(error, (1, expected));
    }
    let output = agent.run(&[&["compile-map"], &in_map[..]].concat());
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: game/maps/bad.map, line 4: unknown statement \"bax\"\n\
         fix: a statement is ambient, light, sky, sun, spawn, box, wedge, cylinder, arch, sphere, hull, model, sprite, mark, ladder, water, force, path, sweep, repeat, repeat-model or entity\n"
    );

    // Spawns where nobody could play.
    let wall = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles\n\n\
        spawn at 2 0 0 # by the wall\nbox min 2.4 -9 0 max 3 9 3 texture bricks";
    fs::write(&map, wall).unwrap();
    for command in ["compile-map", "run-game", "measure-game"] {
        let error = agent.json(&[&[command], &in_map[..]].concat());
        let expected = json!({
            "error": "failed",
            "message": "a player who appears at this spawn is stuck in a shape",
            "file": "game/maps/bad.map",
            "line": 5,
            "fix": "move the spawn up or away from the shape: a player is 0.82 metres \
                wide and 1.83 high",
        });
        assert_eq!(error, (1, expected));
    }
    fs::write(&map, wall.replace("at 2 0 0", "at 20 0 0")).unwrap();
    let output = agent.run(&[&["compile-map"], &in_map[..]].concat());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        "error: game/maps/bad.map, line 5: there is no floor below this spawn\n\
         fix: put a box below the spawn, or move the spawn above one\n"
    );

    // Mistakes that only stop a part of the map.
    let text = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1 max 1 1 0 texture lava\nentity ufo";
    fs::write(&map, text).unwrap();
    let compiled = agent.done(&[&["compile-map"], &in_map[..]].concat());
    assert_eq!(
        compiled["warnings"][0],
        json!({
            "file": "game/textures/lava.png",
            "line": null,
            "message": "does not exist",
            "fix": "add the file, or use another name where it is used",
        })
    );
    assert_eq!(compiled["warnings"][1]["line"], 4);
    assert_eq!(compiled["entities"], 0);
}

#[test]
fn names_with_the_wrong_case_are_reported() {
    let agent = Agent::new("case");
    agent.create_game();
    let game = agent.0.join("game");
    let map = "isotope-map 1\nspawn at 0 0 0\nbox min -1 -1 -1 max 1 1 0 texture wall\n\
        box min -1 -1 2 max 1 1 3 texture grass\nbox min -1 -1 4 max 1 1 5 texture lava\n\
        entity music name song track theme";
    for (file, text) in [
        ("maps/case.map", map),
        ("maps/broken.map", "isotope-map 1\nbax"),
        ("materials/wall.toml", "texture = \"stone\""),
        // `wall` is the material, so this does not matter.
        ("textures/WALL.png", ""),
        ("textures/Stone.png", ""),
        ("textures/Grass.png", ""),
        ("music/Theme.ogg", ""),
        ("models/a.animations.toml", "share = [\"models/b.glb\"]"),
        ("models/B.glb", ""),
        ("controls/usual.toml", "[jump]\ndoes = \"jump\""),
        ("controls/broken.toml", "[jump]\n[jump]"),
    ] {
        fs::write(game.join(file), text).unwrap();
    }
    let checked = agent.done(&["check-project", "--folder", "game"]);
    let warnings = checked["warnings"].as_array().unwrap().iter();
    let warnings: Vec<_> = warnings
        .map(|w| (w["file"].clone(), w["line"].clone(), w["message"].clone()))
        .collect();
    let case = |file: &str, line: Option<usize>, name: &str, real: &str| {
        let message = format!("names {name:?}, but the file is called {real:?}");
        (json!(format!("game/{file}")), json!(line), json!(message))
    };
    let expected = [
        (
            json!("game/maps/broken.map"),
            json!(2),
            json!("unknown statement \"bax\""),
        ),
        (
            json!("game/controls/broken.toml"),
            json!(2),
            json!("duplicate key"),
        ),
        case(
            "maps/case.map",
            Some(4),
            "textures/grass.png",
            "textures/Grass.png",
        ),
        case(
            "maps/case.map",
            Some(6),
            "music/theme.ogg",
            "music/Theme.ogg",
        ),
        case(
            "materials/wall.toml",
            None,
            "textures/stone.png",
            "textures/Stone.png",
        ),
        case(
            "models/a.animations.toml",
            None,
            "models/b.glb",
            "models/B.glb",
        ),
    ];
    assert_eq!(warnings, expected);
}

#[test]
fn a_folder_that_is_no_longer_read_is_reported_once() {
    let agent = Agent::new("unread");
    agent.create_game();
    let old = agent.0.join("game/weapons");
    fs::create_dir(&old).unwrap();
    let commands = ["check-project", "compile-map"];
    let warnings = |command| {
        let done = agent.done(&[command, "--folder", "game"]);
        done["warnings"].as_array().unwrap().clone()
    };
    // Older versions made it for every project, so an empty one means nothing.
    for command in commands {
        assert_eq!(warnings(command), [Value::Null; 0], "{command}");
    }
    for file in ["axe.toml", "bow.toml"] {
        fs::write(old.join(file), "kind = \"melee\"").unwrap();
    }
    for command in commands {
        let found = warnings(command);
        assert_eq!(found.len(), 1, "{command}: {found:?}");
        assert_eq!(found[0]["file"], "game/weapons");
        let message = found[0]["message"].as_str().unwrap();
        assert!(message.contains("docs/item-scripts.md"), "{message}");
    }
}

#[test]
fn check_project_lists_fonts_that_no_script_can_name() {
    let agent = Agent::new("fonts");
    agent.create_game();
    let fonts = agent.0.join("game/fonts");
    fs::create_dir(&fonts).unwrap();
    for file in ["title.ttf", "My Font.ttf"] {
        fs::write(fonts.join(file), "").unwrap();
    }
    let done = agent.done(&["check-project", "--folder", "game"]);
    let warnings = done["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert_eq!(warnings[0]["file"], "game/fonts/My Font.ttf");
}

#[test]
fn check_project_finds_what_is_wrong_with_menus() {
    let agent = Agent::new("menus");
    agent.create_game();
    let game = agent.0.join("game");
    let settings = fs::read_to_string(game.join("isotope.toml")).unwrap();
    let choices = "[play]\npause_menu = 'pause'\nloading_menu = 'loading'\n\
        [maps.'maps/a.map']\ncontrols = 'race'";
    let settings = format!("start_menu = 'main'\n{settings}\n{choices}");
    fs::write(game.join("isotope.toml"), settings).unwrap();
    let pause = "music = 'song'\nbackground.picture = 'bricks'\n[[panels]]\nparts = [
        { kind = 'setting', text = 'a', setting = 'volume' },
        { kind = 'setting', text = 'a', setting = 'blood' },
        { kind = 'key', action = 'jump' },
        { kind = 'key', action = 'dance' },
        { kind = 'button', text = 'a', does = ['open main', 'open other'] },
        { kind = 'button', text = 'a', does = 'play maps/start.map' },
        { kind = 'messages', names = { font = 'bold' }, game = { font = 'titel' } },
    ]";
    fs::create_dir_all(game.join("menus")).unwrap();
    fs::write(game.join("menus/pause.toml"), pause).unwrap();
    fs::write(game.join("menus/main.toml"), "pauses = 1").unwrap();
    let checked = agent.done(&["check-project", "--folder", "game"]);
    let warnings = checked["warnings"].as_array().unwrap().iter();
    let mut found: Vec<_> = warnings
        .map(|w| {
            let file = w["file"].as_str().unwrap();
            let line = w["line"].as_u64().unwrap_or(0);
            format!("{file}, {line}: {}", w["message"].as_str().unwrap())
        })
        .collect();
    found.sort();
    let broken = found.iter().position(|w| w.contains("main.toml, 1"));
    found.remove(broken.expect("it has a mistake"));
    assert_eq!(
        found,
        [
            "game/isotope.toml, 0: there is no controls/race.toml",
            "game/isotope.toml, 0: there is no menus/loading.toml",
            "game/menus/pause.toml, 0: there is no music/song.ogg",
            "game/menus/pause.toml, 11: there is no fonts/titel.ttf",
            "game/menus/pause.toml, 6: the game has no setting `blood`",
            "game/menus/pause.toml, 8: the game has no action `dance`",
            "game/menus/pause.toml, 9: there is no menus/other.toml",
        ]
    );
}

#[test]
fn broken_links_between_entities_are_reported() {
    let agent = Agent::new("links");
    agent.create_game();
    let text = "isotope-map 1
spawn at 0 0 0
box min -1 -1 -1 max 1 1 0 texture tiles
entity door name hall
entity trigger name area min \"0 0 0\" max \"1 1 1\" target \"hall hal area\"";
    fs::write(agent.0.join("game/maps/links.map"), text).unwrap();
    let compiled = agent.done(&["compile-map", "--folder", "game", "--map", "maps/links.map"]);
    let warning = |line: usize, message: &str| json!({ "file": "game/maps/links.map", "line": line, "message": message, "fix": null });
    let warnings = [
        warning(
            4,
            "this \"door\" has no shapes: give it a name, and add \"entity\" and that name to a \
             box or wedge",
        ),
        warning(5, "\"target\" refers to \"hal\", which does not exist"),
        warning(5, "\"target\" refers to \"area\", which can't be activated"),
    ];
    assert_eq!(compiled["warnings"], json!(warnings));
    assert_eq!(compiled["entities"], 2);
    let own = agent.done(&["compile-map", "--map", "machines"]);
    assert_eq!(own["warnings"], json!([]));
}

#[test]
fn scripts_that_are_left_out_are_reported() {
    let agent = Agent::new("scripts");
    agent.create_game();
    let files = [
        "game/scripts/lamp.unknown",
        "game/view-scripts/bar.unknown",
        "game/item-scripts/key.unknown",
    ];
    for file in files {
        fs::write(agent.0.join(file), "").unwrap();
    }
    let compiled = agent.done(&["compile-map", "--folder", "game"]);
    let warning = |file| {
        json!({
            "file": file,
            "line": null,
            "message": "no language in this build reads this file",
            "fix": null,
        })
    };
    assert_eq!(compiled["warnings"], json!(files.map(warning)));
}

#[test]
fn mistakes_in_item_scripts_are_reported() {
    let agent = Agent::new("item-scripts");
    agent.create_game();
    let write = |name: &str, text: &[u8]| {
        fs::write(agent.0.join("game/item-scripts").join(name), text).unwrap();
    };
    write("torch.luau", b"function step(now) end");
    write("Big Key.luau", b"function step(now) end");
    write("key.luau", b"\nstate(3)");
    write("latin.luau", b"-- caf\xe9");
    write("lazy.luau", b"");
    for command in ["check-project", "compile-map"] {
        let checked = agent.done(&[command, "--folder", "game"]);
        let warnings = checked["warnings"].as_array().unwrap().iter();
        let mut found: Vec<_> = warnings
            .map(|w| {
                let file = w["file"]
                    .as_str()
                    .unwrap()
                    .replace("game/item-scripts/", "");
                format!("{file} {}: {}", w["line"], w["message"].as_str().unwrap())
            })
            .collect();
        found.sort();
        assert_eq!(found.len(), 4, "{command}: {found:?}");
        let starts = [
            "Big Key.luau null: the name of an item needs small letters",
            "key.luau 2: ",
            "latin.luau null: is not text in UTF-8",
            "lazy.luau null: it needs a function `step`",
        ];
        for (found, start) in found.iter().zip(starts) {
            assert!(found.starts_with(start), "{command}: {found}");
        }
    }
}

#[test]
fn maps_show_the_textures_of_their_project() {
    let agent = Agent::new("textures");
    agent.create_game();
    let text = "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min 2 -50 -50 max 3 50 50 texture lava\n\
        box min -1 -1 -1 max 1 1 0 texture lava";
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
    let mut text =
        String::from("isotope-map 1\nspawn at 0 -2 1\nbox min -1 -3 0 max 1 -1 1 texture big0\n");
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
    assert_eq!(compile()[0]["file"], "game/textures/lava.png");
}

#[test]
fn maps_use_the_materials_of_their_project() {
    let agent = Agent::new("materials");
    agent.create_game();
    let text = "isotope-map 1\nspawn at 0 0 0\n\
        box min -1 -1 -1 max 1 1 0 texture lava\nbox min 2 -50 -50 max 3 50 50 texture lava";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let mut encoder = png::Encoder::new(
        File::create(agent.0.join("game/textures/rock.png")).unwrap(),
        600,
        300,
    );
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    // Red on the left, blue on the right.
    let row = [[200, 0, 0].repeat(300), [0, 0, 200].repeat(300)].concat();
    writer.write_image_data(&row.repeat(300)).unwrap();
    writer.finish().unwrap();
    let material = agent.0.join("game/materials/lava.toml");
    fs::write(
        &material,
        "texture = \"rock\"\nglow = 1\nlight = 0\nscale = 16\nscroll = [0.5, 0]\nsurface = \"stone\"",
    )
    .unwrap();

    let shot = |output, time| {
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        agent.done(&[&args[..], &["--output", output, "--time", time]].concat());
        let picture = agent.picture(output);
        picture[(360 * 1280 + 600) * 4..][..4].to_vec()
    };
    let (first, later) = (shot("0.png", "0"), shot("1.png", "1"));
    let mut both = [first, later];
    both.sort();
    assert_eq!(both, [[0, 0, 200, 255], [200, 0, 0, 255]]);

    let played = agent.done(&["run-game", "--folder", "game"]);
    assert_eq!(played["after"][0]["surface"], "stone");

    let compile = || agent.done(&["compile-map", "--folder", "game"])["warnings"].clone();
    assert_eq!(compile(), json!([]));
    let settings = agent.0.join("game/isotope.toml");
    let old = fs::read_to_string(&settings).unwrap();
    fs::write(&settings, format!("texture_size = 256\n{old}")).unwrap();
    assert_eq!(
        compile(),
        json!([{
            "file": "game/textures/rock.png",
            "line": null,
            "message": "is 600 x 300 pixels, which is too large, so 150 x 75 are used",
            "fix": "save it smaller, or raise texture_size in the project's settings, up to 2048",
        }])
    );
    fs::write(&settings, old).unwrap();

    fs::write(&material, "texture = \"rock\"\n\nglow = 7").unwrap();
    assert_eq!(
        compile(),
        json!([{
            "file": "game/materials/lava.toml",
            "line": 3,
            "message": "invalid value: floating point `7.0`, expected a number from 0 to 1",
            "fix": "write a number from 0 to 1",
        }])
    );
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

/// Into the button that opens the door and calls the lift, back, and through the
/// door onto the lift.
const RIDE: &str = r#"[
    { "seconds": 1, "forward": 1, "facing": 14 },
    { "seconds": 0.5, "facing": -90 },
    { "seconds": 0.21, "forward": 1 },
    { "seconds": 0.9, "forward": 1, "facing": 0 },
    { "seconds": 7 }
]"#;

#[test]
fn pictures_show_a_game_that_plays() {
    let agent = Agent::new("playing");
    let shot = |run: &str| {
        let also = json!([
            { "after": 2, "output": format!("{run}-open.png") },
            { "after": 0, "output": format!("{run}-shut.png"), "position": [-1.5, -0.5, 1.6] },
            { "after": 2, "output": format!("{run}-lift.png"), "position": [2, 3, 2], "facing": -30 },
        ]);
        let last = format!("{run}.png");
        let args = ["screenshot", "--map", "machines", "--renderer", "soft"];
        let moves = ["--moves", RIDE, "--also", &also.to_string()];
        let saved = agent.done(&[&args[..], &moves, &["--output", &last]].concat());
        assert_eq!(saved["also"][1]["output"], format!("{run}-shut.png"));
        saved
    };
    let saved = shot("a");
    // The lift took the player up to the ledge.
    let played = agent.done(&["run-game", "--map", "machines", "--moves", RIDE]);
    let feet = &played["after"][4]["position"];
    assert!(feet[2].as_f64().unwrap() > 2.9, "{played}");
    assert_eq!(saved["position"][0], feet[0]);
    assert!(saved["position"][2].as_f64().unwrap() > 4.0, "{saved}");

    let pictures = ["", "-open", "-shut", "-lift"];
    shot("b");
    for name in pictures {
        let [a, b] = ["a", "b"].map(|run| agent.picture(&format!("{run}{name}.png")));
        assert!(a == b, "{name} is not the same again");
    }

    let at_rest = |output: &str, position: &str, facing: &str| {
        let args = ["screenshot", "--map", "machines", "--renderer", "soft"];
        let place = ["--position", position, "--facing", facing];
        agent.done(&[&args[..], &place, &["--output", output]].concat());
        agent.picture(output)
    };
    let changed = |a: &[u8], b: &[u8]| {
        let (a, b) = (a.as_chunks::<4>().0, b.as_chunks::<4>().0);
        a.iter().zip(b).filter(|(a, b)| a != b).count()
    };
    // Nothing has happened when the game starts, and the player is behind the
    // camera.
    let shut = at_rest("shut.png", "[-1.5, -0.5, 1.6]", "0");
    assert_eq!(changed(&shut, &agent.picture("a-shut.png")), 0);
    let lift = at_rest("lift.png", "[2, 3, 2]", "-30");
    assert!(changed(&lift, &agent.picture("a-lift.png")) > 10_000);
}

#[test]
fn a_picture_without_moves_shows_the_lights_of_entities() {
    let agent = Agent::new("glow");
    agent.create_game();
    let shot = |name: &str, light: &str, more: &[&str]| {
        let text = format!(
            "isotope-map 1\nambient 2 2 2\nspawn at 5 -8 0\n\
             box min -9 -9 -1 max 9 9 0 texture tiles\n\
             box min -4 2 0 max 4 3 3 texture tiles entity wall\nentity door name wall\n\
             entity moving_light origin \"0 1 1\" color \"255 0 0\" brightness 3 {light}"
        );
        fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
        let output = format!("{name}.png");
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        let place = [
            "--position",
            "[0, -3, 1.6]",
            "--facing",
            "90",
            "--output",
            &output,
        ];
        agent.done(&[&args[..], &place, more].concat());
        agent.picture(&output)
    };
    let red = |picture: &[u8]| {
        let pixels = picture.as_chunks::<4>().0.iter();
        pixels.filter(|[r, g, ..]| *r > 60 && r / 2 > *g).count()
    };
    let on = shot("on", "", &[]);
    assert!(red(&on) > 50_000, "{}", red(&on));
    // Its carrier is where the map puts it, and so is the light.
    assert!(shot("carried", "carrier wall", &[]) == on);
    for (name, off) in [
        ("off", "on false"),
        ("dark", "radius 0.1"),
        ("wrong", "cone 999"),
    ] {
        assert_eq!(red(&shot(name, off, &[])), 0, "{name}");
    }
    // A game that has just begun shows the same.
    let moves = ["--moves", r#"[{ "seconds": 0 }]"#];
    let (still, played) = (red(&on), red(&shot("played", "", &moves)));
    assert!(still.abs_diff(played) < still / 10, "{still} and {played}");
}

#[test]
fn a_picture_shows_what_is_invisible() {
    let agent = Agent::new("shapes");
    agent.create_game();
    let text = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture tiles\n\
        entity trigger name zone min \"2 -1 0.5\" max \"4 1 2.5\"";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
    let shot = |name: &str, more: &[&str]| {
        let output = format!("{name}.png");
        let args = [&args[..], &["--output", &output], more].concat();
        agent.done(&args);
        agent.picture(&output)
    };
    let without = shot("without", &[]);
    for (name, more) in [
        ("collision", &[][..]),
        // Only the server knows it.
        ("triggers", &[]),
        ("hitboxes", &["--position", "[0, -3, 1]", "--facing", "90"]),
    ] {
        let views = json!([name]).to_string();
        let with = shot(name, &[more, &["--show", &views]].concat());
        let without = match more {
            [] => &without,
            // With the player, who is only there while a game runs.
            _ => &shot(
                "player",
                &[more, &["--moves", r#"[{ "seconds": 0 }]"#]].concat(),
            ),
        };
        let (a, b) = (with.as_chunks::<4>().0, without.as_chunks::<4>().0);
        let changed = a.iter().zip(b).filter(|(a, b)| a != b).count();
        assert!((500..500_000).contains(&changed), "{name}: {changed}");
        let again = shot(
            &format!("{name}-again"),
            &[more, &["--show", &views]].concat(),
        );
        assert!(with == again, "{name} is not the same again");
    }

    let wrong = ["--output", "no.png", "--show", r#"["collision", "walls"]"#];
    let (code, error) = agent.json(&[&args[..], &wrong].concat());
    assert_eq!(code, 2, "{error}");
    let problem = error.to_string();
    for part in ["show[1]", "walls", "collision or hitboxes"] {
        assert!(problem.contains(part), "{problem}");
    }
}

#[test]
fn a_picture_shows_what_view_scripts_draw() {
    let agent = Agent::new("view-scripts");
    agent.create_game();
    let script = "function draw()
        draw_box('top left', 100, 50, 0, 0, vector.create(own_speed().x > 1 and 255 or 0, 0, 0))
    end";
    fs::write(agent.0.join("game/view-scripts/box.luau"), script).unwrap();
    agent.done(&[
        "screenshot",
        "--folder",
        "game",
        "--renderer",
        "soft",
        "--output",
        "runs.png",
        "--moves",
        r#"[{ "seconds": 0.5 }, { "seconds": 0.5, "forward": 1 }]"#,
        "--also",
        r#"[{ "after": 1, "output": "stands.png" },
            { "after": 1, "output": "side.png", "position": [0, -2, 1] }]"#,
    ]);
    let color = |file| {
        let place = (40 * 1280 + 60) * 4;
        agent.picture(file)[place..place + 3].to_vec()
    };
    assert_eq!(color("runs.png"), [255, 0, 0]);
    assert_eq!(color("stands.png"), [0, 0, 0]);
    // Nobody looks from there.
    assert_ne!(color("side.png"), [0, 0, 0]);
}

#[test]
fn scripted_moves_use_a_button() {
    let agent = Agent::new("using");
    // Stops out of touch of the button, looks at it, and goes through the door.
    let end = |used: bool| {
        let moves = json!([
            { "seconds": 0.42, "forward": 1, "facing": 14 },
            { "seconds": 0.5, "facing": 17, "pitch": -15 },
            { "seconds": 0.1, "use": used },
            { "seconds": 0.07, "forward": 1, "facing": -90 },
            { "seconds": 0.7 },
            { "seconds": 0.5, "forward": 1, "facing": 0 },
        ]);
        let moves = moves.to_string();
        let played = agent.done(&["run-game", "--map", "machines", "--moves", &moves]);
        played["after"][5]["position"][0].as_f64().unwrap()
    };
    assert!(end(false) < 0.0);
    assert!(end(true) > 1.0);
}

#[test]
fn a_picture_shows_the_effects_that_the_player_sees() {
    let agent = Agent::new("effects");
    agent.create_game();
    let text = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture tiles\n\
        box min 5 -9 0 max 6 9 9 texture tiles\nentity bomb name bomb";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let script = "entity_type('bomb', 'x')\nstate('done', false, 'x')\nfunction tick(self)
        if time() < 1 or get(self, 'done') then return end
        set(self, 'done', true)
        flash_screen(vector.create(255, 0, 0), 1)
        shake_screen(vector.zero, 5, 4)
        show_message('The bomb went off', 3)
    end";
    fs::create_dir_all(agent.0.join("game/scripts")).unwrap();
    fs::write(agent.0.join("game/scripts/bomb.luau"), script).unwrap();
    agent.done(&[
        "screenshot",
        "--folder",
        "game",
        "--renderer",
        "soft",
        "--output",
        "over.png",
        "--moves",
        r#"[{ "seconds": 1.2 }, { "seconds": 1 }, { "seconds": 3 }]"#,
        "--also",
        r#"[{ "after": 0, "output": "before.png" },
            { "after": 1, "output": "flash.png" },
            { "after": 1, "output": "side.png", "position": [0, -4, 1], "facing": 0 },
            { "after": 2, "output": "message.png" }]"#,
    ]);
    let is_red = |file| {
        let place = (600 * 1280 + 640) * 4;
        let [r, g, _] = agent.picture(file)[place..place + 3] else {
            unreachable!()
        };
        r > 200 && g < 100
    };
    assert!(is_red("flash.png"));
    assert!(!is_red("side.png") && !is_red("message.png"));
    // Everything is over in the end.
    let before = agent.picture("before.png");
    assert_ne!(before, agent.picture("message.png"));
    assert_eq!(before, agent.picture("over.png"));
}

#[test]
fn a_player_sees_what_they_hold_the_same_way_every_time() {
    let agent = Agent::new("holds");
    agent.create_game();
    let text = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture tiles\nentity giver";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let script = "entity_type('giver', 'Lets players hold things')
    function tick(self)
        for _, player in players() do player_hold(player, 'wrench') end
    end";
    fs::create_dir_all(agent.0.join("game/scripts")).unwrap();
    fs::write(agent.0.join("game/scripts/giver.luau"), script).unwrap();
    let wrench = include_bytes!("../../../test-files/models/wrench.glb");
    fs::create_dir_all(agent.0.join("game/models")).unwrap();
    fs::write(agent.0.join("game/models/wrench.glb"), wrench).unwrap();
    let take = |name: &str| {
        let moves = r#"[{ "seconds": 0.5, "forward": 1 }, { "seconds": 0.05, "facing": 40 }]"#;
        let output = format!("{name}.png");
        let also = json!([
            { "after": 0, "output": format!("{name}-before.png") },
            { "after": 1, "output": format!("{name}-ahead.png") },
        ]);
        let args = ["screenshot", "--folder", "game", "--renderer", "soft"];
        let rest = ["--output", &output, "--moves", moves, "--also"];
        agent.done(&[&args[..], &rest, &[&also.to_string()]].concat());
        ["-before", "-ahead", ""].map(|end| agent.picture(&format!("{name}{end}.png")))
    };
    let pictures = take("first");
    assert!(pictures == take("second"));
    // The handle is the only red thing here.
    let red = pictures.map(|picture| {
        let is_red = |p: &&[u8; 4]| p[0] > 40 && p[1] < p[0] / 2;
        picture.as_chunks::<4>().0.iter().filter(is_red).count()
    });
    assert_eq!(red[0], 0);
    assert!(red[1] > 5000 && red[2] > 5000, "{red:?}");
}

#[test]
fn a_player_is_seen_from_elsewhere_and_breaks_things() {
    let agent = Agent::new("breaks");
    agent.create_game();
    let text = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture tiles\nentity breakable name pane touch true\n\
        box min 2 -9 0 max 2.2 9 9 texture metal entity pane";
    fs::write(agent.0.join("game/maps/start.map"), text).unwrap();
    let args = [
        "screenshot",
        "--folder",
        "game",
        "--renderer",
        "soft",
        "--output",
        "after.png",
        "--moves",
        r#"[{ "seconds": 1, "forward": 1 }]"#,
        "--also",
        r#"[{ "after": 0, "output": "before.png" },
            { "after": 0, "output": "side.png", "position": [0, -4, 1], "facing": 90 }]"#,
    ];
    agent.done(&args);
    let middle = |file| agent.picture(file)[(360 * 1280 + 640) * 4..][..3].to_vec();
    // The pane, and then nothing.
    assert_ne!(middle("before.png"), [0, 0, 0]);
    assert_eq!(middle("after.png"), [0, 0, 0]);
    // The jacket is the only orange thing here.
    let [r, g, b] = middle("side.png")[..] else {
        panic!()
    };
    assert!(r > g + 40 && g > b, "{r} {g} {b}");
}

/// The only test that may look at the examples, because people change them all the
/// time: each map can be opened, whatever is in it.
#[test]
fn every_map_of_the_examples_opens() {
    let agent = Agent::new("examples");
    let examples = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut opened = 0;
    for project in fs::read_dir(examples).unwrap() {
        let project = project.unwrap();
        let folder = project.file_name().into_string().unwrap();
        for map in fs::read_dir(project.path().join("maps")).unwrap() {
            let map = format!("maps/{}", map.unwrap().file_name().to_str().unwrap());
            let project = ["--workspace", examples, "--folder", &folder];
            let fast = ["--map", &map, "--quality", "preview"];
            agent.done(&[&["compile-map"], &project[..], &fast].concat());
            opened += 1;
        }
    }
    assert!(opened > 0);
}

#[test]
fn pictures_that_cannot_be_taken_or_saved_leave_nothing() {
    let agent = Agent::new("refused");
    fs::write(agent.0.join("mine.png"), "mine").unwrap();
    let problem = |also: &str| {
        let args = ["screenshot", "--renderer", "soft", "--output", "new.png"];
        let moves = ["--moves", r#"[{ "seconds": 0.1 }]"#, "--also", also];
        let (code, error) = agent.json(&[&args[..], &moves].concat());
        assert!(!agent.0.join("new.png").exists());
        assert!(!agent.0.join("other.png").exists());
        (code, error)
    };
    let shot = |after: u32, output: &str| json!({ "after": after, "output": output }).to_string();
    for (also, field) in [
        (format!("[{}]", shot(2, "other.png")), "also[0].after"),
        (format!("[{}]", shot(1, "other.gif")), "also[0].output"),
        (format!("[{}]", shot(1, "new.png")), "output"),
        (format!("[{}]", shot(1, "New.png")), "output"),
        (
            format!("[{},{}]", shot(0, "same.png"), shot(1, "Same.png")),
            "also[1].output",
        ),
        (
            format!("[{}]", vec![shot(0, "other.png"); 9].join(",")),
            "also",
        ),
    ] {
        let (code, error) = problem(&also);
        assert_eq!((code, &error["problems"][0]["field"]), (2, &json!(field)));
    }
    let both = [shot(0, "other.png"), shot(1, "mine.png")].join(",");
    let (code, error) = problem(&format!("[{both}]"));
    assert_eq!((code, &error["file"]), (1, &json!("mine.png")));
    assert_eq!(fs::read(agent.0.join("mine.png")).unwrap(), b"mine");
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

#[test]
fn a_player_starts_on_a_model_but_never_in_one() {
    let agent = Agent::new("on-a-model");
    agent.create_game();
    let models = agent.0.join("game/models");
    fs::create_dir_all(&models).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(models.join("drum.glb"), drum).unwrap();
    let create = |map: &str, spawn: &str| {
        let floor = "box min -9 -9 -1 max 9 9 0 texture tiles";
        let lines = json!(["isotope-map 1", floor, "model drum at 3 0 0", spawn]);
        let in_map = ["create-map", "--folder", "game", "--map", map, "--lines"];
        agent.json(&[&in_map[..], &[&lines.to_string()]].concat())
    };
    let (code, error) = create("maps/in.map", "spawn at 3 0 0");
    assert_eq!(code, 1, "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("stuck in a shape"), "{message}");
    assert!(!agent.0.join("game/maps/in.map").exists());

    let (code, made) = create("maps/on.map", "spawn at 3 0 1");
    assert_eq!(code, 0, "{made}");
    let on = ["run-game", "--folder", "game", "--map", "maps/on.map"];
    let played = agent.done(&[&on[..], &["--moves", r#"[{ "seconds": 1 }]"#]].concat());
    let height = played["after"][0]["position"][2].as_f64().unwrap();
    assert!((height - 0.89).abs() < 0.02, "{played}");
    assert_eq!(played["after"][0]["on_ground"], true);
}

#[test]
fn a_model_can_be_looked_at() {
    let agent = Agent::new("model");
    agent.create_game();
    let models = agent.0.join("game/models");
    fs::create_dir_all(&models).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(models.join("drum.glb"), drum).unwrap();
    fs::write(models.join("half.glb"), &drum[..drum.len() / 2]).unwrap();

    let args = |model: &'static str, output: &'static str| {
        let start = ["screenshot-model", "--folder", "game", "--renderer", "soft"];
        [&start[..], &["--model", model, "--output", output]].concat()
    };
    let saved = agent.done(&args("models/drum.glb", "game/front.png"));
    assert_eq!(saved["materials"], json!(["drum", "lid", "cap"]));
    assert_eq!(saved["max"], json!([0.302, 0.302, 0.89]));
    assert_eq!(saved["warning"], Value::Null);
    let below = args("models/drum.glb", "game/below.png");
    agent.done(&[&below[..], &["--pitch", "60", "--facing=-90"]].concat());
    assert!(agent.picture("game/front.png") != agent.picture("game/below.png"));

    let plant = include_bytes!("../../../test-files/models/plant.glb");
    fs::write(models.join("plant.glb"), plant).unwrap();
    let saved = agent.done(&args("models/plant.glb", "game/still.png"));
    assert_eq!(saved["bones"], 5);
    let expected = json!([
        { "name": "grow", "seconds": 1.0 },
        { "name": "sway", "seconds": 1.0 },
    ]);
    assert_eq!(saved["animations"], expected);
    let height = |saved: &Value| saved["max"][2].as_f64().unwrap();
    let sway = [
        &args("models/plant.glb", "game/sway.png")[..],
        &["--animation", "sway", "--at", "0.25"],
    ];
    let swayed = agent.done(&sway.concat());
    assert!(height(&swayed) < height(&saved) - 0.1, "{swayed}");
    assert!(agent.picture("game/still.png") != agent.picture("game/sway.png"));

    // This one rests half as high again, until an animation ends that.
    let mut importers = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let mut high = model_gltf::import(plant, &importers.take().unwrap()).unwrap();
    let skeleton = high.skeleton.as_mut().unwrap();
    skeleton.shapes.push(assets::Shape {
        name: "high".into(),
        rest: 1.0,
    });
    skeleton.animations = vec![assets::Animation {
        name: "sink".into(),
        repeats: false,
        events: Vec::new(),
        tracks: Vec::new(),
        shapes: vec![assets::ShapeTrack {
            shape: 0,
            step: false,
            times: vec![0.0, 1.0],
            weights: vec![1.0, 0.0],
        }],
        looks: Vec::new(),
    }];
    for mesh in &mut high.meshes {
        let points = mesh.points.iter().zip(0..);
        let offsets = points.map(|(at, point)| assets::Offset {
            point,
            position: [0.0, 0.0, at.position[2] / 2.0],
            normal: [0.0; 3],
        });
        mesh.shapes = vec![offsets.filter(assets::Offset::is_visible).collect()];
    }
    fs::write(models.join("high.glb"), model_gltf::write(&high, None)).unwrap();
    let rests = agent.done(&args("models/high.glb", "game/high.png"));
    assert!(
        (height(&rests) - height(&saved) * 1.5).abs() < 0.01,
        "{rests}"
    );
    let sink = [
        &args("models/high.glb", "game/sunk.png")[..],
        &["--animation", "sink", "--at", "1"],
    ];
    let sunk = agent.done(&sink.concat());
    assert!((height(&sunk) - height(&saved)).abs() < 0.01, "{sunk}");
    assert!(agent.picture("game/sunk.png") != agent.picture("game/high.png"));

    // Without `hitboxes`, there are none in the result.
    assert_eq!(swayed["hitboxes"], json!([]));
    let boxes = args("models/plant.glb", "game/boxes.png");
    let boxes = agent.done(&[&boxes[..], &["--hitboxes"]].concat());
    let named = |bone: &str| {
        let mut all = boxes["hitboxes"].as_array().unwrap().iter();
        all.any(|hitbox| hitbox["bone"] == bone)
    };
    assert!(named("stem.2"), "{boxes}");
    assert!(agent.picture("game/still.png") != agent.picture("game/boxes.png"));
    fs::write(
        models.join("plant.hitboxes.toml"),
        "[\"stem.2\"]\nskip = true",
    )
    .unwrap();
    let fewer = args("models/plant.glb", "game/fewer.png");
    let fewer = agent.done(&[&fewer[..], &["--hitboxes"]].concat());
    let count = |saved: &Value| saved["hitboxes"].as_array().unwrap().len();
    assert_eq!(count(&fewer), count(&boxes) - 1);
    for (more, input, expected) in [
        (["--animation", "run"], "animation", "grow, sway"),
        (["--at", "1"], "at", "an animation"),
    ] {
        let start = args("models/plant.glb", "game/broken.png");
        let (_, error) = agent.json(&[&start[..], &more].concat());
        assert_eq!(error["problems"][0]["field"], input, "{error}");
        assert!(error.to_string().contains(expected), "{error}");
    }

    for (model, expected) in [
        ("models/half.glb", "cut short"),
        ("models/none.glb", "does not exist"),
        ("../drum.glb", "name"),
    ] {
        let (code, error) = agent.json(&args(model, "game/broken.png"));
        assert_eq!(code, 1, "{error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains(expected), "{message}");
        assert!(!agent.0.join("game/broken.png").exists());
    }

    // The project decides how detailed pictures are.
    let settings = agent.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let small = format!("texture_size = 128\n{text}");
    fs::write(&settings, small).unwrap();
    let saved = agent.done(&args("models/drum.glb", "game/small.png"));
    let warning = saved["warning"].as_str().unwrap();
    assert!(warning.contains("512 x 256"), "{warning}");
}

#[test]
fn a_heavy_model_is_reduced_to_the_limits_of_its_type() {
    let agent = Agent::new("reduce");
    agent.create_game();
    let models = agent.0.join("game/models");
    fs::create_dir_all(&models).unwrap();
    let player = include_bytes!("../../model_reduce/tests/heavier/player.glb");
    let mut importers = modules::assemble(&[&texture_png::PngModule]).unwrap();
    let importers = importers.take().unwrap();
    let heavy = heavier::heavier(&model_gltf::import(player, &importers).unwrap(), 10);
    let heavy = model_gltf::write(&heavy, None);
    fs::write(models.join("full.glb"), &heavy).unwrap();
    fs::write(models.join("light.glb"), player).unwrap();
    let reduce = |model: &'static str, output: &'static str| {
        let start = ["reduce-model", "--folder", "game"];
        [&start[..], &["--model", model, "--output", output]].concat()
    };

    // Games can't use it as it is.
    let look = ["screenshot-model", "--folder", "game", "--renderer", "soft"];
    let look = |model| {
        let more = ["--model", model, "--output", "game/look.png"];
        agent.json(&[&look[..], &more].concat())
    };
    let (code, error) = look("models/full.glb");
    assert_eq!(code, 1);
    assert!(error["fix"].as_str().unwrap().contains("reduce-model"));

    // The file that shows the players is a character.
    let done = agent.done(&reduce("models/full.glb", "game/models/player.glb"));
    assert_eq!(done["model_type"], "character");
    assert_eq!(done["warning"], Value::Null);
    assert_eq!(done["output"], "game/models/player.glb");
    let limit = json!({ "triangles": 5000, "texture_size": 1024, "bones": 64 });
    assert_eq!(done["limit"], limit);
    let (before, after) = (&done["before"], &done["after"]);
    assert_eq!(before["triangles"], 264_000);
    assert_eq!(before["textures"], json!([[2048, 2048]]));
    assert_eq!(before["bytes"], heavy.len());
    let triangles = after["triangles"].as_u64().unwrap();
    assert!((4500..=5000).contains(&triangles), "{done}");
    assert_eq!(after["textures"], json!([[1024, 1024]]));
    for same in ["bones", "animations"] {
        assert_eq!(before[same], after[same]);
    }
    let (_, shown) = look("models/player.glb");
    assert_eq!(shown["triangles"], triangles);
    assert_eq!(shown["animations"].as_array().unwrap().len(), 8);

    // Any other model is a small prop, with fewer bones. Nothing is written.
    let (code, error) = agent.json(&reduce("models/full.glb", "game/models/new.glb"));
    assert_eq!(code, 1);
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("22 bones") && message.contains("at most 16"));
    assert!(error["fix"].as_str().unwrap().contains("simpler rig"));
    assert!(!models.join("new.glb").exists());

    // The project can give it another type, and that type other limits.
    let settings = agent.0.join("game/isotope.toml");
    let mut text = fs::read_to_string(&settings).unwrap();
    text += "\n[model_types]\n\"models/full.glb\" = \"held_item\"\n\
        \"models/light.glb\" = \"character\"\n\
        [models.held_item]\ntriangles = 2000\n";
    fs::write(&settings, text).unwrap();
    let done = agent.done(&reduce("models/full.glb", "game/models/new.glb"));
    assert_eq!(done["model_type"], "held_item");
    let triangles = done["after"]["triangles"].as_u64().unwrap();
    assert!((1800..=2000).contains(&triangles), "{done}");

    // It never replaces a file, not even its own.
    for output in ["game/models/player.glb", "game/models/full.glb"] {
        let (code, error) = agent.json(&reduce("models/full.glb", output));
        assert_eq!(code, 1);
        assert!(error["message"].as_str().unwrap().contains("exists"));
    }
    assert_eq!(fs::read(models.join("full.glb")).unwrap(), heavy);

    // What fits its limits can be used as it is.
    let done = agent.done(&reduce("models/light.glb", "game/models/lighter.glb"));
    assert_eq!(done["output"], Value::Null);
    assert_eq!(done["before"], done["after"]);
    assert!(!models.join("lighter.glb").exists());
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

/// The number of the line with the player start.
fn spawn_line(map: &[u8]) -> usize {
    let map = std::str::from_utf8(map).unwrap();
    1 + map
        .lines()
        .position(|line| line.starts_with("spawn"))
        .unwrap()
}

#[test]
fn an_agent_saves_a_group_and_places_it_twice() {
    let agent = Agent::new("group");
    agent.create_game();
    let mcp = Mcp::start(&agent);
    let done = |command: &str, input: Value| {
        let (result, value) = mcp.call(command, input);
        assert_eq!(result["isError"], false, "{command}: {value}");
        value
    };
    let more = [
        "entity door  name hall  move \"0 0 2\"  # up",
        "box min 1 -1 0  max 1.5 1 2  texture metal  entity hall",
        "entity button  name bell  target hall",
        "box min 0.5 -1 1  max 0.75 -0.75 1.25  texture metal  entity bell",
    ];
    let map = "maps/cellar.map";
    let file = agent.0.join("game").join(map);
    let lines = [&SMALL_MAP[..], &more].concat();
    let input = json!({ "folder": "game", "map": map, "lines": lines });
    let made = done("create-map", input);
    let group = "groups/door.group";
    let save = |lines: Value, group: &str| json!({ "folder": "game", "map": map, "revision": made["revision"], "lines": lines, "group": group });
    // The entities of both shapes come along.
    let saved = done("save-group", save(json!([8, 6]), group));
    let expected = [
        "isotope-group 1",
        "entity door  name hall  move \"0 0 2\"  # up",
        "box min 0 -1 0  max 0.5 1 2  texture metal  entity hall",
        "entity button  name bell  target hall",
        "box min -0.5 -1 1  max -0.25 -0.75 1.25  texture metal  entity bell",
    ];
    assert_eq!(saved["lines"], json!(expected));
    let path = agent.0.join("game").join(group);
    let written = fs::read_to_string(&path).unwrap();
    assert_eq!(written, expected.join("\n") + "\n");
    let error = mcp.refused("save-group", save(json!([3]), group));
    assert!(
        error["message"]
            .as_str()
            .unwrap()
            .contains("already exists")
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), written);
    let error = mcp.refused("save-group", save(json!([6, 2]), "groups/b.group"));
    assert_eq!(error["line"], 2);
    let groups = done("list-groups", json!({ "folder": "game" }));
    assert_eq!(groups["groups"], json!([group]));

    let before = fs::read_to_string(&file).unwrap();
    let place = |revision: &Value, at: Value| json!({ "folder": "game", "map": map, "revision": revision, "group": group, "at": at });
    let first = done("place-group", place(&made["revision"], json!([-2, 2, 0])));
    let second = done(
        "place-group",
        place(&first["revision"], json!([-2, -2, 0.1])),
    );
    let added = "\
        entity door  name hall-2  move \"0 0 2\"  # up\n\
        box min -2 1 0  max -1.5 3 2  texture metal  entity hall-2\n\
        entity button  name bell-2  target hall-2\n\
        box min -2.5 1 1  max -2.25 1.25 1.25  texture metal  entity bell-2\n\
        entity door  name hall-3  move \"0 0 2\"  # up\n\
        box min -2 -3 0.1  max -1.5 -1 2.1  texture metal  entity hall-3\n\
        entity button  name bell-3  target hall-3\n\
        box min -2.5 -3 1.1  max -2.25 -2.75 1.35  texture metal  entity bell-3\n";
    assert_eq!(fs::read_to_string(&file).unwrap(), before.clone() + added);
    let compiled = done(
        "compile-map",
        json!({ "folder": "game", "map": map, "quality": "preview" }),
    );
    assert_eq!(compiled["entities"], 6);
    let warnings = compiled["warnings"].to_string();
    assert!(!warnings.contains("hall"), "{warnings}");

    // An old version, a place outside, and a file with a mistake.
    mcp.refused("place-group", place(&made["revision"], json!([0, 0, 0])));
    for x in [999.9, 2000.0, 1e300] {
        mcp.refused("place-group", place(&second["revision"], json!([x, 0, 0])));
    }
    for _ in 0..2 {
        done("undo-map", json!({ "folder": "game", "map": map }));
    }
    assert_eq!(fs::read_to_string(&file).unwrap(), before);
    fs::write(&path, "isotope-group 1\n\nbax").unwrap();
    let error = mcp.refused("place-group", place(&made["revision"], json!([0, 0, 0])));
    assert_eq!(
        (&error["file"], &error["line"]),
        (&json!("game/groups/door.group"), &json!(3))
    );
    let checked = done("check-project", json!({ "folder": "game" }));
    assert_eq!(checked["warnings"][0]["file"], "game/groups/door.group");
}

#[test]
fn a_map_uses_every_sound_in_a_list() {
    let agent = Agent::new("sound-list");
    agent.create_game();
    let sounds = agent.0.join("game/sounds");
    fs::create_dir_all(&sounds).unwrap();
    for name in ["drip-1", "drip-2", "drop"] {
        fs::write(sounds.join(format!("{name}.wav")), "").unwrap();
    }
    let map = "isotope-map 1\nspawn at 0 0 0\nentity random_sound sound \"drip-1 drip-2\"\n";
    fs::write(agent.0.join("game/maps/cave.map"), map).unwrap();
    let list = agent.done(&["list-assets", "--folder", "game", "--kind", "sound"]);
    let assets = list["assets"].as_array().unwrap();
    for (name, used) in [("drip-1", true), ("drip-2", true), ("drop", false)] {
        let asset = assets.iter().find(|asset| asset["name"] == name).unwrap();
        assert_eq!(asset["used"], used, "{name}");
    }
}

#[test]
fn sprites_and_marks_use_their_pictures() {
    let agent = Agent::new("sprite-pictures");
    agent.create_game();
    let textures = agent.0.join("game/textures");
    fs::create_dir_all(&textures).unwrap();
    for name in ["glow", "sign", "hole", "hole_metal", "other_metal"] {
        fs::write(textures.join(format!("{name}.png")), "").unwrap();
    }
    let map = "isotope-map 1\nspawn at 0 0 0\nsprite glow at 0 0 1\n\
               mark sign at 0 0 0 facing 0 0 1\nmark gone at 0 0 0 facing 0 0 1\n";
    fs::write(agent.0.join("game/maps/cave.map"), map).unwrap();
    let script = "entity_type(\"gun\", \"\")\nfunction started(self)\n\
                  place_mark(\"hole\", place(self), vector.create(0, 0, 1))\nend\n";
    fs::write(agent.0.join("game/scripts/gun.luau"), script).unwrap();
    let list = agent.done(&["list-assets", "--folder", "game", "--kind", "texture"]);
    let assets = list["assets"].as_array().unwrap();
    // `hole_metal` is for holes in metal, and nothing places `other`.
    for (name, used) in [
        ("glow", true),
        ("sign", true),
        ("hole", true),
        ("hole_metal", true),
        ("other_metal", false),
    ] {
        let asset = assets.iter().find(|asset| asset["name"] == name).unwrap();
        assert_eq!(asset["used"], used, "{name}");
    }
    let missing = list["missing"].as_array().unwrap();
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert_eq!(missing[0]["file"], "textures/gone.png");
}

#[test]
fn an_agent_places_models_alone_and_in_a_group() {
    let agent = Agent::new("place-models");
    agent.create_game();
    let models = agent.0.join("game/models");
    fs::create_dir_all(models.join("yard")).unwrap();
    let drum = include_bytes!("../../../test-files/models/drum.glb");
    fs::write(models.join("yard/drum.glb"), drum).unwrap();
    fs::write(models.join("broken.glb"), "no model").unwrap();
    let wrench = include_bytes!("../../../test-files/models/wrench.glb");
    let mcp = Mcp::start(&agent);
    let done = |command: &str, input: Value| {
        let (result, value) = mcp.call(command, input);
        assert_eq!(result["isError"], false, "{command}: {value}");
        value
    };
    let list = |kind: Value| done("list-assets", json!({ "folder": "game", "kind": kind }));
    let listed = |list: &Value, name: &str| {
        let mut assets = list["assets"].as_array().unwrap().iter();
        assets.find(|asset| asset["name"] == name).unwrap().clone()
    };

    // How large it is, before it is anywhere.
    let all = list(json!("model"));
    let mut drum = json!({
        "kind": "model", "name": "yard/drum", "file": "models/yard/drum.glb", "package": null,
        "used": false, "min": [-0.302, -0.302, 0.0], "max": [0.302, 0.302, 0.89],
        "triangles": 1216,
        "limits": {
            "model_type": "small_prop",
            "limit": { "triangles": 1500, "texture_size": 512, "bones": 16 },
            "now": { "triangles": 1216, "texture_size": 512, "bones": 0 },
            "before": null,
            "over": false,
        },
        "lighter": [{ "triangles": 850 }, { "triangles": 425 }],
    });
    assert_eq!(listed(&all, "yard/drum"), drum);
    assert_eq!(listed(&all, "broken")["min"], Value::Null);
    // An artist can make one of the lighter versions. Nothing uses the drum yet.
    fs::write(models.join("yard/drum.farthest.glb"), wrench).unwrap();
    let all = list(json!("model"));
    let version = listed(&all, "yard/drum.farthest");
    assert_eq!(version["used"], false);
    assert_eq!(version["lighter"], Value::Null);
    let file = "models/yard/drum.farthest.glb";
    drum["lighter"] = json!([{ "triangles": 850 }, { "triangles": 60, "file": file }]);
    assert_eq!(listed(&all, "yard/drum"), drum);
    // Games leave out what they make themselves if it has more triangles than that, and
    // use it if the file is broken.
    let lighter = || listed(&list(json!("model")), "yard/drum")["lighter"].clone();
    let farthest = models.join("yard/drum.farthest.glb");
    let far = models.join("yard/drum.far.glb");
    fs::rename(&farthest, &far).unwrap();
    let file = "models/yard/drum.far.glb";
    assert_eq!(lighter(), json!([{ "triangles": 60, "file": file }]));
    fs::write(&far, "no model").unwrap();
    assert_eq!(
        lighter(),
        json!([{ "triangles": 850 }, { "triangles": 425 }])
    );
    fs::remove_file(&far).unwrap();
    fs::write(&farthest, wrench).unwrap();
    assert_eq!(all["mistakes"][0]["file"], "game/models/broken.glb");
    let quick = listed(&list(Value::Null), "yard/drum");
    assert_eq!(quick["min"], Value::Null, "{quick}");

    // How long sounds and music last.
    let test_files = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files");
    for file in ["sounds/button.wav", "music/theme.ogg"] {
        let to = agent.0.join("game").join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(test_files.join(file), to).unwrap();
    }
    fs::write(agent.0.join("game/sounds/broken.wav"), "no sound").unwrap();
    let sounds = list(json!("sound"));
    assert_eq!(listed(&sounds, "button")["seconds"], 0.36);
    assert_eq!(listed(&sounds, "broken")["seconds"], Value::Null);
    assert_eq!(sounds["mistakes"][0]["file"], "game/sounds/broken.wav");
    assert_eq!(listed(&list(json!("music")), "theme")["seconds"], 24.0);

    let map = "maps/cellar.map";
    let input = json!({ "folder": "game", "map": map, "lines": SMALL_MAP });
    let made = done("create-map", input);
    let compile = || {
        let input = json!({ "folder": "game", "map": map, "quality": "preview" });
        done("compile-map", input)
    };
    let empty = compile();
    assert_eq!(empty["models"], 0);
    let add = json!([{ "line": 5, "insert": [
        "model yard/drum at 2 2 0  turn 30",
        "model yard/drun at 2 -2 0",
        "model yard/drun at 3 -2 0",
        "model broken at 0 3 0",
        "entity door  name lid",
        "model yard/drum at 2 2 1  solid none  entity lid  # on top",
    ] }]);
    let revision = &made["revision"];
    let input = json!({ "folder": "game", "map": map, "revision": revision, "edits": add });
    let edited = done("edit-map", input);
    let compiled = compile();
    assert_eq!(compiled["models"], 5);
    let about_models = |compiled: &Value| {
        let warnings = compiled["warnings"].as_array().unwrap().clone();
        let mut warnings = warnings.into_iter();
        let of_models = |warning: &Value| warning["message"].as_str().unwrap().contains("model");
        warnings.by_ref().filter(of_models).collect::<Vec<_>>()
    };
    // Each file once, where the map names it first.
    let [wrong, broken] = &about_models(&compiled)[..] else {
        panic!("{compiled}");
    };
    let expected = json!({
        "file": format!("game/{map}"), "line": 6,
        "message": "the model models/yard/drun.glb does not exist",
        "fix": "add the file, or use the name of another model",
    });
    assert_eq!(*wrong, expected);
    assert_eq!(broken["line"], 8);

    let all = list(json!("model"));
    drum["used"] = json!(true);
    assert_eq!(listed(&all, "yard/drum"), drum);
    assert_eq!(
        listed(&list(json!("model")), "yard/drum.farthest")["used"],
        true
    );
    let missing = json!([{
        "kind": "model", "file": "models/yard/drun.glb", "used_by": map, "line": 6,
    }]);
    assert_eq!(all["missing"], missing);

    let group = "groups/drums.group";
    let input = json!({ "folder": "game", "map": map, "revision": edited["revision"], "lines": [5, 10], "group": group });
    let saved = done("save-group", input);
    let expected = json!([
        "isotope-group 1",
        "model yard/drum at 0 0 0  turn 30",
        "entity door  name lid",
        "model yard/drum at 0 0 1  solid none  entity lid  # on top",
    ]);
    assert_eq!(saved["lines"], expected);
    let mut revision = edited["revision"].clone();
    for y in [0, 1] {
        let input = json!({ "folder": "game", "map": map, "revision": revision, "group": group, "at": [-2, y, 0] });
        revision = done("place-group", input)["revision"].clone();
    }
    let input = json!({ "folder": "game", "map": map, "from": 11 });
    let lines = done("read-map", input)["lines"].take();
    let lines = lines.as_array().unwrap().iter();
    let lines: Vec<_> = lines.map(|line| line["text"].as_str().unwrap()).collect();
    let expected = [
        "model yard/drum at -2 0 0  turn 30",
        "entity door  name lid-2",
        "model yard/drum at -2 0 1  solid none  entity lid-2  # on top",
        "model yard/drum at -2 1 0  turn 30",
        "entity door  name lid-3",
        "model yard/drum at -2 1 1  solid none  entity lid-3  # on top",
    ];
    assert_eq!(lines, expected);
    let compiled = compile();
    assert_eq!(compiled["models"], 9);
    assert_eq!(about_models(&compiled).len(), 2, "{compiled}");
}

const SMALL_MAP: [&str; 4] = [
    "isotope-map 1",
    "ambient 255 255 255",
    "spawn at 0 0 0",
    "box min -4 -4 -1  max 4 4 0  texture tiles",
];

#[test]
fn an_agent_builds_and_changes_a_map() {
    let agent = Agent::new("edit");
    agent.create_game();
    let mcp = Mcp::start(&agent);
    let done = |command: &str, input: Value| {
        let (result, value) = mcp.call(command, input);
        assert_eq!(result["isError"], false, "{command}: {value}");
        value
    };
    let map = "maps/cellar.map";
    let file = agent.0.join("game").join(map);
    let input = json!({ "folder": "game", "map": map, "lines": SMALL_MAP });
    let made = done("create-map", input.clone());
    assert!(mcp.refused("create-map", input)["message"].is_string());
    let maps = done("list-maps", json!({ "folder": "game" }));
    assert_eq!(maps["maps"], json!([map, "maps/start.map"]));

    let first = fs::read_to_string(&file).unwrap();
    let edit = |revision: &Value, edits: Value| json!({ "folder": "game", "map": map, "revision": revision, "edits": edits });
    let door = json!([
        { "line": 5, "insert": [
            "entity door  name hall  touch true",
            "box min 1 -1 0  max 1.2 1 2  texture metal  entity hall",
        ] },
        { "line": 2, "remove": 1, "insert": ["ambient 90 90 90  # dark"] },
    ]);
    let second = done("edit-map", edit(&made["revision"], door.clone()));
    assert_eq!(second["line_count"], 6);
    let lines = json!({ "folder": "game", "map": map, "contains": "door" });
    let lines = done("read-map", lines);
    assert_eq!(lines["revision"], second["revision"]);
    let expected = json!([{ "line": 5, "text": "entity door  name hall  touch true" }]);
    assert_eq!(lines["lines"], expected);
    let compiled = done(
        "compile-map",
        json!({ "folder": "game", "map": map, "quality": "preview" }),
    );
    assert_eq!(compiled["entities"], 1);

    // The numbers of an old version, and an edit that breaks the map.
    let old = mcp.refused("edit-map", edit(&made["revision"], door));
    assert!(old["fix"].as_str().unwrap().contains("read-map"), "{old}");
    let kept = fs::read(&file).unwrap();
    let bad = json!([{ "line": 1, "remove": 0, "insert": [] }]);
    mcp.refused("edit-map", edit(&second["revision"], bad));
    let bad = json!([{ "line": 5, "insert": ["bax min 0 0 0"] }]);
    let error = mcp.refused("edit-map", edit(&second["revision"], bad));
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("nothing was changed"), "{message}");
    assert!(message.ends_with("in the line: bax min 0 0 0"), "{message}");
    assert_eq!(fs::read(&file).unwrap(), kept);

    // Undoing outlives the program, and forward and back end where they were.
    drop(mcp);
    let step = |command: &str| agent.json(&[command, "--folder", "game", "--map", map]);
    let (code, undone) = step("undo-map");
    assert_eq!((code, &undone["can_redo"]), (0, &json!(1)));
    assert_eq!(fs::read_to_string(&file).unwrap(), first);
    assert_eq!(step("undo-map").0, 1);
    assert_eq!(step("redo-map").1["revision"], second["revision"]);
    assert_eq!(fs::read(&file).unwrap(), kept);

    // What someone else wrote is never lost.
    let other = String::from_utf8(kept).unwrap() + "# by hand\n";
    fs::write(&file, &other).unwrap();
    let (code, error) = step("undo-map");
    assert_eq!(code, 1);
    assert!(error["message"].as_str().unwrap().contains("another way"));
    assert_eq!(fs::read_to_string(&file).unwrap(), other);
    // Git sees nothing of the old versions.
    let ignored = fs::read_to_string(agent.0.join("game/.isotope/.gitignore")).unwrap();
    assert_eq!(ignored, "*\n");
}

#[test]
fn agents_learn_what_maps_can_be_built_from() {
    let agent = Agent::new("blocks");
    agent.create_game();
    let script = "entity_type(\"beacon\", \"Blinks\")\n";
    fs::write(agent.0.join("game/scripts/beacon.luau"), script).unwrap();
    let material = "texture = \"bricks\"\ntransparency = \"blended\"\n";
    fs::write(agent.0.join("game/materials/haze.toml"), material).unwrap();
    fs::write(agent.0.join("game/materials/bad.toml"), "texture = 3").unwrap();

    let types = agent.done(&["list-entity-types", "--folder", "game"]);
    let types = types["types"].as_array().unwrap();
    let door = types.iter().find(|t| t["name"] == "door").unwrap();
    assert_eq!(door["needs_shapes"], true);
    let moves = door["properties"].as_array().unwrap();
    let moves = moves.iter().find(|p| p["name"] == "move").unwrap();
    assert_eq!(moves["default"], "0 0 2.5");
    assert!(types.iter().any(|t| t["name"] == "beacon"));

    let list = agent.done(&["list-materials", "--folder", "game"]);
    let list = list["materials"].as_array().unwrap();
    let named = |name: &str| list.iter().find(|m| m["name"] == name).unwrap();
    assert_eq!(named("bricks")["surface"], "stone");
    assert_eq!(named("lamp")["gives_light"], true);
    assert_eq!(named("haze")["see_through"], true);
    assert_eq!(named("haze")["file"], "materials/haze.toml");
    assert!(named("bad")["problem"].is_string());

    let guide = agent.done(&["show-guide", "--topic", "script-functions"]);
    assert!(guide["text"].as_str().unwrap().contains("## entity_type"));
    let guide = agent.done(&["show-guide", "--topic", "item-scripts"]);
    assert!(guide["text"].as_str().unwrap().contains("# Item scripts"));
    let guide = agent.done(&["show-guide", "--topic", "item-functions"]);
    assert!(guide["text"].as_str().unwrap().contains("## pressed"));
    let guide = agent.done(&["show-guide", "--topic", "view-functions"]);
    assert!(guide["text"].as_str().unwrap().contains("## draw_text"));
    let map = agent.done(&["read-map", "--from", "2", "--to", "3"]);
    assert_eq!(map["lines"].as_array().unwrap().len(), 2);
}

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

    /// The result that the protocol wraps, and its first text as JSON.
    fn call(&self, command: &str, input: Value) -> (Value, Value) {
        self.connection.call(command, input).expect("an answer")
    }

    fn refused(&self, command: &str, input: Value) -> Value {
        let (result, error) = self.call(command, input.clone());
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

/// Every version that a map has had since the last one that was thrown away.
struct Versions {
    all: Vec<String>,
    now: usize,
}

#[test]
fn a_program_that_is_stopped_at_any_moment_loses_nothing() {
    let agent = Agent::new("stopped");
    agent.create_game();
    let (map, new) = ("maps/start.map", "maps/new.map");
    let file = |name: &str| agent.0.join("game").join(name);
    // So large that writing it takes a while.
    let start = fs::read_to_string(file(map)).unwrap() + &"# a long comment\n".repeat(20_000);
    // Git can give the first map other line ends on Windows.
    let start = start.replace("\r\n", "\n");
    fs::write(file(map), &start).unwrap();
    let whole: Vec<&str> = start.lines().collect();
    let mut versions = Versions {
        all: vec![start.clone()],
        now: 0,
    };
    let input = json!({ "folder": "game", "map": map });
    let started = Instant::now();
    let mut stops = 0;
    // Four at least, and one change, also where programs are slow.
    while started.elapsed() < Duration::from_secs(12) || stops < 4 || versions.now == 0 {
        let mut mcp = Mcp::start(&agent);

        // The map is as it was before the last change, or as it was to become.
        let found = fs::read_to_string(file(map)).unwrap();
        let near = versions.now.saturating_sub(1)..versions.all.len();
        let now = near.rev().find(|&i| versions.all[i] == found);
        versions.now = now.unwrap_or_else(|| panic!("half a map after {stops} stops"));
        // All the way back and forward would take too long.
        let steps = versions.now.min(2);
        for (command, back) in [("undo-map", true), ("redo-map", false)] {
            for step in 1..=steps {
                let (result, answer) = mcp.call(command, input.clone());
                assert_eq!(result["isError"], false, "{command}, {stops}: {answer}");
                let left = if back { step } else { steps - step };
                let found = fs::read_to_string(file(map)).unwrap();
                assert!(found == versions.all[versions.now - left], "{command}");
            }
        }
        if let Ok(found) = fs::read_to_string(file(new)) {
            assert!(found == start, "half a new map after {stops} stops");
            fs::remove_file(file(new)).unwrap();
        }

        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        // Longer each time, so that slow computers also get to the later commands.
        let most = 60_000 * (1 + stops % 5 + stops / 20);
        let delay = Duration::from_micros(u64::from(nanos.subsec_nanos()) / 1000 % most);
        let Mcp {
            program,
            connection,
        } = &mut mcp;
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(delay);
                program.kill().unwrap();
            });
            for turn in 0.. {
                let answer = match turn % 6 {
                    0 => {
                        let _ = fs::remove_file(file(new));
                        let input = json!({ "folder": "game", "map": new, "lines": whole });
                        connection.call("create-map", input)
                    }
                    3 => {
                        versions.now -= 1;
                        connection.call("undo-map", input.clone())
                    }
                    4 => {
                        versions.now += 1;
                        connection.call("redo-map", input.clone())
                    }
                    _ => {
                        let line = format!("# {stops} {turn}");
                        let old = &versions.all[versions.now];
                        let edit = json!({
                            "folder": "game", "map": map,
                            "revision": project::revision(old.as_bytes()),
                            "edits": [{ "line": 2, "insert": [line] }],
                        });
                        let (first, rest) = old.split_once('\n').unwrap();
                        let new = format!("{first}\n{line}\n{rest}");
                        versions.all.truncate(versions.now + 1);
                        versions.all.push(new);
                        versions.now += 1;
                        connection.call("edit-map", edit)
                    }
                };
                let Some((result, answer)) = answer else {
                    break;
                };
                assert_eq!(result["isError"], false, "{stops}: {answer}");
            }
        });
        stops += 1;
        // Whether the last one happened, nobody knows yet.
        let found = fs::read_to_string(file(map)).unwrap();
        if found == start {
            versions.now = 0;
        }
    }
    agent.done(&["undo-map", "--folder", "game", "--map", map]);
    let left = fs::read_dir(file(".isotope")).unwrap();
    let mut left: Vec<_> = left.map(|entry| entry.unwrap().file_name()).collect();
    left.sort();
    assert_eq!(left, [".gitignore", "history", "lock"]);
}

#[test]
fn agents_work_in_the_open_project_and_nowhere_else() {
    let agent = Agent::new("mcp");
    agent.create_game();
    agent.done(&["create-project", "--folder", "other", "--author", "Bob"]);
    assert_eq!(agent.json(&["--mcp", "gone"]).0, 1);
    let mcp = Mcp::start(&agent);

    // A new command belongs in the checks below, if it can reach any file.
    let (_, list) = mcp.call("list-commands", json!({}));
    let list = list["commands"].as_array().unwrap();
    let names: Vec<_> = list.iter().map(|c| c["name"].as_str().unwrap()).collect();
    let checked = [
        "build-package",
        "change-things",
        "check-project",
        "compile-map",
        "copy-file",
        "copy-from-project",
        "copy-project",
        "create-map",
        "create-project",
        "delete-file",
        "edit-file",
        "edit-map",
        "export-game",
        "find-in-map",
        "find-package-versions",
        "import-models",
        "inspect-package",
        "install-package",
        "list-assets",
        "list-commands",
        "list-entity-types",
        "list-files",
        "list-groups",
        "list-maps",
        "list-materials",
        "list-packages",
        "list-projects",
        "list-scripts",
        "list-texts",
        "list-things",
        "measure-game",
        "place-group",
        "read-file",
        "read-map",
        "redo-file",
        "redo-map",
        "reduce-model",
        "remove-package",
        "rename-file",
        "replay-game",
        "run-game",
        "save-group",
        "screenshot",
        "screenshot-menu",
        "screenshot-model",
        "show-crash-reports",
        "show-guide",
        "show-in-view",
        "show-licenses",
        "show-view",
        "try-menu",
        "undo-file",
        "undo-map",
        "write-definitions",
        "write-file",
        "write-files",
    ];
    assert_eq!(names, checked);
    let (_, crashes) = mcp.call("show-crash-reports", json!({}));
    assert_eq!(crashes["folder"], json!(agent.log_folder()));

    // One that it may read is only no recorded game.
    let replay = |file: &str| json!({ "file": file, "folder": "game" });
    let found = mcp.refused("replay-game", replay("game/isotope.toml"));
    assert!(found.to_string().contains("recorded game"), "{found}");
    for file in ["other/isotope.toml", "game/../other/isotope.toml"] {
        let refused = mcp.refused("replay-game", replay(file));
        assert!(
            !refused.to_string().contains("a recorded game"),
            "{refused}"
        );
    }

    let drum = include_bytes!("../../../test-files/models/drum.glb");
    for folder in ["game", "other"] {
        fs::create_dir_all(agent.0.join(folder).join("models")).unwrap();
        fs::write(agent.0.join(folder).join("models/drum.glb"), drum).unwrap();
    }
    let look = |folder: &str, model: &str, output: &str| json!({ "folder": folder, "model": model, "output": output, "renderer": "soft" });
    let model = "models/drum.glb";
    let (result, _) = mcp.call("screenshot-model", look("game", model, "game/drum.png"));
    assert_eq!(result["content"][1]["text"], "game/drum.png");
    assert_eq!(result["content"][2]["mimeType"], "image/png");

    // Its texture is now too large.
    let settings = agent.0.join("game/isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let text = format!("{text}\n[models.small_prop]\ntexture_size = 64\n");
    fs::write(&settings, text).unwrap();
    let reduce = |folder: &str, model: &str, output: &str| json!({ "folder": folder, "model": model, "output": output });
    let (_, reduced) = mcp.call("reduce-model", reduce("game", model, "game/a.glb"));
    assert_eq!(reduced["model_type"], "small_prop");
    let warning = reduced["warning"].as_str().unwrap();
    assert!(warning.contains("[model_types]"), "{warning}");
    assert_eq!(reduced["before"]["textures"][0], json!([512, 256]));
    assert_eq!(reduced["after"]["textures"][0], json!([64, 32]));

    let build = |folder: &str, output: &str| json!({ "folder": folder, "output": output });
    let inspect = |package: &str| json!({ "package": package });
    let (_, built) = mcp.call("build-package", build("game", "game/a.package"));
    let (_, inspected) = mcp.call("inspect-package", inspect("game/a.package"));
    assert_eq!(built["files"], inspected["files"]);
    fs::copy(
        agent.0.join("game/a.package"),
        agent.0.join("other/a.package"),
    )
    .unwrap();

    let of_package = |folder: &str, package: &str| json!({ "folder": folder, "package": package });
    let install = of_package("game", "game/a.package");
    let (_, installed) = mcp.call("install-package", install);
    let input = of_package("game", installed["name"].as_str().unwrap());
    // The project has the same files itself, so nothing uses those of the package.
    mcp.call("remove-package", input);

    let also = json!([
        { "after": 0, "output": "game/z.png", "facing": 90 },
        { "after": 0, "output": "game/a.png", "facing": 180 },
    ]);
    let input =
        json!({ "folder": "game", "output": "game/m.png", "also": also, "renderer": "soft" });
    let (result, shot) = mcp.call("screenshot", input);
    let content = result["content"].as_array().unwrap();
    let names = [
        &shot["output"],
        &shot["also"][0]["output"],
        &shot["also"][1]["output"],
    ];
    assert_eq!(names, ["game/m.png", "game/z.png", "game/a.png"]);
    assert_eq!(content.len(), 1 + 2 * names.len());
    let mut sizes = HashSet::new();
    for (name, shown) in names.iter().zip(content[1..].chunks(2)) {
        assert_eq!(&shown[0]["text"], *name);
        assert_eq!(shown[1]["mimeType"], "image/png");
        // The start of every PNG file, as Base64.
        let image = shown[1]["data"].as_str().unwrap();
        assert!(image.starts_with("iVBORw0KGgo"), "not a PNG file");
        let size = fs::metadata(agent.0.join(name.as_str().unwrap())).unwrap();
        assert_eq!(image.len() as u64, size.len().div_ceil(3) * 4);
        sizes.insert(image.len());
    }
    // So that a mix-up would have been noticed.
    assert_eq!(sizes.len(), names.len());

    fs::write(agent.0.join("game/maps/bad.map"), "isotope-map 1\nbax").unwrap();
    let input = json!({ "folder": "game", "map": "maps/bad.map" });
    let error = mcp.refused("compile-map", input);
    assert_eq!(
        (&error["file"], &error["line"]),
        (&json!("game/maps/bad.map"), &json!(2))
    );
    assert!(error["fix"].is_string());

    let other_map = fs::read(agent.0.join("other/maps/start.map")).unwrap();
    let revision = project::revision(&other_map);
    let change = |command: &str, folder: &str, map: &str| match command {
        "create-map" => json!({ "folder": folder, "map": map, "lines": SMALL_MAP }),
        "edit-map" => {
            let edits = json!([{ "line": 2, "insert": ["# mine"] }]);
            json!({ "folder": folder, "map": map, "revision": revision, "edits": edits })
        }
        _ => json!({ "folder": folder, "map": map }),
    };
    let group_input = |command: &str, folder: &str, map: &str, group: &str| {
        let mut input =
            json!({ "folder": folder, "map": map, "revision": revision, "group": group });
        match command {
            "save-group" => input["lines"] = json!([spawn_line(&other_map)]),
            _ => input["at"] = json!([0, 0, 0]),
        }
        input
    };
    fs::create_dir_all(agent.0.join("other/groups")).unwrap();
    let lamp = "isotope-group 1\nlight at 0 0 1 radius 1\n";
    fs::write(agent.0.join("other/groups/a.group"), lamp).unwrap();
    // It works with the right names, because both projects have the same map.
    for command in ["save-group", "place-group"] {
        let (map, group) = ("maps/start.map", "groups/b.group");
        let (result, value) = mcp.call(command, group_input(command, "game", map, group));
        assert_eq!(result["isError"], false, "{value}");
    }
    for group in [
        "../other/groups/a.group",
        "groups/../../other/groups/a.group",
        "groups/a.map",
        "maps/a.group",
        "groups/.group",
    ] {
        for command in ["save-group", "place-group"] {
            mcp.refused(
                command,
                group_input(command, "game", "maps/start.map", group),
            );
        }
    }
    let refuse_export = |folder: &str, output: &str, programs: &str| {
        let input = json!({ "folder": folder, "output": output, "programs": programs });
        let error = mcp.refused("export-game", input);
        // It must not even get that far.
        assert!(!error.to_string().contains("there is no isotope-game"));
    };
    let absolute = agent.0.join("other").to_str().unwrap().to_string();
    for folder in [
        "other",
        "../other",
        "game/../other",
        "GAME",
        ".",
        "",
        &absolute,
    ] {
        for command in [
            "check-project",
            "compile-map",
            "import-models",
            "list-entity-types",
            "list-groups",
            "list-maps",
            "list-materials",
            "list-packages",
            "list-scripts",
            "list-texts",
            "list-things",
            "measure-game",
            "read-map",
            "run-game",
            "write-definitions",
        ] {
            mcp.refused(command, json!({ "folder": folder }));
        }
        let at = json!({ "folder": folder, "at": [0, 0, 0] });
        mcp.refused("find-in-map", at);
        for command in ["create-map", "edit-map", "undo-map", "redo-map"] {
            mcp.refused(command, change(command, folder, "maps/start.map"));
        }
        for command in ["save-group", "place-group"] {
            let (map, group) = ("maps/start.map", "groups/a.group");
            mcp.refused(command, group_input(command, folder, map, group));
        }
        let steps = json!([{ "add": ["# mine"] }]);
        let things = json!({ "folder": folder, "map": "maps/start.map", "steps": steps });
        mcp.refused("change-things", things);
        // `tests/files.rs` has more of these.
        mcp.refused("list-files", json!({ "folder": folder }));
        for command in ["read-file", "undo-file", "redo-file"] {
            mcp.refused(command, json!({ "folder": folder, "file": "isotope.toml" }));
        }
        for command in ["copy-file", "rename-file"] {
            let map = json!({ "folder": folder, "file": "maps/start.map", "to": "maps/b.map" });
            mcp.refused(command, map);
        }
        let new = json!({ "folder": folder, "file": "texts/a.toml", "lines": [] });
        mcp.refused("write-file", new);
        let menu = json!({ "folder": folder, "menu": "a", "output": "game/b.png" });
        mcp.refused("screenshot-menu", menu);
        mcp.refused("try-menu", json!({ "folder": folder }));
        mcp.refused("screenshot-model", look(folder, model, "game/b.png"));
        mcp.refused("reduce-model", reduce(folder, model, "game/b.glb"));
        mcp.refused("build-package", build(folder, "game/b.package"));
        refuse_export(folder, "game/b", "game");
        refuse_export("game", "game/b", folder);
        let package = format!("{folder}/a.package");
        mcp.refused("inspect-package", inspect(&package));
        mcp.refused("install-package", of_package("game", &package));
        mcp.refused("install-package", of_package(folder, "game/a.package"));
        mcp.refused("remove-package", of_package(folder, "game"));
    }
    for map in [
        "../other/maps/start.map",
        "maps/../../other/maps/start.map",
        &absolute,
    ] {
        mcp.refused("compile-map", json!({ "folder": "game", "map": map }));
        mcp.refused("read-map", json!({ "folder": "game", "map": map }));
        mcp.refused("list-things", json!({ "folder": "game", "map": map }));
        let at = json!({ "folder": "game", "map": map, "at": [0, 0, 0] });
        mcp.refused("find-in-map", at);
        for command in ["create-map", "edit-map", "undo-map", "redo-map"] {
            mcp.refused(command, change(command, "game", map));
        }
        let things = json!({ "folder": "game", "map": map, "steps": [{ "add": ["# mine"] }] });
        mcp.refused("change-things", things);
        for command in ["copy-file", "rename-file"] {
            for (file, to) in [(map, "maps/b.map"), ("maps/start.map", map)] {
                let input = json!({ "folder": "game", "file": file, "to": to });
                mcp.refused(command, input);
            }
        }
    }
    for other in [
        "../other/models/drum.glb",
        "models/../../other/models/drum.glb",
    ] {
        mcp.refused("screenshot-model", look("game", other, "game/b.png"));
        let blend = other.replace(".glb", ".blend");
        mcp.refused("import-models", json!({ "folder": "game", "model": blend }));
        mcp.refused("reduce-model", reduce("game", other, "game/b.glb"));
    }
    mcp.refused("create-project", json!({ "folder": "new", "author": "x" }));
    mcp.refused("copy-project", json!({ "folder": "new", "from": "game" }));
    mcp.refused("copy-project", json!({ "folder": "new", "from": "other" }));
    assert!(!agent.0.join("new").exists());
    // It may take files from the project beside its own, but never change that one.
    let copy = |from: &str, folder: &str| json!({ "folder": folder, "from": from, "files": ["models/drum.glb"], "replace": true });
    mcp.refused("copy-from-project", copy("game", "other"));
    mcp.refused("copy-from-project", copy("../other", "game"));
    let (_, copied) = mcp.call("copy-from-project", copy("other", "game"));
    assert_eq!(copied["files"][0]["file"], "game/models/drum.glb");
    let new = json!({ "file": "texts/a.toml", "lines": ["name = 'A'"] });
    mcp.refused("write-files", json!({ "folder": "other", "files": [new] }));
    assert!(!agent.0.join("other/texts/a.toml").exists());
    for output in [
        "b.png",
        "other/b.png",
        "game/../b.png",
        "../b.png",
        "/b.png",
    ] {
        mcp.refused(
            "screenshot",
            json!({ "output": output, "renderer": "soft" }),
        );
        mcp.refused("screenshot-model", look("game", model, output));
        let model_output = output.replace("png", "glb");
        mcp.refused("reduce-model", reduce("game", model, &model_output));
        let package = output.replace("png", "package");
        mcp.refused("build-package", build("game", &package));
        refuse_export("game", &output.replace(".png", ""), "game");
    }
    let also = json!([{ "after": 0, "output": "other/b.png" }]);
    let input = json!({ "output": "game/b.png", "also": also, "renderer": "soft" });
    mcp.refused("screenshot", input);
    assert!(!agent.0.join("game/b.png").exists());
    assert!(!agent.0.join("new").exists());

    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        // To a file and a folder of the project next to this one.
        let game = agent.0.join("game");
        symlink(
            agent.0.join("other/maps/start.map"),
            game.join("maps/link.map"),
        )
        .unwrap();
        symlink(agent.0.join("other"), game.join("out")).unwrap();
        let input = json!({ "folder": "game", "map": "maps/link.map" });
        let error = mcp.refused("compile-map", input);
        assert!(
            error["message"].as_str().unwrap().contains("link"),
            "{error}"
        );
        mcp.refused(
            "screenshot",
            json!({ "output": "game/out/b.png", "renderer": "soft" }),
        );
        mcp.refused("inspect-package", inspect("game/out/a.package"));
        mcp.refused("build-package", build("game", "game/out/b.package"));
        refuse_export("game", "game/out/b", "game");
        // The project itself, swapped while it is open.
        fs::rename(&game, agent.0.join("moved")).unwrap();
        symlink(agent.0.join("other"), &game).unwrap();
        mcp.refused("check-project", json!({ "folder": "game" }));
        mcp.refused(
            "screenshot",
            json!({ "output": "game/b.png", "renderer": "soft" }),
        );
    }
    for file in ["b.png", "b.glb", "b.package"] {
        assert!(!agent.0.join(file).exists());
        assert!(!agent.0.join("other").join(file).exists());
    }

    for log in fs::read_dir(agent.log_folder()).unwrap() {
        let log = fs::read_to_string(log.unwrap().path()).unwrap();
        assert!(
            !log.contains(&mcp.connection.secret),
            "the secret is in a log"
        );
    }
}

#[test]
fn list_texts_shows_what_a_language_lacks() {
    let agent = Agent::new("texts");
    agent.create_game();
    let game = agent.0.join("game");
    let settings = fs::read_to_string(game.join("isotope.toml")).unwrap();
    let write = |file: &str, text: &str| {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(
        "menus/main.toml",
        "[[panels]]\nparts = [
        { kind = 'text', text = 'Hello' },
        { kind = 'button', text = 'Leave', does = 'quit', asks = 'Sure?', yes = 'Yes', no = 'No' },
        { kind = 'key', action = 'jump' },
        { kind = 'saves', does = 'load', empty = '...' },
    ]",
    );
    write(
        "settings.toml",
        "[blood]\nlabel = 'Blood'\nusual = 'a'\nchoices = { a = 'Much' }",
    );
    write(
        "scripts/a.luau",
        "entity_type('a', 'Runs') function tick()\n show_text('top', 'Run!')\n log('Hidden')\nend",
    );
    let check = || {
        let checked = agent.done(&["check-project", "--folder", "game"]);
        let warnings = checked["warnings"].as_array().unwrap().iter();
        let warnings = warnings.map(|w| {
            let words = |name: &str| w[name].as_str().unwrap_or_default().to_string();
            format!("{}: {}", words("file"), words("message"))
        });
        warnings.collect::<Vec<_>>()
    };
    // It needs no translations.
    let none: [&str; 0] = [];
    assert_eq!(check(), none);

    write("isotope.toml", &format!("language = 'en'\n{settings}"));
    write("texts/en.toml", "name = 'English'");
    let german = "name = 'Deutsch'\n[texts]\nHello = 'Hallo'\nLeave = 'Beenden'\n\
        'Sure?' = 'Sicher?'\nYes = 'Ja'\nNo = 'Nein'\nJump = 'Springen'\nBlood = 'Blut'";
    write("texts/de.toml", german);
    write("texts/fr.toml", "name = 'Français'\n[texts]\na = 1");
    let warnings = check();
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    assert!(warnings[0].starts_with("game/texts/fr.toml: "));
    assert_eq!(
        warnings[1],
        "game/texts/de.toml: 1 of 8 texts of menus, controls and settings have no translation, \
         such as \"Much\""
    );

    let list = |more: &[&str]| {
        let command = ["list-texts", "--folder", "game"];
        agent.done(&[&command, more].concat())
    };
    let all = list(&[]);
    assert_eq!(all["written_in"], "en");
    assert_eq!(all["languages"][0]["name"], "Deutsch");
    let texts = all["texts"].as_array().unwrap();
    let find = |text: &str| texts.iter().find(|found| found["text"] == text);
    let leave = json!({ "text": "Leave", "file": "menus/main.toml", "line": 4,
        "translations": { "de": "Beenden" } });
    assert_eq!(find("Leave"), Some(&leave));
    let run = json!({ "text": "Run!", "file": "scripts/a.luau", "line": 2, "translations": {} });
    assert_eq!(find("Run!"), Some(&run));
    assert_eq!(find("mouse left").unwrap()["file"], Value::Null);
    assert!(find("Hidden").is_none() && find("...").is_none());

    let missing = list(&["--language", "de", "--missing"]);
    assert_eq!(missing["count"], all["languages"][0]["missing"]);
    let count = texts.len() - 7;
    assert_eq!(missing["texts"].as_array().unwrap().len(), count);
    let arabic = list(&["--language", "ar"]);
    let language = json!([{ "language": "ar", "name": null, "missing": texts.len() }]);
    assert_eq!(arabic["languages"], language);

    // Characters that no font of the game has, each with the first line that has it: in
    // menus, in translations, and in what scripts show. Nobody reads comments or the log.
    write(
        "menus/main.toml",
        "[[panels]]\nparts = [\n{ kind = 'text', text = '● Hello' },\n\
         { kind = 'text', text = '● ★ Привет سلام …' },\n]",
    );
    write(
        "scripts/a.luau",
        "entity_type('a', 'Runs') function tick()\n show_message('Go ★')\n log('●')\nend",
    );
    write(
        "texts/de.toml",
        &format!("{german}\n# ● is only a comment\nGo = '日 Los'"),
    );
    write(
        "view-scripts/b.luau",
        "function draw()\n\n add_text('日本語中文字漢 日本')\nend",
    );
    let checked = agent.done(&["check-project", "--folder", "game"]);
    let warnings = checked["warnings"].as_array().unwrap().iter();
    let boxes = warnings.filter_map(|w| {
        let message = w["message"].as_str()?;
        let (_, rest) = message.split_once("players see an empty box instead of ")?;
        let (letter, rest) = rest.split_once(", because no font of the game has this character")?;
        assert!(w["fix"].as_str()?.contains("fonts/interface.ttf"));
        Some(format!(
            "{} {}: {letter}{rest}",
            w["file"].as_str()?,
            w["line"]
        ))
    });
    assert_eq!(
        boxes.collect::<Vec<_>>(),
        [
            "game/menus/main.toml 3: \"●\" (U+25CF)",
            "game/menus/main.toml 4: \"★\" (U+2605)",
            "game/texts/de.toml 11: \"日\" (U+65E5)",
            "game/scripts/a.luau 2: \"★\" (U+2605)",
            "game/view-scripts/b.luau 3: \"中\" (U+4E2D)",
            "game/view-scripts/b.luau 3: \"字\" (U+5B57)",
            "game/view-scripts/b.luau 3: \"文\" (U+6587)",
            "game/view-scripts/b.luau 3: \"日\" (U+65E5)",
            "game/view-scripts/b.luau 3: \"本\" (U+672C), and 2 more characters of this file",
        ]
    );
}

#[test]
fn logs_go_to_the_folder_of_the_user_or_the_one_they_chose() {
    let agent = Agent::new("logs");
    let files = |folder: PathBuf| fs::read_dir(folder).map_or(0, |files| files.count());
    let run = |chosen: &str| {
        let mut command = agent.command(&["list-projects"]);
        command.env("ISOTOPE_LOG_FOLDER", chosen);
        command.output().unwrap()
    };
    agent.done(&["list-projects"]);
    assert_eq!(files(agent.log_folder()), 1);
    assert!(run("").status.success());
    assert_eq!(files(agent.log_folder()), 2);
    assert!(!agent.0.join("logs").exists());

    assert!(run("mine/logs").status.success());
    assert_eq!(files(agent.0.join("mine/logs")), 1);
    fs::write(agent.0.join("file"), "").unwrap();
    let output = run("file");
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    // Its start can be written in other ways, such as without the links of macOS.
    let folder = PathBuf::from(agent.0.file_name().unwrap()).join("file");
    let folder = format!("{}: ", folder.display());
    assert!(error.contains("the log can't be written to "), "{error}");
    assert!(error.contains(&folder), "{error}");
    assert_eq!(files(agent.log_folder()), 2);
}

/// A project from a stranger can have any link in it.
#[test]
#[cfg(unix)]
fn logs_do_not_follow_a_link_in_the_current_folder() {
    let agent = Agent::new("log-link");
    let elsewhere = agent.0.join("elsewhere");
    let files = || fs::read_dir(&elsewhere).unwrap().count();
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, agent.0.join("logs")).unwrap();
    agent.done(&["list-projects"]);
    assert_eq!(files(), 0);
    assert_eq!(fs::read_dir(agent.log_folder()).unwrap().count(), 1);

    // The system names no folder for the user.
    let homeless = || {
        let mut command = agent.command(&["list-projects"]);
        command.env_remove("HOME").env_remove("XDG_CONFIG_HOME");
        command
    };
    let output = homeless().output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("ISOTOPE_LOG_FOLDER"), "{error}");
    assert_eq!(files(), 0);

    // Whoever names the link wants it.
    let output = homeless().env("ISOTOPE_LOG_FOLDER", "logs").output();
    assert!(output.unwrap().status.success());
    assert_eq!(files(), 1);
    fs::remove_file(agent.0.join("logs")).unwrap();
    assert!(homeless().status().unwrap().success());
    assert_eq!(fs::read_dir(agent.0.join("logs")).unwrap().count(), 1);
}

#[test]
fn a_command_ends_with_the_program_that_started_it() {
    let agent = Agent::new("ends");
    agent.create_game();
    // Longer than anyone waits.
    let moves = format!("[{}]", [r#"{ "seconds": 60 }"#; 60].join(","));
    let args = ["run-game", "--folder", "game", "--moves", &moves];
    let mut command = agent.command(&[&args[..], &["--until-input-ends", "--json"]].concat());
    command.stdin(Stdio::null());
    let output = command.output().unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty(), "{output:?}");
}

#[test]
fn an_action_that_the_controls_do_not_have_is_reported() {
    let agent = Agent::new("actions");
    agent.create_game();
    let write = |file: &str, text: &str| {
        let file = agent.0.join("game").join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let settings = fs::read_to_string(agent.0.join("game/isotope.toml")).unwrap();
    write(
        "isotope.toml",
        &format!("{settings}\n[play]\ncontrols = \"usual\"\n"),
    );
    write("controls/usual.toml", "[kick]\n[shout]\n");
    // The last two can only be set down: one as the game has no `throw`, and one as it says.
    let text = "isotope-map 1
spawn at 0 0 0
box min -4 -4 -1 max 4 4 0 texture tiles
entity pushable name a carry true throw_action kick
box min 1 0 0 max 1.4 0.4 0.4 texture tiles entity a
entity pushable name b carry true throw_action hurl
box min 2 0 0 max 2.4 0.4 0.4 texture tiles entity b
entity pushable name c carry true
box min 3 0 0 max 3.4 0.4 0.4 texture tiles entity c
entity pushable name d carry true throw_action \"\"
box min 1 2 0 max 1.4 2.4 0.4 texture tiles entity d";
    write("maps/actions.map", text);
    let compile = ["compile-map", "--folder", "game", "--quality", "preview"];
    let compiled = agent.done(&[&compile[..], &["--map", "maps/actions.map"]].concat());
    let warnings = compiled["warnings"].as_array().unwrap().iter();
    let about_actions: Vec<_> = warnings
        .filter(|warning| warning["message"].as_str().unwrap().contains("action"))
        .collect();
    let expected = json!({
        "file": "game/maps/actions.map",
        "line": 6,
        "message": "the pushable names the action \"hurl\" as its throw_action, and the \
                    controls of the game have no such action, so it never happens",
        "fix": "use one of kick, shout, or add [hurl] with its keys to a file in controls",
    });
    assert_eq!(about_actions, [&expected]);
}

#[test]
fn read_map_finds_lines_by_a_text_in_them() {
    let agent = Agent::new("contains");
    agent.create_game();
    let text = "isotope-map 1
spawn at 0 0 0
Path rails  at 0 0 0  at 9 0 0
box min -4 -4 -1 max 4 4 0 texture tiles
path loop  at 0 0 0  at 9 9 0
entity train name tram path loop";
    fs::write(agent.0.join("game/maps/paths.map"), text).unwrap();
    let read = |contains: &str| {
        let map = ["--folder", "game", "--map", "maps/paths.map"];
        let found = agent.done(&[&["read-map"], &map[..], &["--contains", contains]].concat());
        let lines = found["lines"].as_array().unwrap().iter();
        let numbers: Vec<u64> = lines.map(|line| line["line"].as_u64().unwrap()).collect();
        (numbers, found)
    };
    assert_eq!(read("path").0, [3, 5, 6]);
    assert_eq!(read("PATH LOOP").0, [5, 6]);
    let (none, found) = read("rail road");
    assert_eq!(none, [0; 0]);
    assert_eq!(
        found["none_because"],
        "none of the lines 1 to 6 of game/maps/paths.map contains \"rail road\". A text is \
         searched as it is written, with its spaces, and several words only match next to \
         each other"
    );
    assert_eq!(read("path").1["none_because"], Value::Null);
    let map = ["read-map", "--folder", "game", "--map", "maps/paths.map"];
    let after = agent.done(&[&map[..], &["--from", "9"]].concat());
    assert_eq!(
        after["none_because"],
        "game/maps/paths.map has only 6 lines"
    );
}
