// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the client and the server must agree on.

pub mod gait;
pub mod protocol;

use assets::Playing;
use glam::{Mat4, Vec3};
use physics_api::{Command, STANDING_HEIGHT};
use std::f32::consts::FRAC_PI_2;
use std::hash::Hasher;

/// The server moves the world this many times a second, and a client sends one
/// command for each of them.
pub const TICKS_PER_SECOND: u32 = 60;
pub const TICK_SECONDS: f32 = 1.0 / TICKS_PER_SECOND as f32;
/// How far from their eyes players can use things, in metres.
pub const USE_REACH: f32 = 2.0;
/// How long the dead have to wait before they can return, in seconds.
pub const RETURN_SECONDS: f32 = 2.0;
pub const DEFAULT_PORT: u16 = 27500;

/// When a tick was, in seconds.
pub fn tick_time(tick: u32) -> f64 {
    f64::from(tick) / f64::from(TICKS_PER_SECOND)
}

/// What a player does when these keys are held. The dead only look around, from
/// close to the floor. Client and server both move players by this.
pub fn obeyed(command: &Command, is_dead: bool) -> Command {
    match is_dead {
        true => Command {
            yaw: command.yaw,
            pitch: command.pitch,
            duck: true,
            ..Command::default()
        },
        false => *command,
    }
}

/// Another player at one moment, as shown on screen and as shots find them.
#[derive(Clone, Debug)]
pub struct Figure {
    pub position: Vec3,
    pub yaw: f32,
    pub ducked: bool,
    /// Lies on the floor.
    pub dead: bool,
    /// Each covers those before it, while one fades into the next.
    pub animations: Vec<Playing>,
}

impl Figure {
    /// Arms and legs stay within this, seen from `position`, also in the middle
    /// of a jump.
    pub const REACH: (Vec3, Vec3) = (Vec3::new(-1.0, -1.0, -0.5), Vec3::new(1.0, 1.0, 2.3));

    /// Where the model of the player is.
    pub fn place(&self) -> Mat4 {
        // The front of a model is -Y, and yaw 0 looks along +X.
        let stands =
            Mat4::from_translation(self.position) * Mat4::from_rotation_z(self.yaw + FRAC_PI_2);
        match self.dead {
            // On the back, with the middle where the feet were.
            true => {
                let middle = Vec3::new(0.0, -STANDING_HEIGHT / 2.0, 0.15);
                stands * Mat4::from_translation(middle) * Mat4::from_rotation_x(-FRAC_PI_2)
            }
            false => stands,
        }
    }
}

/// Tells two versions of a map apart. It protects from mistakes, not attacks.
/// Both kinds of line ends count as the same, because Git converts them.
pub fn checksum(map_file: &[u8]) -> u64 {
    let mut hasher = siphasher::sip::SipHasher13::new();
    let mut lines = map_file.split(|byte| *byte == b'\n').peekable();
    while let Some(line) = lines.next() {
        if lines.peek().is_some() {
            hasher.write(line.strip_suffix(b"\r").unwrap_or(line));
            hasher.write(b"\n");
        } else {
            hasher.write(line);
        }
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::checksum;

    #[test]
    fn a_checksum_ignores_only_the_kind_of_line_ends() {
        let map = checksum(b"a\n\nb\n");
        assert_eq!(map, checksum(b"a\r\n\r\nb\r\n"));
        for other in ["a\nb\n", "a\n\nb", "a\r\nb\r\n", "a\n\nb\n\r", "a\n\nc\n"] {
            assert_ne!(map, checksum(other.as_bytes()), "{other:?}");
        }
    }
}
