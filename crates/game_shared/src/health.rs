// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How good a connection is: how long packets take, how many get lost, and what they are
//! for. Both ends measure with this, and tell each other what only they can know, so that
//! a player and whoever runs the server see the same numbers.

use crate::protocol::{Snapshot, ToClient};
use map_api::Map;
use net_api::{MAX_DATAGRAM, MAX_PACKET};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

/// How far back all numbers go, in seconds.
pub const SECONDS: usize = 5;
/// What encryption, UDP and IP add to each packet, in bytes.
pub const ADDED: usize = MAX_DATAGRAM - MAX_PACKET + 28;
/// Losses are counted over this many reports of the other end, which sends one each second.
const REPORTS: usize = 10;
/// Smaller corrections can't be seen, in metres.
pub const LEAST_CORRECTION: f32 = 0.01;

/// What one end knows about a connection.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    /// How long packets take to the player and back. `None` until that is known.
    pub delay: Option<Duration>,
    /// The share of packets that got lost on the way to the player, from 0 to 1.
    pub lost_to_player: Option<f32>,
    pub lost_from_player: Option<f32>,
    /// In bytes per second, with all that [`ADDED`] stands for.
    pub to_player: f32,
    pub from_player: f32,
    /// How often in a second the server put the player somewhere else than their own game
    /// did.
    pub corrections: f32,
    /// The farthest of these, in metres.
    pub farthest: f32,
    /// What `to_player` is for, in bytes per second. The largest comes first.
    pub kinds: Vec<(Kind, f32)>,
}

impl Health {
    /// For people: what it is, and the value with its unit. `kinds` are not in it.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let percent = |share: Option<f32>| match share {
            Some(share) => format!("{:.0} %", share * 100.0),
            None => "unknown".into(),
        };
        let delay = self.delay.map_or("unknown".into(), |delay| {
            format!("{:.0} ms", delay.as_secs_f64() * 1000.0)
        });
        let corrected = match self.corrections > 0.0 {
            true => format!(
                "{:.1} in a second, up to {:.2} m",
                self.corrections, self.farthest
            ),
            false => "none".into(),
        };
        vec![
            ("Delay there and back", delay),
            (
                "Lost on the way to the player",
                percent(self.lost_to_player),
            ),
            (
                "Lost on the way to the server",
                percent(self.lost_from_player),
            ),
            ("Traffic to the player", kilobytes(self.to_player)),
            ("Traffic to the server", kilobytes(self.from_player)),
            ("Corrections by the server", corrected),
        ]
    }
}

/// Of bytes in a second, for people.
pub fn kilobytes(bytes: f32) -> String {
    format!("{:.1} kB/s", bytes / 1000.0)
}

/// What a part of the traffic is for.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The player who gets it: where they are, and the start of every packet.
    You,
    /// The other players that they see.
    Players,
    /// Entities of this type.
    Entity(Arc<str>),
    /// Entities that the map doesn't have, such as those that a script made.
    OtherEntities,
    /// Packets of their own.
    Packets(&'static str),
}

impl fmt::Display for Kind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::You => f.write_str("this player"),
            Self::Players => f.write_str("other players"),
            Self::Entity(name) => f.write_str(name),
            Self::OtherEntities => f.write_str("entities made by scripts"),
            Self::Packets(name) => f.write_str(name),
        }
    }
}

/// The types of the entities of a map, for what packets say about them.
#[derive(Debug, Default)]
pub struct Types {
    /// By their positions in `Map::movers`.
    movers: Vec<Kind>,
    /// By the names of the entities.
    named: HashMap<String, Kind>,
}

impl Types {
    pub fn of(map: &Map) -> Self {
        let mut names: BTreeMap<&str, Arc<str>> = BTreeMap::new();
        let kinds = map.entities.iter().map(|entity| {
            let name = names.entry(&entity.type_name);
            Kind::Entity(name.or_insert_with(|| (*entity.type_name).into()).clone())
        });
        let kinds: Vec<Kind> = kinds.collect();
        let kind = |entity: usize| kinds.get(entity).cloned().unwrap_or(Kind::OtherEntities);
        let named = map
            .entities
            .iter()
            .zip(&kinds)
            .filter_map(|(entity, kind)| {
                let name = entity.properties.iter().find(|(name, _)| name == "name")?;
                Some((name.1.clone(), kind.clone()))
            });
        Self {
            movers: map.movers.iter().map(|mover| kind(mover.entity)).collect(),
            named: named.collect(),
        }
    }

    fn mover(&self, mover: u16) -> Kind {
        let kind = self.movers.get(usize::from(mover));
        kind.cloned().unwrap_or(Kind::OtherEntities)
    }

    fn named(&self, name: &str) -> Kind {
        self.named.get(name).cloned().unwrap_or(Kind::OtherEntities)
    }
}

/// What happened in one second.
#[derive(Default)]
struct Second {
    to_player: usize,
    from_player: usize,
    kinds: BTreeMap<Kind, usize>,
    corrections: u32,
    farthest: f32,
}

/// Measures the traffic of one player, at either end.
pub struct Meter {
    types: Arc<Types>,
    /// When the present second ends.
    ends: Duration,
    present: Second,
    /// Those before it, oldest first.
    past: VecDeque<Second>,
}

impl Meter {
    /// Times come from a clock that starts anywhere.
    pub fn new(types: Arc<Types>, now: Duration) -> Self {
        Self {
            types,
            ends: now + Duration::from_secs(1),
            present: Second::default(),
            past: VecDeque::new(),
        }
    }

    /// Goes on with the next second when one is over. [`get`](Self::get) has only whole
    /// ones, so call this at least once a second.
    pub fn update(&mut self, now: Duration) {
        // A long pause leaves only empty ones.
        let second = Duration::from_secs(1);
        for _ in 0..=SECONDS {
            if now < self.ends {
                return;
            }
            self.ends += second;
            self.past.push_back(std::mem::take(&mut self.present));
            if self.past.len() > SECONDS {
                self.past.pop_front();
            }
        }
        self.ends = self.ends.max(now + second);
    }

    /// A packet for the player, sent or arrived, with the size of what `net_api` carries.
    pub fn to_player(&mut self, message: &ToClient, size: usize) {
        let size = size + ADDED;
        self.present.to_player += size;
        let (types, kinds) = (&self.types, &mut self.present.kinds);
        let mut rest = size;
        let mut add = |kind, size: usize| {
            rest = rest.saturating_sub(size);
            *kinds.entry(kind).or_default() += size;
        };
        let kind = match message {
            ToClient::Snapshot { snapshot, .. } => {
                split(snapshot, types, &mut add);
                Kind::You
            }
            other => Kind::Packets(name(other)),
        };
        *kinds.entry(kind).or_default() += rest;
    }

    /// A packet from the player, in the same way.
    pub fn from_player(&mut self, size: usize) {
        self.present.from_player += size + ADDED;
    }

    /// The server put the player this far from where their own game did.
    pub fn corrected(&mut self, metres: f32) {
        if metres >= LEAST_CORRECTION {
            self.present.corrections += 1;
            self.present.farthest = self.present.farthest.max(metres);
        }
    }

    /// What this end measured itself. The rest is missing. All numbers are 0 in the first
    /// second.
    pub fn get(&self) -> Health {
        let seconds = self.past.len().max(1) as f32;
        let sum =
            |part: fn(&Second) -> usize| self.past.iter().map(part).sum::<usize>() as f32 / seconds;
        let mut kinds: BTreeMap<&Kind, usize> = BTreeMap::new();
        for (kind, size) in self.past.iter().flat_map(|second| &second.kinds) {
            *kinds.entry(kind).or_default() += size;
        }
        let kinds = kinds.into_iter();
        let mut kinds: Vec<_> = kinds
            .map(|(kind, size)| (kind.clone(), size as f32 / seconds))
            .collect();
        kinds.sort_by(|a, b| b.1.total_cmp(&a.1));
        let farthest = self.past.iter().map(|second| second.farthest);
        Health {
            to_player: sum(|second| second.to_player),
            from_player: sum(|second| second.from_player),
            corrections: sum(|second| second.corrections as usize),
            farthest: farthest.fold(0.0, f32::max),
            kinds,
            ..Health::default()
        }
    }
}

/// The parts of a snapshot that are not about the player who gets it.
fn split(snapshot: &Snapshot, types: &Types, add: &mut impl FnMut(Kind, usize)) {
    for change in &snapshot.others {
        add(Kind::Players, change.size());
    }
    for (mover, course) in &snapshot.motions {
        add(types.mover(*mover), course.size());
    }
    for shared in &snapshot.shared {
        add(types.named(shared.entity()), shared.size());
    }
    for (mover, _) in snapshot.presses.iter().chain(&snapshot.carried) {
        add(types.mover(*mover), 3);
    }
}

fn name(message: &ToClient) -> &'static str {
    match message {
        ToClient::Snapshot { .. } => "snapshots",
        ToClient::Sounds { .. } => "sounds",
        ToClient::Steps { .. } => "steps of players out of sight",
        ToClient::Effects { .. } => "effects",
        ToClient::Texts { .. } => "texts on the screen",
        ToClient::Items { .. } => "items in hands",
        ToClient::Music { .. } => "music",
        ToClient::Ongoing { .. } | ToClient::SoundAreas { .. } => "sounds that go on",
        ToClient::Lamps { .. } => "lamps",
        ToClient::Strengths { .. } => "strengths of forces",
        ToClient::Lights { .. } => "lights that move",
        ToClient::Bodies { .. } => "ragdolls",
        ToClient::Shapes { .. } => "debugging shapes",
        ToClient::Flights { .. } => "things that fly",
        ToClient::Bursts { .. } => "bursts",
        ToClient::Marks { .. } => "marks",
        ToClient::Talked { .. } => "chat",
        ToClient::Rows { .. } | ToClient::Delays { .. } => "list of players",
        _ => "other packets",
    }
}

/// Counts the packets that arrive, and compares them with how many the other end sent. It
/// reports that once a second, in a packet that counts too.
#[derive(Debug, Default)]
pub struct Losses {
    arrived: u32,
    /// What the other end had sent at its last report, and what had arrived.
    last: (u32, u32),
    /// How many were sent between two reports, and how many of them are missing.
    reports: VecDeque<(u32, i64)>,
}

impl Losses {
    /// Any packet of this connection has arrived.
    pub fn count(&mut self) {
        self.arrived = self.arrived.wrapping_add(1);
    }

    /// The other end had sent so many packets with this report, which has already been
    /// counted. Older ones than the last are ignored.
    pub fn report(&mut self, sent: u32) {
        let more = sent.wrapping_sub(self.last.0);
        if more == 0 || more > u32::MAX / 2 {
            return;
        }
        // Some may have come before this end knew of the connection, so the first report is
        // only what the next one is compared with.
        let is_first = self.last.0 == 0;
        let arrived = self.arrived.wrapping_sub(self.last.1);
        self.last = (sent, self.arrived);
        if is_first {
            return;
        }
        self.reports
            .push_back((more, i64::from(more) - i64::from(arrived)));
        if self.reports.len() > REPORTS {
            self.reports.pop_front();
        }
    }

    /// From 0 to 1. `None` before the second report.
    pub fn share(&self) -> Option<f32> {
        // One that was overtaken is missing in one report and too many in the next.
        let sent: u64 = self.reports.iter().map(|(sent, _)| u64::from(*sent)).sum();
        let lost: i64 = self.reports.iter().map(|(_, lost)| lost).sum();
        (sent > 0).then(|| (lost.max(0) as f64 / sent as f64) as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Course, Shared};
    use glam::Vec3;
    use map_api::{Entity, Mover};
    use physics_api::{Motion, PlayerState, Pose};
    use world::Value;

    const SECOND: Duration = Duration::from_secs(1);

    fn map() -> Map {
        let entity = |type_name: &str, name: &str| Entity {
            line: None,
            type_name: type_name.into(),
            properties: vec![("name".into(), name.into())],
        };
        Map {
            entities: vec![entity("score", "red"), entity("door", "gate")],
            movers: vec![Mover {
                entity: 1,
                brushes: Vec::new(),
                shadows: Vec::new(),
            }],
            ..Map::default()
        }
    }

    fn snapshot() -> ToClient {
        let score = |name| Shared::new(name, "points", &Value::Number(1.0)).unwrap();
        ToClient::Snapshot {
            session: 1,
            snapshot: Snapshot {
                jumps: 0,
                turned: 0.0,
                tick: 1,
                base: None,
                command: 1,
                you: PlayerState::at(Vec3::ZERO),
                fallen: false,
                is_alone: true,
                others: Vec::new(),
                motions: vec![(0, Course::Own(Motion::still(Pose::default())))],
                shared: vec![score("red"), score("blue")],
                presses: vec![(0, 1)],
                usable: None,
                carried: Vec::new(),
                doing: None,
                item: None,
                control: None,
                tilt: None,
            },
        }
    }

    #[test]
    fn traffic_is_counted_by_what_it_is_for() {
        let mut meter = Meter::new(Arc::new(Types::of(&map())), Duration::ZERO);
        let snapshot = snapshot();
        let size = snapshot.encode().len();
        for tick in 0..120 {
            meter.update(SECOND * tick / 60);
            meter.to_player(&snapshot, size);
            meter.from_player(47);
        }
        assert_eq!(meter.past.len(), 1);
        meter.update(2 * SECOND);
        let health = meter.get();
        assert_eq!(health.to_player, 60.0 * (size + ADDED) as f32);
        assert_eq!(health.from_player, 60.0 * (47 + ADDED) as f32);
        let of = |kind: Kind| health.kinds.iter().find(|(k, _)| *k == kind).unwrap().1;
        assert_eq!(of(Kind::Entity("door".into())), 60.0 * 18.0);
        let red = Shared::new("red", "points", &Value::Number(1.0)).unwrap();
        assert_eq!(of(Kind::Entity("score".into())), 60.0 * red.size() as f32);
        assert!(of(Kind::OtherEntities) > 0.0);
        let sum: f32 = health.kinds.iter().map(|(_, size)| size).sum();
        assert_eq!(sum, health.to_player);
        assert!(health.kinds.is_sorted_by(|a, b| a.1 >= b.1));
        // Nothing of it is left after a while without packets.
        meter.update(100 * SECOND);
        assert_eq!(meter.get(), Health::default());
    }

    #[test]
    fn people_can_read_it() {
        let health = Health {
            delay: Some(Duration::from_millis(104)),
            lost_to_player: Some(0.02),
            to_player: 10_040.0,
            corrections: 0.4,
            farthest: 0.123,
            ..Health::default()
        };
        let values: Vec<String> = health.lines().into_iter().map(|line| line.1).collect();
        let expected = [
            "104 ms",
            "2 %",
            "unknown",
            "10.0 kB/s",
            "0.0 kB/s",
            "0.4 in a second, up to 0.12 m",
        ];
        assert_eq!(values, expected);
    }

    #[test]
    fn corrections_that_can_be_seen_count() {
        let mut meter = Meter::new(Arc::default(), Duration::ZERO);
        for metres in [0.001, 0.5, 0.25] {
            meter.corrected(metres);
        }
        meter.update(SECOND);
        assert_eq!((meter.get().corrections, meter.get().farthest), (2.0, 0.5));
    }

    #[test]
    fn losses_follow_from_what_the_other_end_sent() {
        let mut losses = Losses::default();
        assert_eq!(losses.share(), None);
        let mut sent = 0;
        let mut send = |losses: &mut Losses, every: u32| {
            for _ in 0..100 {
                sent += 1;
                if sent % every != 0 {
                    losses.count();
                }
            }
            losses.report(sent);
        };
        (0..20).for_each(|_| send(&mut losses, 5));
        assert_eq!(losses.share(), Some(0.2));
        // What was sent before this end listened is not lost.
        let mut late = Losses::default();
        late.count();
        late.report(30);
        assert_eq!(late.share(), None);
        late.count();
        late.report(31);
        assert_eq!(late.share(), Some(0.0));
        // An old report changes nothing.
        losses.report(100);
        assert_eq!(losses.share(), Some(0.2));
        (0..REPORTS).for_each(|_| send(&mut losses, u32::MAX));
        assert_eq!(losses.share(), Some(0.0));
    }

    #[test]
    fn reports_from_strangers_can_say_anything() {
        let mut losses = Losses::default();
        for sent in [5, u32::MAX, 0, 1 << 31, 7, u32::MAX / 2, 3] {
            losses.count();
            losses.report(sent);
            assert!(
                losses
                    .share()
                    .is_none_or(|share| (0.0..=1.0).contains(&share))
            );
        }
    }
}
