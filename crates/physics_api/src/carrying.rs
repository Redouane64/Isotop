// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{PLAYER_WIDTH, Physics, PlayerState};
use glam::Vec3;

/// Larger things on any axis can't be carried, in metres. Smaller ones always have
/// room where the player stands.
pub const MAX_CARRIED_SIZE: f32 = 0.8;

/// Between a player and what they hold, so that they don't touch when it is let go.
const GAP: f32 = 0.05;
/// As the sine of the angle. Further down it would be in the feet.
const STEEPEST: f32 = 0.7;

/// The middle of what a player carries, who looks in this direction. `half` is half
/// its size, and the physics must not have it in the way. Clients and the server
/// both ask this, so that it follows the player's look without a delay.
pub fn carried_place(
    physics: &dyn Physics,
    player: &PlayerState,
    direction: Vec3,
    half: Vec3,
) -> Vec3 {
    let body = player.bounds();
    let height = player.eye().z;
    let from = player
        .position
        .with_z(height.min(body.max.z - half.z).max(body.min.z + half.z));
    let up = direction.z.clamp(-STEEPEST, STEEPEST);
    let ahead = direction.with_z(0.0).normalize_or(Vec3::X);
    // Far enough that the two boxes don't overlap, whichever way they lie.
    let apart = PLAYER_WIDTH / 2.0 + half.x.max(half.y) + GAP;
    let away = apart / ahead.abs().max_element();
    let by = ahead * away + Vec3::Z * up * away;
    let free = physics.sweep(from, by, half).map_or(1.0, |hit| hit.share);
    from + by * free
}
