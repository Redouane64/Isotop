// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Someone plays alone and records it. Then a command plays the game again, and someone
//! watches it in the real client.
#![cfg(feature = "luau")]

use commands::Call;
use content::Maps;
use glam::Vec3;
use isotope_game::{Options, start};
use modules::Module;
use platform_api::*;
use render_api::Target;
use serde_json::{Value, json};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// It goes where chance wants.
const IMP: &str = "entity_type('imp', 'For tests')
needs_shapes()
function tick(self)
    if random(0, 1) < 0.1 then
        move_to(self, vector.create(random(-2, 2), random(-2, 2), 0), 4)
    end
end";
const MAP: &str = "isotope-map 1
ambient 255 255 255
box min -20 -20 -1 max 20 20 0 texture a
box min 5 5 0 max 6 6 1 texture a entity imp
entity imp name imp
spawn at 0 0 0 facing 90";
const PROJECT: &str = "format = 1\nname = 'Recorded'\nversion = '1.0.0'\nauthor = 'a'\n\
    license = 'a'\nstart_map = 'maps/a.map'\n";

struct Temp(PathBuf);

impl Temp {
    /// A folder with a project in `game`.
    fn new(name: &str) -> Self {
        let name = format!("isotope-recorded-{name}-{}", std::process::id());
        let temp = Self(std::env::temp_dir().join(name));
        let _ = fs::remove_dir_all(&temp.0);
        for (file, text) in [
            ("isotope.toml", PROJECT),
            ("maps/a.map", MAP),
            ("scripts/imp.luau", IMP),
        ] {
            temp.write(file, text);
        }
        temp
    }

    fn write(&self, file: &str, text: &str) {
        let path = self.0.join("game").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn options(&self) -> Options {
        let names = modules::names(MODULES);
        let project = packages::open(&self.0.join("game"), &names, &["luau"]).unwrap();
        Options {
            maps: Maps {
                project: Some(project),
            },
            ..Options::default()
        }
    }

    /// The only recording.
    fn recording(&self) -> String {
        let files = fs::read_dir(self.0.join("recordings")).unwrap();
        let files: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
        assert_eq!(files.len(), 1, "{files:?}");
        format!("recordings/{}", files[0].to_str().unwrap())
    }

    fn replay(&self, must_match: bool) -> Result<Value, String> {
        let input = json!({
            "folder": "game",
            "file": self.recording(),
            "must_match": must_match,
        });
        run(&self.0, "replay-game", input).map_err(|error| error.to_string())
    }
}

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

const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &audio_silent::SilentModule,
    &script_luau::LuauModule,
];

struct TestWindow;

impl Window for TestWindow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 64,
            height: 36,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

struct Game {
    client: game_client::Client,
    now: Duration,
}

impl Game {
    /// Returns as soon as there is something to see.
    fn new(options: Options) -> Self {
        let mut registry = modules::assemble(MODULES).unwrap();
        let client = start(&mut registry, options, |_| {}).unwrap();
        let now = Duration::ZERO;
        let mut game = Self { client, now };
        game.client.start(&mut TestWindow).unwrap();
        while game.client.placement().is_none() {
            game.frames(1);
            std::thread::sleep(Duration::from_millis(1));
        }
        game
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.now += TICK;
            self.client.frame(&mut TestWindow, self.now).unwrap();
        }
    }

    fn key(&mut self, key: Key, pressed: bool) {
        let event = Event::Key { key, pressed };
        self.client.event(&mut TestWindow, event).unwrap();
    }

    fn press(&mut self, key: Key) {
        self.key(key, true);
        self.key(key, false);
    }

    fn camera(&self) -> Vec3 {
        self.client.placement().unwrap().position
    }

    /// It goes on with the time of the game.
    fn last_command(&self) -> u32 {
        self.client.session().unwrap().last_command()
    }
}

/// Walks forward for two seconds, and then stands for one. Returns where that led.
fn record(temp: &Temp) -> Vec3 {
    let mut game = Game::new(Options {
        record: Some(temp.0.join("recordings")),
        ..temp.options()
    });
    game.key(Key::Letter('W'), true);
    game.frames(120);
    game.key(Key::Letter('W'), false);
    game.frames(60);
    game.client.session().unwrap().player().unwrap().eye()
}

#[test]
fn a_game_that_was_played_alone_runs_again() {
    let temp = Temp::new("again");
    record(&temp);
    let replayed = temp.replay(true).unwrap();
    assert_eq!(replayed["difference"], Value::Null, "{replayed}");
    assert_eq!(replayed["farthest"], 0.0);
    assert_eq!(replayed["doubts"], json!([]));
    assert_eq!(replayed["map"], "game/maps/a.map");
    assert!(replayed["seconds"].as_f64().unwrap() >= 3.0, "{replayed}");

    // It says where a change of the game begins to matter.
    temp.write("scripts/imp.luau", &IMP.replace("0.1", "0.2"));
    let replayed = temp.replay(false).unwrap();
    assert!(replayed["difference"]["tick"].as_u64().unwrap() > 0);
    assert_eq!(replayed["doubts"].as_array().unwrap().len(), 1);
    let error = temp.replay(true).unwrap_err();
    assert!(error.contains("different from tick"), "{error}");

    temp.write("maps/a.map", &MAP.replace("255", "254"));
    let error = temp.replay(false).unwrap_err();
    assert!(error.contains("not the same any more"), "{error}");
    fs::write(temp.0.join(temp.recording()), "nothing").unwrap();
    let error = temp.replay(false).unwrap_err();
    assert!(error.contains("not a recorded game"), "{error}");
}

#[test]
fn someone_can_watch_it_from_everywhere() {
    let temp = Temp::new("watch");
    let end = record(&temp);
    let file = fs::File::open(temp.0.join(temp.recording())).unwrap();
    let mut game = Game::new(Options {
        replay: Some(recordings::open(file).unwrap()),
        ..temp.options()
    });

    // The camera flies, also during a pause, and the game doesn't go on meanwhile.
    game.press(Key::Letter('P'));
    game.frames(2);
    let (camera, command) = (game.camera(), game.last_command());
    game.key(Key::Space, true);
    game.frames(30);
    game.key(Key::Space, false);
    let risen = game.camera() - camera;
    assert!((risen.z - 4.0).abs() < 0.3 && risen.x == 0.0, "{risen}");
    assert_eq!(game.last_command(), command);

    // At an eighth of the speed, a second has about eight ticks.
    game.press(Key::Letter('P'));
    (0..3).for_each(|_| game.press(Key::Left));
    game.frames(64);
    let ticks = game.last_command() - command;
    assert!((7..=10).contains(&ticks), "{ticks}");
    assert!((game.camera() - camera - risen).length() < 0.01);

    // Through the eyes of the player, up to the end and not further.
    (0..5).for_each(|_| game.press(Key::Right));
    game.press(Key::Letter('V'));
    game.frames(200);
    assert!(
        game.camera().distance(end) < 0.05,
        "{} {end}",
        game.camera()
    );
    let command = game.last_command();
    game.frames(30);
    assert_eq!(game.last_command(), command);

    // And back, from where the player was.
    game.press(Key::Letter('V'));
    game.key(Key::Letter('S'), true);
    game.frames(30);
    assert!((game.camera().distance(end) - 4.0).abs() < 0.3);
}
