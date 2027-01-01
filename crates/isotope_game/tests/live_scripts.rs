// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Someone saves scripts of a project while the game runs.

use game_client::Client;
use game_start::{Options, start};
use modules::Module;
use platform_api::{App, AppResult, Event, Flow, Platform, Window, WindowOptions};
use platform_test::Scripted;
use std::fs;
use std::path::PathBuf;
use std::time::Duration;

const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture tiles
entity teller name main";
const MENU: &str = "[[panels]]\nat = 'top left'
parts = [{ kind = 'button', text = 'Back', does = 'back' }]";

/// Shows its word, whether it still counts from before, and what the item says.
fn teller(word: &str) -> String {
    format!(
        "entity_type('teller', '') state('steps', 0, '') state('item', '', '')
        local calls = 0
        function told(self, message) set(self, 'item', message) end
        function tick(self)
            calls += 1
            set(self, 'steps', get(self, 'steps') + 1)
            for _, player in players() do
                if player_holds(player) ~= 'torch' then player_hold(player, 'torch') end
            end
            local kept = if get(self, 'steps') > calls then 'kept' else 'new'
            show_text('top', `{word} {{kept}} {{get(self, 'item')}}`)
        end"
    )
}

fn torch(message: &str) -> String {
    format!("function step() tell('{message}') end")
}

/// A project that is gone after the test.
struct Temp(PathBuf);

impl Temp {
    fn write(&self, file: &str, text: &str) {
        let path = self.0.join("game").join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Waits for what the screen shows, and then saves a file.
struct Author {
    client: Client,
    folder: Temp,
    steps: Vec<(&'static str, &'static str, String)>,
    done: usize,
    has_menu: bool,
}

impl App for Author {
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()> {
        self.client.start(window)
    }

    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow> {
        self.client.event(window, event)
    }

    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow> {
        // The files are looked at by the real clock.
        std::thread::sleep(Duration::from_millis(2));
        let flow = self.client.frame(window, now)?;
        let texts = self.client.session().map_or(&[][..], |s| s.texts());
        let shown = texts.first().map_or("", |(_, text)| text.as_str());
        if let Some((expected, file, source)) = self.steps.get(self.done) {
            if shown == *expected {
                self.folder.write(file, source);
                self.done += 1;
            }
            return Ok(flow);
        }
        self.has_menu = self.client.has_menu();
        Ok(if self.has_menu { Flow::Exit } else { flow })
    }

    fn is_loading(&self) -> bool {
        self.client.is_loading()
    }
}

#[test]
fn saved_scripts_change_the_running_game() {
    let folder = std::env::temp_dir().join(format!("isotope-live-{}", std::process::id()));
    fs::create_dir(&folder).unwrap();
    let folder = Temp(folder);
    folder.write(
        "isotope.toml",
        "format = 1\nname = 'Live'\nauthor = 'Ada'\nversion = '1.0.0'\nlicense = 'MIT'\nstart_map = 'maps/start.map'",
    );
    folder.write("maps/start.map", MAP);
    folder.write("menus/note.toml", MENU);
    folder.write("scripts/teller.luau", &teller("one"));
    folder.write("item-scripts/torch.luau", &torch("dim"));
    folder.write("view-scripts/view.luau", "function draw() end");

    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 10_000,
        events: Vec::new(),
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
    let project = project::open(&folder.0.join("game"), &modules::names(&modules)).unwrap();
    let options = Options {
        maps: content::Maps {
            project: Some(project),
        },
        ..Options::default()
    };
    let client = start(&mut registry, options, |_| {}).unwrap();
    let view = "function draw() request('open note') end";
    let mut author = Author {
        client,
        folder,
        steps: vec![
            ("one new dim", "scripts/teller.luau", teller("two")),
            // The mistake changes nothing, and the next change still counts.
            ("two kept dim", "scripts/teller.luau", "oops(".into()),
            ("two kept dim", "item-scripts/torch.luau", torch("bright")),
            ("two kept bright", "view-scripts/view.luau", view.into()),
        ],
        done: 0,
        has_menu: false,
    };
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 64,
        height: 36,
        icon: None,
    };
    platform.run(window, &mut author).unwrap();
    assert!(author.has_menu, "after {} files", author.done);
}
