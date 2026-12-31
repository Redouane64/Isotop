// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Sound, World};
use glam::Vec3;

/// Bursts in one step, and how many are seen at once.
pub const MAX_BURSTS: usize = 64;

/// Glowing pieces that fly apart and shrink, for everyone to see. They change nothing in
/// the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Burst {
    place: Vec3,
    size: f32,
    colors: [[u8; 3]; 3],
}

impl Burst {
    /// In metres.
    pub const MAX_SIZE: f32 = 50.0;
    const COLORS: [[u8; 3]; 3] = [[255, 244, 190], [255, 160, 40], [190, 60, 16]];

    /// `size` is how far the pieces fly, in metres. The colors are at most 3, from the
    /// hottest to the coldest, or none for the usual ones. All values can come from a
    /// stranger.
    pub fn new(place: Vec3, size: f32, colors: &[[u8; 3]]) -> Result<Self, String> {
        // False for what is not a number.
        if !place.abs().cmple(Vec3::splat(Sound::MAX_PLACE)).all() {
            return Err("the place is too far from the map".into());
        }
        if !(size > 0.0 && size <= Self::MAX_SIZE) {
            let max = Self::MAX_SIZE;
            return Err(format!("the size is from more than 0 to {max} metres"));
        }
        let colors = match *colors {
            [] => Self::COLORS,
            [one] => [one; 3],
            [hot, cold] => {
                let middle = |i| u8::midpoint(hot[i], cold[i]);
                [hot, [0, 1, 2].map(middle), cold]
            }
            [hot, middle, cold] => [hot, middle, cold],
            _ => return Err("it has 3 colors at most".into()),
        };
        Ok(Self {
            place,
            size,
            colors,
        })
    }

    pub fn place(&self) -> Vec3 {
        self.place
    }

    pub fn size(&self) -> f32 {
        self.size
    }

    /// From the hottest to the coldest.
    pub fn colors(&self) -> [[u8; 3]; 3] {
        self.colors
    }
}

impl World {
    /// Shows it to everyone. After [`MAX_BURSTS`] in one step it does nothing.
    pub fn burst(&mut self, burst: Burst) {
        if self.bursts.len() < MAX_BURSTS {
            self.bursts.push(burst);
        }
    }

    /// Those since the last step began.
    pub fn bursts(&self) -> &[Burst] {
        &self.bursts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_places_and_colors_have_limits() {
        let new = |x, size, colors: usize| Burst::new(Vec3::X * x, size, &vec![[7; 3]; colors]);
        assert!(new(1.0, 50.0, 3).is_ok());
        for bad in [f32::NAN, f32::INFINITY, -1e9, 1e9] {
            assert!(new(bad, 1.0, 0).is_err() && new(0.0, bad, 0).is_err());
        }
        assert!(new(0.0, 0.0, 0).is_err() && new(0.0, 1.0, 4).is_err());
    }

    #[test]
    fn there_are_always_three_colors() {
        let colors = |colors: &[_]| Burst::new(Vec3::ZERO, 1.0, colors).unwrap().colors();
        assert_eq!(colors(&[[9, 0, 1]]), [[9, 0, 1]; 3]);
        let two = colors(&[[255, 0, 10], [255, 100, 0]]);
        assert_eq!(two, [[255, 0, 10], [255, 50, 5], [255, 100, 0]]);
    }
}
