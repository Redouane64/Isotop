// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Ragdolls, as clients see them: where the first part of each is, and how all its parts
//! are turned.

use super::{Invalid, MAX_PACKET, MAX_PLAYERS, Reader, Writer, YOU};
use glam::{Quat, Vec3};
use rigid_api::MAX_PARTS;
use std::f32::consts::SQRT_2;

/// Ragdolls that one player can see at once: one for each player, and 16 left behind.
pub const MAX_BODIES: usize = MAX_PLAYERS + 16;
/// The bits that [`ToClient::Bodies`](super::ToClient::Bodies) can have in `all`.
const KNOWN: u64 = (1 << MAX_BODIES) - 1;
/// In a packet, instead of the number of a player, for a body that was left behind.
const LEFT: u8 = YOU - 1;
/// The start of a packet with bodies, and what is before them.
const START: usize = 5 + 8 + 4 + 8 + 1;

/// A ragdoll at one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenBody {
    /// Below [`MAX_BODIES`].
    pub number: u8,
    /// The tick at which it began. No other one has the same number and tick.
    pub began: u32,
    /// The `Other::id` of the player it is, or [`YOU`]. `None` if it was left behind.
    pub of: Option<u8>,
    /// The origin of the first part.
    pub position: Vec3,
    /// How each part is turned in the world, from 1 to [`MAX_PARTS`] of them.
    pub turns: Vec<SmallTurn>,
}

impl SeenBody {
    /// The bytes that it takes in a packet.
    pub fn size(&self) -> usize {
        1 + 4 + 1 + 12 + 1 + 4 * self.turns.len()
    }

    /// Where the first part is, and how each part is turned, on the way to a later moment of
    /// the same ragdoll. `share` is 0 here and 1 there.
    pub fn between(&self, later: &Self, share: f32) -> (Vec3, Vec<Quat>) {
        let position = self.position.lerp(later.position, share);
        let turns = self.turns.iter().zip(&later.turns);
        let turns = turns.map(|(from, to)| match from == to {
            // What lies still stays so to the last digit.
            true => from.quat(),
            false => from.quat().slerp(to.quat(), share),
        });
        (position, turns.collect())
    }
}

/// How many of these, from the first one on, fit in one packet. It is at least one if there
/// are any.
pub fn bodies_that_fit(bodies: &[SeenBody]) -> usize {
    let sizes = bodies.iter().scan(START, |size, body| {
        *size += body.size();
        Some(*size)
    });
    sizes.take_while(|size| *size <= MAX_PACKET).count()
}

/// A rotation in four bytes, which is exact to 0.003 radians. The same rotation always has
/// the same bytes, and unpacking and packing it again changes nothing.
///
/// A rotation and its negative are the same, so the largest of the four numbers, or one that
/// is almost as large, can be left out: it is positive, and follows from the others. The two highest bits say which one it
/// is. Ten bits for each of the others hold it in [`PARTS`](Self::PARTS), plus `PARTS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SmallTurn(u32);

impl Default for SmallTurn {
    fn default() -> Self {
        Self::pack(3, [0; 3])
    }
}

impl SmallTurn {
    /// Into how many parts the largest possible number is divided, the root of a half.
    const PARTS: i32 = 511;

    /// How much larger the square of another number can be than that of the one that is left
    /// out, in parts. Without this, some rotations would have nothing close enough.
    const SLACK: i32 = 2000;

    /// Something that is no rotation becomes none at all.
    pub fn new(turn: Quat) -> Self {
        // Two ways to write exactly the same rotation are rare, but possible. Starting from
        // one of them, the second time always finds the first of both.
        Self::closest(Self::closest(turn).quat())
    }

    fn closest(turn: Quat) -> Self {
        let numbers = (turn * turn.length_recip()).to_array();
        let mut best = (f32::INFINITY, Self::default());
        // The largest number of a rotation is never below a half. Where several are almost
        // the same, each can be the one to leave out.
        for (left_out, number) in numbers.into_iter().enumerate() {
            if number.is_nan() || number.abs() < 0.48 {
                continue;
            }
            let turn = numbers.map(|other| other * number.signum());
            let lower = others(turn, left_out).map(|other| {
                let parts = (other * SQRT_2 * Self::PARTS as f32).floor() as i32;
                parts.clamp(-Self::PARTS, Self::PARTS - 1)
            });
            // Rounding each number for itself can be wrong by almost twice as much, because
            // the one that is left out makes up for all of them.
            for corner in 0..8 {
                let parts = [0, 1, 2].map(|i| lower[i] + (corner >> i & 1));
                let packed = Self::pack(left_out, parts);
                if !packed.is_proper() {
                    continue;
                }
                let error = (packed.quat() - Quat::from_array(turn)).length_squared();
                if error < best.0 {
                    best = (error, packed);
                }
            }
        }
        best.1
    }

    pub fn quat(self) -> Quat {
        let (left_out, parts) = self.unpack();
        let scale = SQRT_2 * Self::PARTS as f32;
        let mut numbers = [0.0; 4];
        let places = (0..4).filter(|place| *place != left_out);
        for (place, part) in places.zip(parts) {
            numbers[place] = part as f32 / scale;
        }
        numbers[left_out] = (Self::rest(parts) as f32).sqrt() / scale;
        Quat::from_array(numbers)
    }

    fn pack(left_out: usize, parts: [i32; 3]) -> Self {
        let parts = parts.into_iter().zip([20, 10, 0]);
        let parts = parts.map(|(part, shift)| ((part + Self::PARTS) as u32) << shift);
        Self(parts.fold((left_out as u32) << 30, |all, part| all | part))
    }

    fn unpack(self) -> (usize, [i32; 3]) {
        let parts = [20, 10, 0].map(|shift| (self.0 >> shift & 1023) as i32 - Self::PARTS);
        ((self.0 >> 30) as usize, parts)
    }

    /// The square of the number that is left out, in parts.
    fn rest(parts: [i32; 3]) -> i32 {
        2 * Self::PARTS * Self::PARTS - parts.map(|part| part * part).iter().sum::<i32>()
    }

    /// Whether about the largest number is left out. It then always has a length of 1.
    fn is_proper(self) -> bool {
        let (_, parts) = self.unpack();
        let least = Self::rest(parts) + Self::SLACK;
        parts.iter().all(|part| part * part <= least)
    }
}

fn others([x, y, z, w]: [f32; 4], left_out: usize) -> [f32; 3] {
    match left_out {
        0 => [y, z, w],
        1 => [x, z, w],
        2 => [x, y, w],
        _ => [x, y, z],
    }
}

impl Writer {
    pub(super) fn bodies(self, all: u64, bodies: &[SeenBody]) -> Self {
        let w = self.u64(all).u8(bodies.len() as u8);
        bodies.iter().fold(w, |w, body| {
            let w = w.u8(body.number).u32(body.began);
            let w = w.u8(body.of.unwrap_or(LEFT)).vec3(body.position);
            let w = w.u8(body.turns.len() as u8);
            body.turns.iter().fold(w, |w, turn| w.u32(turn.0))
        })
    }
}

impl Reader<'_> {
    pub(super) fn bodies(&mut self) -> Result<(u64, Vec<SeenBody>), Invalid> {
        let all = self.u64()?;
        if all & !KNOWN != 0 {
            return Err(Invalid::Malformed);
        }
        let count = self.count(MAX_BODIES)?;
        let mut bodies = Vec::with_capacity(count);
        // Each at most once, and only those that the player should see.
        let mut missing = all;
        for _ in 0..count {
            let body = self.body()?;
            let bit = 1 << body.number;
            if missing & bit == 0 {
                return Err(Invalid::Malformed);
            }
            missing &= !bit;
            bodies.push(body);
        }
        Ok((all, bodies))
    }

    fn body(&mut self) -> Result<SeenBody, Invalid> {
        let number = self.u8()?;
        if usize::from(number) >= MAX_BODIES {
            return Err(Invalid::Malformed);
        }
        let began = self.u32()?;
        let of = match self.u8()? {
            LEFT => None,
            of if of == YOU || usize::from(of) < MAX_PLAYERS => Some(of),
            _ => return Err(Invalid::Malformed),
        };
        let position = self.vec3()?;
        let count = self.count(MAX_PARTS)?;
        if count == 0 {
            return Err(Invalid::Malformed);
        }
        let turns = (0..count).map(|_| self.small_turn());
        Ok(SeenBody {
            number,
            began,
            of,
            position,
            turns: turns.collect::<Result<_, _>>()?,
        })
    }

    fn small_turn(&mut self) -> Result<SmallTurn, Invalid> {
        let turn = SmallTurn(self.u32()?);
        turn.is_proper().then_some(turn).ok_or(Invalid::Malformed)
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::protocol::ToClient;
    use std::f32::consts::FRAC_1_SQRT_2;

    pub fn body(number: u8, parts: usize) -> SeenBody {
        let turn = |part| Quat::from_rotation_x(part as f32 * 0.3);
        SeenBody {
            number,
            began: u32::MAX,
            of: [None, Some(YOU), Some(31)][usize::from(number % 3)],
            position: Vec3::new(1.0, -2.0, 3.0),
            turns: (0..parts).map(|part| SmallTurn::new(turn(part))).collect(),
        }
    }

    pub fn packet(all: u64, bodies: Vec<SeenBody>) -> ToClient {
        ToClient::Bodies {
            session: 1,
            tick: 7,
            all,
            bodies,
        }
    }

    /// As many as the server can send at once.
    pub fn full_packet(parts: usize) -> ToClient {
        let mut bodies: Vec<_> = (0..MAX_BODIES as u8).map(|i| body(i, parts)).collect();
        bodies.truncate(bodies_that_fit(&bodies));
        packet(KNOWN, bodies)
    }

    #[test]
    fn a_packet_is_filled_with_as_many_bodies_as_fit() {
        for (parts, expected) in [(MAX_PARTS, 7), (16, 13), (1, MAX_BODIES)] {
            let full = full_packet(parts);
            let ToClient::Bodies { bodies, .. } = &full else {
                unreachable!();
            };
            assert_eq!(bodies.len(), expected);
            let size = full.encode().len();
            let sizes = bodies.iter().map(SeenBody::size);
            assert_eq!(size, START + sizes.sum::<usize>());
            assert!(size <= MAX_PACKET);
            assert!(expected == MAX_BODIES || size + bodies[0].size() > MAX_PACKET);
        }
        assert_eq!(bodies_that_fit(&[]), 0);
    }

    #[test]
    fn bodies_that_no_server_can_show_are_refused() {
        let decode = |packet: ToClient| ToClient::decode(&packet.encode());
        let is_read = |all, bodies| decode(packet(all, bodies)).is_ok();
        assert!(is_read(0b101, vec![body(2, 3), body(0, 1)]));
        assert!(is_read(KNOWN, vec![body(47, 1)]));
        // Too high, twice, or gone.
        assert!(!is_read(1 << 48, vec![]));
        assert!(!is_read(KNOWN, vec![body(48, 1)]));
        assert!(!is_read(KNOWN, vec![body(64, 1)]));
        assert!(!is_read(KNOWN, vec![body(2, 1), body(2, 1)]));
        assert!(!is_read(0b10, vec![body(2, 1)]));
        // Too few or too many parts.
        assert!(!is_read(1, vec![body(0, 0)]));
        assert!(!is_read(1, vec![body(0, MAX_PARTS + 1)]));
        let with = |change: fn(&mut SeenBody)| {
            let mut body = body(0, 1);
            change(&mut body);
            is_read(1, vec![body])
        };
        assert!(with(|_| {}));
        assert!(!with(|body| body.of = Some(MAX_PLAYERS as u8)));
        assert!(!with(|body| body.position.y = f32::NAN));
        assert!(!with(|body| body.position.z = 1e6));
        // Longer than 1, a part out of range, and a larger number than the one left out.
        assert!(!with(|body| body.turns[0] = SmallTurn(u32::MAX)));
        assert!(!with(|body| body.turns[0] = SmallTurn(0)));
        assert!(!with(|body| body.turns[0] = SmallTurn::pack(3, [0, 0, 512])));
        assert!(!with(
            |body| body.turns[0] = SmallTurn::pack(0, [440, 400, 0])
        ));
    }

    /// From all directions, and many where two or more numbers are almost the same.
    fn turns() -> impl Iterator<Item = Quat> {
        let mut random = 1u64;
        let mut next = move || {
            random = random
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (random >> 40) as f32 / (1 << 23) as f32 - 1.0
        };
        let (half, root) = (0.5, FRAC_1_SQRT_2);
        let exact = [
            Quat::IDENTITY,
            Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
            Quat::from_xyzw(root, -root, 0.0, 0.0),
            Quat::from_xyzw(0.0, root, 0.0, root),
            Quat::from_xyzw(half, half, half, half),
            Quat::from_xyzw(-half, half, -half, half),
        ];
        let random = (0..200_000).map(move |i| {
            let near = match i % 3 {
                0 => Quat::from_xyzw(0.0, 0.0, 0.0, 0.0),
                1 => exact[i / 3 % exact.len()] * 50.0,
                _ => exact[i / 3 % exact.len()] * 1e4,
            };
            (near + Quat::from_xyzw(next(), next(), next(), next())).normalize()
        });
        exact.into_iter().chain(random)
    }

    #[test]
    fn small_turns_are_exact_enough_and_stable() {
        let mut worst = 0.0f32;
        for turn in turns() {
            let small = SmallTurn::new(turn);
            let read = small.quat();
            assert!(read.is_normalized(), "{turn} {read}");
            assert!(small.is_proper());
            // `Quat::angle_between` is not exact for small angles.
            let apart = (read - turn).length().min((read + turn).length());
            worst = worst.max(4.0 * (apart / 2.0).asin());
            assert_eq!(SmallTurn::new(read), small, "{turn}");
            assert_eq!(SmallTurn::new(-read), small, "{turn}");
            assert_eq!(SmallTurn::new(-turn), small, "{turn}");
        }
        assert!(worst < 0.003, "{worst}");
    }

    #[test]
    fn what_is_no_rotation_becomes_none() {
        assert_eq!(SmallTurn::new(Quat::IDENTITY), SmallTurn::default());
        assert_eq!(SmallTurn::default().quat(), Quat::IDENTITY);
        for number in [0.0, f32::NAN, f32::INFINITY] {
            let wrong = Quat::from_array([number; 4]);
            assert_eq!(SmallTurn::new(wrong), SmallTurn::default());
        }
    }
}
