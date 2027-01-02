// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{PlayerId, Sound, World};
use glam::Vec3;

/// Effects that logic can start in one step.
const MAX_EFFECTS: usize = 64;

/// Something on the screen of a player that says what happens around them. It
/// changes nothing in the world, nor where anyone looks.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    kind: EffectKind,
    seconds: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectKind {
    /// Fills the view with this red, green and blue, and fades out.
    Flash([u8; 3]),
    /// Fades the view to this red, green and blue, which then stays until another one or
    /// a flash follows.
    Cover([u8; 3]),
    /// Shakes the view, less and less, and less for players further away.
    Shake {
        place: Vec3,
        /// How far the view turns at `place`, in degrees.
        strength: f32,
        /// How far away nothing shakes, in metres.
        range: f32,
    },
    /// A line of text.
    Message(String),
}

impl Effect {
    /// The longest an effect can take.
    pub const MAX_SECONDS: f32 = 60.0;
    /// In degrees.
    pub const MAX_STRENGTH: f32 = 10.0;
    /// Of a message, in bytes.
    pub const MAX_TEXT: usize = 200;

    /// All values can come from a stranger, also those of the others.
    pub fn flash(color: [u8; 3], seconds: f32) -> Result<Self, String> {
        Self::new(EffectKind::Flash(color), seconds)
    }

    pub fn cover(color: [u8; 3], seconds: f32) -> Result<Self, String> {
        Self::new(EffectKind::Cover(color), seconds)
    }

    pub fn shake(place: Vec3, strength: f32, seconds: f32, range: f32) -> Result<Self, String> {
        // False for what is not a number.
        if !place.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() {
            return Err("the place is too far from the map".into());
        }
        if !(strength > 0.0 && strength <= Self::MAX_STRENGTH) {
            let max = Self::MAX_STRENGTH;
            return Err(format!("the strength is from more than 0 to {max} degrees"));
        }
        if !(range > 0.0 && range <= Sound::MAX_RANGE) {
            let max = Sound::MAX_RANGE;
            return Err(format!("it is felt from more than 0 to {max} metres away"));
        }
        let kind = EffectKind::Shake {
            place,
            strength,
            range,
        };
        Self::new(kind, seconds)
    }

    /// Removes what is not text. Another line becomes a space.
    pub fn message(text: &str, seconds: f32) -> Result<Self, String> {
        if text.len() > Self::MAX_TEXT {
            let max = Self::MAX_TEXT;
            return Err(format!("a message can have {max} bytes at most"));
        }
        let one_line = text.replace(['\n', '\t'], " ");
        let plain: String = one_line.chars().filter(|c| !c.is_control()).collect();
        if plain.trim().is_empty() {
            return Err("a message needs a text".into());
        }
        Self::new(EffectKind::Message(plain), seconds)
    }

    fn new(kind: EffectKind, seconds: f32) -> Result<Self, String> {
        if !(seconds > 0.0 && seconds <= Self::MAX_SECONDS) {
            let max = Self::MAX_SECONDS;
            return Err(format!("it takes from more than 0 to {max} seconds"));
        }
        Ok(Self { kind, seconds })
    }

    pub fn kind(&self) -> &EffectKind {
        &self.kind
    }

    pub fn seconds(&self) -> f32 {
        self.seconds
    }
}

impl World {
    /// Shows an effect to everyone, or to one player. After many in one step it
    /// does nothing.
    pub fn show(&mut self, effect: Effect, player: Option<PlayerId>) {
        if self.effects.len() < MAX_EFFECTS {
            self.effects.push((effect, player));
        }
    }

    /// What began to show since the last step began, and to whom if not to all.
    pub fn effects(&self) -> &[(Effect, Option<PlayerId>)] {
        &self.effects
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_is_one_line_of_plain_text() {
        let message = Effect::message("a\nb\u{1b}[31m\0é", 1.0).unwrap();
        assert_eq!(*message.kind(), EffectKind::Message("a b[31mé".into()));
        assert!(Effect::message(&"é".repeat(100), 1.0).is_ok());
        for bad in ["", " \n", "\u{7}", &"é".repeat(101)] {
            assert!(Effect::message(bad, 1.0).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn times_and_sizes_have_limits() {
        for seconds in [0.0, -1.0, 61.0, f32::NAN, f32::INFINITY] {
            assert!(Effect::flash([255; 3], seconds).is_err());
            assert!(Effect::cover([255; 3], seconds).is_err());
        }
        let shake = |x, strength, range| Effect::shake(Vec3::X * x, strength, 1.0, range);
        assert!(shake(1.0, 10.0, 1000.0).is_ok());
        for bad in [
            shake(1e9, 1.0, 1.0),
            shake(f32::NAN, 1.0, 1.0),
            shake(0.0, 11.0, 1.0),
            shake(0.0, f32::NAN, 1.0),
            shake(0.0, 1.0, 0.0),
            shake(0.0, 1.0, 1001.0),
        ] {
            assert!(bad.is_err());
        }
    }
}
