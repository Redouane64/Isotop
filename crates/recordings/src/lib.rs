// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The file of a recorded game: what came into a server from outside, in order, from which
//! the same game can be played again.
//!
//! It begins with a [`Header`]. Then come [`Event`]s. Those before an [`Event::Tick`] were
//! there when that tick ran. A file that is cut off, such as by a crash, is good up to its
//! last whole tick. Every number is little-endian.

mod bytes;
mod files;
mod writing;

use bytes::Reader;
use game_shared::protocol::{Cheat, Given, MAX_PLAYERS, Moment, is_cheat_name};
use glam::Vec3;
use physics_api::Command;
use std::f32::consts::FRAC_PI_2;
use std::fmt;
use world::{Channel, PlayerName, TalkText, Value};

pub use files::{OpenError, create, open};
pub use writing::Writer;

/// What the name of such a file ends with.
pub const ENDING: &str = "recording";
/// About 30 hours of one player, or one hour of 32.
pub const MAX_BYTES: u64 = 512 << 20;

const MAGIC: &[u8; 8] = b"ISOREC\r\n";
const VERSION: u16 = 1;
/// Bytes of a text in the header.
const MAX_TEXT: usize = 255;
/// A moment goes on by 512 / 60 parts between two commands.
const USUAL_STEPS: [u16; 2] = [8, 9];

/// What has to be the same for a game to run as it did.
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    /// The version of the engine.
    pub engine: String,
    /// `game_shared::protocol::VERSION`.
    pub protocol: u16,
    /// Such as `linux x86_64`. Others calculate almost the same, but not always.
    pub system: String,
    pub map: String,
    /// Of the map, as in `game_shared::checksum`.
    pub map_checksum: u64,
    /// Of everything else that the program loads and that can change the game, such as its
    /// scripts.
    pub content: u64,
    pub max_players: u8,
    /// Of the random numbers of the world.
    pub seed: u64,
    /// Whether it has the names of players and what they wrote.
    pub has_talk: bool,
}

/// Players are named by their place, which is below [`Header::max_players`].
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The tick ran. This is a checksum of what is most important after it.
    Tick(u16),
    /// How everything was after the last tick.
    Check {
        world: u32,
        players: Vec<(u8, Vec3)>,
    },
    Joined {
        place: u8,
        /// `None` if the recording leaves it out, or if they have none.
        name: Option<PlayerName>,
    },
    Left(u8),
    /// With its number, which is higher than that of the one before.
    Command {
        place: u8,
        number: u32,
        given: Given,
    },
    Cheat {
        place: u8,
        cheat: Cheat,
    },
    Said {
        place: u8,
        channel: Channel,
        text: TalkText,
    },
    /// Someone wrote something, which the recording leaves out.
    SaidSomething,
    /// Whoever joined last had chosen a name, which the recording leaves out.
    HadName,
    /// Which player start comes next, before the first tick.
    NextSpawn(u16),
    /// How long packets take to a player and back, in milliseconds.
    Delay {
        place: u8,
        delay: u16,
    },
    /// The client heard how far up the server made the player look, and knew it from this
    /// command on.
    KnowsPitch {
        place: u8,
        number: u32,
    },
    /// Whoever runs the server set a rule, or removed it.
    Rule {
        name: String,
        value: Option<Value>,
    },
    /// Something was kept from another map.
    Keep {
        name: String,
        value: Value,
    },
    AllowCheats(bool),
    /// The first player starts here.
    Start {
        eye: Vec3,
        yaw: f32,
        pitch: f32,
    },
    /// The game went on from a saved one, or from another map.
    Restored(Vec<u8>),
}

/// Why something is no recording that can be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// It doesn't begin like one.
    NoRecording,
    OtherVersion,
    Damaged,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoRecording => "this file is not a recorded game",
            Self::OtherVersion => "it was recorded by another version of the engine",
            Self::Damaged => "the recorded game is damaged",
        })
    }
}

impl std::error::Error for Error {}

/// A recording to play.
#[derive(Clone)]
pub struct Recording {
    pub header: Header,
    bytes: Vec<u8>,
    /// Where the next event begins.
    at: usize,
    /// Where the last whole tick ends, with what belongs to it.
    end: usize,
    ticks: u32,
    last: Lasts,
}

/// The last command of each player, because the next one only says what is different.
type Lasts = [Option<(u32, Given)>; MAX_PLAYERS];

impl Recording {
    /// The bytes can come from a stranger.
    pub fn read(bytes: Vec<u8>) -> Result<Self, Error> {
        let rest = bytes.strip_prefix(MAGIC).ok_or(Error::NoRecording)?;
        let mut r = Reader(rest);
        if r.u16()? != VERSION {
            return Err(Error::OtherVersion);
        }
        let header = Header {
            engine: r.text(MAX_TEXT)?.into(),
            protocol: r.u16()?,
            system: r.text(MAX_TEXT)?.into(),
            map: r.text(MAX_TEXT)?.into(),
            map_checksum: r.u64()?,
            content: r.u64()?,
            max_players: r.u8()?,
            seed: r.u64()?,
            has_talk: r.bool()?,
        };
        if !(1..=MAX_PLAYERS).contains(&usize::from(header.max_players)) {
            return Err(Error::Damaged);
        }
        let start = bytes.len() - r.0.len();
        let mut recording = Self {
            header,
            at: start,
            end: bytes.len(),
            bytes,
            ticks: 0,
            last: [None; MAX_PLAYERS],
        };
        let mut end = start;
        loop {
            match recording.read_next() {
                Ok(Some(event)) => {
                    if matches!(event, Event::Tick(_)) {
                        recording.ticks += 1;
                    }
                    if matches!(event, Event::Tick(_) | Event::Check { .. }) {
                        end = recording.at;
                    }
                }
                Ok(None) => break,
                Err(Problem::CutOff) => break,
                Err(Problem::Wrong) => return Err(Error::Damaged),
            }
        }
        (recording.at, recording.end) = (start, end);
        recording.last = [None; MAX_PLAYERS];
        Ok(recording)
    }

    /// How many ticks it has in all.
    pub fn ticks(&self) -> u32 {
        self.ticks
    }

    /// The next event, or `None` at the end.
    pub fn next_event(&mut self) -> Option<Event> {
        // `read` has seen all of them.
        self.read_next().ok().flatten()
    }

    /// The same, but it comes again.
    pub fn peek(&self) -> Option<Event> {
        let mut last = self.last;
        let mut r = Reader(&self.bytes[self.at..self.end]);
        event(&mut r, &mut last, self.header.max_players).ok()
    }

    fn read_next(&mut self) -> Result<Option<Event>, Problem> {
        let rest = &self.bytes[self.at..self.end];
        if rest.is_empty() {
            return Ok(None);
        }
        let mut r = Reader(rest);
        let event = event(&mut r, &mut self.last, self.header.max_players)?;
        self.at = self.end - r.0.len();
        Ok(Some(event))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Problem {
    CutOff,
    Wrong,
}

impl From<Problem> for Error {
    fn from(_: Problem) -> Self {
        Self::Damaged
    }
}

/// The upper three bits of the first byte of an event. The others are the place of the
/// player, or [`other`] says what it is.
mod kind {
    pub const OTHER: u8 = 0;
    pub const COMMAND: u8 = 1;
    pub const JOINED: u8 = 2;
    pub const LEFT: u8 = 3;
    pub const CHEAT: u8 = 4;
    pub const SAID: u8 = 5;
    pub const DELAY: u8 = 6;
    pub const KNOWS_PITCH: u8 = 7;
}

mod other {
    pub const TICK: u8 = 0;
    pub const CHECK: u8 = 1;
    pub const SAID_SOMETHING: u8 = 2;
    pub const HAD_NAME: u8 = 8;
    pub const NEXT_SPAWN: u8 = 9;
    pub const RULE: u8 = 3;
    pub const KEEP: u8 = 4;
    pub const ALLOW_CHEATS: u8 = 5;
    pub const START: u8 = 6;
    pub const RESTORED: u8 = 7;
}

/// What is different from the command before.
mod changed {
    pub const WALK: u8 = 1;
    pub const YAW: u8 = 2;
    pub const PITCH: u8 = 4;
    pub const KEYS: u8 = 8;
    pub const ACTIONS: u8 = 16;
    /// The number is not the next one.
    pub const NUMBER: u8 = 32;
    /// The view did not go on by the first of `USUAL_STEPS`, but the second.
    pub const LONG_STEP: u8 = 64;
    /// Nor by that.
    pub const VIEW: u8 = 128;
}

/// Before the first command of a player.
const NOTHING: (u32, Given) = (
    0,
    Given {
        command: Command {
            forward: 0,
            side: 0,
            yaw: 0.0,
            pitch: 0.0,
            jump: false,
            duck: false,
            use_key: false,
        },
        view: Moment::from_bits(0),
        actions: 0,
    },
);

fn event(r: &mut Reader, lasts: &mut Lasts, places: u8) -> Result<Event, Problem> {
    let first = r.u8()?;
    let (kind, place) = (first >> 5, first & 31);
    if kind != kind::OTHER && place >= places {
        return Err(Problem::Wrong);
    }
    Ok(match kind {
        kind::OTHER => match place {
            other::TICK => Event::Tick(r.u16()?),
            other::CHECK => {
                let world = r.u32()?;
                let count = r.u8()?;
                let players = (0..count).map(|_| Ok((r.u8()?, r.vec3()?)));
                let players = players.collect::<Result<_, Problem>>()?;
                Event::Check { world, players }
            }
            other::SAID_SOMETHING => Event::SaidSomething,
            other::HAD_NAME => Event::HadName,
            other::NEXT_SPAWN => Event::NextSpawn(r.u16()?),
            other::RULE => Event::Rule {
                name: r.text(MAX_TEXT)?.into(),
                value: match r.bool()? {
                    true => Some(r.value()?),
                    false => None,
                },
            },
            other::KEEP => Event::Keep {
                name: r.text(MAX_TEXT)?.into(),
                value: r.value()?,
            },
            other::ALLOW_CHEATS => Event::AllowCheats(r.bool()?),
            other::START => Event::Start {
                eye: r.vec3()?,
                yaw: r.finite()?,
                pitch: r.finite()?,
            },
            other::RESTORED => {
                let length = r.u32()? as usize;
                Event::Restored(r.take(length)?.into())
            }
            _ => return Err(Problem::Wrong),
        },
        kind::COMMAND => {
            let last = &mut lasts[usize::from(place)];
            let (number, given) = command(r, last.unwrap_or(NOTHING))?;
            *last = Some((number, given));
            Event::Command {
                place,
                number,
                given,
            }
        }
        kind::JOINED => {
            lasts[usize::from(place)] = None;
            let name = r.text(PlayerName::MAX_BYTES)?;
            let name = match name {
                "" => None,
                name => Some(PlayerName::new(name).ok_or(Problem::Wrong)?),
            };
            Event::Joined { place, name }
        }
        kind::LEFT => Event::Left(place),
        kind::CHEAT => {
            let cheat = match r.u8()? {
                0 => Cheat::GoTo(r.vec3()?),
                1 => {
                    let name = r.text(MAX_TEXT)?;
                    if !is_cheat_name(name) {
                        return Err(Problem::Wrong);
                    }
                    Cheat::Activate(name.into())
                }
                _ => return Err(Problem::Wrong),
            };
            Event::Cheat { place, cheat }
        }
        kind::SAID => Event::Said {
            place,
            channel: Channel::new(r.text(MAX_TEXT)?).ok_or(Problem::Wrong)?,
            text: TalkText::new(r.text(MAX_TEXT)?).ok_or(Problem::Wrong)?,
        },
        kind::DELAY => Event::Delay {
            place,
            delay: r.u16()?,
        },
        kind::KNOWS_PITCH => Event::KnowsPitch {
            place,
            number: r.u32()?,
        },
        _ => return Err(Problem::Wrong),
    })
}

fn command(r: &mut Reader, (number, before): (u32, Given)) -> Result<(u32, Given), Problem> {
    let changes = r.u8()?;
    let has = |change| changes & change != 0;
    let number = match has(changed::NUMBER) {
        true => r.u32().map(|new| (new > number).then_some(new))?,
        false => number.checked_add(1),
    };
    let number = number.ok_or(Problem::Wrong)?;
    let mut given = before;
    let command = &mut given.command;
    if has(changed::WALK) {
        [command.forward, command.side] = [r.u8()? as i8, r.u8()? as i8];
        if [command.forward, command.side].contains(&i8::MIN) {
            return Err(Problem::Wrong);
        }
    }
    if has(changed::YAW) {
        command.yaw = r.finite()?;
    }
    if has(changed::PITCH) {
        command.pitch = r.finite()?;
        if command.pitch.abs() > FRAC_PI_2 {
            return Err(Problem::Wrong);
        }
    }
    if has(changed::KEYS) {
        let keys = r.u8()?;
        [command.jump, command.duck, command.use_key] = [1, 2, 4].map(|key| keys & key != 0);
    }
    if has(changed::ACTIONS) {
        given.actions = r.u16()?;
    }
    let step = USUAL_STEPS[usize::from(has(changed::LONG_STEP))];
    given.view = Moment::from_bits(match has(changed::VIEW) {
        true => r.u16()?,
        false => before.view.to_bits().wrapping_add(step),
    });
    Ok((number, given))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Header {
        Header {
            engine: "0.1.0".into(),
            protocol: 7,
            system: "linux x86_64".into(),
            map: "maps/start.map".into(),
            map_checksum: 1 << 60,
            content: 5,
            max_players: 3,
            seed: u64::MAX,
            has_talk: true,
        }
    }

    fn given(yaw: f32, view: u16) -> Given {
        let command = Command {
            yaw,
            forward: 127,
            use_key: yaw > 1.0,
            ..NOTHING.1.command
        };
        Given {
            command,
            view: Moment::from_bits(view),
            actions: 3,
        }
    }

    fn all() -> Vec<Event> {
        let name = || String::from("difficulty");
        let command = |place, number, yaw, view| Event::Command {
            place,
            number,
            given: given(yaw, view),
        };
        vec![
            Event::AllowCheats(true),
            Event::Rule {
                name: name(),
                value: Some(Value::Number(2.5)),
            },
            Event::Rule {
                name: name(),
                value: None,
            },
            Event::Keep {
                name: name(),
                value: Value::Text("hard".into()),
            },
            Event::Keep {
                name: name(),
                value: Value::Vector(Vec3::X),
            },
            Event::Start {
                eye: Vec3::ONE,
                yaw: 1.0,
                pitch: -1.0,
            },
            Event::Restored(vec![1, 2, 3]),
            Event::Joined {
                place: 0,
                name: PlayerName::new("Ada"),
            },
            Event::Joined {
                place: 2,
                name: None,
            },
            command(0, 4, 0.5, 65530),
            Event::Tick(9),
            command(0, 5, 0.5, 2),
            command(0, 6, 1.5, 11),
            command(2, 1, 0.0, 8),
            Event::Delay {
                place: 2,
                delay: 80,
            },
            Event::KnowsPitch {
                place: 0,
                number: 6,
            },
            Event::Cheat {
                place: 0,
                cheat: Cheat::GoTo(Vec3::Y),
            },
            Event::Cheat {
                place: 2,
                cheat: Cheat::Activate("door".into()),
            },
            Event::Said {
                place: 2,
                channel: Channel::new("all").unwrap(),
                text: TalkText::new("hello").unwrap(),
            },
            Event::SaidSomething,
            Event::HadName,
            Event::NextSpawn(300),
            Event::Left(2),
            Event::Tick(10),
            Event::Check {
                world: 77,
                players: vec![(0, Vec3::Z)],
            },
        ]
    }

    fn written(events: &[Event]) -> Vec<u8> {
        let mut writer = Writer::new(&header());
        for event in events {
            writer.add(event);
        }
        writer.take()
    }

    #[test]
    fn everything_comes_back() {
        let bytes = written(&all());
        let mut recording = Recording::read(bytes).unwrap();
        assert_eq!((&recording.header, recording.ticks()), (&header(), 2));
        for event in all() {
            assert_eq!(recording.peek().as_ref(), Some(&event));
            assert_eq!(recording.next_event(), Some(event));
        }
        assert_eq!(recording.next_event(), None);
    }

    #[test]
    fn a_file_that_is_cut_off_is_good_up_to_its_last_tick() {
        let bytes = written(&all());
        let start = written(&[]).len();
        for end in start..bytes.len() {
            let mut recording = Recording::read(bytes[..end].into()).unwrap();
            let mut last = None;
            while let Some(event) = recording.next_event() {
                last = Some(event);
            }
            assert!(matches!(last, None | Some(Event::Tick(_))), "{last:?}");
        }
        assert!(Recording::read(bytes[..start - 1].into()).is_err());
    }

    #[test]
    fn what_no_server_writes_is_refused() {
        assert_eq!(
            Recording::read(b"PNG".into()).err(),
            Some(Error::NoRecording)
        );
        let bad = [
            // A place that the server doesn't have.
            vec![kind::LEFT << 5 | 3],
            // An angle that is no number, and one that nobody can look at.
            [
                &[kind::COMMAND << 5, changed::YAW][..],
                &f32::NAN.to_le_bytes(),
            ]
            .concat(),
            [
                &[kind::COMMAND << 5, changed::PITCH][..],
                &2f32.to_le_bytes(),
            ]
            .concat(),
            // A number that is not higher.
            vec![kind::COMMAND << 5, changed::NUMBER, 0, 0, 0, 0],
            vec![31],
        ];
        for bad in bad {
            let bytes = [written(&[]), bad.clone()].concat();
            let found = Recording::read(bytes).err();
            assert_eq!(found, Some(Error::Damaged), "{bad:?}");
        }
    }

    #[test]
    fn a_second_of_standing_still_takes_few_bytes() {
        let mut writer = Writer::new(&header());
        writer.take();
        for tick in 0..60 {
            writer.add(&Event::Command {
                place: 0,
                number: 1 + tick,
                given: given(0.5, (f64::from(tick) * 512.0 / 60.0).round() as u16),
            });
            writer.add(&Event::Tick(1));
        }
        assert!(writer.take().len() < 320);
    }
}
