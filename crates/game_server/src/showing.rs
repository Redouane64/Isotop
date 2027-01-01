// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Shapes for debugging, for players who ask for them on a server that allows cheats.

use crate::abuse::Dropped;
use crate::{Player, Server, TICK};
use debug_shapes::{AIM, Board, Color, MAX_VIEWS, Shape, TRIGGERS};
use game_shared::protocol::{SHOW_SECONDS, TICKS_PER_SHAPES, shape_parts};
use glam::Vec3;
use net_api::limit::{Allowance, Rate};
use physics_api::Bounds;
use std::mem;
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityId, Value, World};

/// Packets of one player. A real client sends one per second, and one at each change.
const SHOWS: Rate = Rate {
    burst: 20.0,
    per_second: 10.0,
};
/// How long someone sees their views without asking again.
const REMEMBERED: Duration = Duration::from_secs(SHOW_SECONDS);
/// Of an area without players, and with one.
const EMPTY: Color = [255, 170, 40];
const ENTERED: Color = [60, 255, 90];

/// The views that one player asked for.
pub struct Showing {
    views: Vec<String>,
    asked: Duration,
    packets: Allowance,
}

impl Showing {
    pub fn new(now: Duration) -> Self {
        Self {
            views: Vec::new(),
            asked: now,
            packets: Allowance::new(SHOWS, now),
        }
    }

    fn wants(&self, view: &str) -> bool {
        self.views.iter().any(|name| name == view)
    }
}

impl Server {
    pub(crate) fn show(
        &mut self,
        from: SocketAddr,
        session: u64,
        views: Vec<String>,
    ) -> Result<(), Dropped> {
        let Ok(index) = self.find(from, session) else {
            return self.say_goodbye_again(from, session);
        };
        let Some(player) = &mut self.players[index] else {
            return Err(Dropped::Unknown);
        };
        let showing = &mut player.showing;
        if !showing.packets.take(SHOWS, self.now) {
            return Err(Dropped::Excessive);
        }
        if self.allows_cheats {
            (showing.views, showing.asked) = (views, self.now);
        }
        Ok(())
    }

    /// The board for the next tick, with the views that players want now. If all together
    /// want more than [`MAX_VIEWS`], those that were on before stay.
    pub(crate) fn take_board(&mut self) -> Board {
        let mut board = mem::take(&mut self.board);
        for player in self.players.iter_mut().flatten() {
            let showing = &mut player.showing;
            let is_over = self.now.saturating_sub(showing.asked) >= REMEMBERED;
            if is_over || !self.allows_cheats {
                showing.views.clear();
            }
        }
        let players = self.players.iter().flatten();
        let wanted: Vec<&String> = players.flat_map(|player| &player.showing.views).collect();
        if wanted.is_empty() {
            if board.views().len() > 0 {
                board = Board::default();
            }
            return board;
        }
        let before = board.views().map(String::from);
        let mut views: Vec<String> = before.filter(|view| wanted.contains(&view)).collect();
        for view in wanted {
            if views.len() < MAX_VIEWS && !views.contains(view) {
                views.push(view.clone());
            }
        }
        board.show(views);
        // Several ticks can run at the same time of the clock.
        let now = TICK * self.tick.wrapping_add(1);
        match self.tick.is_multiple_of(TICKS_PER_SHAPES) {
            true => board.begin(now),
            // Nobody got what the last tick drew.
            false => board.go_on(now),
        }
        board
    }

    /// Tells everyone who asked what is in their views, if it is time for it. This comes on
    /// top of what the outbox allows.
    pub(crate) fn send_shapes(&mut self, board: &Board) {
        if board.views().len() == 0 || !self.tick.is_multiple_of(TICKS_PER_SHAPES) {
            return;
        }
        // Not on the board, so that many areas leave room there.
        let areas = match board.is_on(TRIGGERS) {
            true => areas(&self.world),
            false => Vec::new(),
        };
        let mut packets = Vec::new();
        for player in self.players.iter_mut().flatten() {
            if player.showing.views.is_empty() {
                continue;
            }
            let shapes = chosen(player, board, &areas);
            for message in shape_parts(player.session, self.tick, shapes) {
                packets.push(player.pack(message));
            }
        }
        for (address, packet) in packets {
            self.send_packet(address, &packet);
        }
    }
}

/// The shapes in the views of a player, the most important first. That is in turns the newest
/// of what players aimed at, and the nearest of everything else, so that neither takes all
/// the room.
fn chosen<'a>(player: &Player, board: &'a Board, areas: &'a [Shape]) -> Vec<&'a Shape> {
    let showing = &player.showing;
    let wanted = board.shapes().filter(|(view, _)| showing.wants(view));
    let (aims, others): (Vec<_>, Vec<_>) = wanted.partition(|(view, _)| *view == AIM);
    let areas = areas.iter().filter(|_| showing.wants(TRIGGERS));
    let others = others.into_iter().map(|(_, shape)| shape).chain(areas);
    let eye = player.state.eye();
    let mut near: Vec<(f32, &Shape)> = others
        .map(|shape| (shape.place().distance_squared(eye), shape))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut aims = aims.into_iter().rev().map(|(_, shape)| shape);
    let mut near = near.into_iter().map(|(_, shape)| shape);
    let mut chosen = Vec::with_capacity(aims.len() + near.len());
    while aims.len() + near.len() > 0 {
        chosen.extend(aims.next());
        chosen.extend(near.next());
    }
    chosen
}

/// The areas of all entities whose types have the corners of one, `min` and `max`, each with
/// a label.
fn areas(world: &World) -> Vec<Shape> {
    let corner = |id: EntityId, name: &str| match world.value(id, name) {
        Ok(Value::Vector(corner)) => Some(*corner),
        _ => None,
    };
    let areas = world.ids().filter_map(|id| {
        let (min, max) = (corner(id, "min")?, corner(id, "max")?);
        if min == max {
            return None;
        }
        let area = Bounds { min, max };
        let mut players = world.players().iter();
        let is_entered = players.any(|player| player.state.bounds().overlaps(&area));
        let color = if is_entered { ENTERED } else { EMPTY };
        let (kind, name) = (world.type_of(id).ok()?.name(), world.name(id).ok()?);
        let text = format!("{kind} {name}");
        let middle: Vec3 = (min + max) / 2.0;
        let shapes = [
            Shape::cuboid(min, max),
            Shape::label(middle, text.trim_end()),
        ];
        Some(shapes.map(|shape| shape.color(color)))
    });
    areas.flatten().collect()
}
