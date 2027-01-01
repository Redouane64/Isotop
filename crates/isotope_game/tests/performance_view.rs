// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Opens the performance view and the network view in a game, as a player does and as a game
//! does, and looks at the picture and at the report that the first one leaves behind.

use game_client::Client;
use isotope_game::{Options, prepare};
use modules::Module;
use platform_api::{Event, Key, Platform, WindowOptions};
use platform_test::Scripted;
use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

const MODULES: &[&dyn Module] = &[
    &audio_silent::SilentModule,
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];
const F3: Key = Key::Function(3);
/// Half of the usual window, at half the scale, because drawing takes long here.
const SIZE: [u32; 2] = [640, 360];
const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles";
const CONTROLS: &str = "[measure]\nkeys = ['P']\nrequest = 'show performance'\n\
    [connection]\nkeys = ['N']\nrequest = 'show network'\n";

struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A game with a key of its own for each view.
fn game(name: &str, play: &str) -> Temp {
    let parent = format!("isotope-performance-{name}-{}", std::process::id());
    let temp = Temp(std::env::temp_dir().join(parent));
    fs::create_dir(&temp.0).unwrap();
    let line = |text| project::Line::new(text).unwrap();
    let new = project::NewProject {
        folder: project::FolderName::new("game").unwrap(),
        name: line("Game"),
        author: line("Ada"),
        license: line("MIT"),
    };
    project::create(&temp.0, &new).unwrap();
    let folder = temp.0.join("game");
    fs::write(folder.join("maps/start.map"), MAP).unwrap();
    fs::create_dir_all(folder.join("controls")).unwrap();
    fs::write(folder.join("controls/own.toml"), CONTROLS).unwrap();
    let settings = folder.join("isotope.toml");
    let text = fs::read_to_string(&settings).unwrap();
    let text = format!("{text}\n[play]\ncontrols = 'own'\n{play}\n");
    fs::write(settings, text).unwrap();
    temp
}

/// Plays with these keys, each pressed before a frame. Returns the client and what it
/// saved so far.
fn play(temp: &Temp, keys: &[(u32, Key)]) -> (Client, Rc<RefCell<Vec<String>>>) {
    let project = project::open(&temp.0.join("game"), &["net_memory"]).unwrap();
    let saved = Rc::new(RefCell::new(Vec::new()));
    let reports = saved.clone();
    let options = Options {
        maps: content::Maps {
            project: Some(project),
        },
        save_report: Some(Box::new(move |text| {
            reports.borrow_mut().push(text.into());
            Ok("report.json".into())
        })),
        ..Default::default()
    };
    let mut registry = modules::assemble(MODULES).unwrap();
    let (mut client, games) = prepare(&mut registry, options, |_| {}).unwrap();
    games.play(&mut client, None, None).unwrap();
    let tap = |&(frame, key)| [true, false].map(|pressed| (frame, Event::Key { key, pressed }));
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 60,
        events: keys.iter().flat_map(tap).collect(),
        scale: 0.5,
    };
    let window = WindowOptions {
        title: String::new(),
        width: SIZE[0],
        height: SIZE[1],
        icon: None,
    };
    Box::new(platform).run(window, &mut client).unwrap();
    (client, saved)
}

/// How far to the right and down the picture differs from one without any view.
fn covered(temp: &Temp, keys: &[(u32, Key)]) -> [usize; 2] {
    let picture = |keys: &[_]| play(temp, keys).0.capture().unwrap().unwrap();
    let (without, with) = (picture(&[]), picture(keys));
    let (a, b) = (
        without.rgba.as_chunks::<4>().0,
        with.rgba.as_chunks::<4>().0,
    );
    let width = SIZE[0] as usize;
    let different = (0..a.len()).filter(|&i| a[i] != b[i]);
    different.fold([0, 0], |[x, y], i| {
        [x.max(i % width + 1), y.max(i / width + 1)]
    })
}

#[test]
fn f3_goes_through_the_views() {
    let temp = game("steps", "");
    let [_, numbers] = covered(&temp, &[(30, F3)]);
    assert!((1..40).contains(&numbers), "{numbers}");
    let [right, bottom] = covered(&temp, &[(30, F3), (31, F3)]);
    assert!(bottom > 100, "{bottom}");
    assert!(right < 640 / 2 - 25, "the middle stays free: {right}");
    let network = [(30, F3), (31, F3), (32, F3)];
    let [right, bottom] = covered(&temp, &network);
    assert!(bottom > 100, "{bottom}");
    assert!(right < 640 / 2 - 25, "the middle stays free: {right}");
    let closed = [&network[..], &[(50, F3)]].concat();
    assert_eq!(covered(&temp, &closed), [0, 0]);
}

#[test]
fn a_game_can_show_how_good_the_connection_is() {
    let temp = game("network", "debug_view = false");
    let key = Key::Letter('N');
    assert!(covered(&temp, &[(30, key)])[1] > 100);
    assert_eq!(covered(&temp, &[(30, key), (50, key)]), [0, 0]);
    // It measures no frames, and so leaves no report.
    let (client, saved) = play(&temp, &[(30, key)]);
    assert!(client.measurements().frames().is_empty());
    drop(client);
    assert!(saved.borrow().is_empty());
}

#[test]
fn a_game_can_keep_the_view_for_itself() {
    let temp = game("own", "debug_view = false");
    assert_eq!(covered(&temp, &[(30, F3)]), [0, 0]);
    assert!(covered(&temp, &[(30, Key::Letter('P'))])[1] > 100);
    assert_eq!(
        covered(&temp, &[(30, Key::Letter('P')), (50, Key::Letter('P'))]),
        [0, 0]
    );
}

#[test]
fn closing_the_view_or_the_game_saves_a_report() {
    let temp = game("report", "");
    let (_client, saved) = play(&temp, &[(30, F3), (50, F3)]);
    assert!(saved.borrow().is_empty(), "it is still open");
    let (client, saved) = play(&temp, &[(30, F3), (31, F3), (50, F3)]);
    // As the program stores it.
    let config = diagnostics::Config {
        program: "game",
        version: "1.0.0",
        user_folder: Some(temp.0.clone()),
        console: "error",
    };
    let diagnostics = diagnostics::init(config).unwrap();
    let path = diagnostics.save_report("performance", "json", &saved.borrow()[0]);
    let path = path.unwrap();
    assert_eq!(path.parent(), diagnostics.log_path().parent());
    let report = fs::read(path).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&report).unwrap();
    assert_eq!(report["frames"], 50 - 31);
    let times = report["times"].as_array().unwrap();
    // Honest about itself.
    assert!(times.iter().any(|time| time["name"] == "performance view"));
    drop(client);
    assert_eq!(saved.borrow().len(), 1);

    let (mut client, saved) = play(&temp, &[(30, Key::Letter('P'))]);
    client.leave();
    assert_eq!(saved.borrow().len(), 1);
    let (client, saved) = play(&temp, &[(30, Key::Letter('P'))]);
    drop(client);
    assert_eq!(saved.borrow().len(), 1);
}
