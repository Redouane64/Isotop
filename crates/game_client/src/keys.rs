// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the player holds and presses, and the actions that this means.

use controls::{Does, Effect, PlayerControls};
use glam::Vec2;
use platform_api::{ControllerButton, ControllerStick, Event, Key, MouseButton};
use project::ShortName;
use requests::Request;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::time::Duration;
use view_scripts::{Action, Pressed};

use crate::views;

/// How far the wheel turns for one press, in pixels: about one of its steps.
const NOTCH: f32 = 49.0;
/// Nobody presses more keys than this between two frames.
const MAX_REQUESTS: usize = 16;
/// The view jumps no further than this after a frame that took long.
const LONGEST_TURN: Duration = Duration::from_millis(100);

/// The game's own actions, one bit for each by its number in [`controls::Effect::Own`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OwnActions {
    pub held: u16,
    /// Since the last command to the server, however short.
    pub pressed: u16,
}

/// The key that an event presses, if an action can have it. For menus that wait for one.
pub fn pressed_key(event: &Event) -> Option<controls::Key> {
    match event {
        Event::Scrolled { dy, .. } if *dy != 0.0 => wheel(*dy),
        _ => key_of(event)
            .filter(|(_, pressed)| *pressed)
            .map(|(key, _)| key),
    }
}

fn wheel(dy: f32) -> Option<controls::Key> {
    controls::Key::new(if dy > 0.0 { "wheel up" } else { "wheel down" })
}

/// The key that an event presses or releases. The wheel does neither for long.
pub(crate) fn key_of(event: &Event) -> Option<(controls::Key, bool)> {
    let (name, pressed) = match *event {
        Event::Key { key, pressed } => {
            let name = match key {
                Key::Letter(c) | Key::Sign(c) => c.to_string(),
                Key::Digit(n) => n.to_string(),
                Key::Function(n) => format!("F{n}"),
                Key::Numpad(c) => format!("numpad {c}"),
                Key::NumpadEnter => "numpad enter".into(),
                named => format!("{named:?}"),
            };
            (name, pressed)
        }
        Event::MouseButton { button, pressed } => {
            let name = match button {
                MouseButton::Left => "mouse left",
                MouseButton::Right => "mouse right",
                MouseButton::Middle => "mouse middle",
                MouseButton::Back => "mouse back",
                MouseButton::Forward => "mouse forward",
            };
            (name.into(), pressed)
        }
        Event::Controller { button, pressed } => {
            let name = match button {
                ControllerButton::Up => "controller up",
                ControllerButton::Down => "controller down",
                ControllerButton::Left => "controller left",
                ControllerButton::Right => "controller right",
                ControllerButton::South => "controller south",
                ControllerButton::East => "controller east",
                ControllerButton::West => "controller west",
                ControllerButton::North => "controller north",
                ControllerButton::LeftShoulder => "controller left shoulder",
                ControllerButton::RightShoulder => "controller right shoulder",
                ControllerButton::LeftTrigger => "controller left trigger",
                ControllerButton::RightTrigger => "controller right trigger",
                ControllerButton::LeftStick => "controller left stick",
                ControllerButton::RightStick => "controller right stick",
                ControllerButton::Start => "controller start",
                ControllerButton::Select => "controller select",
            };
            (name.into(), pressed)
        }
        _ => return None,
    };
    Some((controls::Key::new(&name)?, pressed))
}

#[derive(Default)]
pub(crate) struct Keys {
    pub controls: PlayerControls,
    held: HashSet<controls::Key>,
    /// Actions that were pressed, and no command has said so yet.
    tapped: BTreeSet<ShortName>,
    /// Those of the game's own that were pressed, and no view script knows it yet.
    news: BTreeSet<ShortName>,
    requests: Vec<Request>,
    /// How far the wheel turned since it last pressed something.
    turned: f32,
    /// Where the sticks of the controller are. Positive is right and down.
    left_stick: Vec2,
    right_stick: Vec2,
    /// When [`Keys::turn`] was last called.
    looked_at: Option<Duration>,
}

impl Keys {
    pub fn new(controls: PlayerControls) -> Self {
        Self {
            controls,
            ..Default::default()
        }
    }

    /// Holding a key down can send it many times. Only the first returns what the engine
    /// does.
    pub fn press(&mut self, key: controls::Key) -> Option<Does> {
        if !self.held.insert(key) {
            return None;
        }
        let (action, _) = self.controls.now().with_key(key)?;
        let action = action.clone();
        self.tap(&action)
    }

    pub fn release(&mut self, key: controls::Key) {
        self.held.remove(&key);
    }

    /// Presses and releases an action. The next command still carries it.
    pub fn tap(&mut self, name: &ShortName) -> Option<Does> {
        let Some(action) = self.controls.now().get(name) else {
            tracing::warn!(action = &**name, "the game has no such action");
            return None;
        };
        let does = match &action.effect {
            Effect::Asks(request) => {
                self.ask(request.clone());
                return None;
            }
            Effect::Engine(does) => Some(*does),
            Effect::Own(_) => {
                self.news.insert(name.clone());
                None
            }
        };
        self.tapped.insert(name.clone());
        does
    }

    /// Whether this presses an action that joins a server.
    pub fn joins(&self, request: &Request) -> bool {
        let Request::Press(name) = request else {
            return false;
        };
        let action = self.controls.now().get(name);
        action.is_some_and(|action| matches!(action.effect, Effect::Asks(Request::Join(_))))
    }

    pub fn ask(&mut self, request: Request) {
        if self.requests.len() < MAX_REQUESTS {
            self.requests.push(request);
        }
    }

    /// Returns the key that this presses and releases, if the wheel turned far enough.
    pub fn turn_wheel(&mut self, dy: f32) -> Option<controls::Key> {
        if self.turned * dy < 0.0 {
            self.turned = 0.0;
        }
        self.turned += dy;
        if self.turned.abs() < NOTCH {
            return None;
        }
        self.turned = 0.0;
        wheel(dy)
    }

    /// Whether an action that does this is held, or was pressed since the last command.
    pub fn is_on(&self, does: Does) -> bool {
        let mut actions = self.controls.now().actions();
        actions.any(|(name, action)| {
            action.effect == Effect::Engine(does)
                && (self.tapped.contains(name) || self.is_held(&action.keys))
        })
    }

    pub fn own(&self) -> OwnActions {
        let mut own = OwnActions::default();
        for (name, action) in self.controls.now().actions() {
            if let Effect::Own(number) = action.effect {
                own.held |= u16::from(self.is_held(&action.keys)) << number;
                own.pressed |= u16::from(self.tapped.contains(name)) << number;
            }
        }
        own
    }

    /// The names of those that [`own`](Self::own) tells about.
    pub fn own_names(&self) -> Vec<&str> {
        let own = self.own();
        let names = self.controls.now().own().enumerate();
        let is_on = |number| (own.held | own.pressed) >> number & 1 != 0;
        let names = names.filter(|(number, _)| is_on(*number));
        names.map(|(_, name)| &**name).collect()
    }

    /// For view scripts, with what was pressed since the last call.
    pub fn take_known(&mut self) -> BTreeMap<String, Action> {
        let news = std::mem::take(&mut self.news);
        views::actions(self.controls.now(), |name, action| Pressed {
            is_held: news.contains(name) || self.is_held(&action.keys),
            was_pressed: news.contains(name),
        })
    }

    /// Forgets what was pressed before there was anything to see.
    pub fn start(&mut self) {
        self.news.clear();
    }

    fn is_held(&self, keys: &[controls::Key]) -> bool {
        keys.iter().any(|key| self.held.contains(key))
    }

    /// A command has carried what was pressed.
    pub fn end_taps(&mut self) {
        self.tapped.clear();
    }

    pub fn push_stick(&mut self, stick: ControllerStick, at: Vec2) {
        match stick {
            ControllerStick::Left => self.left_stick = at,
            ControllerStick::Right => self.right_stick = at,
        }
    }

    /// How much of the full speed the left stick asks for: forward and to the right.
    pub fn walk(&self) -> [f32; 2] {
        [-self.left_stick.y, self.left_stick.x]
    }

    /// How far the right stick turned the view since the last frame, to the right and
    /// down. Pushed all the way for a second, it is 1.
    pub fn turn(&mut self, now: Duration) -> Vec2 {
        let last = self.looked_at.replace(now).unwrap_or(now);
        let time = now.saturating_sub(last).min(LONGEST_TURN);
        // Halfway is only a quarter as fast, for aiming.
        self.right_stick * self.right_stick.length() * time.as_secs_f32()
    }

    pub fn end_game(&mut self) {
        self.tapped.clear();
        self.news.clear();
        self.requests.clear();
    }

    pub fn release_all(&mut self) {
        self.held.clear();
        self.tapped.clear();
        self.news.clear();
        self.turned = 0.0;
        self.left_stick = Vec2::ZERO;
        self.right_stick = Vec2::ZERO;
    }

    pub fn take_requests(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.requests)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use controls::Controls;

    fn name(name: &str) -> ShortName {
        ShortName::new(name).unwrap()
    }

    fn key(name: &str) -> controls::Key {
        controls::Key::new(name).unwrap()
    }

    fn keys(file: &str) -> Keys {
        let controls = Controls::read(file.as_bytes()).unwrap();
        Keys::new(PlayerControls::new(controls, None, None))
    }

    /// Otherwise a file could name a key that nothing presses.
    #[test]
    fn every_key_that_a_file_can_name_can_be_pressed() {
        use {ControllerButton as Pad, MouseButton as Mouse};
        let mut all: Vec<Key> = ('A'..='Z').map(Key::Letter).collect();
        all.extend((0..=9).map(Key::Digit));
        all.extend((1..=12).map(Key::Function));
        all.extend("-=[]\\;',./".chars().map(Key::Sign));
        all.extend("0123456789+-*/.".chars().map(Key::Numpad));
        all.extend([Key::Up, Key::Down, Key::Left, Key::Right]);
        all.extend([Key::Space, Key::Shift, Key::Control, Key::Alt, Key::Tab]);
        all.extend([Key::Enter, Key::NumpadEnter, Key::Backspace, Key::Backquote]);
        all.extend([Key::Insert, Key::Delete, Key::Home, Key::End]);
        all.extend([Key::PageUp, Key::PageDown, Key::Escape]);
        let pressed = true;
        let mut events: Vec<Event> = Vec::new();
        events.extend(all.into_iter().map(|key| Event::Key { key, pressed }));
        let mouse = [Mouse::Left, Mouse::Right, Mouse::Middle, Mouse::Back];
        let mouse = mouse.into_iter().chain([Mouse::Forward]);
        events.extend(mouse.map(|button| Event::MouseButton { button, pressed }));
        let pad = [Pad::Up, Pad::Down, Pad::Left, Pad::Right, Pad::South];
        let pad = pad.into_iter().chain([Pad::East, Pad::West, Pad::North]);
        let pad = pad.chain([Pad::LeftShoulder, Pad::RightShoulder]);
        let pad = pad.chain([Pad::LeftTrigger, Pad::RightTrigger]);
        let pad = pad.chain([Pad::LeftStick, Pad::RightStick, Pad::Start, Pad::Select]);
        events.extend(pad.map(|button| Event::Controller { button, pressed }));
        events.extend([9.0, -9.0].map(|dy| Event::Scrolled { dx: 0.0, dy }));

        let (found, taken): (Vec<_>, Vec<_>) = events
            .iter()
            .partition(|event| pressed_key(event).is_some());
        let taken: Vec<_> = taken.into_iter().copied().collect();
        let of = |key| Event::Key { key, pressed };
        let engine = [Key::Function(3), Key::Function(11), Key::Escape];
        assert_eq!(taken, engine.map(of));
        let found: HashSet<_> = found.into_iter().filter_map(pressed_key).collect();
        assert_eq!(found, controls::Key::all().collect());
    }

    #[test]
    fn a_short_press_lasts_until_a_command_carries_it() {
        let mut keys = keys("[a]\nkeys = ['G']\n[b]\nkeys = ['H', 'J']\n[c]\ndoes = 'jump'");
        assert_eq!(keys.press(key("H")), None);
        assert_eq!(
            keys.own(),
            OwnActions {
                held: 2,
                pressed: 2
            }
        );
        keys.release(key("H"));
        assert_eq!(
            keys.own(),
            OwnActions {
                held: 0,
                pressed: 2
            }
        );
        keys.end_taps();
        assert_eq!(keys.own(), OwnActions::default());

        // It has no key, but a menu can press it.
        assert_eq!(keys.tap(&name("c")), Some(Does::Jump));
        assert!(keys.is_on(Does::Jump));
        keys.end_taps();
        assert!(!keys.is_on(Does::Jump));

        keys.press(key("G"));
        keys.end_taps();
        // The system repeats it.
        assert_eq!(keys.press(key("G")), None);
        assert_eq!(
            keys.own(),
            OwnActions {
                held: 1,
                pressed: 0
            }
        );
        keys.release_all();
        assert_eq!(keys.own(), OwnActions::default());
    }

    #[test]
    fn a_key_asks_once_for_each_press() {
        let mut keys = keys("[a]\nkeys = ['F5']\nrequest = 'save quick'");
        for _ in 0..2 {
            keys.press(key("F5"));
            keys.press(key("F5"));
            keys.release(key("F5"));
        }
        assert_eq!(keys.take_requests().len(), 2);
        assert_eq!(keys.take_requests(), []);
        for _ in 0..1000 {
            keys.tap(&name("a"));
        }
        assert_eq!(keys.take_requests().len(), MAX_REQUESTS);
    }

    #[test]
    fn the_wheel_presses_once_for_each_step() {
        let mut keys = Keys::default();
        assert_eq!(keys.turn_wheel(50.0), Some(key("wheel up")));
        // A touchpad moves in small steps, and turning back starts anew.
        assert_eq!(keys.turn_wheel(-30.0), None);
        assert_eq!(keys.turn_wheel(30.0), None);
        assert_eq!(keys.turn_wheel(-30.0), None);
        assert_eq!(keys.turn_wheel(-30.0), Some(key("wheel down")));
        assert_eq!(keys.turn_wheel(-30.0), None);
    }

    #[test]
    fn the_right_stick_turns_the_view_for_as_long_as_it_is_held() {
        let at = Duration::from_millis;
        let mut keys = Keys::default();
        // Time that passed before does not count.
        assert_eq!(keys.turn(at(5000)), Vec2::ZERO);
        keys.push_stick(ControllerStick::Right, Vec2::new(1.0, 0.0));
        assert!((keys.turn(at(5050)) - Vec2::new(0.05, 0.0)).length() < 1e-6);
        assert_eq!(keys.turn(at(5050)), Vec2::ZERO);
        // The game stood still for a while.
        assert!((keys.turn(at(9000)) - Vec2::new(0.1, 0.0)).length() < 1e-6);
        keys.push_stick(ControllerStick::Right, Vec2::new(0.0, -0.5));
        assert!((keys.turn(at(9100)) - Vec2::new(0.0, -0.025)).length() < 1e-6);
        keys.release_all();
        assert_eq!(keys.turn(at(9200)), Vec2::ZERO);
    }
}
