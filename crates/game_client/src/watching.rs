// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What someone sees who watches a recorded game: how fast it goes, and from where they
//! look.

use crate::Client;
use crate::session::Session;
use camera_api::{Axes, Placement};
use controls::Does;
use game_shared::Figure;
use glam::{Vec2, Vec3};
use physics_api::PlayerState;
use platform_api::{Event, Key};
use std::time::Duration;
use ui::{Align, Rect, TextStyle, Ui};

/// How fast a game can go, as a share of its own speed.
const PACES: [(f32, &str); 6] = [
    (0.125, "1/8 speed"),
    (0.25, "1/4 speed"),
    (0.5, "1/2 speed"),
    (1.0, ""),
    (2.0, "double speed"),
    (4.0, "4 times the speed"),
];
const USUAL: usize = 3;
/// In metres per second, whatever the pace of the game is.
const FAST: f32 = 8.0;
const SLOW: f32 = 2.0;
/// Players are shown a moment later than they are.
const REST: Duration = Duration::from_millis(250);
const HELP: &str = "P pauses, the left and right arrow change the speed, and the key for \
                    cameras shows what each player sees";
/// How long the help is there at first.
const HELP_FOR: Duration = Duration::from_secs(12);

/// A server that plays a recorded game.
pub trait Replayed {
    fn progress(&self) -> Seen;

    /// Whoever watches is here now.
    fn watch_from(&self, place: Vec3);
}

/// How far it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub played: Duration,
    pub length: Duration,
    /// The first moment that was not as it is in the recording.
    pub differs_from: Option<Duration>,
}

pub(crate) struct Watching {
    replay: Box<dyn Replayed>,
    pace: usize,
    is_paused: bool,
    /// Where the free camera is, once there is something to see.
    place: Option<Vec3>,
    /// Whose eyes the camera is at.
    whose: Option<u8>,
    /// By the clock of the platform.
    began: Option<Duration>,
    last: Duration,
    /// When the game ended, by its own clock.
    ended: Option<Duration>,
}

impl Watching {
    fn new(replay: Box<dyn Replayed>) -> Self {
        Self {
            replay,
            pace: USUAL,
            is_paused: false,
            place: None,
            whose: None,
            began: None,
            last: Duration::ZERO,
            ended: None,
        }
    }

    /// How fast the time of the game goes now. At its end, it goes on until the last moment
    /// is on the screen.
    pub fn pace(&mut self, time: Duration) -> f32 {
        let seen = self.replay.progress();
        if seen.played >= seen.length {
            self.ended.get_or_insert(time);
        }
        let has_ended = self.ended.is_some_and(|ended| time > ended + REST);
        match self.is_paused || has_ended {
            true => 0.0,
            false => PACES[self.pace].0,
        }
    }

    /// Returns whether the key means something here.
    fn press(&mut self, key: Key) -> bool {
        match key {
            Key::Letter('P') => self.is_paused = !self.is_paused,
            Key::Left => self.pace = self.pace.saturating_sub(1),
            Key::Right => self.pace = (self.pace + 1).min(PACES.len() - 1),
            _ => return false,
        }
        true
    }

    /// Goes on to the eyes of the next player, and after the last one to the free camera.
    fn next_camera(&mut self, session: &Session) {
        let after = |id: &u8| self.whose.is_none_or(|whose| *id > whose);
        self.whose = session.others().find(after);
    }

    pub fn draw(&self, ui: &mut Ui, screen: Rect, now: Duration) {
        let Seen {
            played,
            length,
            differs_from,
        } = self.replay.progress();
        let mut text = format!("Replay {} of {}", clock(played), clock(length));
        let pace = match self.is_paused {
            true => "paused",
            false if played >= length => "ended",
            false => PACES[self.pace].1,
        };
        if !pace.is_empty() {
            text = format!("{text}, {pace}");
        }
        if let Some(from) = differs_from {
            text = format!("{text}\nNot as in the recording since {}", clock(from));
        }
        let is_new = self
            .began
            .is_some_and(|began| now.saturating_sub(began) < HELP_FOR);
        if is_new || self.is_paused {
            text = format!("{text}\n{HELP}");
        }
        let style = TextStyle {
            size: 16.0,
            align: Align::Center,
            ..Default::default()
        };
        let free = screen.shrink(20.0);
        let size = ui.measure(&text, &style, free.size().x.clamp(1.0, 420.0));
        let area = free.place(Vec2::new(0.5, 1.0), size);
        ui.fill(area.shrink(-6.0), [0, 0, 0, 130]);
        ui.text(area, &text, &style);
    }
}

impl Client {
    /// The game that was joined last is a recorded one. Whoever plays can't take part: they
    /// fly through it, and choose how fast it goes.
    pub fn watch(&mut self, replay: Box<dyn Replayed>) {
        if let Some(game) = &mut self.game {
            game.watching = Some(Watching::new(replay));
        }
    }

    pub(crate) fn watching(&self) -> Option<&Watching> {
        self.game.as_ref()?.watching.as_ref()
    }

    /// Returns whether the event was for the replay.
    pub(crate) fn in_replay(&mut self, event: &Event) -> bool {
        let has_scene = self.scene().is_some();
        let game = self.game.as_mut().filter(|_| has_scene);
        let Some(watching) = game.and_then(|game| game.watching.as_mut()) else {
            return false;
        };
        matches!(*event, Event::Key { key, pressed: true } if watching.press(key))
    }

    /// Chooses the next camera of a replay. Returns `false` without one.
    pub(crate) fn next_watched(&mut self) -> bool {
        let Some(game) = &mut self.game else {
            return false;
        };
        let Some(watching) = &mut game.watching else {
            return false;
        };
        watching.next_camera(&game.session);
        true
    }

    /// Moves the free camera, also while the game stands still.
    pub(crate) fn fly(&mut self, real_time: Duration) {
        let on = |does| f32::from(u8::from(self.keys.is_on(does)));
        let stick = self.keys.walk();
        let ahead = on(Does::Forward) - on(Does::Back) + stick[0];
        let aside = on(Does::Right) - on(Does::Left) + stick[1];
        let up = on(Does::Jump) - on(Does::Duck);
        let speed = if self.keys.is_on(Does::Walk) {
            SLOW
        } else {
            FAST
        };
        let is_free = !self.screens.menus().is_open();
        let axes = Axes::new(self.yaw, self.pitch);
        let way = axes.forward * ahead + axes.right * aside + Vec3::Z * up;
        let game = self.game.as_mut().filter(|game| game.scene.is_some());
        let Some(watching) = game.and_then(|game| game.watching.as_mut()) else {
            return;
        };
        // No command has to carry them first.
        self.keys.end_taps();
        watching.began.get_or_insert(real_time);
        let since = real_time.saturating_sub(std::mem::replace(&mut watching.last, real_time));
        // Not far after the computer was busy.
        let seconds = since.as_secs_f32().min(0.1);
        if is_free && way != Vec3::ZERO && watching.whose.is_none() {
            let place = watching.place.unwrap_or_default();
            watching.place = Some(place + way.clamp_length_max(1.0) * speed * seconds);
        }
    }

    /// Where the camera of a replay is, and the player whose eyes it is at. `None` without
    /// a replay.
    pub(crate) fn watch_now(&mut self, now: Duration) -> Option<Placement> {
        let game = self.game.as_mut()?;
        let watching = game.watching.as_mut()?;
        let seen = watching.whose.and_then(|id| game.session.figure(id, now));
        if seen.is_none() {
            // They left.
            watching.whose = None;
        }
        let place = match (&seen, watching.place) {
            (Some(figure), _) => {
                (self.yaw, self.pitch) = (figure.yaw, figure.pitch);
                eye_of(figure)
            }
            (None, Some(place)) => place,
            (None, None) => game.session.eye(now)?,
        };
        // The free camera goes on from there.
        watching.place = Some(place);
        watching.replay.watch_from(place);
        Some(
            self.camera
                .stand_at(place, [self.yaw, self.pitch], now, false),
        )
    }
}

/// Leaves out whoever the camera is in.
pub(crate) fn hide_watched(figures: &mut Vec<Figure>, camera: Vec3) {
    figures.retain(|figure| eye_of(figure) != camera);
}

fn eye_of(figure: &Figure) -> Vec3 {
    let player = PlayerState {
        ducked: figure.ducked,
        ..PlayerState::at(figure.position)
    };
    player.eye()
}

fn clock(time: Duration) -> String {
    let seconds = time.as_secs();
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
