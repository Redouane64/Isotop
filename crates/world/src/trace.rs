// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{EntityId, PlayerId, World};
use debug_shapes::{AIM, Shape};
use glam::Vec3;
use physics_api::{Bounds, Physics, PlayerState, Wet};
use std::cell::{Ref, RefCell};
use std::rc::Rc;
use std::time::Duration;

/// How long the view [`AIM`] shows a line, unless the same player aims again.
const AIM_TIME: Duration = Duration::from_secs(5);
const AT_PLAYER: [u8; 3] = [255, 60, 60];
const AT_OTHERS: [u8; 3] = [255, 230, 90];

/// The program that runs the world moves things with the same physics.
pub type SharedPhysics = Rc<RefCell<Box<dyn Physics>>>;

/// What a line hits first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    pub place: Vec3,
    /// Out of the surface, with a length of 1.
    pub normal: Vec3,
    /// Neither this nor a player for what belongs to the map itself, and for an
    /// entity that was removed in this step.
    pub entity: Option<EntityId>,
    pub player: Option<PlayerId>,
    /// Of the body of the player, such as `head`, if that is known.
    pub part: Option<&'static str>,
    /// What the shape has there, for [`World::texture`]. `None` for players and models.
    pub texture: Option<usize>,
}

/// What the program that runs the world remembers of what players saw.
pub trait Sight {
    /// The first other player on the straight line `by` from `from`, where this player
    /// saw them. Shapes are not in the way.
    fn trace(&self, world: &World, player: PlayerId, from: Vec3, by: Vec3) -> Option<Sighted>;

    /// Where the others are for such a line, for the view [`AIM`]. `hit` is what the line hit
    /// in the end.
    fn shapes(
        &self,
        _world: &World,
        _player: PlayerId,
        _from: Vec3,
        _by: Vec3,
        _hit: Option<&Trace>,
    ) -> Vec<Shape> {
        Vec::new()
    }
}

/// Someone whom a [`Sight`] found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sighted {
    pub player: PlayerId,
    pub part: &'static str,
    /// How much of the line is before them, from 0 to 1.
    pub share: f32,
}

impl World {
    /// Without one, lines only hit players.
    pub fn set_physics(&mut self, physics: SharedPhysics) {
        self.physics = Some(physics);
    }

    /// The program that runs the world gives it before each step. Without one,
    /// [`trace_as_seen_by`](Self::trace_as_seen_by) finds no players.
    pub fn set_sight(&mut self, sight: Option<Box<dyn Sight>>) {
        self.sight = sight;
    }

    /// How a player is in water. Without physics, nobody is.
    pub fn wet(&self, player: &PlayerState) -> Option<Wet> {
        self.physics.as_ref()?.borrow().wet(player)
    }

    /// The program that runs the world gives it `Map::textures`.
    pub fn set_textures(&mut self, textures: Vec<String>) {
        self.textures = textures;
    }

    /// What the map calls a texture or material of a [`Trace`].
    pub fn texture(&self, texture: usize) -> Option<&str> {
        self.textures.get(texture).map(String::as_str)
    }

    /// What logic that moves shapes by itself asks. `None` without physics.
    pub fn physics(&self) -> Option<Ref<'_, Box<dyn Physics>>> {
        Some(self.physics.as_ref()?.borrow())
    }

    /// The entity with this position in `Map::movers`, unless it was removed.
    pub fn entity_of(&self, mover: usize) -> Option<EntityId> {
        let id = self.by_mover.get(&mover).copied();
        id.filter(|id| self.contains(*id))
    }

    /// Follows a straight line. It passes through whatever it starts in, so it can
    /// start inside an entity or a player. Everything is where it was after the
    /// last step.
    pub fn trace(&self, from: Vec3, to: Vec3) -> Option<Trace> {
        let by = to - from;
        let mut first = self.trace_shapes(from, by);
        for player in self.players() {
            let Some((share, normal)) = enter(&player.state.bounds(), from, by) else {
                continue;
            };
            if first.is_none_or(|(before, _)| share < before) {
                let trace = Trace {
                    place: from + by * share,
                    normal,
                    entity: None,
                    player: Some(player.id),
                    part: None,
                    texture: None,
                };
                first = Some((share, trace));
            }
        }
        first.map(|(_, trace)| trace)
    }

    /// Follows a straight line from the eyes of a player, who is never hit. The others
    /// are where this player saw them, and shapes where they were after the last step.
    pub fn trace_as_seen_by(&self, player: PlayerId, by: Vec3) -> Option<Trace> {
        let from = self.player(player)?.state.eye();
        let shapes = self.trace_shapes(from, by);
        let free = shapes.map_or(1.0, |(share, _)| share);
        let sight = self.sight.as_ref();
        let seen = sight.and_then(|sight| sight.trace(self, player, from, by));
        let seen = seen.filter(|seen| seen.share < free).map(|seen| Trace {
            place: from + by * seen.share,
            // The boxes that stand for a body say little about its surface.
            normal: -by.normalize_or_zero(),
            entity: None,
            player: Some(seen.player),
            part: Some(seen.part),
            texture: None,
        });
        let hit = seen.or(shapes.map(|(_, trace)| trace));
        if debug_shapes::is_on(AIM) {
            self.show_aim(player, from, by, hit.as_ref());
        }
        hit
    }

    /// Shows how the line of a player was judged, until they aim again in a later step.
    fn show_aim(&self, player: PlayerId, from: Vec3, by: Vec3, hit: Option<&Trace>) {
        let to = hit.map_or(from + by, |hit| hit.place);
        let what = match hit {
            None => "nothing",
            Some(hit) => hit.part.unwrap_or_else(|| {
                let of = hit.entity.and_then(|id| self.type_of(id).ok());
                of.map_or("map", |of| of.name())
            }),
        };
        let color = match hit.and_then(|hit| hit.player) {
            Some(_) => AT_PLAYER,
            None => AT_OTHERS,
        };
        let sight = self.sight.as_ref();
        let mut shapes = sight.map_or(Vec::new(), |sight| {
            sight.shapes(self, player, from, by, hit)
        });
        let own = [
            Shape::line(from, to),
            Shape::sphere(to, 0.05),
            Shape::label(to + Vec3::Z * 0.15, what),
        ];
        shapes.extend(own.map(|shape| shape.color(color).in_front()));
        debug_shapes::renew(AIM, player.to_bits(), shapes, AIM_TIME);
    }

    /// Where a line first meets a shape. Players are not in the way.
    pub(crate) fn first_shape(&self, from: Vec3, to: Vec3) -> Option<Vec3> {
        self.trace_shapes(from, to - from)
            .map(|(_, trace)| trace.place)
    }

    /// How much of the line is before the first shape, and what is there.
    fn trace_shapes(&self, from: Vec3, by: Vec3) -> Option<(f32, Trace)> {
        let contact = self.physics()?.trace(from, by)?;
        let trace = Trace {
            place: from + by * contact.share,
            normal: contact.normal,
            entity: contact.mover.and_then(|mover| self.entity_of(mover)),
            player: None,
            part: None,
            texture: contact.texture,
        };
        Some((contact.share, trace))
    }
}

/// How much of a line is before a box, and the side where it gets in. `None` if it
/// starts inside or misses the box.
pub(crate) fn enter(bounds: &Bounds, from: Vec3, by: Vec3) -> Option<(f32, Vec3)> {
    let (mut enter, mut leave, mut normal) = (f32::MIN, 1.0f32, Vec3::ZERO);
    for axis in 0..3 {
        let (min, max) = (bounds.min[axis] - from[axis], bounds.max[axis] - from[axis]);
        if by[axis] == 0.0 {
            if min >= 0.0 || max <= 0.0 {
                return None;
            }
            continue;
        }
        let (near, far) = match by[axis] > 0.0 {
            true => (min / by[axis], max / by[axis]),
            false => (max / by[axis], min / by[axis]),
        };
        if near > enter {
            enter = near;
            normal = Vec3::ZERO;
            normal[axis] = -by[axis].signum();
        }
        leave = leave.min(far);
    }
    (enter >= 0.0 && enter < leave).then_some((enter, normal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_gets_into_a_box_from_every_side() {
        let bounds = Bounds {
            min: Vec3::ZERO,
            max: Vec3::ONE,
        };
        let middle = Vec3::splat(0.5);
        for axis in Vec3::AXES {
            for side in [axis, -axis] {
                let from = middle + side * 2.0;
                assert_eq!(enter(&bounds, from, side * -3.0), Some((0.5, side)));
                assert_eq!(enter(&bounds, from, side * -1.0), None);
                assert_eq!(enter(&bounds, from, side), None);
                assert_eq!(enter(&bounds, middle, side * 3.0), None);
            }
        }
        let past = enter(&bounds, Vec3::new(-1.0, 0.5, 0.5), Vec3::new(1.0, 2.0, 0.0));
        assert_eq!(past, None);
    }
}
