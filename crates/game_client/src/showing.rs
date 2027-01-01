// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which debugging views the player has switched on, and the shapes that the server sends
//! for them. `docs/debug-shapes.md` describes them.

use crate::Client;
use crate::invisible::Invisible;
use crate::wireframe::Wireframe;
use debug_shapes::{Board, MAX_VIEWS, Shape, View, Views, is_view_name};
use game_shared::protocol::{CheatAnswer, MAX_SHAPE_PARTS, ToServer};
use std::collections::BTreeSet;
use std::time::Duration;

/// How often to tell the server what it should send, because it forgets that.
const ASK: Duration = Duration::from_secs(1);
/// Without a whole round for this long, the shapes are out of date.
const PATIENCE: Duration = Duration::from_secs(1);

/// The shapes of the server, as a session asks for them.
#[derive(Default)]
pub struct Asked {
    views: BTreeSet<String>,
    /// The server has not been told yet.
    is_new: bool,
    next_ask: Duration,
    /// When a whole round arrived last, or the wait for one began.
    since: Duration,
    /// The newest round that is not whole yet.
    coming: Option<Round>,
    /// The last whole one.
    shown: Option<(u32, Vec<Shape>)>,
}

struct Round {
    tick: u32,
    parts: Vec<Option<Vec<Shape>>>,
}

impl Asked {
    /// Instead of those before. Without any, the server should stop.
    pub fn show(&mut self, views: impl IntoIterator<Item = String>) {
        let views = views.into_iter().filter(|name| is_view_name(name));
        let views = views.take(MAX_VIEWS).collect();
        if self.views != views {
            self.views = views;
            self.is_new = true;
            if self.views.is_empty() {
                self.forget();
            }
        }
    }

    fn forget(&mut self) {
        (self.coming, self.shown) = (None, None);
    }

    /// What to tell the server now, if anything. Call it in every frame.
    pub fn next(&mut self, now: Duration, session: u64) -> Option<ToServer> {
        if now.saturating_sub(self.since) > PATIENCE {
            self.since = now;
            self.forget();
        }
        let is_due = !self.views.is_empty() && now >= self.next_ask;
        if !(self.is_new || is_due) {
            return None;
        }
        self.is_new = false;
        self.next_ask = now + ASK;
        Some(ToServer::Show {
            session,
            views: self.views.iter().cloned().collect(),
        })
    }

    /// Takes a part of a round. What nobody asked for, or what is late, does nothing.
    pub fn arrived(&mut self, now: Duration, tick: u32, [part, parts]: [u8; 2], new: Vec<Shape>) {
        let (part, parts) = (usize::from(part), usize::from(parts));
        let is_old = |last: Option<u32>, next| last.is_some_and(|last| next <= last);
        if self.views.is_empty()
            || part >= parts
            || parts > MAX_SHAPE_PARTS
            || is_old(self.shown.as_ref().map(|(tick, _)| *tick), tick)
        {
            return;
        }
        if self.coming.as_ref().is_none_or(|round| round.tick < tick) {
            let parts = vec![None; parts];
            self.coming = Some(Round { tick, parts });
        }
        let Some(round) = self.coming.as_mut().filter(|round| {
            // Anything else is older, or makes no sense.
            round.tick == tick && round.parts.len() == parts
        }) else {
            return;
        };
        round.parts[part] = Some(new);
        if round.parts.iter().all(Option::is_some) {
            let parts = std::mem::take(&mut round.parts).into_iter().flatten();
            self.shown = Some((tick, parts.flatten().collect()));
            self.coming = None;
            self.since = now;
        }
    }

    /// Those of the last whole round. `None` until one has arrived.
    pub fn shapes(&self) -> Option<&[Shape]> {
        self.shown.as_ref().map(|(_, shapes)| &**shapes)
    }
}

/// What the player has chosen, which stays for all maps and games.
pub struct Showing {
    /// All that the program has.
    known: Views,
    on: BTreeSet<&'static str>,
    /// Belongs to the present renderer. `None` until there is something to draw.
    pub wireframe: Option<Wireframe>,
}

/// What ends with a game.
#[derive(Default)]
pub struct InGame {
    /// Empty while nothing is on, or the server doesn't allow cheats.
    pub board: Board,
    pub invisible: Invisible,
}

impl Showing {
    pub fn new(known: Views) -> Self {
        Self {
            known,
            on: BTreeSet::new(),
            wireframe: None,
        }
    }

    /// Takes over what another client shows.
    pub fn follow(&mut self, before: &Self) {
        self.on.clone_from(&before.on);
    }
}

impl Client {
    /// Shows a debugging view, or hides it if it is on, in this game and all later ones.
    /// Returns whether it is on now. Only games whose server allows cheats show any, so it
    /// fails elsewhere, and if the program has no such view.
    pub fn show_shapes(&mut self, view: &str) -> Result<bool, String> {
        let Some(View { name, .. }) = self.showing.known.0.iter().find(|one| one.name == view)
        else {
            return Err(format!("there is no view {view:?}"));
        };
        if !self
            .session()
            .is_some_and(|session| session.allows_cheats())
        {
            return Err(CheatAnswer::NotAllowed.to_string());
        }
        let on = &mut self.showing.on;
        if on.remove(name) {
            return Ok(false);
        }
        if on.len() >= MAX_VIEWS {
            return Err(format!("only {MAX_VIEWS} views can be on"));
        }
        on.insert(name);
        Ok(true)
    }

    /// The debugging views of the program, and whether each is on.
    pub fn views(&self) -> impl Iterator<Item = (View, bool)> {
        let Showing { known, on, .. } = &self.showing;
        known.0.iter().map(|view| (*view, on.contains(view.name)))
    }

    /// For the request `show shapes`.
    pub(crate) fn toggle_shapes(&mut self, view: &str) {
        if let Err(problem) = self.show_shapes(view) {
            tracing::warn!(view, problem, "no shapes are shown");
        }
    }

    /// Starts the shapes of this frame. Give the board back after it.
    pub(crate) fn begin_shapes(&mut self, now: Duration) -> Board {
        let Some(game) = &mut self.game else {
            return Board::default();
        };
        let on = Some(&self.showing.on).filter(|_| game.session.allows_cheats());
        let on = || on.into_iter().flatten().copied();
        let board = &mut game.showing.board;
        if !board.views().eq(on()) {
            board.show(on().map(String::from));
            game.session.show_shapes(on().map(String::from));
        }
        board.begin(now);
        std::mem::take(board)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    const MS: Duration = Duration::from_millis(1);

    fn asked() -> Asked {
        let mut asked = Asked::default();
        asked.show(["a".into()]);
        asked.next(Duration::ZERO, 1).unwrap();
        asked
    }

    fn shapes(radius: u8) -> Vec<Shape> {
        vec![Shape::sphere(Vec3::ZERO, radius.into())]
    }

    fn radii(asked: &Asked) -> Option<Vec<f32>> {
        let radius = |shape: &Shape| match shape.form {
            debug_shapes::Form::Sphere { radius, .. } => radius,
            _ => panic!("{shape:?}"),
        };
        asked
            .shapes()
            .map(|shapes| shapes.iter().map(radius).collect())
    }

    #[test]
    fn the_server_hears_of_changes_at_once_and_then_every_second() {
        let mut asked = Asked::default();
        let views = |asked: &mut Asked, ms: u32| match asked.next(MS * ms, 7) {
            Some(ToServer::Show { session: 7, views }) => Some(views.join(" ")),
            None => None,
            other => panic!("{other:?}"),
        };
        assert_eq!(views(&mut asked, 0), None);
        asked.show(["b", "a", "No name"].map(String::from));
        assert_eq!(views(&mut asked, 10).unwrap(), "a b");
        asked.show(["a", "b"].map(String::from));
        assert_eq!(views(&mut asked, 1000), None);
        assert_eq!(views(&mut asked, 1010).unwrap(), "a b");
        asked.show(["a".into()]);
        assert_eq!(views(&mut asked, 1020).unwrap(), "a");
        asked.show([]);
        assert_eq!(views(&mut asked, 1030).unwrap(), "");
        assert_eq!(views(&mut asked, 9000), None);
        asked.show((0..99).map(|i| format!("view-{i}")));
        assert_eq!(asked.views.len(), MAX_VIEWS);
    }

    #[test]
    fn only_whole_rounds_count_and_none_after_a_newer_one() {
        let mut asked = asked();
        asked.arrived(MS, 10, [1, 2], shapes(2));
        assert_eq!(radii(&asked), None);
        asked.arrived(MS, 10, [1, 2], shapes(2));
        asked.arrived(MS, 10, [0, 2], shapes(1));
        assert_eq!(radii(&asked).unwrap(), [1.0, 2.0]);
        // Of this one, a part is lost.
        asked.arrived(MS, 16, [0, 2], shapes(3));
        asked.arrived(MS, 22, [0, 2], shapes(4));
        asked.arrived(MS, 16, [1, 2], shapes(3));
        asked.arrived(MS, 4, [0, 1], shapes(9));
        asked.arrived(MS, 10, [0, 1], shapes(9));
        assert_eq!(radii(&asked).unwrap(), [1.0, 2.0]);
        asked.arrived(MS, 22, [1, 2], shapes(5));
        assert_eq!(radii(&asked).unwrap(), [4.0, 5.0]);
        asked.arrived(MS, 28, [0, 1], Vec::new());
        assert_eq!(radii(&asked).unwrap(), [0.0; 0]);
    }

    #[test]
    fn old_shapes_are_forgotten() {
        let mut asked = asked();
        asked.arrived(MS * 900, 10, [0, 1], shapes(1));
        asked.next(MS * 1900, 1);
        assert!(asked.shapes().is_some());
        asked.next(MS * 1901, 1);
        assert!(asked.shapes().is_none());
        asked.arrived(MS * 2000, 16, [0, 1], shapes(1));
        asked.show([]);
        assert!(asked.shapes().is_none());
        // It was on its way.
        asked.arrived(MS * 2001, 22, [0, 1], shapes(1));
        assert!(asked.shapes().is_none());
    }

    #[test]
    fn a_hostile_server_does_no_harm() {
        let mut nobody = Asked::default();
        nobody.arrived(MS, 1, [0, 1], shapes(1));
        nobody.arrived(MS, 2, [0, 2], shapes(1));
        assert!(nobody.shapes().is_none() && nobody.coming.is_none());

        let mut asked = asked();
        for parts in [[0, 0], [2, 2], [0, 7], [255, 255]] {
            asked.arrived(MS, 1, parts, shapes(1));
        }
        assert!(asked.coming.is_none());
        asked.arrived(MS, 1, [0, 1], shapes(1));
        // Another count of parts, and a tick after which there is none.
        asked.arrived(MS, u32::MAX, [0, 3], shapes(2));
        asked.arrived(MS, u32::MAX, [2, 6], shapes(2));
        asked.arrived(MS, u32::MAX, [0, 1], shapes(2));
        asked.arrived(MS, 2, [0, 1], shapes(2));
        assert_eq!(radii(&asked).unwrap(), [1.0]);
        // It can go on after that.
        asked.next(MS * 1100, 1);
        asked.arrived(MS * 1200, 3, [0, 1], shapes(3));
        assert_eq!(radii(&asked).unwrap(), [3.0]);
    }
}
