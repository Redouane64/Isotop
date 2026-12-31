// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The packets that clients and servers exchange.
//!
//! Joining takes two round trips. The server only remembers a client once the
//! client has repeated a token sent to its address, so nobody can fill the
//! server, or aim its answers at a stranger, by forging addresses:
//!
//! ```text
//! client                     server
//! Hello      ------------>
//!            <------------   Challenge
//! Join       ------------>
//!            <------------   Welcome, or Refused
//! Input      ------------>
//!            <------------   Snapshot, and Sounds, Effects, Texts, Items, Music,
//!                         Flights and Bursts when there are any
//! ```
//!
//! After that every packet carries a random session number, which someone who
//! cannot read the traffic cannot guess. Between computers, `net_api::Secure`
//! also encrypts all of these packets.
//!
//! Every packet starts with two fixed bytes, the protocol version and its kind.
//! That start, and the whole of `Hello` and `Refused`, must stay the same in
//! every version, so that different versions can tell each other so.

use crate::MAX_REWIND;
use crate::gait::Stride;
use animations::Act;
use glam::Vec3;
use item_scripts::{ItemState, MAX_VALUES, Turn};
use net_api::MAX_PACKET;
use physics_api::{Command, Motion, PlayerState};
use std::f32::consts::{FRAC_PI_2, PI};
use weapons::{Event, Gun, Weapon};
use world::{
    Burst, Effect, EffectKind, Item, MAX_SOUNDS, Path, ProjectileId, ScreenPlace, ScreenText,
    Sound, Track, is_name,
};

/// Raise this whenever packets, movement or game rules change.
pub const VERSION: u16 = 20;
const MARK: [u8; 2] = *b"IS";
/// `Hello` is padded to this, so that no answer to it is larger than itself.
pub const HELLO_SIZE: usize = 64;
pub const MAX_PLAYERS: usize = 32;
/// Recent commands are repeated in every packet in case some were lost.
pub const MAX_COMMANDS: usize = 16;
pub const MAX_NAME: usize = 64;
/// Actions that only the game knows. Each has a bit in [`Given::actions`].
pub const MAX_ACTIONS: usize = u16::BITS as usize;
const MAX_ACTION_NAME: usize = 32;
/// Movers in one snapshot. More would not fit beside a full server's players.
pub const MAX_MOTIONS: usize = 7;
/// Things in one snapshot that players carry.
pub const MAX_CARRIED: usize = 8;
/// Actions of players in one snapshot.
pub const MAX_DOINGS: usize = 8;
/// Stands for the player who gets a snapshot. Nobody else has this number.
pub const YOU: u8 = u8::MAX;
/// Pressed buttons in one snapshot, for the same reason.
pub const MAX_PRESSES: usize = 4;
/// Effects in one packet. More messages of the greatest length would not fit.
pub const MAX_EFFECTS: usize = 5;
/// Flights in one packet. A server sends several packets if there are more.
pub const MAX_FLIGHTS: usize = 16;
/// Bursts in one packet. A server sends several packets if there are more.
pub const MAX_BURSTS: usize = 32;

#[derive(Clone, Debug, PartialEq)]
pub enum ToServer {
    Hello {
        nonce: u64,
    },
    Join {
        nonce: u64,
        token: u64,
    },
    Input {
        session: u64,
        /// The number of the last command. The ones before it count down.
        last: u32,
        commands: Vec<Given>,
    },
    Bye {
        session: u64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToClient {
    Challenge {
        nonce: u64,
        token: u64,
    },
    Refused {
        nonce: u64,
        reason: Refusal,
    },
    Welcome {
        nonce: u64,
        session: u64,
        map: String,
        checksum: u64,
        /// Which way to look at first, and how far up.
        yaw: f32,
        pitch: f32,
        /// The names of the game's own actions, at most [`MAX_ACTIONS`]. Their order says
        /// which bits they have, so that a client with other files can't mix them up.
        actions: Vec<String>,
    },
    Snapshot {
        session: u64,
        snapshot: Snapshot,
    },
    /// What this player can hear, each in several packets, because some get lost.
    /// At most [`MAX_SOUNDS`]. Snapshots of a full server have no room for them.
    Sounds {
        session: u64,
        sounds: Vec<Played>,
    },
    /// What this player sees besides the world, each in several packets too. At
    /// most [`MAX_EFFECTS`], which began in this order.
    Effects {
        session: u64,
        effects: Vec<Shown>,
    },
    /// All that stays on the screen of this player now, in the order of
    /// `ScreenPlace::ALL`. The one with the latest tick counts.
    Texts {
        session: u64,
        tick: u32,
        texts: Vec<(ScreenPlace, ScreenText)>,
    },
    /// What each player holds, by `Other::id`, or `YOU`. Who holds nothing is not in it.
    /// The one with the latest tick counts.
    Items {
        session: u64,
        tick: u32,
        items: Vec<(u8, Item)>,
        /// The name of this player's own weapon, and its `OwnGun::arming`.
        weapon: Option<(String, u8)>,
        /// [`OwnItem::taking`] for what this player holds now, whether it has a script or
        /// not.
        taking: u8,
    },
    /// What plays now. The one with the latest tick counts.
    Music {
        session: u64,
        tick: u32,
        track: Option<Track>,
    },
    /// What became of things that fly, each in several packets, because some get lost.
    /// At most [`MAX_FLIGHTS`].
    Flights {
        session: u64,
        flights: Vec<(ProjectileId, Flight)>,
    },
    /// What everyone sees burst, each in several packets too. At most [`MAX_BURSTS`].
    Bursts {
        session: u64,
        bursts: Vec<ShownBurst>,
    },
    /// The game is over for this player.
    Bye {
        session: u64,
        reason: Farewell,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Full,
    Version,
}

/// Why the server ends the game of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Farewell {
    /// The server stops, for everyone.
    Stopped,
    /// Nothing was heard from this player for too long.
    Silent,
}

/// A command, and what the player saw when giving it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Given {
    pub command: Command,
    /// The moment at which the other players were shown.
    pub view: Moment,
    /// Which of the game's own actions the player holds, by their places in
    /// [`ToClient::Welcome`]. They don't move the player.
    pub actions: u16,
}

/// A time of the server's clock in two bytes: in 512ths of a second, which start again
/// every 128 seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moment(u16);

impl Moment {
    const PARTS: f64 = 512.0;

    pub fn new(seconds: f64) -> Self {
        Self((seconds * Self::PARTS).round() as i64 as u16)
    }

    /// In seconds. A client can say anything, so it is never later than `now`, nor
    /// more than `MAX_REWIND` before.
    pub fn seconds(self, now: f64) -> f64 {
        let later = self.0.wrapping_sub(Self::new(now).0) as i16;
        let parts = (now * Self::PARTS).round() + f64::from(later);
        (parts / Self::PARTS).clamp(now - MAX_REWIND, now)
    }

    /// Up to an earlier one, or the most or least that fits.
    fn since(self, earlier: Self) -> u8 {
        let parts = self.0.wrapping_sub(earlier.0) as i16;
        parts.clamp(0, u8::MAX.into()) as u8
    }
}

/// The world as one player needs to know it.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub tick: u32,
    /// The last command that `you` includes.
    pub command: u32,
    pub you: PlayerState,
    pub others: Vec<Other>,
    /// How some of the map's movers move, each until a newer one arrives. Movers
    /// that never left their place are not sent. `Motion::broke` tells what broke.
    pub motions: Vec<(u16, Motion)>,
    /// The movers that were pressed as buttons lately, and how many ticks before
    /// `tick`. Each comes in several snapshots, because packets get lost.
    pub presses: Vec<(u16, u8)>,
    /// The mover that the use key would reach now, or that this player holds.
    pub usable: Option<u16>,
    /// The movers that players carry, and the `Other::id` of each player, or `YOU`.
    /// They are not in the way of anyone.
    pub carried: Vec<(u16, u8)>,
    /// What some of the players did last, such as reloading. Who never did anything is
    /// not sent, and more than fit take turns.
    pub doings: Vec<Doing>,
    /// The weapon of this player, after `command`.
    pub gun: Option<OwnGun>,
    /// What this player holds, after `command`, if it has a script.
    pub item: Option<OwnItem>,
}

/// What a client needs to know to go on with the script of its own item as the server
/// will. Its name comes with [`ToClient::Items`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OwnItem {
    pub state: ItemState,
    /// Goes up whenever the player gets something into the hand, also the same again, or
    /// has it taken away. After 255 comes 0. So it is clear which name belongs to this.
    pub taking: u8,
}

/// What a client needs to know to go on with its own weapon as the server will.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnGun {
    pub gun: Gun,
    /// The last one that [`Gun::step`] got. See [`next_gun_tick`].
    pub tick: u32,
    /// The number of this player for [`weapons::directions`].
    pub player: u8,
    /// Differs from that of the weapon before, so that it is clear which name belongs
    /// to this.
    pub arming: u8,
    /// The button that is held threw something, so it doesn't fire.
    pub threw: bool,
}

impl OwnGun {
    /// Goes on by one command, in this tick of the server. Whoever carries something
    /// has no hand free.
    pub fn step(
        &mut self,
        weapon: &Weapon,
        now: u32,
        command: &Command,
        carries: bool,
    ) -> Option<Event> {
        self.tick = next_gun_tick(self.tick, now);
        self.threw = command.fire && (self.threw || carries);
        let fires = command.fire && !self.threw;
        let reloads = command.reload && !carries;
        self.gun.step(weapon, self.tick, fires, reloads)
    }
}

/// How many ticks a weapon can catch up on. As many commands can run at once when
/// packets come in bunches.
const MAX_GUN_DELAY: u32 = 7;

/// The tick for [`Gun::step`] with the next command of a player, after the one before
/// and in this tick of the server. Every command takes a tick, as for whoever gives it,
/// but the time of the server is the limit. So it doesn't help to send more commands.
pub fn next_gun_tick(last: u32, now: u32) -> u32 {
    let delay = now.wrapping_sub(last).saturating_sub(1);
    now.wrapping_sub(delay.min(MAX_GUN_DELAY))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Doing {
    /// `Other::id`, or `YOU`.
    pub player: u8,
    pub act: Act,
    /// How many snapshots before this one it began, or the most that fits.
    pub ago: u8,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Other {
    pub id: u8,
    pub position: Vec3,
    pub yaw: Angle,
    pub pitch: Angle,
    pub ducked: bool,
    /// Goes up when the player is put somewhere at once, and starts again after 3.
    pub jumps: u8,
    /// The mover this player stands on.
    pub riding: Option<u16>,
    pub stride: Stride,
}

/// A direction in two bytes, which is exact to 0.003 degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Angle(i16);

impl Angle {
    const PARTS: f32 = 32_768.0 / PI;

    pub fn new(radians: f32) -> Self {
        // Half a turn to the left is also one to the right.
        Self((radians * Self::PARTS).round() as i64 as i16)
    }

    /// From half a turn to the right to half a turn to the left.
    pub fn radians(self) -> f32 {
        f32::from(self.0) / Self::PARTS
    }
}

/// A sound that logic on the server started. The tick and the number together
/// belong to no other, so nobody has to hear it twice.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    pub tick: u32,
    pub number: u8,
    /// The command with which the player who gets this caused it, if they did.
    pub command: Option<u32>,
    pub sound: Sound,
}

/// An effect that logic on the server showed. Its number says as much as that of a
/// sound, and counts for itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub tick: u32,
    pub number: u8,
    pub effect: Effect,
}

/// A burst, with the tick at which it began. No other one has the same tick and number.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShownBurst {
    pub tick: u32,
    pub number: u8,
    pub burst: Burst,
}

/// What became of something that flies.
#[derive(Clone, Debug, PartialEq)]
pub enum Flight {
    /// It takes this path, until it is told another one or that it ended.
    Path {
        path: Path,
        model: Item,
        /// As in `world::Projectile`.
        bounces: bool,
    },
    /// Nobody sees it any more, from this tick and this many 256ths of a tick on.
    End { tick: u32, part: u8 },
}

/// Why a packet was not understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// A `Hello` from a client that speaks another version.
    OtherVersion {
        nonce: u64,
    },
    Malformed,
}

struct Writer(Vec<u8>);

impl Writer {
    fn new(kind: u8) -> Self {
        let mut bytes = Vec::with_capacity(MAX_PACKET);
        bytes.extend(MARK);
        bytes.extend(VERSION.to_le_bytes());
        bytes.push(kind);
        Self(bytes)
    }
    fn u8(mut self, v: u8) -> Self {
        self.0.push(v);
        self
    }
    fn u16(mut self, v: u16) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u32(mut self, v: u32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u64(mut self, v: u64) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn f32(mut self, v: f32) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn angle(self, v: Angle) -> Self {
        self.u16(v.0 as u16)
    }
    fn vec3(self, v: Vec3) -> Self {
        self.f32(v.x).f32(v.y).f32(v.z)
    }
    /// At most 255 bytes.
    fn text(mut self, text: &str) -> Self {
        self.0.push(text.len() as u8);
        self.0.extend(text.as_bytes());
        self
    }
    fn effect(self, effect: &Effect) -> Self {
        let w = self.f32(effect.seconds());
        match effect.kind() {
            EffectKind::Flash([r, g, b]) => w.u8(0).u8(*r).u8(*g).u8(*b),
            EffectKind::Shake {
                place,
                strength,
                range,
            } => w.u8(1).vec3(*place).f32(*strength).f32(*range),
            EffectKind::Message(text) => w.u8(2).text(text),
        }
    }
    fn gun(self, own: Option<OwnGun>) -> Self {
        let Some(OwnGun {
            gun,
            tick,
            player,
            arming,
            threw,
        }) = own
        else {
            return self.u8(0);
        };
        let flags = 1 | u8::from(gun.released) << 1 | u8::from(gun.reloaded.is_some()) << 2;
        let flags = flags | u8::from(threw) << 3;
        let w = self.u8(flags).u8(player).u8(arming).u32(tick);
        let w = w.u16(gun.magazine).u16(gun.spare).u32(gun.ready);
        match gun.reloaded {
            Some(end) => w.u32(end),
            None => w,
        }
    }
    /// The first byte has the number of values, and which other parts follow.
    fn item(self, own: Option<OwnItem>) -> Self {
        let Some(OwnItem { state, taking }) = own else {
            return self.u8(0);
        };
        let last = state.values.iter().rposition(|v| v.to_bits() != 0);
        let values = &state.values[..last.map_or(0, |last| last + 1)];
        let Turn { up, left } = state.tilt;
        let is_tilted = [up, left].iter().any(|v| v.to_bits() != 0);
        let flags = ITEM | values.len() as u8;
        let flags = flags | if is_tilted { ITEM_TILTED } else { 0 };
        let flags = flags | if state.held != 0 { ITEM_HELD } else { 0 };
        let flags = flags | if state.blocked != 0 { ITEM_BLOCKED } else { 0 };
        let w = self.u8(flags).u8(taking).u32(state.start).u32(state.tick);
        let mut w = values.iter().fold(w, |w, value| w.f32(*value));
        if is_tilted {
            w = w.f32(up).f32(left);
        }
        for keys in [state.held, state.blocked] {
            if keys != 0 {
                w = w.u16(keys);
            }
        }
        w
    }
    fn motion(self, motion: Motion) -> Self {
        let w = self.vec3(motion.end());
        match motion.path() {
            Some((from, start, ticks)) => w.u8(1).vec3(from).u32(start).u32(ticks),
            None => w.u8(0),
        }
    }
    fn flight(self, (id, flight): &(ProjectileId, Flight)) -> Self {
        let w = self.u32(id.0);
        match flight {
            Flight::Path {
                path,
                model,
                bounces,
            } => {
                let w = w.u8(u8::from(*bounces)).u32(path.start).u8(path.part);
                let w = w.vec3(path.from).vec3(path.velocity).f32(path.fall);
                w.text(model.name())
            }
            Flight::End { tick, part } => w.u8(2).u32(*tick).u8(*part),
        }
    }
    fn burst(self, shown: &ShownBurst) -> Self {
        let burst = &shown.burst;
        let mut w = self.u32(shown.tick).u8(shown.number);
        w = w.vec3(burst.place()).f32(burst.size());
        w.0.extend(burst.colors().as_flattened());
        w
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Invalid> {
        let (first, rest) = self.0.split_first_chunk().ok_or(Invalid::Malformed)?;
        self.0 = rest;
        Ok(*first)
    }
    fn u8(&mut self) -> Result<u8, Invalid> {
        Ok(self.array::<1>()?[0])
    }
    fn u16(&mut self) -> Result<u16, Invalid> {
        Ok(u16::from_le_bytes(self.array()?))
    }
    fn u32(&mut self) -> Result<u32, Invalid> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Invalid> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    /// Refuses infinity and "not a number", which would spread through
    /// everything calculated from them, and sizes no map can have.
    fn f32(&mut self) -> Result<f32, Invalid> {
        let v = f32::from_le_bytes(self.array()?);
        if v.abs() <= 1e5 {
            Ok(v)
        } else {
            Err(Invalid::Malformed)
        }
    }
    /// The number of a script, which may be larger.
    fn finite(&mut self) -> Result<f32, Invalid> {
        let v = f32::from_le_bytes(self.array()?);
        v.is_finite().then_some(v).ok_or(Invalid::Malformed)
    }
    /// How fast to walk. The one value that is out of range is -128.
    fn speed(&mut self) -> Result<i8, Invalid> {
        let v = self.u8()? as i8;
        if v == i8::MIN {
            return Err(Invalid::Malformed);
        }
        Ok(v)
    }
    /// Nobody can look further up than straight up.
    fn pitch(&mut self) -> Result<f32, Invalid> {
        let v = self.f32()?;
        if v.abs() <= FRAC_PI_2 {
            Ok(v)
        } else {
            Err(Invalid::Malformed)
        }
    }
    fn angle(&mut self) -> Result<Angle, Invalid> {
        Ok(Angle(self.u16()? as i16))
    }
    fn vec3(&mut self) -> Result<Vec3, Invalid> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    fn effect(&mut self) -> Result<Effect, Invalid> {
        let seconds = self.f32()?;
        let effect = match self.u8()? {
            0 => Effect::flash(self.array()?, seconds),
            1 => Effect::shake(self.vec3()?, self.f32()?, seconds, self.f32()?),
            2 => {
                let text = self.text(Effect::MAX_TEXT)?;
                // A server has already removed what is not plain text.
                let is_plain = |effect: &Effect| *effect.kind() == EffectKind::Message(text.into());
                let effect = Effect::message(text, seconds);
                return effect.ok().filter(is_plain).ok_or(Invalid::Malformed);
            }
            _ => return Err(Invalid::Malformed),
        };
        effect.map_err(|_| Invalid::Malformed)
    }
    fn gun(&mut self) -> Result<Option<OwnGun>, Invalid> {
        let flags = self.flags(15)?;
        if flags & 1 == 0 {
            return match flags {
                0 => Ok(None),
                _ => Err(Invalid::Malformed),
            };
        }
        let (player, arming, tick) = (self.u8()?, self.u8()?, self.u32()?);
        let gun = Gun {
            magazine: self.u16()?,
            spare: self.u16()?,
            ready: self.u32()?,
            reloaded: (flags & 4 != 0).then(|| self.u32()).transpose()?,
            released: flags & 2 != 0,
        };
        Ok(Some(OwnGun {
            gun,
            tick,
            player,
            arming,
            threw: flags & 8 != 0,
        }))
    }
    fn item(&mut self) -> Result<Option<OwnItem>, Invalid> {
        let flags = self.u8()?;
        if flags & ITEM == 0 {
            return match flags {
                0 => Ok(None),
                _ => Err(Invalid::Malformed),
            };
        }
        let count = usize::from(flags & ITEM_VALUES);
        let mut state = ItemState::default();
        let taking = self.u8()?;
        (state.start, state.tick) = (self.u32()?, self.u32()?);
        for value in state.values.get_mut(..count).ok_or(Invalid::Malformed)? {
            *value = self.finite()?;
        }
        if flags & ITEM_TILTED != 0 {
            (state.tilt.up, state.tilt.left) = (self.finite()?, self.finite()?);
            if !state.tilt.is_possible() {
                return Err(Invalid::Malformed);
            }
        }
        if flags & ITEM_HELD != 0 {
            state.held = self.u16()?;
        }
        if flags & ITEM_BLOCKED != 0 {
            state.blocked = self.u16()?;
        }
        Ok(Some(OwnItem { state, taking }))
    }
    fn motion(&mut self) -> Result<Motion, Invalid> {
        let to = self.vec3()?;
        let motion = if self.flags(1)? != 0 {
            Motion::new(self.vec3()?, to, self.u32()?, self.u32()?)
        } else {
            Some(Motion::still(to)).filter(|m| m.end() == to)
        };
        motion.ok_or(Invalid::Malformed)
    }
    fn flight(&mut self) -> Result<(ProjectileId, Flight), Invalid> {
        let id = ProjectileId(self.u32()?);
        let kind = self.count(2)?;
        let (tick, part) = (self.u32()?, self.u8()?);
        let flight = match kind {
            0 | 1 => Flight::Path {
                path: Path {
                    start: tick,
                    part,
                    from: self.vec3()?,
                    velocity: self.vec3()?,
                    fall: self.f32()?,
                },
                model: Item::new(self.text(Item::MAX_NAME)?).map_err(|_| Invalid::Malformed)?,
                bounces: kind == 1,
            },
            _ => Flight::End { tick, part },
        };
        Ok((id, flight))
    }
    fn burst(&mut self) -> Result<ShownBurst, Invalid> {
        let (tick, number) = (self.u32()?, self.u8()?);
        let (place, size) = (self.vec3()?, self.f32()?);
        let colors = [self.array()?, self.array()?, self.array()?];
        let burst = Burst::new(place, size, &colors).map_err(|_| Invalid::Malformed)?;
        Ok(ShownBurst {
            tick,
            number,
            burst,
        })
    }
    fn flags(&mut self, known: u8) -> Result<u8, Invalid> {
        let v = self.u8()?;
        if v & !known == 0 {
            Ok(v)
        } else {
            Err(Invalid::Malformed)
        }
    }
    fn count(&mut self, max: usize) -> Result<usize, Invalid> {
        let v = usize::from(self.u8()?);
        if v <= max {
            Ok(v)
        } else {
            Err(Invalid::Malformed)
        }
    }
    fn text(&mut self, max: usize) -> Result<&'a str, Invalid> {
        let length = self.count(max)?;
        let (text, rest) = self.0.split_at_checked(length).ok_or(Invalid::Malformed)?;
        self.0 = rest;
        std::str::from_utf8(text).map_err(|_| Invalid::Malformed)
    }
    fn end<T>(self, value: T) -> Result<T, Invalid> {
        if self.0.is_empty() {
            Ok(value)
        } else {
            Err(Invalid::Malformed)
        }
    }
}

/// The bits of the first byte of an item.
const ITEM_VALUES: u8 = 15;
const ITEM: u8 = 16;
const ITEM_TILTED: u8 = 32;
const ITEM_HELD: u8 = 64;
const ITEM_BLOCKED: u8 = 128;
const _: () = assert!(MAX_VALUES <= ITEM_VALUES as usize);

/// No map has as many.
const NO_MOVER: u16 = u16::MAX;

const HELLO: u8 = 0;
const JOIN: u8 = 1;
const INPUT: u8 = 2;
const CLIENT_BYE: u8 = 3;
const REFUSED: u8 = 128;
const CHALLENGE: u8 = 129;
const WELCOME: u8 = 130;
const SNAPSHOT: u8 = 131;
const SERVER_BYE: u8 = 132;
const SOUNDS: u8 = 133;
const EFFECTS: u8 = 134;
const TEXTS: u8 = 135;
const ITEMS: u8 = 136;
const MUSIC: u8 = 137;
const FLIGHTS: u8 = 138;
const BURSTS: u8 = 139;

/// The version and kind of a packet, and a reader for the rest.
fn open(packet: &[u8]) -> Result<(u16, u8, Reader<'_>), Invalid> {
    let mut reader = Reader(packet);
    if packet.len() > MAX_PACKET || reader.array()? != MARK {
        return Err(Invalid::Malformed);
    }
    Ok((reader.u16()?, reader.u8()?, reader))
}

impl ToServer {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Hello { nonce } => {
                let mut bytes = Writer::new(HELLO).u64(*nonce).0;
                bytes.resize(HELLO_SIZE, 0);
                bytes
            }
            Self::Join { nonce, token } => Writer::new(JOIN).u64(*nonce).u64(*token).0,
            Self::Input {
                session,
                last,
                commands,
            } => {
                let w = Writer::new(INPUT).u64(*session).u32(*last);
                let w = w.u8(commands.len() as u8);
                // One byte reaches back half a second from the last one, and the server
                // goes no further.
                let w = match commands.split_last() {
                    Some((last, before)) => {
                        let w = w.u16(last.view.0);
                        let before = before.iter();
                        before.fold(w, |w, given| w.u8(last.view.since(given.view)))
                    }
                    None => w,
                };
                commands
                    .iter()
                    .fold(w, |w, given| {
                        let c = given.command;
                        let w = w
                            .u8(c.forward as u8)
                            .u8(c.side as u8)
                            .f32(c.yaw)
                            .f32(c.pitch)
                            .u8(u8::from(c.jump)
                                | u8::from(c.duck) << 1
                                | u8::from(c.use_key) << 2
                                | u8::from(c.fire) << 3
                                | u8::from(c.reload) << 4
                                | u8::from(given.actions != 0) << 5);
                        match given.actions {
                            0 => w,
                            actions => w.u16(actions),
                        }
                    })
                    .0
            }
            Self::Bye { session } => Writer::new(CLIENT_BYE).u64(*session).0,
        }
    }

    pub fn decode(packet: &[u8]) -> Result<Self, Invalid> {
        let (version, kind, mut r) = open(packet)?;
        if kind == HELLO {
            if packet.len() != HELLO_SIZE {
                return Err(Invalid::Malformed);
            }
            let nonce = r.u64()?;
            return if version == VERSION {
                Ok(Self::Hello { nonce })
            } else {
                Err(Invalid::OtherVersion { nonce })
            };
        }
        if version != VERSION {
            return Err(Invalid::Malformed);
        }
        let message = match kind {
            JOIN => Self::Join {
                nonce: r.u64()?,
                token: r.u64()?,
            },
            INPUT => {
                let (session, last) = (r.u64()?, r.u32()?);
                let count = r.count(MAX_COMMANDS)?;
                let mut views = Vec::with_capacity(count);
                if count > 0 {
                    let last = r.u16()?;
                    for _ in 1..count {
                        views.push(Moment(last.wrapping_sub(r.u8()?.into())));
                    }
                    views.push(Moment(last));
                }
                let mut commands = Vec::with_capacity(count);
                for view in views {
                    let (forward, side) = (r.speed()?, r.speed()?);
                    let (yaw, pitch) = (r.f32()?, r.pitch()?);
                    let flags = r.flags(63)?;
                    let command = Command {
                        forward,
                        side,
                        yaw,
                        pitch,
                        jump: flags & 1 != 0,
                        duck: flags & 2 != 0,
                        use_key: flags & 4 != 0,
                        fire: flags & 8 != 0,
                        reload: flags & 16 != 0,
                    };
                    let actions = match flags & 32 {
                        0 => 0,
                        _ => r.u16()?,
                    };
                    commands.push(Given {
                        command,
                        view,
                        actions,
                    });
                }
                Self::Input {
                    session,
                    last,
                    commands,
                }
            }
            CLIENT_BYE => Self::Bye { session: r.u64()? },
            _ => return Err(Invalid::Malformed),
        };
        r.end(message)
    }
}

impl ToClient {
    pub fn encode(&self) -> Vec<u8> {
        match self {
            Self::Challenge { nonce, token } => Writer::new(CHALLENGE).u64(*nonce).u64(*token).0,
            Self::Refused { nonce, reason } => {
                let reason = match reason {
                    Refusal::Full => 0,
                    Refusal::Version => 1,
                };
                Writer::new(REFUSED).u64(*nonce).u8(reason).0
            }
            Self::Welcome {
                nonce,
                session,
                map,
                checksum,
                yaw,
                pitch,
                actions,
            } => {
                let w = Writer::new(WELCOME).u64(*nonce).u64(*session);
                let w = w.u64(*checksum).f32(*yaw).f32(*pitch).text(map);
                let w = w.u8(actions.len() as u8);
                actions.iter().fold(w, |w, name| w.text(name)).0
            }
            Self::Snapshot { session, snapshot } => {
                let you = &snapshot.you;
                let flags = u8::from(you.on_ground)
                    | u8::from(you.ducked) << 1
                    | u8::from(you.jump_held) << 2
                    | u8::from(you.off_ladder) << 3;
                let w = Writer::new(SNAPSHOT).u64(*session);
                let w = w.u32(snapshot.tick).u32(snapshot.command);
                let w = w.vec3(you.position).vec3(you.velocity).u8(flags);
                let w = w.u8(snapshot.others.len() as u8);
                let w = snapshot.others.iter().fold(w, |w, o| {
                    let flags =
                        u8::from(o.ducked) | u8::from(o.riding.is_some()) << 1 | o.jumps << 2;
                    let w = w.u8(o.id).vec3(o.position).angle(o.yaw).angle(o.pitch);
                    let mut w = w.u8(flags);
                    w.0.extend(o.stride.to_bytes());
                    match o.riding {
                        Some(mover) => w.u16(mover),
                        None => w,
                    }
                });
                let w = w.u8(snapshot.motions.len() as u8);
                let motions = snapshot.motions.iter();
                let w = motions.fold(w, |w, (mover, motion)| w.u16(*mover).motion(*motion));
                let w = w.u8(snapshot.presses.len() as u8);
                let presses = snapshot.presses.iter();
                let w = presses.fold(w, |w, (mover, ago)| w.u16(*mover).u8(*ago));
                let w = w.u16(snapshot.usable.unwrap_or(NO_MOVER));
                let w = w.u8(snapshot.carried.len() as u8);
                let carried = snapshot.carried.iter();
                let w = carried.fold(w, |w, (mover, by)| w.u16(*mover).u8(*by));
                let w = w.u8(snapshot.doings.len() as u8);
                let doings = snapshot.doings.iter();
                let w = doings.fold(w, |w, doing| {
                    let Act { action, number } = doing.act;
                    w.u8(doing.player).u8(action).u8(number).u8(doing.ago)
                });
                w.gun(snapshot.gun).item(snapshot.item).0
            }
            Self::Sounds { session, sounds } => {
                let w = Writer::new(SOUNDS).u64(*session).u8(sounds.len() as u8);
                let add = |w: Writer, played: &Played| {
                    let sound = &played.sound;
                    let w = w.u32(played.tick).u8(played.number);
                    // The first command has the number 1.
                    let w = w.u32(played.command.unwrap_or(0)).text(sound.name());
                    w.vec3(sound.place()).f32(sound.range())
                };
                sounds.iter().fold(w, add).0
            }
            Self::Effects { session, effects } => {
                let w = Writer::new(EFFECTS).u64(*session).u8(effects.len() as u8);
                let add = |w: Writer, shown: &Shown| {
                    w.u32(shown.tick).u8(shown.number).effect(&shown.effect)
                };
                effects.iter().fold(w, add).0
            }
            Self::Texts {
                session,
                tick,
                texts,
            } => {
                let w = Writer::new(TEXTS).u64(*session).u32(*tick);
                let w = w.u8(texts.len() as u8);
                let add = |w: Writer, (place, text): &(ScreenPlace, ScreenText)| {
                    w.u8(*place as u8).text(text.as_str())
                };
                texts.iter().fold(w, add).0
            }
            Self::Items {
                session,
                tick,
                items,
                weapon,
                taking,
            } => {
                let w = Writer::new(ITEMS).u64(*session).u32(*tick);
                let (name, arming) = weapon.as_ref().map_or(("", 0), |(name, n)| (name, *n));
                let w = w.text(name).u8(arming).u8(*taking);
                let w = w.u8(items.len() as u8);
                let items = items.iter();
                items.fold(w, |w, (id, item)| w.u8(*id).text(item.name())).0
            }
            Self::Music {
                session,
                tick,
                track,
            } => {
                let name = track.as_ref().map_or("", Track::name);
                Writer::new(MUSIC).u64(*session).u32(*tick).text(name).0
            }
            Self::Flights { session, flights } => {
                let w = Writer::new(FLIGHTS).u64(*session);
                let w = w.u8(flights.len() as u8);
                flights.iter().fold(w, Writer::flight).0
            }
            Self::Bursts { session, bursts } => {
                let w = Writer::new(BURSTS).u64(*session).u8(bursts.len() as u8);
                bursts.iter().fold(w, Writer::burst).0
            }
            Self::Bye { session, reason } => {
                let reason = match reason {
                    Farewell::Stopped => 0,
                    Farewell::Silent => 1,
                };
                Writer::new(SERVER_BYE).u64(*session).u8(reason).0
            }
        }
    }

    pub fn decode(packet: &[u8]) -> Result<Self, Invalid> {
        let (version, kind, mut r) = open(packet)?;
        if version != VERSION && kind != REFUSED {
            return Err(Invalid::Malformed);
        }
        let message = match kind {
            CHALLENGE => Self::Challenge {
                nonce: r.u64()?,
                token: r.u64()?,
            },
            REFUSED => Self::Refused {
                nonce: r.u64()?,
                reason: match r.u8()? {
                    0 => Refusal::Full,
                    1 => Refusal::Version,
                    _ => return Err(Invalid::Malformed),
                },
            },
            WELCOME => {
                let (nonce, session, checksum) = (r.u64()?, r.u64()?, r.u64()?);
                let (yaw, pitch) = (r.f32()?, r.pitch()?);
                let map = r.text(MAX_NAME)?;
                let count = r.count(MAX_ACTIONS)?;
                let mut actions = Vec::with_capacity(count);
                for _ in 0..count {
                    let name = r.text(MAX_ACTION_NAME)?;
                    if !is_name(name, MAX_ACTION_NAME) {
                        return Err(Invalid::Malformed);
                    }
                    actions.push(name.into());
                }
                Self::Welcome {
                    nonce,
                    session,
                    map: map.into(),
                    checksum,
                    yaw,
                    pitch,
                    actions,
                }
            }
            SNAPSHOT => {
                let (session, tick, command) = (r.u64()?, r.u32()?, r.u32()?);
                let (position, velocity) = (r.vec3()?, r.vec3()?);
                let flags = r.flags(15)?;
                let count = r.count(MAX_PLAYERS)?;
                let mut others = Vec::with_capacity(count);
                for _ in 0..count {
                    let (id, position) = (r.u8()?, r.vec3()?);
                    let (yaw, pitch) = (r.angle()?, r.angle()?);
                    let flags = r.flags(15)?;
                    let stride = Stride::from_bytes(r.array()?).ok_or(Invalid::Malformed)?;
                    others.push(Other {
                        id,
                        position,
                        yaw,
                        pitch,
                        ducked: flags & 1 != 0,
                        jumps: flags >> 2,
                        riding: (flags & 2 != 0).then(|| r.u16()).transpose()?,
                        stride,
                    });
                }
                let count = r.count(MAX_MOTIONS)?;
                let mut motions = Vec::with_capacity(count);
                for _ in 0..count {
                    motions.push((r.u16()?, r.motion()?));
                }
                let count = r.count(MAX_PRESSES)?;
                let mut presses = Vec::with_capacity(count);
                for _ in 0..count {
                    presses.push((r.u16()?, r.u8()?));
                }
                let you = PlayerState {
                    position,
                    velocity,
                    on_ground: flags & 1 != 0,
                    ducked: flags & 2 != 0,
                    jump_held: flags & 4 != 0,
                    off_ladder: flags & 8 != 0,
                };
                let usable = Some(r.u16()?).filter(|mover| *mover != NO_MOVER);
                let count = r.count(MAX_CARRIED)?;
                let mut carried = Vec::with_capacity(count);
                for _ in 0..count {
                    carried.push((r.u16()?, r.u8()?));
                }
                let count = r.count(MAX_DOINGS)?;
                let mut doings = Vec::with_capacity(count);
                for _ in 0..count {
                    doings.push(Doing {
                        player: r.u8()?,
                        act: Act {
                            action: r.u8()?,
                            number: r.u8()?,
                        },
                        ago: r.u8()?,
                    });
                }
                Self::Snapshot {
                    session,
                    snapshot: Snapshot {
                        tick,
                        command,
                        you,
                        others,
                        motions,
                        presses,
                        usable,
                        carried,
                        doings,
                        gun: r.gun()?,
                        item: r.item()?,
                    },
                }
            }
            SOUNDS => {
                let session = r.u64()?;
                let count = r.count(MAX_SOUNDS)?;
                let mut sounds = Vec::with_capacity(count);
                for _ in 0..count {
                    let (tick, number, command) = (r.u32()?, r.u8()?, r.u32()?);
                    let (name, place) = (r.text(Sound::MAX_NAME)?, r.vec3()?);
                    let sound = Sound::new(name, place, r.f32()?);
                    sounds.push(Played {
                        tick,
                        number,
                        command: Some(command).filter(|command| *command != 0),
                        sound: sound.map_err(|_| Invalid::Malformed)?,
                    });
                }
                Self::Sounds { session, sounds }
            }
            EFFECTS => {
                let session = r.u64()?;
                let count = r.count(MAX_EFFECTS)?;
                let mut effects = Vec::with_capacity(count);
                for _ in 0..count {
                    effects.push(Shown {
                        tick: r.u32()?,
                        number: r.u8()?,
                        effect: r.effect()?,
                    });
                }
                Self::Effects { session, effects }
            }
            TEXTS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let count = r.count(ScreenPlace::ALL.len())?;
                let mut texts: Vec<(ScreenPlace, ScreenText)> = Vec::with_capacity(count);
                for _ in 0..count {
                    let place = ScreenPlace::ALL.get(usize::from(r.u8()?));
                    let place = *place.ok_or(Invalid::Malformed)?;
                    if texts.last().is_some_and(|(last, _)| *last >= place) {
                        return Err(Invalid::Malformed);
                    }
                    let text = r.text(ScreenText::MAX_BYTES)?;
                    // A server has already removed what is not plain text.
                    let plain = ScreenText::new(text).ok();
                    let plain = plain.filter(|plain| plain.as_str() == text);
                    texts.push((place, plain.ok_or(Invalid::Malformed)?));
                }
                Self::Texts {
                    session,
                    tick,
                    texts,
                }
            }
            ITEMS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let weapon = match (r.text(weapons::MAX_NAME)?, r.u8()?) {
                    ("", 0) => None,
                    (name, arming) if is_name(name, weapons::MAX_NAME) => {
                        Some((name.into(), arming))
                    }
                    _ => return Err(Invalid::Malformed),
                };
                let taking = r.u8()?;
                let count = r.count(MAX_PLAYERS)?;
                let mut items = Vec::with_capacity(count);
                for _ in 0..count {
                    let (id, item) = (r.u8()?, Item::new(r.text(Item::MAX_NAME)?));
                    items.push((id, item.map_err(|_| Invalid::Malformed)?));
                }
                Self::Items {
                    session,
                    tick,
                    items,
                    weapon,
                    taking,
                }
            }
            MUSIC => Self::Music {
                session: r.u64()?,
                tick: r.u32()?,
                track: match r.text(Track::MAX_NAME)? {
                    "" => None,
                    name => Some(Track::new(name).map_err(|_| Invalid::Malformed)?),
                },
            },
            FLIGHTS => {
                let session = r.u64()?;
                let count = r.count(MAX_FLIGHTS)?;
                let flights = (0..count).map(|_| r.flight()).collect::<Result<_, _>>()?;
                Self::Flights { session, flights }
            }
            BURSTS => {
                let session = r.u64()?;
                let count = r.count(MAX_BURSTS)?;
                let bursts = (0..count).map(|_| r.burst()).collect::<Result<_, _>>()?;
                Self::Bursts { session, bursts }
            }
            SERVER_BYE => Self::Bye {
                session: r.u64()?,
                reason: match r.u8()? {
                    0 => Farewell::Stopped,
                    1 => Farewell::Silent,
                    _ => return Err(Invalid::Malformed),
                },
            },
            _ => return Err(Invalid::Malformed),
        };
        r.end(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn given(command: Command) -> Given {
        let view = Moment::new(3.0 + f64::from(command.side) / 60.0);
        Given {
            command,
            view,
            actions: command.side as u16 % 3 * 0x7fff,
        }
    }

    fn command(n: u8) -> Command {
        Command {
            forward: -127,
            side: n as i8,
            yaw: 1.5,
            pitch: -0.25,
            jump: n.is_multiple_of(2),
            duck: n.is_multiple_of(3),
            use_key: n.is_multiple_of(5),
            fire: n.is_multiple_of(7),
            reload: n.is_multiple_of(4),
        }
    }

    fn to_server() -> Vec<ToServer> {
        vec![
            ToServer::Hello { nonce: 7 },
            ToServer::Join { nonce: 7, token: 9 },
            ToServer::Input {
                session: u64::MAX,
                last: 100,
                commands: (0..MAX_COMMANDS as u8).map(|n| given(command(n))).collect(),
            },
            ToServer::Bye { session: 3 },
        ]
    }

    fn to_client() -> Vec<ToClient> {
        let other = |id| Other {
            id,
            position: Vec3::new(1.0, -2.0, 3.0),
            yaw: Angle::new(0.5),
            pitch: Angle::new(0.1),
            ducked: id % 2 == 0,
            jumps: id % 4,
            riding: Some(u16::from(id)),
            stride: Stride::from_bytes([id % 7, id, 1, 2]).unwrap(),
        };
        let motion = |id: u16| {
            let still = Motion::still(Vec3::new(0.0, -1.5, f32::from(id)));
            match id {
                0 => still,
                _ => still.towards(100, Vec3::Z * 3.0, 0.1),
            }
        };
        let you = PlayerState {
            on_ground: true,
            jump_held: true,
            off_ladder: true,
            ..PlayerState::at(Vec3::new(4.0, 5.0, 6.0))
        };
        vec![
            ToClient::Challenge { nonce: 1, token: 2 },
            ToClient::Refused {
                nonce: 1,
                reason: Refusal::Version,
            },
            ToClient::Welcome {
                nonce: 1,
                session: 2,
                map: "é".repeat(MAX_NAME / 2),
                checksum: 3,
                yaw: 0.5,
                pitch: -0.25,
                actions: vec!["a".repeat(MAX_ACTION_NAME); MAX_ACTIONS],
            },
            ToClient::Snapshot {
                session: 1,
                snapshot: Snapshot {
                    tick: 5,
                    command: 6,
                    you,
                    others: (1..MAX_PLAYERS as u8).map(other).collect(),
                    motions: (0..MAX_MOTIONS as u16).map(|id| (id, motion(id))).collect(),
                    presses: (0..MAX_PRESSES as u16).map(|id| (id, 200)).collect(),
                    usable: Some(3),
                    carried: (0..MAX_CARRIED as u16).map(|id| (id, YOU)).collect(),
                    doings: (0..MAX_DOINGS as u8)
                        .map(|id| Doing {
                            player: id,
                            act: Act {
                                action: id,
                                number: 200,
                            },
                            ago: 255,
                        })
                        .collect(),
                    gun: Some(OwnGun {
                        gun: Gun {
                            magazine: 1000,
                            spare: 9999,
                            ready: 7,
                            reloaded: Some(u32::MAX),
                            released: true,
                        },
                        tick: 5,
                        player: 31,
                        arming: 255,
                        threw: true,
                    }),
                    item: Some(own_item()),
                },
            },
            ToClient::Sounds {
                session: 1,
                sounds: (0..MAX_SOUNDS as u8).map(played).collect(),
            },
            effects(vec![
                Effect::message(&"é".repeat(Effect::MAX_TEXT / 2), 60.0)
                    .unwrap();
                MAX_EFFECTS
            ]),
            effects(vec![
                Effect::flash([255, 0, 7], 0.5).unwrap(),
                Effect::shake(Vec3::new(1.0, -2.0, 3.0), 2.5, 1.5, 40.0).unwrap(),
            ]),
            texts(&"é".repeat(ScreenText::MAX_BYTES / 2)),
            ToClient::Texts {
                session: 1,
                tick: 9,
                texts: Vec::new(),
            },
            ToClient::Items {
                session: 1,
                tick: 7,
                items: (0..MAX_PLAYERS as u8)
                    .map(|id| (id, Item::new(&"i".repeat(Item::MAX_NAME)).unwrap()))
                    .collect(),
                weapon: Some(("w".repeat(weapons::MAX_NAME), 255)),
                taking: 255,
            },
            ToClient::Items {
                session: 1,
                tick: 7,
                items: Vec::new(),
                weapon: None,
                taking: 0,
            },
            ToClient::Music {
                session: 1,
                tick: 7,
                track: Some(Track::new(&"m".repeat(Track::MAX_NAME)).unwrap()),
            },
            ToClient::Music {
                session: 1,
                tick: 8,
                track: None,
            },
            flights((0..MAX_FLIGHTS as u32).map(|_| flight()).collect()),
            flights(vec![Flight::End { tick: 7, part: 8 }]),
            bursts(MAX_BURSTS as u8),
            bye(Farewell::Stopped),
            bye(Farewell::Silent),
        ]
    }

    fn own_item() -> OwnItem {
        OwnItem {
            state: ItemState {
                start: 7,
                tick: u32::MAX,
                values: [f32::MIN, 0.0, 0.1, f32::MAX, 5.0, 6.0, 7.0, 8.0],
                tilt: Turn {
                    up: -90.0,
                    left: 90.0,
                },
                held: 0x8001,
                blocked: 0x0102,
            },
            taking: 255,
        }
    }

    fn write_item(item: Option<OwnItem>) -> Vec<u8> {
        Writer(Vec::new()).item(item).0
    }

    #[test]
    fn an_item_takes_no_more_room_than_it_needs() {
        let size = |change: fn(&mut ItemState)| {
            let mut state = ItemState::default();
            change(&mut state);
            let item = Some(OwnItem { state, taking: 3 });
            let bytes = write_item(item);
            let mut reader = Reader(&bytes);
            assert_eq!(reader.item(), Ok(item));
            reader.end(()).unwrap();
            bytes.len()
        };
        assert_eq!(write_item(None), [0]);
        let least = size(|_| {});
        assert_eq!(least, 10);
        assert_eq!(size(|s| s.values[1] = 2.0), least + 8);
        assert_eq!(size(|s| s.values[7] = 2.0), least + 32);
        assert_eq!(size(|s| s.tilt.left = 2.0), least + 8);
        assert_eq!(size(|s| s.held = 1), least + 2);
        assert_eq!(size(|s| s.blocked = 1), least + 2);
    }

    #[test]
    fn items_that_no_server_can_have_are_refused() {
        let good = write_item(Some(own_item()));
        let read = |bytes: &[u8]| Reader(bytes).item();
        assert!(read(&good).is_ok());
        // After the flags, the number and two ticks come 8 values and the tilt.
        for (at, bad) in [
            (10, f32::NAN),
            (38, f32::INFINITY),
            (42, f32::NAN),
            (46, 91.0),
        ] {
            let mut bytes = good.clone();
            bytes[at..at + 4].copy_from_slice(&bad.to_le_bytes());
            assert!(read(&bytes).is_err(), "{bad} at {at}");
        }
        for flags in [1, ITEM_HELD, ITEM | 9] {
            let bytes = [&[flags], &good[1..], &good[1..]].concat();
            assert!(read(&bytes).is_err(), "{flags}");
        }
    }

    fn bye(reason: Farewell) -> ToClient {
        ToClient::Bye { session: 3, reason }
    }

    #[test]
    fn a_farewell_for_an_unknown_reason_is_refused() {
        let mut packet = bye(Farewell::Silent).encode();
        *packet.last_mut().unwrap() = 2;
        assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
        packet.pop();
        assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
    }

    fn flight() -> Flight {
        Flight::Path {
            path: Path {
                from: Vec3::new(1.0, -2.0, 3.0),
                velocity: Vec3::new(0.1, 0.0, -0.2),
                fall: 0.005,
                start: 1000,
                part: 255,
            },
            model: Item::new(&"m".repeat(Item::MAX_NAME)).unwrap(),
            bounces: true,
        }
    }

    fn bursts(count: u8) -> ToClient {
        let colors = [[255, 0, 7], [1, 2, 3], [0; 3]];
        let burst = Burst::new(Vec3::new(1.0, -2.0, 3.0), 5.0, &colors).unwrap();
        let shown = |number| ShownBurst {
            tick: 7,
            number,
            burst,
        };
        ToClient::Bursts {
            session: 1,
            bursts: (0..count).map(shown).collect(),
        }
    }

    #[test]
    fn bursts_that_no_server_can_show_are_refused() {
        // After the start of a packet, the session, the count, the tick and the number
        // come the place and the size.
        let place = 5 + 8 + 1 + 4 + 1;
        for (at, bad) in [f32::NAN, 0.0, -1.0, 51.0]
            .map(|size| (place + 12, size))
            .into_iter()
            .chain([(place, f32::NAN), (place, 1e9)])
        {
            let mut packet = bursts(1).encode();
            packet[at..at + 4].copy_from_slice(&bad.to_le_bytes());
            assert!(ToClient::decode(&packet).is_err(), "{bad} at {at}");
        }
        assert!(ToClient::decode(&bursts(MAX_BURSTS as u8 + 1).encode()).is_err());
    }

    fn flights(flights: Vec<Flight>) -> ToClient {
        ToClient::Flights {
            session: 1,
            flights: (0..).map(ProjectileId).zip(flights).collect(),
        }
    }

    #[test]
    fn flights_that_no_server_can_tell_are_refused() {
        let decode = |flight| ToClient::decode(&flights(vec![flight]).encode());
        for bad in [f32::NAN, f32::INFINITY, 1e9] {
            let Flight::Path {
                path,
                model,
                bounces,
            } = flight()
            else {
                unreachable!()
            };
            let paths = [
                Path {
                    from: Vec3::X * bad,
                    ..path
                },
                Path {
                    velocity: Vec3::Y * bad,
                    ..path
                },
                Path { fall: bad, ..path },
            ];
            for path in paths {
                let model = model.clone();
                assert!(
                    decode(Flight::Path {
                        path,
                        model,
                        bounces
                    })
                    .is_err()
                );
            }
        }
        let mut packet = flights(vec![flight()]).encode();
        *packet.last_mut().unwrap() = b'/';
        assert!(ToClient::decode(&packet).is_err());
    }

    fn texts(text: &str) -> ToClient {
        let text = |place| (place, ScreenText::new(text).unwrap());
        ToClient::Texts {
            session: 1,
            tick: 9,
            texts: ScreenPlace::ALL.map(text).to_vec(),
        }
    }

    fn effects(effects: Vec<Effect>) -> ToClient {
        let shown = effects.into_iter().zip(0..).map(|(effect, number)| Shown {
            tick: 5,
            number,
            effect,
        });
        ToClient::Effects {
            session: 1,
            effects: shown.collect(),
        }
    }

    fn played(number: u8) -> Played {
        let name = "a".repeat(Sound::MAX_NAME);
        let sound = Sound::new(&name, Vec3::new(1.0, -2.0, 3.0), 22.0);
        Played {
            tick: 5,
            number,
            command: (number > 0).then_some(u32::MAX),
            sound: sound.unwrap(),
        }
    }

    #[test]
    fn angles_keep_their_direction() {
        for radians in [0.0, 1.5, -1.5, 3.1, 100.0, -1e5, PI] {
            let off = Angle::new(radians).radians() - radians;
            let off = off - (off / (2.0 * PI)).round() * 2.0 * PI;
            // Large numbers are not exact themselves.
            assert!(off.abs() < 1e-4 + radians.abs() * 1e-6, "{radians}: {off}");
        }
    }

    #[test]
    fn sounds_that_no_server_can_play_are_refused() {
        let good = ToClient::Sounds {
            session: 1,
            sounds: vec![played(0)],
        }
        .encode();
        // After the start of a packet, the session, the count, the tick, the
        // number, the command and the length of the name.
        let name = 5 + 8 + 1 + 4 + 1 + 4 + 1;
        let range = good.len() - 4;
        let with = |at: usize, bytes: &[u8]| {
            let mut packet = good.clone();
            packet[at..at + bytes.len()].copy_from_slice(bytes);
            ToClient::decode(&packet)
        };
        assert!(with(name, b"b-2_c").is_ok());
        for bad in [&b"../"[..], b"/", b"A", b"-", b"\xff"] {
            assert_eq!(with(name, bad), Err(Invalid::Malformed), "{bad:?}");
        }
        for bad in [0.0f32, -1.0, f32::NAN, 1001.0] {
            let packet = with(range, &bad.to_le_bytes());
            assert_eq!(packet, Err(Invalid::Malformed), "{bad}");
        }
        assert_eq!(with(5 + 8, &[255]), Err(Invalid::Malformed));
    }

    #[test]
    fn effects_that_no_server_can_show_are_refused() {
        // After the start of a packet, the session, the count, the tick and the
        // number come the seconds and the kind.
        let seconds = 5 + 8 + 1 + 4 + 1;
        let kind = seconds + 4;
        let check = |effect: Effect, at: usize, bytes: &[u8], is_good: bool| {
            let mut packet = effects(vec![effect]).encode();
            packet[at..at + bytes.len()].copy_from_slice(bytes);
            let result = ToClient::decode(&packet);
            assert_eq!(result.is_ok(), is_good, "{bytes:?} at {at}: {result:?}");
        };
        let flash = || Effect::flash([1, 2, 3], 1.0).unwrap();
        let shake = || Effect::shake(Vec3::X, 1.0, 1.0, 1.0).unwrap();
        let message = || Effect::message("abc", 1.0).unwrap();
        check(flash(), seconds, &2f32.to_le_bytes(), true);
        for bad in [0.0f32, -1.0, f32::NAN, 61.0] {
            check(flash(), seconds, &bad.to_le_bytes(), false);
            for at in [kind + 1 + 12, kind + 1 + 16] {
                check(shake(), at, &(bad * 100.0).to_le_bytes(), false);
            }
        }
        check(flash(), kind, &[3], false);
        check(message(), kind + 2, b"x\"y", true);
        for bad in [&b"\n"[..], b"\0", b"\x1b", b"\xff", b"   "] {
            check(message(), kind + 2, bad, false);
        }
        check(flash(), 5 + 8, &[255], false);
    }

    #[test]
    fn texts_that_no_server_can_write_are_refused() {
        // After the start of a packet, the session and the tick.
        let count = 5 + 8 + 4;
        let check = |at: usize, bytes: &[u8], is_good: bool| {
            let mut packet = texts("a\nb").encode();
            packet[at..at + bytes.len()].copy_from_slice(bytes);
            let result = ToClient::decode(&packet);
            assert_eq!(result.is_ok(), is_good, "{bytes:?} at {at}: {result:?}");
        };
        let place = count + 1;
        let text = place + 2;
        check(text, b"xyz", true);
        for bad in [&b"\0"[..], b"\x1b", b"\t", b"\xff", b"   "] {
            check(text, bad, false);
        }
        check(place, &[6], false);
        // The same place twice, and too many.
        check(place, &[1], false);
        check(count, &[7], false);
    }

    #[test]
    fn packets_survive_the_trip_and_fit() {
        for message in to_server() {
            let packet = message.encode();
            let size = packet.len();
            assert!(size <= MAX_PACKET, "{size} bytes: {message:?}");
            assert_eq!(ToServer::decode(&packet), Ok(message));
        }
        for message in to_client() {
            let packet = message.encode();
            let size = packet.len();
            assert!(size <= MAX_PACKET, "{size} bytes: {message:?}");
            assert_eq!(ToClient::decode(&packet), Ok(message));
        }
    }

    #[test]
    fn a_weapon_never_gets_more_time_than_the_server_has() {
        // A command in every tick, several at once, and a bunch after a while.
        for (last, now, next) in [(9, 10, 10), (10, 10, 10), (0, 7, 1), (0, 9, 2), (0, 99, 92)] {
            assert_eq!(next_gun_tick(last, now), next, "{last} {now}");
            // Also when the numbers start again.
            let [last, now, next] = [last, now, next].map(|tick: u32| tick.wrapping_sub(5));
            assert_eq!(next_gun_tick(last, now), next);
        }
    }

    #[test]
    fn a_moment_is_never_far_from_now() {
        // Before and after the numbers start again.
        for now in [0.7, 127.9, 128.1, 100_000.0] {
            let told = |seconds: f64| now - Moment::new(now + seconds).seconds(now);
            for back in [0.0, 0.1, 0.25, 0.499] {
                assert!((told(-back) - back).abs() < 0.001, "{now} {back}");
            }
            for (made_up, back) in [(-0.6, 0.5), (-50.0, 0.5), (0.01, 0.0), (50.0, 0.0)] {
                assert!((told(made_up) - back).abs() < 1e-9, "{now} {made_up}");
            }
        }
    }

    #[test]
    fn a_command_from_long_before_the_last_stays_old() {
        let views = [-9.0, 0.02, 0.0].map(|away| Moment::new(128.0 + away));
        let packet = ToServer::Input {
            session: 1,
            last: 3,
            commands: views
                .map(|view| Given {
                    command: command(0),
                    view,
                    actions: 0,
                })
                .into(),
        };
        let Ok(ToServer::Input { commands, .. }) = ToServer::decode(&packet.encode()) else {
            panic!("a good packet");
        };
        let back: Vec<f64> = commands
            .iter()
            .map(|given| 128.0 - given.view.seconds(128.0))
            .collect();
        assert_eq!(back, [255.0 / 512.0, 0.0, 0.0]);
    }

    #[test]
    fn own_actions_only_take_room_while_someone_holds_them() {
        let packet = |actions| {
            let given = Given {
                actions,
                ..given(command(0))
            };
            let input = ToServer::Input {
                session: 1,
                last: 1,
                commands: vec![given],
            };
            input.encode().len()
        };
        assert_eq!(packet(1), packet(0) + 2);
    }

    #[test]
    fn answers_to_strangers_are_never_larger_than_the_question() {
        for message in &to_client()[..2] {
            assert!(message.encode().len() <= HELLO_SIZE);
        }
    }

    #[test]
    fn another_version_is_recognised() {
        let mut packet = ToServer::Hello { nonce: 7 }.encode();
        packet[2] += 1;
        let other = Err(Invalid::OtherVersion { nonce: 7 });
        assert_eq!(ToServer::decode(&packet), other);
        let mut packet = to_client()[1].encode();
        packet[2] += 1;
        assert_eq!(ToClient::decode(&packet).as_ref(), Ok(&to_client()[1]));
    }

    #[test]
    fn numbers_that_are_not_numbers_are_refused() {
        for bad in [f32::NAN, f32::INFINITY, 1e30] {
            let packet = ToServer::Input {
                session: 1,
                last: 1,
                commands: vec![given(Command {
                    yaw: bad,
                    ..command(0)
                })],
            };
            let result = ToServer::decode(&packet.encode());
            assert_eq!(result, Err(Invalid::Malformed));
        }
    }

    #[test]
    fn commands_that_no_client_can_give_are_refused() {
        let decode = |command| {
            let packet = ToServer::Input {
                session: 1,
                last: 1,
                commands: vec![given(command)],
            };
            ToServer::decode(&packet.encode())
        };
        let good = command(0);
        for pitch in [FRAC_PI_2, -FRAC_PI_2] {
            assert!(decode(Command { pitch, ..good }).is_ok());
        }
        #[rustfmt::skip]
        let bad = [
            Command { forward: -128, ..good },
            Command { side: -128, ..good },
            Command { pitch: 1.6, ..good },
            Command { pitch: -1.6, ..good },
        ];
        for command in bad {
            assert_eq!(decode(command), Err(Invalid::Malformed), "{command:?}");
        }
    }

    #[test]
    fn damaged_packets_never_panic() {
        let packets: Vec<Vec<u8>> = to_server()
            .iter()
            .map(ToServer::encode)
            .chain(to_client().iter().map(ToClient::encode))
            .collect();
        let mut random = 1u64;
        for packet in &packets {
            for length in 0..packet.len() {
                assert!(ToServer::decode(&packet[..length]).is_err());
                assert!(ToClient::decode(&packet[..length]).is_err());
            }
            for _ in 0..5000 {
                random = random
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let mut damaged = packet.clone();
                let at = (random >> 40) as usize % damaged.len();
                damaged[at] = (random >> 32) as u8;
                let _ = ToServer::decode(&damaged);
                let _ = ToClient::decode(&damaged);
            }
        }
    }
}
