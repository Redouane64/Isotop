// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player chooses changes the running game, and is still there afterwards.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::Duration;

use audio_api::*;
use game_client::Client;
use isotope_game::{Options, prepare, start};
use modules::{Info, Module, RegisterError, Registry, assemble};
use platform_api::{App, Event, Window};
use render_api::{Backend, RenderError, Renderers, Target};
use settings::{Setting, Settings, Value};

thread_local! {
    /// Each test has its own.
    static VOLUMES: Cell<[f32; 3]> = const { Cell::new([0.0; 3]) };
}

/// Remembers the volumes, and brings a renderer that never works.
struct Parts;

impl Module for Parts {
    fn info(&self) -> Info {
        Info {
            name: "parts",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Renderers>().0.push(Backend {
            name: "broken",
            create: |_| Err(RenderError::Unavailable("no driver".into())),
        });
        registry.provide::<Box<dyn Audio>>(Box::new(Ears))
    }
}

struct Ears;

impl Audio for Ears {
    fn set_volume(&mut self, group: Group, volume: f32) {
        let mut volumes = VOLUMES.get();
        volumes[group as usize] = volume;
        VOLUMES.set(volumes);
    }
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        Ok(SoundId(1))
    }
    fn play(&mut self, _: &Play) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(1))
    }
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn move_to(&mut self, _: PlayingId, _: glam::Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(1))
    }
    fn set_listener(&mut self, _: Listener) {}
}

const MODULES: &[&dyn Module] = &[
    &Parts,
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
];

/// Does what it is asked for only when `settle` is called, as real ones can.
#[derive(Default)]
struct Slow {
    asked: Vec<bool>,
    is_full: bool,
}

impl Slow {
    fn settle(&mut self) {
        self.is_full = self.asked.last().copied().unwrap_or(self.is_full);
    }
}

impl Window for Slow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 32,
            height: 18,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
    fn set_full_screen(&mut self, is_on: bool) {
        self.asked.push(is_on);
    }
    fn is_full_screen(&self) -> bool {
        self.is_full
    }
}

struct Temp(PathBuf);

impl Temp {
    fn new(name: &str) -> Self {
        let name = format!("isotope-client-settings-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn settings(&self) -> Settings {
        Settings::open(Some(&self.0), None).unwrap()
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Without a game, as in a menu before one.
fn client(settings: Settings) -> Client {
    let options = Options {
        settings,
        ..Options::default()
    };
    let mut registry = assemble(MODULES).unwrap();
    prepare(&mut registry, options, |_| {}).unwrap().0
}

fn frame(client: &mut Client, window: &mut Slow, second: u64) {
    client.frame(window, Duration::from_secs(second)).unwrap();
}

#[test]
fn a_change_applies_at_once_and_is_there_after_a_restart() {
    let temp = Temp::new("volume");
    let mut window = Slow::default();
    let mut client = client(temp.settings());
    client.start(&mut window).unwrap();
    assert_eq!(VOLUMES.get(), [1.0, 0.5, 1.0]);
    let settings = client.settings_mut();
    settings.set("volume", Value::Number(0.5)).unwrap();
    settings.set("volume-effects", Value::Number(0.2)).unwrap();
    frame(&mut client, &mut window, 0);
    assert_eq!(VOLUMES.get(), [0.1, 0.25, 0.5]);
    client.event(&mut window, Event::CloseRequested).unwrap();
    assert_eq!(temp.settings().number("volume-effects"), 0.2);
}

#[test]
fn the_setting_and_the_window_agree_on_full_screen() {
    let mut window = Slow::default();
    let mut settings = Settings::default();
    settings.set("full-screen", Value::Switch(true)).unwrap();
    let mut client = client(settings);
    client.start(&mut window).unwrap();
    frame(&mut client, &mut window, 0);
    frame(&mut client, &mut window, 1);
    // A window that is not ready yet has not said no.
    assert!(client.settings().is_on("full-screen"));
    window.settle();
    frame(&mut client, &mut window, 2);
    assert_eq!(window.asked, [true]);

    // The player uses the key for it.
    window.is_full = false;
    frame(&mut client, &mut window, 3);
    assert!(!client.settings().is_on("full-screen"));
    assert_eq!(window.asked, [true]);

    // From a menu, it is only tried out.
    let settings = client.settings_mut();
    let now = Duration::from_secs(4);
    settings
        .change("full-screen", Value::Switch(true), now)
        .unwrap();
    frame(&mut client, &mut window, 4);
    window.settle();
    frame(&mut client, &mut window, 18);
    assert_eq!(client.settings().trial(), Some(1));
    frame(&mut client, &mut window, 19);
    assert_eq!(window.asked, [true, true, false]);
    assert_eq!(client.settings().trial(), None);
}

#[test]
fn a_chosen_renderer_that_does_not_work_ends_nothing() {
    let temp = Temp::new("renderer");
    std::fs::write(temp.0.join("machine.toml"), "renderer = 'broken'").unwrap();
    let mut chosen = client(temp.settings());
    chosen.start(&mut Slow::default()).unwrap();
    assert!(chosen.capture().unwrap().is_ok());
    let Some(Setting::Choice { value, choices }) = chosen.settings().get("renderer") else {
        panic!("it is no choice");
    };
    assert_eq!(value, "broken");
    let names: Vec<_> = choices.iter().map(|(name, _)| &**name).collect();
    assert_eq!(names, ["automatic", "broken", "soft"]);

    // Whoever names one on the command line wants no other.
    let options = Options {
        renderer: Some("broken".into()),
        ..Options::default()
    };
    let mut registry = assemble(MODULES).unwrap();
    let mut named = start(&mut registry, options, |_| {}).unwrap();
    let error = named.start(&mut Slow::default()).unwrap_err();
    assert!(error.to_string().contains("no driver"), "{error}");
}
