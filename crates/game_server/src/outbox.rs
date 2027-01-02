// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Chooses what one player gets besides the snapshots, so that all of it together never
//! needs more than 64 kB in a second. What has no room is offered again with the next
//! snapshot for as long as it is news.

use crate::sounds::Heard;
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::*;
use glam::Vec3;
use net_api::limit::{Allowance, Rate};
use net_api::{MAX_DATAGRAM, MAX_PACKET};
use std::collections::HashMap;
use std::time::Duration;
use world::{MAX_SOUNDS, ProjectileId};

/// In bytes. Both together are the most that can leave within any second.
const DATA: Rate = Rate {
    burst: 8_000.0,
    per_second: 56_000.0,
};
/// What encryption, UDP and IP add to a packet, in bytes.
const ADDED: usize = MAX_DATAGRAM - MAX_PACKET + 28;
/// Packets of one kind to choose from. The allowance hardly ever has room for more.
const MAX_PACKETS: usize = 4;
/// Ticks after which something counts as never told. Clients forget what flies when they
/// hear nothing of it for twice as long.
const FORGOTTEN: u32 = 2 * TICKS_PER_SECOND;
const KINDS: usize = 18;

/// Something that is told several times, by what no other one has.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Thing {
    Effect(u32, u8),
    Sound(u32, u8),
    Step(u32, u8),
    /// With its start, because each bounce begins another one.
    Path(ProjectileId, u32, u8),
    End(ProjectileId),
    Burst(u32, u8),
    Mark(u32, u8),
}

struct Packet {
    message: ToClient,
    /// How often the player was told what is in it. `None` for what always comes first.
    told: Option<u32>,
    things: Vec<Thing>,
}

pub struct Outbox {
    allowance: Allowance,
    /// How often the player was told something, and the last tick at which that was.
    told: HashMap<Thing, (u32, u32)>,
    waiting: Vec<Packet>,
    /// The kind that had to wait last time, so that no other one always comes before it.
    first: usize,
}

impl Outbox {
    pub fn new(now: Duration) -> Self {
        Self {
            allowance: Allowance::new(DATA, now),
            told: HashMap::new(),
            waiting: Vec::new(),
            first: 0,
        }
    }

    /// Counts a snapshot, which is sent in any case.
    pub fn count(&mut self, snapshot: &ToClient, now: Duration) {
        self.allowance.fill(DATA, now);
        self.allowance.spend(size(snapshot));
    }

    /// Something that seldom changes, and comes before what happens all the time.
    pub fn add(&mut self, message: ToClient) {
        self.waiting.push(Packet {
            message,
            told: None,
            things: Vec::new(),
        });
    }

    /// Bodies, which may all move at once. So they take turns with what happens, like
    /// something that the player was never told.
    pub fn add_bodies(&mut self, packets: Vec<ToClient>) {
        self.waiting
            .extend(packets.into_iter().map(|message| Packet {
                message,
                told: Some(0),
                things: Vec::new(),
            }));
    }

    pub fn add_effects(&mut self, session: u64, effects: &[Shown]) {
        let effects = effects
            .iter()
            .map(|shown| (Thing::Effect(shown.tick, shown.number), 0.0, shown));
        self.add_all(MAX_EFFECTS, effects, |effects| ToClient::Effects {
            session,
            effects: effects.into_iter().cloned().collect(),
        });
    }

    pub fn add_sounds<'a>(&mut self, session: u64, sounds: impl Iterator<Item = Heard<'a>>) {
        let sounds = sounds.map(|heard| {
            let thing = Thing::Sound(heard.played.tick, heard.played.number);
            // What players do themselves must not be silent.
            let distance = match heard.command {
                Some(_) => -1.0,
                None => heard.distance,
            };
            (thing, distance, heard)
        });
        self.add_all(MAX_SOUNDS, sounds, |sounds| ToClient::Sounds {
            session,
            sounds: sounds.into_iter().map(Heard::to_played).collect(),
        });
    }

    pub fn add_steps(&mut self, session: u64, steps: &[Step], ears: Vec3) {
        let steps = steps.iter().map(|step| {
            let thing = Thing::Step(step.tick, step.number);
            (thing, step.place.distance(ears), step)
        });
        self.add_all(MAX_STEPS, steps, |steps| ToClient::Steps {
            session,
            steps: steps.into_iter().cloned().collect(),
        });
    }

    pub fn add_flights(
        &mut self,
        session: u64,
        flights: &[(ProjectileId, Flight)],
        tick: u32,
        eye: Vec3,
    ) {
        let now = f64::from(tick);
        let flights = flights.iter().map(|told| match &told.1 {
            Flight::Path { path, .. } => {
                let thing = Thing::Path(told.0, path.start, path.part);
                (thing, path.at(now).distance(eye), told)
            }
            // Without it, something would fly on for seconds.
            Flight::End { .. } => (Thing::End(told.0), -1.0, told),
        });
        self.add_all(MAX_FLIGHTS, flights, |flights| ToClient::Flights {
            session,
            flights: flights.into_iter().cloned().collect(),
        });
    }

    pub fn add_bursts(&mut self, session: u64, bursts: &[ShownBurst], eye: Vec3) {
        let bursts = bursts.iter().map(|shown| {
            let thing = Thing::Burst(shown.tick, shown.number);
            (thing, shown.burst.place().distance(eye), shown)
        });
        self.add_all(MAX_BURSTS, bursts, |bursts| ToClient::Bursts {
            session,
            bursts: bursts.into_iter().copied().collect(),
        });
    }

    pub fn add_marks(
        &mut self,
        session: u64,
        marks: &[ShownMark],
        eye: Vec3,
        place_of: impl Fn(&ShownMark) -> Vec3,
    ) {
        let marks = marks.iter().map(|shown| {
            let thing = Thing::Mark(shown.tick, shown.number);
            (thing, place_of(shown).distance(eye), shown)
        });
        self.add_all(MAX_MARKS, marks, |marks| ToClient::Marks {
            session,
            marks: marks.into_iter().cloned().collect(),
        });
    }

    /// Makes packets of things with their distances: first those that the player was told
    /// least often, and among them the nearest.
    fn add_all<T>(
        &mut self,
        most: usize,
        things: impl Iterator<Item = (Thing, f32, T)>,
        message: impl Fn(Vec<T>) -> ToClient,
    ) {
        let times = |thing| self.told.get(&thing).map_or(0, |(times, _)| *times);
        let mut things: Vec<_> = things
            .enumerate()
            .map(|(place, (thing, distance, what))| (times(thing), distance, place, thing, what))
            .collect();
        things.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let mut things = things.into_iter().take(MAX_PACKETS * most).peekable();
        while let Some((told, ..)) = things.peek() {
            let told = Some(*told);
            let mut packet: Vec<_> = things.by_ref().take(most).collect();
            // Within a packet they stay in the order in which they came.
            packet.sort_by_key(|(_, _, place, ..)| *place);
            let (things, what) = packet.into_iter().map(|p| (p.3, p.4)).unzip();
            self.waiting.push(Packet {
                message: message(what),
                told,
                things,
            });
        }
    }

    /// What to send now of all that was added. The kinds take turns, but nothing is
    /// repeated before everything new was told. When something has no room, the rest waits
    /// too, or small packets would never let a large one through.
    pub fn take(&mut self, tick: u32) -> Vec<ToClient> {
        self.told
            .retain(|_, (_, last)| tick.wrapping_sub(*last) < FORGOTTEN);
        let mut sent = Vec::new();
        let mut turn = std::mem::take(&mut self.first);
        loop {
            let order = |packet: &Packet| {
                let kind = kind(&packet.message);
                (packet.told, (kind + KINDS - turn) % KINDS)
            };
            let packets = self.waiting.iter().enumerate();
            let Some((next, _)) = packets.min_by_key(|(_, packet)| order(packet)) else {
                break;
            };
            let packet = self.waiting.remove(next);
            let kind = kind(&packet.message);
            let size = size(&packet.message);
            if size > self.allowance.left() {
                self.first = kind;
                self.waiting.clear();
                break;
            }
            self.allowance.spend(size);
            for thing in packet.things {
                let (times, last) = self.told.entry(thing).or_default();
                *times += 1;
                *last = tick;
            }
            turn = kind + 1;
            sent.push(packet.message);
        }
        sent
    }
}

/// Of a packet as it leaves, in bytes.
fn size(message: &ToClient) -> f32 {
    (message.encode().len() + ADDED) as f32
}

/// The order in which they are sent when none had to wait.
fn kind(message: &ToClient) -> usize {
    match message {
        ToClient::Texts { .. } => 0,
        ToClient::Items { .. } => 1,
        ToClient::Music { .. } => 2,
        ToClient::Lamps { .. } => 3,
        ToClient::Strengths { .. } => 4,
        ToClient::Lights { .. } => 5,
        ToClient::Ongoing { .. } => 6,
        ToClient::SoundAreas { .. } => 7,
        ToClient::Talked { .. } => 8,
        ToClient::Rows { .. } => 9,
        ToClient::Delays { .. } => 10,
        ToClient::Effects { .. } => 11,
        ToClient::Sounds { .. } => 12,
        ToClient::Steps { .. } => 13,
        ToClient::Bodies { .. } => 14,
        ToClient::Flights { .. } => 15,
        ToClient::Bursts { .. } => 16,
        _ => KINDS - 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::told::Told;
    use world::{Burst, ScreenPlace, ScreenText, Sound, Track};

    fn outbox() -> Outbox {
        Outbox::new(Duration::ZERO)
    }

    /// Spends all but this many bytes.
    fn leave(outbox: &mut Outbox, bytes: f32) {
        let left = outbox.allowance.left();
        outbox.allowance.spend(left - bytes);
    }

    fn sounds(count: u8) -> Vec<Played> {
        let sound = |number| Played {
            tick: 1,
            number,
            command: None,
            sound: Sound::new("horn", Vec3::ZERO, 9.0).unwrap(),
        };
        (0..count).map(sound).collect()
    }

    fn bursts(count: u8) -> Vec<ShownBurst> {
        let shown = |number| ShownBurst {
            tick: 1,
            number,
            burst: Burst::new(Vec3::X * f32::from(number), 1.0, &[]).unwrap(),
        };
        (0..count).map(shown).collect()
    }

    /// The first sound is the furthest away. Returns which were sent, in packets.
    fn hear(outbox: &mut Outbox, sounds: &[Played], own: Option<u8>, tick: u32) -> Vec<Vec<u8>> {
        let heard = sounds.iter().map(|played| Heard {
            played,
            command: (own == Some(played.number)).then_some(7),
            distance: 1.0 - f32::from(played.number) / 100.0,
        });
        outbox.add_sounds(1, heard);
        let sent = outbox.take(tick).into_iter();
        let numbers = |message| match message {
            ToClient::Sounds { sounds, .. } => sounds.iter().map(|s| s.number).collect(),
            other => panic!("{other:?}"),
        };
        sent.map(numbers).collect()
    }

    #[test]
    fn what_was_told_least_often_comes_first_and_then_the_nearest() {
        let mut outbox = outbox();
        let all = sounds(24);
        // Room for one packet each time.
        let mut hear = |own, tick| {
            leave(&mut outbox, 400.0);
            let mut packets = hear(&mut outbox, &all, own, tick);
            assert_eq!(packets.len(), 1);
            packets.remove(0)
        };
        let own_and_nearest: Vec<u8> = [0].into_iter().chain(17..24).collect();
        assert_eq!(hear(Some(0), 2), own_and_nearest);
        assert_eq!(hear(Some(0), 4), (9..17).collect::<Vec<_>>());
        assert_eq!(hear(Some(0), 6), (1..9).collect::<Vec<_>>());
        assert_eq!(hear(Some(0), 8), own_and_nearest);
        // Long after, nothing counts any more.
        assert_eq!(outbox.told.len(), 24);
        outbox.take(1000);
        assert!(outbox.told.is_empty());
    }

    #[test]
    fn an_end_and_what_flies_near_now_come_first() {
        let path = |id, from| {
            let path = world::Path {
                from,
                velocity: Vec3::X,
                fall: 0.0,
                start: 0,
                part: 0,
            };
            let model = world::Item::new("ball").unwrap();
            let bounces = false;
            let flight = Flight::Path {
                path,
                model,
                bounces,
            };
            (ProjectileId(id), flight)
        };
        // After 100 ticks, the later ones are nearer, although they began far away.
        let mut flights: Vec<_> = (0..20)
            .map(|id| path(id, Vec3::NEG_X * id as f32))
            .collect();
        flights.push((ProjectileId(99), Flight::End { tick: 3, part: 0 }));
        let mut outbox = outbox();
        outbox.add_flights(1, &flights, 100, Vec3::ZERO);
        let sent = outbox.take(100);
        let ToClient::Flights { flights, .. } = &sent[0] else {
            panic!("{sent:?}");
        };
        let ids: Vec<u32> = flights.iter().map(|(id, _)| id.0).collect();
        assert_eq!(ids, (5..20).chain([99]).collect::<Vec<_>>());
    }

    #[test]
    fn no_kind_always_has_to_wait() {
        let mut outbox = outbox();
        let mut told = [0, 0];
        for tick in 1..=20 {
            // All of them are new each time, and there is room for one packet.
            let mut sounds = sounds(32);
            sounds.iter_mut().for_each(|played| played.tick = tick);
            let mut bursts = bursts(32);
            bursts.iter_mut().for_each(|shown| shown.tick = tick);
            let heard = sounds.iter().map(|played| Heard {
                played,
                command: None,
                distance: 0.0,
            });
            outbox.add_sounds(1, heard);
            outbox.add_bursts(1, &bursts, Vec3::ZERO);
            leave(&mut outbox, 1100.0);
            for message in outbox.take(tick) {
                told[usize::from(matches!(message, ToClient::Bursts { .. }))] += 1;
            }
        }
        assert!(told.iter().all(|told| *told >= 9), "{told:?}");
    }

    #[test]
    fn what_is_new_comes_before_what_is_repeated() {
        let mut outbox = outbox();
        assert_eq!(hear(&mut outbox, &sounds(8), None, 2).len(), 1);
        // Sounds would be first, but they were told already.
        let old = sounds(8);
        let heard = old.iter().map(|played| Heard {
            played,
            command: None,
            distance: 0.0,
        });
        outbox.add_sounds(1, heard);
        outbox.add_bursts(1, &bursts(1), Vec3::ZERO);
        let sent = outbox.take(4);
        assert!(matches!(
            sent[..],
            [ToClient::Bursts { .. }, ToClient::Sounds { .. }]
        ));
    }

    #[test]
    fn a_text_comes_as_soon_as_there_is_room_and_as_often_as_usual() {
        let mut outbox = outbox();
        let mut told = Told::default();
        let track = Some(Track::new("theme").unwrap());
        let mut at = Vec::new();
        for tick in (2..60).step_by(2) {
            let Some(track) = told.news(tick, track.clone()) else {
                continue;
            };
            outbox.add(ToClient::Music {
                session: 1,
                tick,
                track,
            });
            outbox.add_bursts(1, &bursts(1), Vec3::ZERO);
            // For longer than it would have been repeated.
            leave(&mut outbox, if tick < 30 { 5.0 } else { 900.0 });
            for message in outbox.take(tick) {
                if let ToClient::Music { .. } = message {
                    told.sent();
                    at.push(tick);
                }
            }
        }
        assert_eq!(at, (30..50).step_by(2).collect::<Vec<_>>());
    }

    #[test]
    fn small_packets_leave_room_for_a_large_one() {
        let mut outbox = outbox();
        let text = ScreenText::new(&"x".repeat(ScreenText::MAX_BYTES)).unwrap();
        let texts = ToClient::Texts {
            session: 1,
            tick: 1,
            texts: ScreenPlace::ALL.map(|place| (place, text.clone())).into(),
        };
        let large = size(&texts);
        leave(&mut outbox, 0.0);
        let mut tick = 0;
        loop {
            tick += 2;
            // Always half of what the text needs is added.
            outbox.allowance.spend(-large / 2.0);
            outbox.add(texts.clone());
            outbox.add_bursts(1, &bursts(8), Vec3::ZERO);
            let sent = outbox.take(tick);
            if let Some(first) = sent.first() {
                assert!(matches!(first, ToClient::Texts { .. }), "{first:?}");
                break;
            }
        }
        assert!(tick <= 6, "{tick}");
    }
}
