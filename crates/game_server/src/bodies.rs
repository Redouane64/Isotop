// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What one player is told about ragdolls.

use crate::sounds::REPEATED;
use game_shared::protocol::{SeenBody, ToClient, bodies_that_fit};
use game_shared::{TICKS_PER_SECOND, TICKS_PER_SNAPSHOT};
use glam::Vec3;
use std::collections::BTreeMap;

/// How many times to tell something that changed.
const TIMES: u32 = REPEATED / TICKS_PER_SNAPSHOT;
/// With more that move, each is only told with every second snapshot.
const MANY: usize = 4;

/// Those that lie still, or are gone, are told several times and then once in a second,
/// because packets get lost.
#[derive(Default)]
pub struct ToldBodies {
    /// As in [`ToClient::Bodies`].
    all: u64,
    /// How many more times to tell that. `None` while there was never any.
    left: Option<u32>,
    bodies: BTreeMap<u8, ToldBody>,
}

#[derive(Default)]
struct ToldBody {
    last: Option<SeenBody>,
    left: u32,
    /// The tick of the last time.
    sent: u32,
}

impl ToldBodies {
    /// Packets for the snapshot of this tick about `now`, which are all that the player
    /// should see. What waited longest comes first, and then what is near.
    pub fn news(
        &mut self,
        (session, tick): (u64, u32),
        now: Vec<SeenBody>,
        eye: Vec3,
    ) -> Vec<ToClient> {
        let all = now.iter().fold(0, |all, body| all | 1 << body.number);
        if all != self.all {
            self.all = all;
            self.left = Some(TIMES);
        }
        let Some(left) = &mut self.left else {
            return Vec::new();
        };
        let again = u32::from(tick.is_multiple_of(TICKS_PER_SECOND));
        *left = again.max(*left);
        self.bodies.retain(|number, _| all & 1 << number != 0);
        let mut moving = 0;
        for body in &now {
            let told = self.bodies.entry(body.number).or_default();
            told.left = again.max(told.left);
            if told.last.as_ref() != Some(body) {
                told.left = TIMES;
                moving += 1;
            }
        }
        let every = TICKS_PER_SNAPSHOT * if moving > MANY { 2 } else { 1 };
        let waiting = now.into_iter().filter_map(|body| {
            let told = self.bodies.get(&body.number)?;
            let is_due = told.last.is_none() || tick.wrapping_sub(told.sent) >= every;
            let first = (told.sent, body.position.distance(eye));
            (is_due && told.left > 0).then_some((first, body))
        });
        let mut waiting: Vec<_> = waiting.collect();
        waiting.sort_by(|((a, near), _), ((b, far), _)| a.cmp(b).then(near.total_cmp(far)));
        let mut bodies: Vec<SeenBody> = waiting.into_iter().map(|(_, body)| body).collect();
        let mut packets = Vec::new();
        while !bodies.is_empty() || packets.is_empty() && *left > 0 {
            let rest = bodies.split_off(bodies_that_fit(&bodies));
            packets.push(ToClient::Bodies {
                session,
                tick,
                all,
                bodies: std::mem::replace(&mut bodies, rest),
            });
        }
        packets
    }

    /// There was room for a packet with these.
    pub fn sent(&mut self, tick: u32, bodies: &[SeenBody]) {
        self.left = self.left.map(|left| left.saturating_sub(1));
        for body in bodies {
            if let Some(told) = self.bodies.get_mut(&body.number) {
                told.left = told.left.saturating_sub(1);
                told.sent = tick;
                told.last = Some(body.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_shared::protocol::SmallTurn;

    fn body(number: u8, x: f32) -> SeenBody {
        SeenBody {
            number,
            began: 1,
            of: None,
            position: Vec3::X * x,
            turns: vec![SmallTurn::default(); 16],
        }
    }

    /// Which bodies are in each packet.
    fn news(told: &mut ToldBodies, tick: u32, now: &[SeenBody], arrives: bool) -> Vec<Vec<u8>> {
        let packets = told.news((1, tick), now.to_vec(), Vec3::ZERO);
        let numbers = packets.into_iter().map(|packet| {
            let ToClient::Bodies { bodies, .. } = packet else {
                panic!("{packet:?}");
            };
            if arrives {
                told.sent(tick, &bodies);
            }
            bodies.iter().map(|body| body.number).collect()
        });
        numbers.collect()
    }

    #[test]
    fn what_lies_still_is_told_again_and_again_and_then_once_a_second() {
        let mut told = ToldBodies::default();
        assert!(news(&mut told, 58, &[], true).is_empty());
        assert!(news(&mut told, 60, &[], true).is_empty());
        let still = [body(3, 1.0)];
        let count = |told: &mut ToldBodies, ticks: std::ops::Range<u32>, now: &[SeenBody]| {
            let all = ticks.step_by(2).map(|tick| news(told, tick, now, true));
            all.map(|packets| packets.len()).sum::<usize>()
        };
        assert_eq!(count(&mut told, 62..120, &still), TIMES as usize);
        assert_eq!(count(&mut told, 120..240, &still), 2);
        // That it is gone too, without any body.
        assert_eq!(news(&mut told, 240, &[], true), [[0u8; 0]]);
        assert_eq!(count(&mut told, 242..300, &[]), TIMES as usize - 1);
        // Without room, it stays news.
        assert_eq!(news(&mut told, 302, &still, false), [[3]]);
        assert_eq!(news(&mut told, 304, &still, true), [[3]]);
    }

    #[test]
    fn many_that_move_take_turns_and_none_waits_for_ever() {
        let mut told = ToldBodies::default();
        let now = |tick: u32| -> Vec<SeenBody> {
            let moved = |number| body(number, f32::from(number) + tick as f32);
            (0..20).map(moved).collect()
        };
        let first = news(&mut told, 2, &now(2), true);
        assert_eq!(first.iter().map(Vec::len).collect::<Vec<_>>(), [13, 7]);
        // Only again which ones there are.
        assert_eq!(news(&mut told, 4, &now(4), true), [[0u8; 0]]);
        // Room for one packet only: then the others come first.
        let packets = told.news((1, 6), now(6), Vec3::ZERO);
        if let ToClient::Bodies { bodies, .. } = &packets[0] {
            told.sent(6, bodies);
        }
        assert_eq!(
            news(&mut told, 8, &now(8), true)[0],
            (13..20).collect::<Vec<u8>>()
        );
        // Few are told each time.
        let few = |tick| now(tick)[..MANY].to_vec();
        for tick in [20, 22, 24] {
            assert_eq!(news(&mut told, tick, &few(tick), true), [[0, 1, 2, 3]]);
        }
    }
}
