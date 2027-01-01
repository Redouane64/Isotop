// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a map in the same client as real games, but without a window, and says where the
//! time and the memory go.

use crate::command_line::wrong;
use crate::maps::{load, load_parts};
use crate::play::{Move, RunGame, TICK, check_actions, warnings};
use crate::screenshot::{cannot_open, usual_size, wanted_renderer};
use commands::{Command, Context, Error};
use controls::{Action, Controls, Does, Effect, Key};
use game_client::pressed_key;
use game_shared::TICKS_PER_SECOND;
use game_start::{Options, Place, Shell};
use measurements::Report;
use platform_api::{App, ControllerButton, ControllerStick, Event, Flow, MouseButton, Window};
use project::Warning;
use render_api::{Renderers, Target};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use settings::Settings;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// The first ones prepare what later ones only use, and nobody notices them.
const FRAMES_BEFORE: u32 = 10;

#[derive(Deserialize, JsonSchema)]
struct MeasureGame {
    #[serde(flatten)]
    game: RunGame,
    /// The only renderer to use, such as soft, which needs no graphics card. The one in
    /// machine.toml unless given, or else the first that works.
    #[serde(default)]
    renderer: Option<String>,
    /// Width and height of the picture in pixels. 1280 and 720 unless given.
    #[serde(default = "usual_size")]
    #[schemars(inner(range(min = 100, max = 4096)))]
    size: [u32; 2],
}

#[derive(Serialize, JsonSchema)]
struct Measured {
    /// The map that was played first.
    map: String,
    /// The renderer that drew it.
    renderer: String,
    /// About the last 3600 frames, which are a minute of the game.
    #[serde(flatten)]
    report: Report,
    /// What the game left out, such as a script with a mistake.
    warnings: Vec<Warning>,
}

pub fn measure_game() -> Command {
    Command::read_only(
        "measure-game",
        "Plays a map without a window, with the moves of run-game, and says how long each module \
         needed for a frame, what was drawn, how much memory that took, and which frames were the \
         slowest. It draws all 60 frames of each second as fast as it can. That can be faster than \
         real time with gl, but a second of the game can take 20 seconds with soft: so give short \
         moves, and a smaller size. Loading the map comes on top and isn't measured. With gl, the \
         times leave out what the graphics card does by itself.",
        run,
    )
}

fn run(context: &Context, input: MeasureGame) -> Result<Measured, Error> {
    let RunGame {
        folder,
        map,
        start,
        moves,
    } = input.game;
    // For the same errors and warnings as in `run-game`.
    let loaded = load(context, folder.clone(), map)?;
    check_actions(&moves, &loaded.controls)?;
    let keys = moves.iter().enumerate();
    let keys = keys.map(|(i, held)| keys_of(i, held, &loaded.controls));
    let keys = keys.collect::<Result<Vec<_>, _>>()?;
    if moves.iter().all(|held| ticks(held) == 0) {
        return Err(wrong("moves", "at least one tick, 0.02 seconds", "none"));
    }
    let warnings = warnings(loaded.mistakes, folder.as_deref());

    let (maps, mut registry) = load_parts(context, folder.as_deref())?;
    let _ = registry.take::<Box<dyn audio_api::Audio>>();
    let silent: Box<dyn audio_api::Audio> = Box::new(audio_silent::Silent::default());
    registry.provide(silent).map_err(Error::failed)?;
    let renderers = registry.slot::<Renderers>().0.iter();
    let renderers: Vec<_> = renderers.map(|backend| backend.name).collect();
    let drawn_by = Rc::new(Cell::new(""));
    let drew = drawn_by.clone();
    let options = Options {
        settings: Settings::open(None, maps.project.as_ref()).unwrap_or_default(),
        maps,
        map: Some(loaded.name),
        renderer: wanted_renderer(input.renderer)?,
        // Nobody changes a file meanwhile, and the player looks around at once.
        is_exported: true,
        is_trial: true,
        place: start.map(Place::from),
        ..Options::default()
    };
    let shell = Shell::new(&mut registry, options, move |info| drew.set(info.backend));
    let mut game = Game {
        shell: shell.map_err(Error::failed)?,
        window: Offscreen(input.size),
        now: Duration::ZERO,
    };
    let started = game.shell.start(&mut game.window);
    started.map_err(|error| cannot_open(error, &renderers))?;
    game.play(&moves, &keys).map_err(Error::failed)?;
    let report = game.shell.client().measurements().report();
    let why = game.shell.take_told();
    Ok(Measured {
        report: report.ok_or_else(|| {
            let why = why.map_or(String::new(), |why| format!(": {why}"));
            Error::failed(format!("the game ended before anything was measured{why}"))
        })?,
        map: loaded.file,
        renderer: drawn_by.get().into(),
        warnings,
    })
}

fn ticks(held: &Move) -> u32 {
    (held.seconds * TICKS_PER_SECOND as f32).round() as u32
}

struct Offscreen([u32; 2]);

impl Window for Offscreen {
    fn target(&self) -> Target {
        let [width, height] = self.0;
        Target::Offscreen { width, height }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _title: &str) {}
    fn capture_mouse(&mut self, _captured: bool) {}
}

struct Game {
    shell: Shell,
    window: Offscreen,
    now: Duration,
}

type Played<T> = platform_api::AppResult<T>;

impl Game {
    /// Ends early if the game does.
    fn play(&mut self, moves: &[Move], keys: &[Vec<Key>]) -> Played<()> {
        self.play_moves(moves, keys)?;
        self.shell.client_mut().measure(false);
        Ok(())
    }

    fn play_moves(&mut self, moves: &[Move], keys: &[Vec<Key>]) -> Played<()> {
        if self.wait_for_map()? == Flow::Exit {
            return Ok(());
        }
        for _ in 0..FRAMES_BEFORE {
            if self.frame()? == Flow::Exit {
                return Ok(());
            }
        }
        let mut before: &[Key] = &[];
        for (held, keys) in moves.iter().zip(keys) {
            for key in before.iter().filter(|key| !keys.contains(key)) {
                self.press(*key, false)?;
            }
            for key in keys.iter().filter(|key| !before.contains(key)) {
                self.press(*key, true)?;
            }
            before = keys;
            let stick = Event::ControllerStick {
                stick: ControllerStick::Left,
                x: held.side,
                y: -held.forward,
            };
            self.shell.event(&mut self.window, stick)?;
            let [yaw, pitch] = [held.facing, held.pitch].map(|angle| angle.map(f32::to_radians));
            self.shell.client_mut().look_to(yaw, pitch);
            for _ in 0..ticks(held) {
                // A script can open another map.
                if self.wait_for_map()? == Flow::Exit {
                    return Ok(());
                }
                self.shell.client_mut().measure(true);
                if self.frame()? == Flow::Exit {
                    return Ok(());
                }
            }
        }
        Ok(())
    }

    /// Until the player sees it. Measures nothing meanwhile.
    fn wait_for_map(&mut self) -> Played<Flow> {
        while self.shell.client().placement().is_none() {
            self.shell.client_mut().measure(false);
            if self.shell.client().session().is_none() || self.frame()? == Flow::Exit {
                return Ok(Flow::Exit);
            }
            if self.shell.is_loading() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok(Flow::Continue)
    }

    fn frame(&mut self) -> Played<Flow> {
        self.now += TICK;
        self.shell.frame(&mut self.window, self.now)
    }

    fn press(&mut self, key: Key, pressed: bool) -> Played<()> {
        if let Some(event) = event_of(key, pressed) {
            self.shell.event(&mut self.window, event)?;
        }
        Ok(())
    }
}

/// What the player holds down in a move, besides the stick to walk.
fn keys_of(i: usize, held: &Move, controls: &Controls) -> Result<Vec<Key>, Error> {
    let key = |is_it: &dyn Fn(&str, &Action) -> bool, field: &str| {
        let mut actions = controls
            .actions()
            .filter(|(name, action)| is_it(name, action));
        let mut keys = actions.by_ref().flat_map(|(_, action)| &action.keys);
        let key = keys.find(|key| event_of(**key, true).is_some());
        let expected = "an action of the game with a key that can be held down";
        let field = format!("moves[{i}].{field}");
        key.copied()
            .ok_or_else(|| wrong(&field, expected, "one without"))
    };
    let engine = [
        (held.jump, Does::Jump, "jump"),
        (held.duck, Does::Duck, "duck"),
        (held.use_key, Does::Use, "use"),
    ];
    let engine = engine.into_iter().filter(|(is_held, ..)| *is_held);
    let engine = engine
        .map(|(_, does, field)| key(&|_, action| action.effect == Effect::Engine(does), field));
    let own = held.actions.iter();
    let own = own.map(|wanted| key(&|name, _| name == wanted, "actions"));
    engine.chain(own).collect()
}

/// `None` for the wheel, which nobody can hold.
fn event_of(key: Key, pressed: bool) -> Option<Event> {
    use platform_api::Key as Board;
    use {ControllerButton as Pad, MouseButton as Mouse};
    #[rustfmt::skip]
    let named = [
        Board::Up, Board::Down, Board::Left, Board::Right, Board::Space, Board::Shift,
        Board::Control, Board::Alt, Board::Tab, Board::Enter, Board::NumpadEnter,
        Board::Backspace, Board::Backquote, Board::Insert, Board::Delete, Board::Home,
        Board::End, Board::PageUp, Board::PageDown,
    ];
    #[rustfmt::skip]
    let pad = [
        Pad::Up, Pad::Down, Pad::Left, Pad::Right, Pad::South, Pad::East, Pad::West, Pad::North,
        Pad::LeftShoulder, Pad::RightShoulder, Pad::LeftTrigger, Pad::RightTrigger,
        Pad::LeftStick, Pad::RightStick, Pad::Start, Pad::Select,
    ];
    let mouse = [
        Mouse::Left,
        Mouse::Right,
        Mouse::Middle,
        Mouse::Back,
        Mouse::Forward,
    ];
    let board = named.into_iter();
    let board = board.chain(('A'..='Z').map(Board::Letter));
    let board = board.chain((0..=9).map(Board::Digit));
    let board = board.chain((1..=12).map(Board::Function));
    let board = board.chain("-=[]\\;',./".chars().map(Board::Sign));
    let board = board.chain("0123456789+-*/.".chars().map(Board::Numpad));
    let events = |pressed| {
        let board = board.clone().map(move |key| Event::Key { key, pressed });
        let mouse = mouse.map(|button| Event::MouseButton { button, pressed });
        let pad = pad.map(|button| Event::Controller { button, pressed });
        board.chain(mouse).chain(pad)
    };
    let place = events(true).position(|event| pressed_key(&event) == Some(key))?;
    events(pressed).nth(place)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_but_the_wheel_can_be_held() {
        let without = Key::all().filter(|key| event_of(*key, true).is_none());
        let without: Vec<_> = without.map(Key::name).collect();
        assert_eq!(without, ["wheel up", "wheel down"]);
    }
}
