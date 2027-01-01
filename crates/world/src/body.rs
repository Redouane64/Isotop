// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Follows, PlayerId};
use physics_api::{Bounds, Motion, Pose};

/// The shapes that a map gives an entity. Players see them and bump into them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Position in `map_api::Map::movers`.
    pub mover: usize,
    /// The box around the shapes, where the map puts them.
    pub bounds: Bounds,
    /// Counts [`World::tick`](crate::World::tick). Logic sets this to make the entity move.
    /// Standing still at another place puts it there at once, without pushing anyone.
    pub motion: Motion,
    /// It was put somewhere at once since the last step, even if it has set off
    /// from there already. [`jump`](Self::jump) sets this, and the program that
    /// runs the world clears it.
    pub jumped: bool,
    /// Players can't see, touch or use it. Logic sets this. It can still move. What
    /// appears, here or by a jump, waits until nobody is inside.
    pub hidden: bool,
    /// Whether the shapes were really there after the last step, neither hidden nor
    /// waiting to appear. The program that runs the world sets this.
    pub is_there: bool,
    /// Someone was in the way during the last step. The program that runs the
    /// world then replaces the motion with standing still.
    pub blocked: bool,
    /// Whatever moves pushes it along instead of going through it. If it has no
    /// room, the other one is blocked. Logic sets this, and moves it.
    pub loose: bool,
    /// Who carries it. Then it is in nobody's way, and is shown in front of them,
    /// wherever they look. Logic sets this.
    pub carried_by: Option<PlayerId>,
    /// The last tick at which it worked as a button. Logic sets this so that
    /// players hear it.
    pub pressed: Option<u32>,
    /// Another one that it follows on a path. Then [`World::line_up`](crate::World::line_up)
    /// sets its motion. [`World::follow`](crate::World::follow) sets this.
    pub follows: Option<Follows>,
}

impl Body {
    pub fn new(mover: usize, bounds: Bounds) -> Self {
        Self {
            mover,
            bounds,
            motion: Motion::default(),
            jumped: false,
            hidden: false,
            is_there: true,
            blocked: false,
            loose: false,
            carried_by: None,
            pressed: None,
            follows: None,
        }
    }

    /// Puts it at another place at once, without pushing anyone, whatever motion
    /// follows in the same step.
    pub fn jump(&mut self, to: impl Into<Pose>) {
        self.motion = Motion::still(to);
        self.jumped = true;
    }

    /// Whether players can touch it now.
    pub fn is_touchable(&self) -> bool {
        self.is_there && !self.hidden
    }
}
