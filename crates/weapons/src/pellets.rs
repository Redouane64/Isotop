// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use glam::Vec3;
use std::f64::consts::TAU;

/// Where the pellets of a shot fly, each with a length of 1: up to `spread` degrees
/// away from where the player looks, evenly over the circle. `yaw` and `pitch` are
/// in radians, as in `physics_api::Command`, and must be finite.
///
/// The same input has the same result on every system, to the last bit. The sine of
/// the standard library doesn't promise that, but the one of `libm` does.
pub fn directions(
    pellets: u8,
    spread: f32,
    (yaw, pitch): (f32, f32),
    tick: u32,
    player: u32,
) -> impl Iterator<Item = Vec3> {
    let (sin_yaw, cos_yaw) = libm::sincosf(yaw);
    let (sin_pitch, cos_pitch) = libm::sincosf(pitch);
    let ahead = Vec3::new(cos_yaw * cos_pitch, sin_yaw * cos_pitch, sin_pitch);
    let right = Vec3::new(sin_yaw, -cos_yaw, 0.0);
    let up = Vec3::new(-cos_yaw * sin_pitch, -sin_yaw * sin_pitch, cos_pitch);
    let reach = libm::tan(f64::from(spread).to_radians());
    let mut random = Random(u64::from(tick) << 32 | u64::from(player));
    (0..pellets).map(move |_| {
        // The root makes up for the smaller space near the middle.
        let distance = reach * random.share().sqrt();
        let (sin, cos) = libm::sincos(TAU * random.share());
        let (x, y) = ((distance * cos) as f32, (distance * sin) as f32);
        (ahead + right * x + up * y).normalize()
    })
}

/// SplitMix64, as in `world`. Seeds that are close to each other have nothing in
/// common.
struct Random(u64);

impl Random {
    /// From 0 up to, but not including, 1.
    fn share(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut n = self.0;
        n = (n ^ (n >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        n = (n ^ (n >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((n ^ (n >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOK: (f32, f32) = (2.0, -0.7);

    fn ahead() -> Vec3 {
        directions(1, 0.0, LOOK, 0, 0).next().unwrap()
    }

    #[test]
    fn without_spread_they_fly_where_the_player_looks() {
        let (yaw, pitch) = LOOK;
        let level = Vec3::new(yaw.cos(), yaw.sin(), 0.0) * pitch.cos();
        assert!(ahead().distance(level + Vec3::Z * pitch.sin()) < 1e-6);
    }

    #[test]
    fn they_fill_the_circle_evenly() {
        let ahead = ahead();
        let (mut inner, mut sum) = (0, Vec3::ZERO);
        for tick in 0..1000 {
            for direction in directions(10, 10.0, LOOK, tick, 3) {
                assert!((direction.length() - 1.0).abs() < 1e-6);
                let angle = direction.dot(ahead).min(1.0).acos().to_degrees();
                assert!(angle < 10.01, "{angle}");
                inner += u32::from(angle < 5.0);
                sum += direction;
            }
        }
        // Half the radius is a quarter of the space.
        assert!((2300..2700).contains(&inner), "{inner}");
        assert!(sum.normalize().distance(ahead) < 0.005);
    }

    #[test]
    fn every_shot_and_every_player_has_others() {
        let shot = |tick, player| directions(4, 5.0, LOOK, tick, player).collect::<Vec<_>>();
        assert_eq!(shot(7, 1), shot(7, 1));
        let all = [shot(7, 1), shot(8, 1), shot(7, 2), shot(1, 7)].concat();
        for (i, direction) in all.iter().enumerate() {
            assert!(!all[..i].contains(direction));
        }
    }

    /// The numbers are from Linux on x86-64. Other systems must have the same.
    #[test]
    fn every_system_has_the_same_directions() {
        const EXPECTED: [[u32; 3]; 2] = [
            [3198851353, 1061552394, 3205106100],
            [3192512239, 1060240385, 3207656109],
        ];
        let bits = directions(2, 10.0, LOOK, 12345, 6).map(|d| d.to_array().map(f32::to_bits));
        assert_eq!(bits.collect::<Vec<_>>(), EXPECTED);
    }
}
