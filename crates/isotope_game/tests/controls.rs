// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Playing with the keys that a project chose, and those that the player did.

use controls::Key as Name;
use game_client::{Client, OwnActions};
use game_start::{Options, start};
use modules::Module;
use platform_api::{Event, Key, MouseButton, Platform, WindowOptions};
use platform_test::Scripted;
use project::ShortName;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const USUAL: &str = "[forward]\nkeys = ['Up']\ndoes = 'forward'
[use]\nkeys = ['mouse middle']\ndoes = 'use'
[flare]\nkeys = ['G']
[quick-save]\nkeys = ['F5', 'wheel up']\nrequest = 'save quick'\n";
const DRIVING: &str = "[gas]\nkeys = ['W']\ndoes = 'forward'\n";
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";

/// A project, and a folder for what the player chooses. Both are gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let parent = format!("isotope-{name}-{}", std::process::id());
        let parent = std::env::temp_dir().join(parent);
        fs::create_dir(&parent).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&parent, &new).unwrap();
        Self(parent)
    }

    /// Chooses the two files, one of them for a single map.
    fn choose_controls(&self) {
        let game = self.0.join("game");
        let settings = game.join("isotope.toml");
        let text = fs::read_to_string(&settings).unwrap();
        let choices = "[play]\ncontrols = 'usual'\n[maps.'maps/race.map']\ncontrols = 'driving'\n";
        fs::write(settings, format!("{text}\n{choices}")).unwrap();
        fs::create_dir_all(game.join("controls")).unwrap();
        fs::write(game.join("controls/usual.toml"), USUAL).unwrap();
        fs::write(game.join("controls/driving.toml"), DRIVING).unwrap();
        for map in ["start", "race"] {
            fs::write(game.join(format!("maps/{map}.map")), MAP).unwrap();
        }
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Plays 60 frames, and `change` can do something before.
fn play(
    temp: &Path,
    map: Option<&str>,
    events: &[(u32, Event)],
    change: impl Fn(&mut Client),
) -> Client {
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 60,
        events: events.to_vec(),
        scale: 1.0,
    };
    let modules: [&dyn Module; 7] = [
        &render_soft::SoftModule,
        &platform,
        &net_memory::MemoryModule,
        &physics_classic::ClassicModule,
        &map_text::TextModule,
        &audio_silent::SilentModule,
        &script_luau::LuauModule,
    ];
    let mut registry = modules::assemble(&modules).unwrap();
    let project = project::open(&temp.join("game"), &modules::names(&modules)).unwrap();
    let options = Options {
        maps: content::Maps {
            project: Some(project),
        },
        map: map.map(String::from),
        user_folder: Some(temp.join("user")),
        ..Options::default()
    };
    let mut client = start(&mut registry, options, |_| {}).unwrap();
    change(&mut client);
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    client
}

fn press(key: Key) -> Event {
    Event::Key { key, pressed: true }
}

/// How far the player got.
fn distance(client: &Client) -> f32 {
    client.session().unwrap().player().unwrap().position.x
}

#[test]
fn a_project_and_each_of_its_maps_choose_the_keys() {
    let temp = Temp::new("chosen-keys");
    temp.choose_controls();
    let walk = |map, key| distance(&play(&temp.0, map, &[(30, press(key))], |_| {}));
    let (w, up) = (Key::Letter('W'), Key::Up);
    assert!(walk(None, up) > 0.5);
    assert_eq!(walk(None, w), 0.0);
    let race = Some("maps/race.map");
    assert!(walk(race, w) > 0.5);
    assert_eq!(walk(race, up), 0.0);

    // With a mistake in it, nobody should be unable to move.
    fs::write(temp.0.join("game/controls/usual.toml"), "[forward").unwrap();
    assert!(walk(None, w) > 0.5);
}

#[test]
fn keys_reach_the_game_and_the_program() {
    let temp = Temp::new("own-keys");
    temp.choose_controls();
    let button = |button| Event::MouseButton {
        button,
        pressed: true,
    };
    let wheel = Event::Scrolled { dx: 0.0, dy: 50.0 };
    let mut client = play(
        &temp.0,
        None,
        &[
            // While the mouse is free, it only scrolls.
            (28, wheel),
            (29, button(MouseButton::Left)),
            (30, press(Key::Letter('G'))),
            (31, press(Key::Function(5))),
            (32, wheel),
        ],
        |_| {},
    );
    let own = client.own_actions();
    assert_eq!(
        own,
        OwnActions {
            held: 1,
            pressed: 0
        }
    );
    let save = "save quick".parse().unwrap();
    assert_eq!(
        client.take_requests(),
        [save, "save quick".parse().unwrap()]
    );
    assert_eq!(client.take_requests(), []);

    // As a menu does it.
    let flare = ShortName::new("flare").unwrap();
    client.press(&flare).unwrap();
    assert_eq!(
        client.own_actions(),
        OwnActions {
            held: 1,
            pressed: 1
        }
    );
}

#[test]
fn scripts_hear_of_own_actions_and_displays_can_ask_the_program() {
    let temp = Temp::new("scripted-keys");
    temp.choose_controls();
    let game = temp.0.join("game");
    let write = |file: &str, text: &str| {
        let file = game.join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    let script = "entity_type('flares', 'x')
        local count = 0
        function tick(self)
            for _, player in players() do
                if was_pressed(player, 'flare') then
                    count += 1
                    show_text('top', `{count}`)
                end
            end
        end";
    write("scripts/flares.luau", script);
    write(
        "maps/start.map",
        &format!("{MAP}\nentity flares name flares"),
    );
    let display = "function draw()
        if was_pressed('flare') then
            request('save map')
            log(`{key_of('flare')} at volume {setting('volume')}`)
        end
    end";
    write("view-scripts/display.luau", display);
    // The first is shorter than a frame.
    let g = Key::Letter('G');
    let release = Event::Key {
        key: g,
        pressed: false,
    };
    let events = [(30, press(g)), (30, release), (40, press(g))];
    let mut client = play(&temp.0, None, &events, |_| {});
    let texts = client.session().unwrap().texts();
    assert_eq!(texts[0].1.as_str(), "2");
    let save = "save map".parse().unwrap();
    let again = "save map".parse().unwrap();
    assert_eq!(client.take_requests(), [save, again]);
}

#[test]
fn what_a_player_changes_holds_the_next_time() {
    let temp = Temp::new("changed-keys");
    temp.choose_controls();
    let forward = ShortName::new("forward").unwrap();
    let key = game_client::pressed_key(&press(Key::Letter('G'))).unwrap();
    let g = [(30, press(Key::Letter('G')))];
    let client = play(&temp.0, None, &g, |client| {
        let had = client.change_key(&forward, key).unwrap();
        assert_eq!(had.as_deref(), Some("flare"));
    });
    assert!(distance(&client) > 0.5);
    let client = play(&temp.0, None, &g, |_| {});
    assert!(distance(&client) > 0.5);
    let now = client.controls().now();
    assert_eq!(now.get(&forward).unwrap().keys, [Name::new("G").unwrap()]);

    let client = play(&temp.0, None, &g, |client| client.reset_controls());
    assert_eq!(distance(&client), 0.0);
}

#[test]
fn a_display_can_not_join_a_server_through_an_action() {
    let temp = Temp::new("joining-display");
    temp.choose_controls();
    let game = temp.0.join("game");
    let join = "[sneak]\nrequest = 'join 127.0.0.1:9'\n";
    fs::write(game.join("controls/usual.toml"), format!("{USUAL}{join}")).unwrap();
    let display = "function draw()
        request('press sneak')
        request('save map')
    end";
    fs::create_dir_all(game.join("view-scripts")).unwrap();
    fs::write(game.join("view-scripts/display.luau"), display).unwrap();
    let mut client = play(&temp.0, None, &[], |_| {});
    let asked = client.take_requests();
    assert!(!asked.is_empty());
    let save = "save map".parse().unwrap();
    assert!(asked.iter().all(|request| *request == save), "{asked:?}");
}
