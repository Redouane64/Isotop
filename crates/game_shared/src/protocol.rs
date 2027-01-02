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
//!                         Ongoing, SoundAreas, Lamps, Strengths, Lights, Bodies, Flights,
//!                         Bursts and Steps when there are any
//! Cheat      ------------>
//!            <------------   CheatAnswer
//! ```
//!
//! What players write and who plays comes in `Talk`, `Talked`, `Rows` and `Delays`. Once a
//! second, `Report` and `Delays` say how good the connection is. `Show` asks for `Shapes`,
//! for whoever develops a game.
//!
//! Whoever runs the server can send it commands in `Administer`, with a token as in `Join`
//! but without joining, and gets `Administered` back.
//!
//! After that every packet carries a random session number, which someone who
//! cannot read the traffic cannot guess. Between computers, `net_api::Secure`
//! also encrypts all of these packets.
//!
//! Every packet starts with two fixed bytes, the protocol version and its kind.
//! That start, and the whole of `Hello` and `Refused`, must stay the same in
//! every version, so that different versions can tell each other so.

mod bodies;
mod change;
mod talk;

pub use bodies::{MAX_BODIES, SeenBody, SmallTurn, bodies_that_fit};
pub use change::{Change, Shared};
pub use talk::{Author, MAX_TALK_TEXTS, Row, TalkAsk, TalkLine};

use crate::MAX_REWIND;
use crate::gait::Stride;
use animations::Act;
use debug_shapes::{Form, MAX_LABEL, MAX_VIEW_NAME, MAX_VIEWS, Shape, is_view_name};
use glam::{Quat, Vec3};
use item_scripts::{ItemState, MAX_VALUES, Turn};
use map_api::{MAX_FLOWS, MAX_SWITCHED};
use net_api::MAX_PACKET;
use physics_api::{Behind, Command, Faces, Follow, Line, Motion, PlayerState, Pose, Way};
use std::collections::BTreeSet;
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::fmt;
use world::{
    Burst, Effect, EffectKind, Item, Light, LookLimits, MAX_SOUNDS, Mark, OngoingSound, Path,
    PlayerName, ProjectileId, ScreenPlace, ScreenText, Shine, Sound, SoundArea, Strength, Track,
    World, is_name,
};

/// Raise this whenever packets, movement or game rules change.
pub const VERSION: u16 = 43;
/// In the first byte of a motion.
const TURNED: u8 = 0x80;
/// Instead of the first byte of a motion, for something that follows another mover.
const BEHIND: u8 = 5;
/// The first byte of a motion that tumbles, besides [`TURNED`].
const TUMBLES: u8 = 6;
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
/// Movers in one snapshot. There can be room for fewer.
pub const MAX_MOTIONS: usize = 64;
/// Values of entities in one snapshot. There can be room for fewer.
pub const MAX_SHARED: usize = 64;
/// Values of entities that a server shares at a time, and that a client keeps.
pub const MAX_SHARED_VALUES: usize = 4096;
/// Things in one snapshot that players carry.
pub const MAX_CARRIED: usize = 8;
/// Stands for the player who gets a snapshot. Nobody else has this number.
pub const YOU: u8 = u8::MAX;
/// In a packet, instead of the number of a player.
const NOBODY: u8 = u8::MAX;
/// Pressed buttons in one snapshot, for the same reason.
pub const MAX_PRESSES: usize = 4;
/// Effects in one packet. More messages of the greatest length would not fit.
pub const MAX_EFFECTS: usize = 5;
/// Flights in one packet. A server sends several packets if there are more.
pub const MAX_FLIGHTS: usize = 16;
/// Bursts in one packet. A server sends several packets if there are more.
pub const MAX_BURSTS: usize = 32;
/// Surface marks in one packet. A server sends several packets if there are more.
pub const MAX_MARKS: usize = 16;
/// Steps in one packet. A server sends several packets if there are more.
pub const MAX_STEPS: usize = 20;
/// Lamps in one packet. All of a map, each with the longest pattern, would not fit.
pub const MAX_LAMPS: usize = 32;
/// Lights that move, for one player at once. They all fit in one packet.
pub const MAX_SEEN_LIGHTS: usize = 32;
/// Sounds that go on, and areas with a sound or an echo, for one player at once. All of each
/// kind fit in one packet.
pub const MAX_SEEN_ONGOING: usize = 16;
pub const MAX_SEEN_AREAS: usize = 12;
/// How long a server remembers a [`ToServer::Show`].
pub const SHOW_SECONDS: u64 = 4;
/// Ticks between two rounds of [`ToClient::Shapes`], and the packets of one.
pub const TICKS_PER_SHAPES: u32 = 6;
pub const MAX_SHAPE_PARTS: usize = 6;
/// In one [`ToClient::Piece`].
pub const PIECE_BYTES: usize = 1024;
/// The largest game that a server can offer, as large as a package can be.
pub const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
/// Bytes in the password of a server, for players or for administration.
pub const MAX_PASSWORD: usize = 64;
/// Bytes in the name that a server has for people.
pub const MAX_SERVER_NAME: usize = 64;
/// Bytes in one command for the administration of a server.
pub const MAX_ORDER: usize = 512;
/// Bytes in one part of the answer to it, and how many parts there can be.
pub const MAX_ANSWER_PART: usize = 1024;
pub const MAX_ANSWER_PARTS: usize = 32;
/// Bytes of each text in an [`Offer`].
pub const MAX_OFFER_TEXT: usize = 200;

#[derive(Clone, Debug, PartialEq)]
pub enum ToServer {
    Hello {
        nonce: u64,
    },
    Join {
        nonce: u64,
        token: u64,
        /// Empty if the player knows of none. At most [`MAX_PASSWORD`] bytes.
        password: String,
        /// What the player wants to be called. The server changes it if someone else is
        /// called so, and gives a name to those without one.
        name: Option<PlayerName>,
        /// The session that this player had on the map before, if the server told them to go
        /// on with this one. Nobody else knows it.
        previous: Option<u64>,
    },
    /// Asks for [`ToClient::Offer`], instead of joining.
    AskOffer {
        nonce: u64,
        token: u64,
    },
    /// Asks for pieces of the game that the server offers. No place in the game is needed.
    Fetch {
        nonce: u64,
        token: u64,
        /// [`Offer::id`]. If the server offers something else, it answers with that.
        id: u64,
        first: u32,
        /// The lowest bit stands for the piece `first`, and each one above for the next.
        wanted: u64,
    },
    Input {
        session: u64,
        /// The tick of the last snapshot that arrived, or 0. The server then sends what
        /// has changed since.
        seen: u32,
        /// The number of the last command. The ones before it count down.
        last: u32,
        commands: Vec<Given>,
    },
    /// Asks for something that the rules of the game don't allow. The client repeats it
    /// until the answer arrives, and only then asks for the next one.
    Cheat {
        session: u64,
        /// The first one has the number 1, and each later one a higher number.
        number: u32,
        cheat: Cheat,
    },
    /// Asks for [`ToClient::Shapes`] of these views, at most [`MAX_VIEWS`], instead of those
    /// before. The server forgets them after [`SHOW_SECONDS`], so a client asks again every
    /// second. Only a server that allows cheats sends any.
    Show {
        session: u64,
        views: Vec<String>,
    },
    /// What the player got of [`ToClient::Talked`] and [`ToClient::Rows`], and what they ask
    /// for. The client repeats it until [`ToClient::Talked::asked`] says that it arrived, and
    /// only then asks for the next one.
    Talk {
        session: u64,
        /// The number of the last text that arrived, or 0.
        heard: u32,
        /// The last [`ToClient::Rows::upto`] that the client knows, or 0.
        listed: u32,
        /// The first one has the number 1, and each later one a higher number.
        ask: Option<(u32, TalkAsk)>,
    },
    /// How good the connection is, as only the player's end can know. It comes once a second.
    Report {
        session: u64,
        /// The packets with this session so far, this one included.
        sent: u32,
        /// Of those from the server, in percent. `None` if the player doesn't know yet.
        lost: Option<u8>,
        /// How often the player was corrected in the last `health::SECONDS`.
        corrections: u16,
        /// The farthest of these, in metres, from 0.
        farthest: f32,
    },
    /// A command from whoever runs the server. They repeat it until the whole answer has
    /// arrived. The server runs it once.
    Administer {
        nonce: u64,
        token: u64,
        /// The first one has the number 1, and each later one with this nonce a higher one.
        number: u32,
        /// At most [`MAX_PASSWORD`] bytes.
        password: String,
        /// At most [`MAX_ORDER`] bytes, without control characters.
        order: String,
    },
    Bye {
        session: u64,
    },
}

/// What becomes of [`ToServer::Administer`].
#[derive(Clone, Debug, PartialEq)]
pub enum Administered {
    /// A part of the answer, and how many there are. Some may get lost.
    Part {
        part: u8,
        parts: u8,
        text: String,
    },
    Refused(NoAdministration),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAdministration {
    /// Nobody can administer this server from elsewhere.
    Off,
    WrongPassword,
    /// Too many wrong passwords came from this address. Later, another one counts.
    Wait,
}

impl fmt::Display for NoAdministration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Off => "this server has no password for administration in its settings",
            Self::WrongPassword => "the password is wrong",
            Self::Wait => "there were too many wrong passwords; try again in a minute",
        })
    }
}

/// What a player can ask for, if the server allows it.
#[derive(Clone, Debug, PartialEq)]
pub enum Cheat {
    /// To be here at once, with the feet at this place.
    GoTo(Vec3),
    /// To start every entity with this name, as a script does. It follows
    /// With [`is_cheat_name`]. Entities can have other names than those of files.
    Activate(String),
}

/// Whether an entity with this name can be activated with a [`Cheat`].
pub fn is_cheat_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && !name.contains(char::is_control)
}

/// What became of a [`Cheat`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheatAnswer {
    Done,
    NotAllowed,
    /// Nobody can stand at that place.
    NoRoom,
    /// Nothing with that name can be started.
    NoEntity,
}

impl fmt::Display for CheatAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Done => "done",
            Self::NotAllowed => "this server doesn't allow cheats",
            Self::NoRoom => "nobody can stand there",
            Self::NoEntity => "nothing with this name can be activated",
        })
    }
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
        /// What the server is called, for people. Empty if it has no name.
        server: String,
        map: String,
        checksum: u64,
        /// Which way to look at first, and how far up.
        yaw: f32,
        pitch: f32,
        /// Whether the server does what a [`Cheat`] asks for.
        allows_cheats: bool,
        /// The server knows [`ToServer::Join::previous`], so the numbers of [`Self::Talked`] and
        /// [`ToServer::Talk::ask`] go on from there. Otherwise, they start anew.
        goes_on: bool,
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
    /// How some of the lamps shine now, at most [`MAX_LAMPS`]. Lamps are known by their
    /// positions in `Map::switched`. For each, the one with the latest tick counts. Those
    /// that nobody was told about shine as the map says.
    Lamps {
        session: u64,
        tick: u32,
        /// The number of the first one. The others follow it.
        first: u8,
        shines: Vec<Shine>,
    },
    /// How strong the forces and currents are that something switches, by position in
    /// `Map::flows`. The one with the latest tick counts. While nobody was told about them,
    /// they are as the map says.
    Strengths {
        session: u64,
        tick: u32,
        strengths: Vec<Strength>,
    },
    /// All lights that move and that this player should see, at most [`MAX_SEEN_LIGHTS`].
    /// The one with the latest tick counts.
    Lights {
        session: u64,
        tick: u32,
        lights: Vec<SeenLight>,
    },
    /// The sounds that go on which this player is most likely to hear, at most
    /// [`MAX_SEEN_ONGOING`]. The one with the latest tick counts.
    Ongoing {
        session: u64,
        tick: u32,
        sounds: Vec<SeenOngoing>,
    },
    /// The same for areas with a sound or an echo, at most [`MAX_SEEN_AREAS`]. Each has a number
    /// as in `world::Sounding`, and here at most once.
    SoundAreas {
        session: u64,
        tick: u32,
        areas: Vec<(u32, SoundArea)>,
    },
    /// The ragdolls that this player should see now. Each packet says for itself which ones
    /// those are, but they may be spread over several packets, and those that did not change
    /// may be missing. For each number, the one with the latest tick counts.
    Bodies {
        session: u64,
        tick: u32,
        /// A bit for each [`SeenBody::number`]. What is not in it is gone.
        all: u64,
        /// As many as [`bodies_that_fit`]. Each is in `all`, and here at most once.
        bodies: Vec<SeenBody>,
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
    /// Flat marks placed on surfaces, each in several packets too. At most [`MAX_MARKS`].
    Marks {
        session: u64,
        marks: Vec<ShownMark>,
    },
    /// The sounds in the animations of players whom this one can hear, but doesn't see or may
    /// not have seen yet, each in several packets too. At most [`MAX_STEPS`].
    Steps {
        session: u64,
        steps: Vec<Step>,
    },
    /// What became of the cheat with this number.
    CheatAnswer {
        session: u64,
        number: u32,
        answer: CheatAnswer,
    },
    /// What others or the game say to this player, which comes again until the player has
    /// heard it.
    Talked {
        session: u64,
        /// The number of the last [`TalkAsk`] that the server took, or 0.
        asked: u32,
        /// The number of the first text. Each later one has the next number. Some before it
        /// may be lost for good, if there were too many.
        first: u32,
        /// At most [`MAX_TALK_TEXTS`].
        lines: Vec<TalkLine>,
    },
    /// What changed about those who play, which comes again until the player knows it.
    Rows {
        session: u64,
        /// It only helps a client that knows everything up to this change.
        after: u32,
        /// The client then knows everything up to this one.
        upto: u32,
        /// By `Other::id`. `None` if nobody has this place any more.
        rows: Vec<(u8, Option<Row>)>,
    },
    /// How long packets take to each player and back, in milliseconds, by `Other::id`. The
    /// one with the latest tick counts. It comes once a second, and also says how good the
    /// connection is.
    Delays {
        session: u64,
        tick: u32,
        delays: Vec<(u8, u16)>,
        /// The packets with this session so far, this one included.
        sent: u32,
        /// Of those from this player, in percent. `None` if the server doesn't know yet.
        lost: Option<u8>,
    },
    /// Which game the server offers for download, if any.
    Offer {
        nonce: u64,
        offer: Option<Offer>,
    },
    Piece {
        nonce: u64,
        /// [`Offer::id`]
        id: u64,
        index: u32,
        /// [`PIECE_BYTES`] of them, or fewer in the last piece.
        bytes: Vec<u8>,
    },
    Administered {
        nonce: u64,
        number: u32,
        answer: Administered,
    },
    /// The shapes of the views in [`ToServer::Show`]. Those with the same tick belong
    /// together, and replace all with an earlier one. See [`shape_parts`].
    Shapes {
        session: u64,
        tick: u32,
        /// From 0, and how many there are: at most [`MAX_SHAPE_PARTS`].
        part: u8,
        parts: u8,
        shapes: Vec<Shape>,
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
    /// The server has a password, and the player sent none.
    Password,
    WrongPassword,
    /// Too many wrong passwords came from this address. Later, another one counts.
    Wait,
    Banned,
}

/// A game that players can download from the server, as one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    pub sha256: [u8; 32],
    /// In bytes, at most [`MAX_DOWNLOAD`].
    pub size: u64,
    /// What follows is only for people to read before they agree. Each has at most
    /// [`MAX_OFFER_TEXT`] bytes.
    pub name: String,
    pub version: String,
    pub author: String,
    pub license: String,
}

impl Offer {
    /// Tells two offers apart. It protects from mistakes, and `sha256` from attacks.
    pub fn id(&self) -> u64 {
        let [a, b, c, d, e, f, g, h, ..] = self.sha256;
        u64::from_le_bytes([a, b, c, d, e, f, g, h])
    }

    pub fn pieces(&self) -> u32 {
        self.size.div_ceil(PIECE_BYTES as u64) as u32
    }
}

/// Why the server ends the game of a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Farewell {
    /// The server stops, for everyone.
    Stopped,
    /// Nothing was heard from this player for too long.
    Silent,
    Kicked,
    Banned,
    /// The server goes on with another map. The player can join again at once.
    NextMap,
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

    /// For [`from_bits`](Self::from_bits), such as in a file.
    pub fn to_bits(self) -> u16 {
        self.0
    }

    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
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
    /// The snapshot that the changes in `others` begin with, which this player said they
    /// got. `None` if they begin with nothing.
    pub base: Option<u32>,
    /// The last command that `you` includes.
    pub command: u32,
    pub you: PlayerState,
    /// As in [`Other::jumps`], for this player.
    pub jumps: u8,
    /// How far this player was turned in all when they were put somewhere, in radians, from
    /// 0 to a whole turn. Commands leave it out of their yaw and the server adds it, so that
    /// those turn too that were given before the player could know.
    pub turned: f32,
    /// Whether this player is a ragdoll. Their commands then don't move them.
    pub fallen: bool,
    /// Nobody else is in the game, seen or not.
    pub is_alone: bool,
    /// The players that this one could see, by their ids. Whoever is missing can't be
    /// seen, or left.
    pub others: Vec<Change>,
    /// How some of the map's movers move, each until a newer one arrives. They are
    /// repeated until the player got them. Movers that never left their place are not
    /// sent. `Motion::broke` tells what broke.
    pub motions: Vec<(u16, Course)>,
    /// Properties of entities that their types share, and which of them are gone, repeated
    /// in the same way.
    pub shared: Vec<Shared>,
    /// The movers that were pressed as buttons lately, and how many ticks before
    /// `tick`. Each comes in several snapshots, because packets get lost.
    pub presses: Vec<(u16, u8)>,
    /// The mover that the use key would reach now, or that this player holds.
    pub usable: Option<u16>,
    /// The movers that players carry, and the `Other::id` of each player, or `YOU`.
    /// They are not in the way of anyone.
    pub carried: Vec<(u16, u8)>,
    /// What this player did last, such as waving, and how many snapshots ago it began, or
    /// the most that fits.
    pub doing: Option<(Act, u8)>,
    /// What this player holds, after `command`, if it has a script.
    pub item: Option<OwnItem>,
    /// Whether the player controls something, and then stands still.
    pub control: Option<Controlling>,
    /// How far up this player looks when the server chose that last, and a number that
    /// changes whenever it does.
    pub tilt: Option<(u8, Angle)>,
}

/// [`Snapshot::tilt`].
type Tilt = Option<(u8, Angle)>;

/// How a player sees who controls something other than themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Controlling {
    /// Where the view is instead of at their camera: a place that goes along with a mover,
    /// as if that were where the map puts it, or that stays.
    pub camera: Option<(Option<u16>, Vec3)>,
    /// How far they can turn the look. Packets have them as exact as an [`Angle`].
    pub limits: Option<LookLimits>,
}

/// How a mover moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Course {
    Own(Motion),
    /// As the mover `leader` on its path, but behind it. Whatever the leader does later,
    /// this one does too, without being told. It stays while its leader has no course of its
    /// own along a path.
    Behind {
        leader: u16,
        behind: Behind,
    },
}

impl Course {
    /// The bytes that a mover with it takes in a snapshot.
    pub fn size(self) -> usize {
        match self {
            Self::Own(motion) => motion_size(motion),
            Self::Behind { .. } => 28,
        }
    }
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

/// What a player does on top of moving. By default, they never did anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Doing {
    pub act: Act,
    /// The tick at which it began.
    pub begun: u32,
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
    /// What the player did last.
    pub doing: Doing,
}

impl Other {
    /// What changes begin with for a player who was not seen before.
    pub fn unknown(id: u8) -> Self {
        Self {
            id,
            position: Vec3::ZERO,
            yaw: Angle::default(),
            pitch: Angle::default(),
            ducked: false,
            jumps: 0,
            riding: None,
            stride: Stride::default(),
            doing: Doing::default(),
        }
    }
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

/// A surface mark, with the tick at which it was placed. No other one has the same tick and number.
#[derive(Clone, Debug, PartialEq)]
pub struct ShownMark {
    pub tick: u32,
    pub number: u8,
    pub mark: Mark,
}

/// A light that can move. Packets round its numbers a little.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenLight {
    pub light: Light,
    pub holder: Holder,
    /// As in `world::Shining`. A flash can stay in the list after its end.
    pub since: u32,
    pub fades: Option<f32>,
}

/// A sound that goes on.
#[derive(Clone, Debug, PartialEq)]
pub struct SeenOngoing {
    /// As in `world::Sounding`. No other one in a packet has the same.
    pub number: u32,
    pub sound: OngoingSound,
    pub holder: Holder,
}

/// What a light or a sound moves with, as clients know it. For a sound, there is no offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Holder {
    /// Nothing. A packet adds the light's offset to this place, and then has none.
    Place(Vec3),
    /// By `Other::id`, or `YOU`. The offset is from the eyes, as they look.
    Player(u8),
    /// By its position in `Map::movers`, with a point of it where the map puts it. A packet
    /// adds the offset to that too. The point and the direction of the light turn with the
    /// mover.
    Mover(u16, Vec3),
    Flight(ProjectileId),
}

/// A footstep, or another sound in the animation of a player. No other one has the same
/// tick and number.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub tick: u32,
    pub number: u8,
    /// The `Other::id` of the player, if they are in the snapshot of this tick. A client that
    /// got that one and another with them before knows this step already. `None` for someone
    /// who is out of sight, because nobody may know who it is.
    pub by: Option<u8>,
    /// Where the player was then.
    pub place: Vec3,
    /// As that of a [`Sound`].
    pub name: String,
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

fn motion_size(motion: Motion) -> usize {
    let (size, pose) = match motion.way() {
        Way::Still(pose) => (15, pose),
        Way::Line(line) => (35, line.from),
        Way::Turn(turn) => (43, turn.base),
        Way::Follow(_) => return 52,
        Way::Broken { pose, .. } => (19, pose),
        Way::Tumble(tumble) => (51, tumble.from),
    };
    size + if is_turned(pose) { 28 } else { 0 }
}

/// Whether a pose is more than a distance.
fn is_turned(pose: Pose) -> bool {
    pose != Pose::from(pose.place())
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
    fn f64(mut self, v: f64) -> Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn percent(self, v: Option<u8>) -> Self {
        self.u8(v.unwrap_or(UNKNOWN))
    }
    fn angle(self, v: Angle) -> Self {
        self.u16(v.0 as u16)
    }
    fn control(self, control: Option<Controlling>, tilt: Tilt) -> Self {
        let Controlling { camera, limits } = control.unwrap_or_default();
        let mover = camera.and_then(|(mover, _)| mover);
        let w = self.u8(u8::from(control.is_some())
            | u8::from(camera.is_some()) << 1
            | u8::from(mover.is_some()) << 2
            | u8::from(limits.is_some()) << 3
            | u8::from(tilt.is_some()) << 4);
        let w = camera
            .map(|(_, place)| place)
            .into_iter()
            .fold(w, Self::vec3);
        let w = mover.into_iter().fold(w, Self::u16);
        let w = limits.into_iter().fold(w, |w, limits| {
            let LookLimits {
                yaw,
                pitch,
                aside,
                upward,
            } = limits;
            let angles = [yaw, pitch, aside, upward].map(Angle::new);
            angles.into_iter().fold(w, Self::angle)
        });
        let add = |w: Self, (number, pitch)| w.u8(number).angle(pitch);
        tilt.into_iter().fold(w, add)
    }
    fn vec3(self, v: Vec3) -> Self {
        self.f32(v.x).f32(v.y).f32(v.z)
    }
    fn long_text(self, text: &str) -> Self {
        let mut w = self.u16(text.len() as u16);
        w.0.extend(text.as_bytes());
        w
    }
    /// At most 255 bytes.
    fn text(mut self, text: &str) -> Self {
        self.0.push(text.len() as u8);
        self.0.extend(text.as_bytes());
        self
    }
    fn shape(self, shape: &Shape) -> Self {
        let kind = match &shape.form {
            Form::Line { .. } => 0,
            Form::Box { .. } => 1,
            Form::Sphere { .. } => 2,
            Form::Label { .. } => 3,
        };
        let front = if shape.in_front { SHAPE_IN_FRONT } else { 0 };
        let [r, g, b] = shape.color;
        let w = self.u8(kind | front).u8(r).u8(g).u8(b);
        match &shape.form {
            Form::Line { from, to } => w.vec3(*from).vec3(*to),
            Form::Box {
                center,
                half,
                rotation,
            } => rotation
                .to_array()
                .into_iter()
                .fold(w.vec3(*center).vec3(*half), Self::f32),
            Form::Sphere { center, radius } => w.vec3(*center).f32(*radius),
            Form::Label { at, text } => w.vec3(*at).text(text),
        }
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
            EffectKind::Cover([r, g, b]) => w.u8(3).u8(*r).u8(*g).u8(*b),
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
    fn course(self, course: Course) -> Self {
        match course {
            Course::Own(motion) => self.motion(motion),
            Course::Behind { leader, behind } => {
                let w = self.u8(BEHIND).u16(leader).f64(behind.distance);
                let w = w.f64(behind.home).u16(behind.home_path);
                w.f32(behind.axles).u8(behind.faces as u8)
            }
        }
    }
    /// The first byte has the kind of the way, and whether its pose is turned.
    fn motion(self, motion: Motion) -> Self {
        let kind = |w: Self, kind, pose| {
            let is_turned = is_turned(pose);
            let w = w.u8(kind | if is_turned { TURNED } else { 0 });
            let w = w.vec3(pose.place());
            if !is_turned {
                return w;
            }
            let [x, y, z, w_] = pose.turn().to_array();
            w.f32(x).f32(y).f32(z).f32(w_).vec3(pose.pivot())
        };
        match motion.way() {
            Way::Still(pose) => kind(self, 0, pose),
            Way::Line(line) => {
                let w = kind(self, 1, line.from).vec3(line.to);
                w.u32(line.start).u32(line.ticks)
            }
            Way::Turn(turn) => {
                let w = kind(self, 2, turn.base).vec3(turn.axis);
                let w = w.f32(turn.from).f32(turn.to);
                w.u32(turn.start).f32(turn.speed)
            }
            Way::Follow(follow) => {
                let w = self.u8(3).u16(follow.path).f64(follow.home);
                let w = w.u16(follow.home_path);
                let w = w.f64(follow.from).f64(follow.to).u32(follow.start);
                let w = w.f32(follow.enter).f32(follow.speed).f32(follow.gain);
                w.f32(follow.axles).u8(follow.faces as u8)
            }
            Way::Broken { pose, tick } => kind(self, 4, pose).u32(tick),
            Way::Tumble(tumble) => {
                let w = kind(self, TUMBLES, tumble.from).vec3(tumble.to);
                let w = tumble.turn.to_array().into_iter().fold(w, Self::f32);
                w.u32(tumble.start).u32(tumble.ticks)
            }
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
    fn mark(self, shown: &ShownMark) -> Self {
        let mark = &shown.mark;
        let w = self
            .u32(shown.tick)
            .u8(shown.number)
            .text(mark.picture())
            .vec3(mark.place())
            .vec3(mark.normal())
            .f32(mark.size())
            .f32(mark.turn());
        match mark.mover() {
            Some(mover) => w.u8(1).u16(mover as u16),
            None => w.u8(0),
        }
    }
    /// The first byte has the kind of the holder, and which other parts follow. At most 34
    /// bytes.
    fn light(self, seen: &SeenLight) -> Self {
        let light = &seen.light;
        let kind = match seen.holder {
            Holder::Place(_) => 0,
            Holder::Player(_) => 1,
            Holder::Mover(..) => 2,
            Holder::Flight(_) => 3,
        };
        let flags = kind
            | if light.beam().is_some() {
                LIGHT_SPOT
            } else {
                0
            };
        let flags = flags | if seen.fades.is_some() { LIGHT_FADES } else { 0 };
        let [r, g, b] = light.color();
        let w = self.u8(flags).u8(r).u8(g).u8(b).u32(seen.since);
        let w = w.parts(light.brightness(), BRIGHTNESS_PARTS);
        let mut w = w.parts(light.radius(), RADIUS_PARTS);
        if let Some(beam) = light.beam() {
            w = w.parts(beam.angle, ANGLE_PARTS).direction(beam.direction);
        }
        if let Some(seconds) = seen.fades {
            w = w.parts(seconds, FADE_PARTS);
        }
        let offset = light.offset();
        match seen.holder {
            Holder::Place(at) => w.vec3(at + offset),
            Holder::Mover(mover, point) => w.u16(mover).vec3(point + offset),
            Holder::Player(id) => w.u8(id).offset(offset),
            Holder::Flight(id) => w.u32(id.0).offset(offset),
        }
    }
    fn ongoing(self, seen: &SeenOngoing) -> Self {
        let sound = &seen.sound;
        let w = self.u32(seen.number).text(sound.name());
        let w = w.f32(sound.range()).f32(sound.volume()).f32(sound.fade());
        match seen.holder {
            Holder::Place(at) => w.u8(0).vec3(at),
            Holder::Player(id) => w.u8(1).u8(id),
            Holder::Mover(mover, point) => w.u8(2).u16(mover).vec3(point),
            Holder::Flight(id) => w.u8(3).u32(id.0),
        }
    }
    /// An empty text stands for no sound.
    fn sound_area(self, (number, area): &(u32, SoundArea)) -> Self {
        let w = area
            .corners()
            .into_iter()
            .fold(self.u32(*number), Self::vec3);
        let w = w.text(area.sound().unwrap_or_default());
        w.f32(area.volume()).f32(area.echo()).f32(area.fade())
    }
    /// More than 0, in this many parts of 1. It is rounded up, so that it never gets too
    /// small.
    fn parts(self, v: f32, parts: f32) -> Self {
        self.u16((v * parts).ceil() as u16)
    }
    fn offset(self, v: Vec3) -> Self {
        let parts = (v * OFFSET_PARTS).round().to_array();
        parts.into_iter().fold(self, |w, v| w.u16(v as i16 as u16))
    }
    /// As how far to turn left and then up. Straight up and down need no turn.
    fn direction(self, v: Vec3) -> Self {
        let up = Angle::new(v.z.atan2(v.truncate().length()));
        let left = match up.0.abs() {
            STRAIGHT_UP => Angle::default(),
            _ => Angle::new(v.y.atan2(v.x)),
        };
        self.angle(left).angle(up)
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
    fn percent(&mut self) -> Result<Option<u8>, Invalid> {
        match self.u8()? {
            UNKNOWN => Ok(None),
            percent @ 0..=100 => Ok(Some(percent)),
            _ => Err(Invalid::Malformed),
        }
    }
    /// Only for what is checked later. It can be infinite, or no number.
    fn any(&mut self) -> Result<f32, Invalid> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    /// The same.
    fn f64(&mut self) -> Result<f64, Invalid> {
        Ok(f64::from_le_bytes(self.array()?))
    }
    /// The number of a script, which may be larger.
    fn finite(&mut self) -> Result<f32, Invalid> {
        let v = self.any()?;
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
    fn control(&mut self) -> Result<(Option<Controlling>, Tilt), Invalid> {
        let flags = self.flags(31)?;
        // Nothing else comes without the first.
        if flags & 1 == 0 && flags & 14 != 0 || flags & 6 == 4 {
            return Err(Invalid::Malformed);
        }
        let mut camera = None;
        if flags & 2 != 0 {
            let place = self.vec3()?;
            let mover = match flags & 4 {
                0 => None,
                _ => Some(self.u16()?),
            };
            camera = Some((mover, place));
        }
        let mut limits = None;
        if flags & 8 != 0 {
            let read = LookLimits {
                yaw: self.angle()?.radians(),
                pitch: self.angle()?.radians(),
                // Half a turn to the right is also one to the left.
                aside: self.angle()?.radians().abs(),
                upward: self.angle()?.radians().abs(),
            };
            if !read.is_possible() {
                return Err(Invalid::Malformed);
            }
            limits = Some(read);
        }
        let tilt = match flags & 16 {
            0 => None,
            _ => Some((self.u8()?, self.angle()?)),
        };
        // The client sends it back in its commands.
        if tilt.is_some_and(|(_, pitch)| pitch.radians().abs() > FRAC_PI_2) {
            return Err(Invalid::Malformed);
        }
        let control = Controlling { camera, limits };
        Ok(((flags & 1 != 0).then_some(control), tilt))
    }
    fn vec3(&mut self) -> Result<Vec3, Invalid> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    fn shape(&mut self) -> Result<Shape, Invalid> {
        let (kind, color) = (self.u8()?, self.array()?);
        let shape = match kind & !SHAPE_IN_FRONT {
            0 => Shape::line(self.vec3()?, self.vec3()?),
            1 => {
                let (center, half) = (self.vec3()?, self.vec3()?);
                let rotation = [self.f32()?, self.f32()?, self.f32()?, self.f32()?];
                let rotation = Quat::from_array(rotation);
                if !rotation.is_normalized() {
                    return Err(Invalid::Malformed);
                }
                Shape::turned_box(center, half, rotation)
            }
            2 => Shape::sphere(self.vec3()?, self.f32()?),
            3 => Shape::label(self.vec3()?, self.text(MAX_LABEL)?),
            _ => return Err(Invalid::Malformed),
        };
        Ok(Shape {
            in_front: kind & SHAPE_IN_FRONT != 0,
            ..shape.color(color)
        })
    }
    fn effect(&mut self) -> Result<Effect, Invalid> {
        let seconds = self.f32()?;
        let effect = match self.u8()? {
            0 => Effect::flash(self.array()?, seconds),
            3 => Effect::cover(self.array()?, seconds),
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
    fn course(&mut self) -> Result<Course, Invalid> {
        if self.0.first() != Some(&BEHIND) {
            return self.motion().map(Course::Own);
        }
        self.u8()?;
        let leader = self.u16()?;
        let behind = Behind {
            distance: self.f64()?,
            home: self.f64()?,
            home_path: self.u16()?,
            axles: self.f32()?,
            faces: self.faces()?,
        };
        match behind.is_possible() {
            true => Ok(Course::Behind { leader, behind }),
            false => Err(Invalid::Malformed),
        }
    }
    fn faces(&mut self) -> Result<Faces, Invalid> {
        let faces = Faces::ALL.get(usize::from(self.u8()?));
        faces.copied().ok_or(Invalid::Malformed)
    }
    fn motion(&mut self) -> Result<Motion, Invalid> {
        let kind = self.u8()?;
        let has_turn = kind & TURNED != 0;
        let way = match kind & !TURNED {
            0 => Way::Still(self.pose(has_turn)?),
            1 => Way::Line(Line {
                from: self.pose(has_turn)?,
                to: self.vec3()?,
                start: self.u32()?,
                ticks: self.u32()?,
            }),
            2 => Way::Turn(physics_api::Turn {
                base: self.pose(has_turn)?,
                axis: self.vec3()?,
                from: self.finite()?,
                to: self.any()?,
                start: self.u32()?,
                speed: self.f32()?,
            }),
            3 if !has_turn => Way::Follow(Follow {
                path: self.u16()?,
                home: self.f64()?,
                home_path: self.u16()?,
                from: self.f64()?,
                to: self.f64()?,
                start: self.u32()?,
                enter: self.f32()?,
                speed: self.f32()?,
                gain: self.f32()?,
                axles: self.f32()?,
                faces: self.faces()?,
            }),
            4 => Way::Broken {
                pose: self.pose(has_turn)?,
                tick: self.u32()?,
            },
            TUMBLES => Way::Tumble(physics_api::Tumble {
                from: self.pose(has_turn)?,
                to: self.vec3()?,
                turn: Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?),
                start: self.u32()?,
                ticks: self.u32()?,
            }),
            _ => return Err(Invalid::Malformed),
        };
        Motion::checked(way).ok_or(Invalid::Malformed)
    }
    fn pose(&mut self, has_turn: bool) -> Result<Pose, Invalid> {
        let place = self.vec3()?;
        let (turn, pivot) = match has_turn {
            true => (
                Quat::from_xyzw(self.f32()?, self.f32()?, self.f32()?, self.f32()?),
                self.vec3()?,
            ),
            false => (Quat::IDENTITY, Vec3::ZERO),
        };
        Pose::new(place, turn, pivot).ok_or(Invalid::Malformed)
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
    fn mark(&mut self) -> Result<ShownMark, Invalid> {
        let (tick, number) = (self.u32()?, self.u8()?);
        let picture = self.text(Mark::MAX_NAME)?;
        let (place, normal) = (self.vec3()?, self.vec3()?);
        let (size, turn) = (self.f32()?, self.f32()?);
        let mover = match self.u8()? {
            0 => None,
            1 => Some(usize::from(self.u16()?)),
            _ => return Err(Invalid::Malformed),
        };
        let mark =
            Mark::new(picture, place, normal, size, turn, mover).map_err(|_| Invalid::Malformed)?;
        Ok(ShownMark { tick, number, mark })
    }
    fn light(&mut self) -> Result<SeenLight, Invalid> {
        let wrong = |_| Invalid::Malformed;
        let flags = self.flags(LIGHT_HOLDER | LIGHT_SPOT | LIGHT_FADES)?;
        let (color, since) = (self.array()?, self.u32()?);
        let brightness = self.parts(BRIGHTNESS_PARTS)?;
        let radius = self.parts(RADIUS_PARTS)?;
        let mut light = Light::new(color, brightness, radius).map_err(wrong)?;
        if flags & LIGHT_SPOT != 0 {
            let angle = self.parts(ANGLE_PARTS)?;
            light = light.spot(angle, self.direction()?).map_err(wrong)?;
        }
        let fades = match flags & LIGHT_FADES {
            0 => None,
            _ => Some(self.parts(FADE_PARTS)?),
        };
        if fades.is_some_and(|seconds| !(seconds > 0.0 && seconds <= World::MAX_FLASH)) {
            return Err(Invalid::Malformed);
        }
        let holder = match flags & LIGHT_HOLDER {
            0 => Holder::Place(self.vec3()?),
            1 => Holder::Player(self.u8()?),
            2 => Holder::Mover(self.u16()?, self.vec3()?),
            _ => Holder::Flight(ProjectileId(self.u32()?)),
        };
        if let Holder::Player(_) | Holder::Flight(_) = holder {
            light = light.at(self.offset()?).map_err(wrong)?;
        }
        Ok(SeenLight {
            light,
            holder,
            since,
            fades,
        })
    }
    fn ongoing(&mut self) -> Result<SeenOngoing, Invalid> {
        let (number, name) = (self.u32()?, self.text(Sound::MAX_NAME)?);
        let sound = OngoingSound::new(name, self.f32()?, self.f32()?, self.f32()?);
        let sound = sound.map_err(|_| Invalid::Malformed)?;
        let holder = match self.u8()? {
            0 => Holder::Place(self.vec3()?),
            1 => Holder::Player(self.u8()?),
            2 => Holder::Mover(self.u16()?, self.vec3()?),
            3 => Holder::Flight(ProjectileId(self.u32()?)),
            _ => return Err(Invalid::Malformed),
        };
        Ok(SeenOngoing {
            number,
            sound,
            holder,
        })
    }
    fn sound_area(&mut self) -> Result<(u32, SoundArea), Invalid> {
        let number = self.u32()?;
        let corners = [self.vec3()?, self.vec3()?];
        let sound = Some(self.text(Sound::MAX_NAME)?).filter(|name| !name.is_empty());
        let area = SoundArea::new(corners, sound, self.f32()?, self.f32()?, self.f32()?);
        Ok((number, area.map_err(|_| Invalid::Malformed)?))
    }
    fn parts(&mut self, parts: f32) -> Result<f32, Invalid> {
        Ok(f32::from(self.u16()?) / parts)
    }
    fn offset(&mut self) -> Result<Vec3, Invalid> {
        let mut part = || Ok(f32::from(self.u16()? as i16) / OFFSET_PARTS);
        Ok(Vec3::new(part()?, part()?, part()?))
    }
    fn direction(&mut self) -> Result<Vec3, Invalid> {
        let (left, up) = (self.angle()?, self.angle()?);
        match up.0 {
            STRAIGHT_UP if left.0 == 0 => Ok(Vec3::Z),
            STRAIGHT_DOWN if left.0 == 0 => Ok(Vec3::NEG_Z),
            _ if up.0.unsigned_abs() < STRAIGHT_UP as u16 => Ok(Command {
                yaw: left.radians(),
                pitch: up.radians(),
                ..Command::default()
            }
            .direction()),
            _ => Err(Invalid::Malformed),
        }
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
        self.chars(length)
    }
    fn long_text(&mut self, max: usize) -> Result<&'a str, Invalid> {
        let length = usize::from(self.u16()?);
        match length <= max {
            true => self.chars(length),
            false => Err(Invalid::Malformed),
        }
    }
    fn chars(&mut self, length: usize) -> Result<&'a str, Invalid> {
        let (text, rest) = self.0.split_at_checked(length).ok_or(Invalid::Malformed)?;
        self.0 = rest;
        std::str::from_utf8(text).map_err(|_| Invalid::Malformed)
    }
    fn offer(&mut self) -> Result<Offer, Invalid> {
        let (sha256, size) = (self.array()?, self.u64()?);
        if !(1..=MAX_DOWNLOAD).contains(&size) {
            return Err(Invalid::Malformed);
        }
        let mut text = || self.text(MAX_OFFER_TEXT).map(String::from);
        Ok(Offer {
            sha256,
            size,
            name: text()?,
            version: text()?,
            author: text()?,
            license: text()?,
        })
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

/// The bits of the first byte of a light.
const LIGHT_HOLDER: u8 = 3;
const LIGHT_SPOT: u8 = 4;
const LIGHT_FADES: u8 = 8;
/// Into how many parts of 1 the numbers of lights are divided, so that the largest just
/// fit in two bytes. Powers of two survive each trip as they are.
const BRIGHTNESS_PARTS: f32 = 512.0;
const RADIUS_PARTS: f32 = 1024.0;
const ANGLE_PARTS: f32 = 256.0;
const FADE_PARTS: f32 = 4096.0;
const OFFSET_PARTS: f32 = 256.0;
/// A quarter of a turn, in an [`Angle`].
const STRAIGHT_UP: i16 = 1 << 14;
const STRAIGHT_DOWN: i16 = -STRAIGHT_UP;
const _: () = assert!(MAX_VALUES <= ITEM_VALUES as usize);

/// In the first byte of a shape.
const SHAPE_IN_FRONT: u8 = 16;

/// Instead of a percentage.
const UNKNOWN: u8 = u8::MAX;

/// No map has as many.
const NO_MOVER: u16 = u16::MAX;

const HELLO: u8 = 0;
const JOIN: u8 = 1;
const INPUT: u8 = 2;
const CLIENT_BYE: u8 = 3;
const ASK_OFFER: u8 = 4;
const FETCH: u8 = 5;
const CHEAT: u8 = 6;
const ADMINISTER: u8 = 7;
const TALK: u8 = 8;
const REPORT: u8 = 9;
const SHOW: u8 = 10;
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
const STEPS: u8 = 140;
const OFFER: u8 = 141;
const PIECE: u8 = 142;
const CHEAT_ANSWER: u8 = 143;
const ADMINISTERED: u8 = 144;
const TALKED: u8 = 145;
const ROWS: u8 = 146;
const DELAYS: u8 = 147;
const LAMPS: u8 = 148;
const SHAPES: u8 = 149;
const LIGHTS: u8 = 150;
const BODIES: u8 = 151;
const STRENGTHS: u8 = 152;
const ONGOING: u8 = 153;
const SOUND_AREAS: u8 = 154;
const MARKS: u8 = 155;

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
            Self::Join {
                nonce,
                token,
                password,
                name,
                previous,
            } => {
                let w = Writer::new(JOIN).u64(*nonce).u64(*token);
                let name = name.as_ref().map_or("", PlayerName::as_str);
                let w = w.text(password).text(name);
                match previous {
                    None => w.u8(0).0,
                    Some(session) => w.u8(1).u64(*session).0,
                }
            }
            Self::AskOffer { nonce, token } => Writer::new(ASK_OFFER).u64(*nonce).u64(*token).0,
            Self::Fetch {
                nonce,
                token,
                id,
                first,
                wanted,
            } => {
                let w = Writer::new(FETCH).u64(*nonce).u64(*token);
                w.u64(*id).u32(*first).u64(*wanted).0
            }
            Self::Input {
                session,
                seen,
                last,
                commands,
            } => {
                let w = Writer::new(INPUT).u64(*session).u32(*seen).u32(*last);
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
                                | u8::from(given.actions != 0) << 3);
                        match given.actions {
                            0 => w,
                            actions => w.u16(actions),
                        }
                    })
                    .0
            }
            Self::Cheat {
                session,
                number,
                cheat,
            } => {
                let w = Writer::new(CHEAT).u64(*session).u32(*number);
                match cheat {
                    Cheat::GoTo(place) => w.u8(0).vec3(*place).0,
                    Cheat::Activate(name) => w.u8(1).text(name).0,
                }
            }
            Self::Talk {
                session,
                heard,
                listed,
                ask,
            } => {
                let w = Writer::new(TALK).u64(*session).u32(*heard).u32(*listed);
                match ask {
                    None => w.u8(0).0,
                    Some((number, ask)) => w.ask(ask).u32(*number).0,
                }
            }
            Self::Report {
                session,
                sent,
                lost,
                corrections,
                farthest,
            } => {
                let w = Writer::new(REPORT).u64(*session).u32(*sent);
                w.percent(*lost).u16(*corrections).f32(*farthest).0
            }
            Self::Show { session, views } => {
                let w = Writer::new(SHOW).u64(*session).u8(views.len() as u8);
                views.iter().fold(w, |w, name| w.text(name)).0
            }
            Self::Administer {
                nonce,
                token,
                number,
                password,
                order,
            } => {
                let w = Writer::new(ADMINISTER).u64(*nonce).u64(*token);
                w.u32(*number).text(password).long_text(order).0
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
                password: r.text(MAX_PASSWORD)?.into(),
                name: match r.0.first() {
                    Some(0) => r.u8().map(|_| None)?,
                    _ => Some(r.player_name()?),
                },
                previous: match r.flags(1)? {
                    0 => None,
                    _ => Some(r.u64()?),
                },
            },
            ASK_OFFER => Self::AskOffer {
                nonce: r.u64()?,
                token: r.u64()?,
            },
            FETCH => Self::Fetch {
                nonce: r.u64()?,
                token: r.u64()?,
                id: r.u64()?,
                first: r.u32()?,
                wanted: r.u64()?,
            },
            INPUT => {
                let (session, seen, last) = (r.u64()?, r.u32()?, r.u32()?);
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
                    let flags = r.flags(15)?;
                    let command = Command {
                        forward,
                        side,
                        yaw,
                        pitch,
                        jump: flags & 1 != 0,
                        duck: flags & 2 != 0,
                        use_key: flags & 4 != 0,
                    };
                    let actions = match flags & 8 {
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
                    seen,
                    last,
                    commands,
                }
            }
            CHEAT => Self::Cheat {
                session: r.u64()?,
                number: r.u32()?,
                cheat: match r.u8()? {
                    0 => Cheat::GoTo(r.vec3()?),
                    1 => {
                        let name = r.text(MAX_NAME)?;
                        if !is_cheat_name(name) {
                            return Err(Invalid::Malformed);
                        }
                        Cheat::Activate(name.into())
                    }
                    _ => return Err(Invalid::Malformed),
                },
            },
            TALK => Self::Talk {
                session: r.u64()?,
                heard: r.u32()?,
                listed: r.u32()?,
                ask: match r.ask()? {
                    None => None,
                    Some(ask) => Some((r.u32()?, ask)),
                },
            },
            REPORT => Self::Report {
                session: r.u64()?,
                sent: r.u32()?,
                lost: r.percent()?,
                corrections: r.u16()?,
                farthest: match r.f32()? {
                    farthest if farthest >= 0.0 => farthest,
                    _ => return Err(Invalid::Malformed),
                },
            },
            SHOW => {
                let session = r.u64()?;
                let count = r.count(MAX_VIEWS)?;
                let mut views = Vec::with_capacity(count);
                for _ in 0..count {
                    let name = r.text(MAX_VIEW_NAME)?;
                    if !is_view_name(name) {
                        return Err(Invalid::Malformed);
                    }
                    views.push(name.into());
                }
                Self::Show { session, views }
            }
            ADMINISTER => {
                let (nonce, token, number) = (r.u64()?, r.u64()?, r.u32()?);
                let password = r.text(MAX_PASSWORD)?.into();
                let order = r.long_text(MAX_ORDER)?;
                if order.contains(char::is_control) {
                    return Err(Invalid::Malformed);
                }
                Self::Administer {
                    nonce,
                    token,
                    number,
                    password,
                    order: order.into(),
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
                    Refusal::Password => 2,
                    Refusal::WrongPassword => 3,
                    Refusal::Wait => 4,
                    Refusal::Banned => 5,
                };
                Writer::new(REFUSED).u64(*nonce).u8(reason).0
            }
            Self::Welcome {
                nonce,
                session,
                server,
                map,
                checksum,
                yaw,
                pitch,
                allows_cheats,
                goes_on,
                actions,
            } => {
                let w = Writer::new(WELCOME).u64(*nonce).u64(*session);
                let w = w.u64(*checksum).f32(*yaw).f32(*pitch);
                let w = w.text(server).text(map);
                let flags = u8::from(*allows_cheats) | u8::from(*goes_on) << 1;
                let w = w.u8(flags).u8(actions.len() as u8);
                actions.iter().fold(w, |w, name| w.text(name)).0
            }
            Self::Snapshot { session, snapshot } => {
                let you = &snapshot.you;
                let flags = u8::from(you.on_ground)
                    | u8::from(you.ducked) << 1
                    | u8::from(you.jump_held) << 2
                    | u8::from(you.off_ladder) << 3
                    | u8::from(snapshot.is_alone) << 4
                    | (snapshot.jumps & 3) << 5
                    | u8::from(snapshot.turned != 0.0) << 7;
                let w = Writer::new(SNAPSHOT).u64(*session);
                let w = w.u32(snapshot.tick).u32(snapshot.base.unwrap_or(0));
                let w = w.u32(snapshot.command);
                let w = w.vec3(you.position).vec3(you.velocity).u8(flags);
                let w = match snapshot.turned {
                    0.0 => w,
                    turned => w.f32(turned),
                };
                let w = w.changes(&snapshot.others);
                let w = w.u8(snapshot.motions.len() as u8);
                let motions = snapshot.motions.iter();
                let w = motions.fold(w, |w, (mover, course)| w.u16(*mover).course(*course));
                let w = w.u8(snapshot.shared.len() as u8);
                let w = snapshot.shared.iter().fold(w, Writer::shared);
                let w = w.u8(snapshot.presses.len() as u8);
                let presses = snapshot.presses.iter();
                let w = presses.fold(w, |w, (mover, ago)| w.u16(*mover).u8(*ago));
                let w = w.u16(snapshot.usable.unwrap_or(NO_MOVER));
                let w = w.u8(snapshot.carried.len() as u8);
                let carried = snapshot.carried.iter();
                let w = carried.fold(w, |w, (mover, by)| w.u16(*mover).u8(*by));
                let fallen = u8::from(snapshot.fallen) << 1;
                let w = match snapshot.doing {
                    Some((Act { action, number }, ago)) => {
                        w.u8(1 | fallen).u8(action).u8(number).u8(ago)
                    }
                    None => w.u8(fallen),
                };
                w.item(snapshot.item)
                    .control(snapshot.control, snapshot.tilt)
                    .0
            }
            Self::Sounds { session, sounds } => {
                let w = Writer::new(SOUNDS).u64(*session).u8(sounds.len() as u8);
                let add = |w: Writer, played: &Played| {
                    let sound = &played.sound;
                    let w = w.u32(played.tick).u8(played.number);
                    // The first command has the number 1.
                    let w = w.u32(played.command.unwrap_or(0)).text(sound.name());
                    w.vec3(sound.place())
                        .f32(sound.range())
                        .text(sound.material().unwrap_or_default())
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
                taking,
            } => {
                let w = Writer::new(ITEMS).u64(*session).u32(*tick);
                let w = w.u8(*taking).u8(items.len() as u8);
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
            Self::Lamps {
                session,
                tick,
                first,
                shines,
            } => {
                let w = Writer::new(LAMPS).u64(*session).u32(*tick);
                let w = w.u8(*first).u8(shines.len() as u8);
                shines.iter().fold(w, |w, shine| w.text(shine.letters())).0
            }
            Self::Strengths {
                session,
                tick,
                strengths,
            } => {
                let w = Writer::new(STRENGTHS).u64(*session).u32(*tick);
                let w = w.u8(strengths.len() as u8);
                let add = |w: Writer, s: &Strength| {
                    let w = w.f32(s.from()).f32(s.to());
                    w.u32(s.start()).u16(s.ticks())
                };
                strengths.iter().fold(w, add).0
            }
            Self::Lights {
                session,
                tick,
                lights,
            } => {
                let w = Writer::new(LIGHTS).u64(*session).u32(*tick);
                let w = w.u8(lights.len() as u8);
                lights.iter().fold(w, Writer::light).0
            }
            Self::Ongoing {
                session,
                tick,
                sounds,
            } => {
                let w = Writer::new(ONGOING).u64(*session).u32(*tick);
                let w = w.u8(sounds.len() as u8);
                sounds.iter().fold(w, Writer::ongoing).0
            }
            Self::SoundAreas {
                session,
                tick,
                areas,
            } => {
                let w = Writer::new(SOUND_AREAS).u64(*session).u32(*tick);
                let w = w.u8(areas.len() as u8);
                areas.iter().fold(w, Writer::sound_area).0
            }
            Self::Bodies {
                session,
                tick,
                all,
                bodies,
            } => {
                let w = Writer::new(BODIES).u64(*session).u32(*tick);
                w.bodies(*all, bodies).0
            }
            Self::Shapes {
                session,
                tick,
                part,
                parts,
                shapes,
            } => {
                let w = Writer::new(SHAPES).u64(*session).u32(*tick);
                let w = w.u8(*part).u8(*parts).u8(shapes.len() as u8);
                shapes.iter().fold(w, Writer::shape).0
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
            Self::Marks { session, marks } => {
                let w = Writer::new(MARKS).u64(*session).u8(marks.len() as u8);
                marks.iter().fold(w, Writer::mark).0
            }
            Self::Steps { session, steps } => {
                let w = Writer::new(STEPS).u64(*session).u8(steps.len() as u8);
                let add = |w: Writer, step: &Step| {
                    let by = step.by.unwrap_or(NOBODY);
                    let w = w.u32(step.tick).u8(step.number).u8(by);
                    w.vec3(step.place).text(&step.name)
                };
                steps.iter().fold(w, add).0
            }
            Self::CheatAnswer {
                session,
                number,
                answer,
            } => {
                let w = Writer::new(CHEAT_ANSWER).u64(*session).u32(*number);
                w.u8(match answer {
                    CheatAnswer::Done => 0,
                    CheatAnswer::NotAllowed => 1,
                    CheatAnswer::NoRoom => 2,
                    CheatAnswer::NoEntity => 3,
                })
                .0
            }
            Self::Offer { nonce, offer } => {
                let w = Writer::new(OFFER).u64(*nonce);
                let Some(offer) = offer else {
                    return w.u8(0).0;
                };
                let mut w = w.u8(1);
                w.0.extend(offer.sha256);
                let w = w.u64(offer.size).text(&offer.name).text(&offer.version);
                w.text(&offer.author).text(&offer.license).0
            }
            Self::Piece {
                nonce,
                id,
                index,
                bytes,
            } => {
                let mut w = Writer::new(PIECE).u64(*nonce).u64(*id).u32(*index);
                w = w.u16(bytes.len() as u16);
                w.0.extend(bytes);
                w.0
            }
            Self::Talked {
                session,
                asked,
                first,
                lines,
            } => {
                let w = Writer::new(TALKED).u64(*session).u32(*asked).u32(*first);
                let w = w.u8(lines.len() as u8);
                lines.iter().fold(w, Writer::talk_line).0
            }
            Self::Rows {
                session,
                after,
                upto,
                rows,
            } => {
                let w = Writer::new(ROWS).u64(*session).u32(*after).u32(*upto);
                let w = w.u8(rows.len() as u8);
                let add = |w: Writer, (place, row): &(u8, Option<Row>)| w.row(*place, row.as_ref());
                rows.iter().fold(w, add).0
            }
            Self::Delays {
                session,
                tick,
                delays,
                sent,
                lost,
            } => {
                let w = Writer::new(DELAYS).u64(*session).u32(*tick);
                let w = w.u32(*sent).percent(*lost);
                let w = w.u8(delays.len() as u8);
                delays
                    .iter()
                    .fold(w, |w, (id, delay)| w.u8(*id).u16(*delay))
                    .0
            }
            Self::Administered {
                nonce,
                number,
                answer,
            } => {
                let w = Writer::new(ADMINISTERED).u64(*nonce).u32(*number);
                match answer {
                    Administered::Part { part, parts, text } => {
                        w.u8(0).u8(*part).u8(*parts).long_text(text).0
                    }
                    Administered::Refused(why) => {
                        w.u8(match why {
                            NoAdministration::Off => 1,
                            NoAdministration::WrongPassword => 2,
                            NoAdministration::Wait => 3,
                        })
                        .0
                    }
                }
            }
            Self::Bye { session, reason } => {
                let reason = match reason {
                    Farewell::Stopped => 0,
                    Farewell::Silent => 1,
                    Farewell::Kicked => 2,
                    Farewell::Banned => 3,
                    Farewell::NextMap => 4,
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
                    2 => Refusal::Password,
                    3 => Refusal::WrongPassword,
                    4 => Refusal::Wait,
                    5 => Refusal::Banned,
                    _ => return Err(Invalid::Malformed),
                },
            },
            WELCOME => {
                let (nonce, session, checksum) = (r.u64()?, r.u64()?, r.u64()?);
                let (yaw, pitch) = (r.f32()?, r.pitch()?);
                let (server, map) = (r.text(MAX_SERVER_NAME)?, r.text(MAX_NAME)?);
                if server.contains(char::is_control) {
                    return Err(Invalid::Malformed);
                }
                let flags = r.flags(3)?;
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
                    server: server.into(),
                    map: map.into(),
                    checksum,
                    yaw,
                    pitch,
                    allows_cheats: flags & 1 != 0,
                    goes_on: flags & 2 != 0,
                    actions,
                }
            }
            SNAPSHOT => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let base = Some(r.u32()?).filter(|base| *base != 0);
                let command = r.u32()?;
                let (position, velocity) = (r.vec3()?, r.vec3()?);
                let flags = r.u8()?;
                let turned = match flags & 128 {
                    0 => 0.0,
                    _ => r.f32()?,
                };
                if !(0.0..=TAU).contains(&turned) {
                    return Err(Invalid::Malformed);
                }
                let others = r.changes()?;
                let count = r.count(MAX_MOTIONS)?;
                let mut motions = Vec::with_capacity(count);
                for _ in 0..count {
                    motions.push((r.u16()?, r.course()?));
                }
                let count = r.count(MAX_SHARED)?;
                let shared = (0..count).map(|_| r.shared()).collect::<Result<_, _>>()?;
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
                let more = r.flags(3)?;
                let doing = match more & 1 {
                    0 => None,
                    _ => {
                        let (action, number) = (r.u8()?, r.u8()?);
                        Some((Act { action, number }, r.u8()?))
                    }
                };
                let item = r.item()?;
                let (control, tilt) = r.control()?;
                Self::Snapshot {
                    session,
                    snapshot: Snapshot {
                        tick,
                        base,
                        command,
                        you,
                        jumps: flags >> 5 & 3,
                        turned,
                        fallen: more & 2 != 0,
                        is_alone: flags & 16 != 0,
                        others,
                        motions,
                        shared,
                        presses,
                        usable,
                        carried,
                        doing,
                        item,
                        control,
                        tilt,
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
                    let sound = match r.text(Sound::MAX_MATERIAL)? {
                        "" => sound,
                        material => sound.and_then(|sound| sound.on(material)),
                    };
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
            LAMPS => {
                let (session, tick, first) = (r.u64()?, r.u32()?, r.u8()?);
                let count = r.count(MAX_LAMPS)?;
                if usize::from(first) + count > MAX_SWITCHED {
                    return Err(Invalid::Malformed);
                }
                let mut shines = Vec::with_capacity(count);
                for _ in 0..count {
                    let shine = Shine::new(r.text(Shine::MAX_LENGTH)?);
                    shines.push(shine.map_err(|_| Invalid::Malformed)?);
                }
                Self::Lamps {
                    session,
                    tick,
                    first,
                    shines,
                }
            }
            STRENGTHS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let count = r.count(MAX_FLOWS)?;
                let strength = |_| {
                    let strength = Strength::new(r.f32()?, r.f32()?, r.u32()?, r.u16()?);
                    strength.map_err(|_| Invalid::Malformed)
                };
                Self::Strengths {
                    session,
                    tick,
                    strengths: (0..count).map(strength).collect::<Result<_, _>>()?,
                }
            }
            LIGHTS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let count = r.count(MAX_SEEN_LIGHTS)?;
                let lights = (0..count).map(|_| r.light()).collect::<Result<_, _>>()?;
                Self::Lights {
                    session,
                    tick,
                    lights,
                }
            }
            ONGOING => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let count = r.count(MAX_SEEN_ONGOING)?;
                let sounds: Vec<_> = (0..count).map(|_| r.ongoing()).collect::<Result<_, _>>()?;
                let mut numbers = BTreeSet::new();
                if !sounds.iter().all(|sound| numbers.insert(sound.number)) {
                    return Err(Invalid::Malformed);
                }
                Self::Ongoing {
                    session,
                    tick,
                    sounds,
                }
            }
            SOUND_AREAS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let count = r.count(MAX_SEEN_AREAS)?;
                let areas: Vec<_> = (0..count)
                    .map(|_| r.sound_area())
                    .collect::<Result<_, _>>()?;
                let mut numbers = BTreeSet::new();
                if !areas.iter().all(|(number, _)| numbers.insert(*number)) {
                    return Err(Invalid::Malformed);
                }
                Self::SoundAreas {
                    session,
                    tick,
                    areas,
                }
            }
            BODIES => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let (all, bodies) = r.bodies()?;
                Self::Bodies {
                    session,
                    tick,
                    all,
                    bodies,
                }
            }
            SHAPES => {
                let (session, tick, part, parts) = (r.u64()?, r.u32()?, r.u8()?, r.u8()?);
                if part >= parts || usize::from(parts) > MAX_SHAPE_PARTS {
                    return Err(Invalid::Malformed);
                }
                let count = r.u8()?;
                let shapes = (0..count).map(|_| r.shape()).collect::<Result<_, _>>()?;
                Self::Shapes {
                    session,
                    tick,
                    part,
                    parts,
                    shapes,
                }
            }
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
            MARKS => {
                let session = r.u64()?;
                let count = r.count(MAX_MARKS)?;
                let marks = (0..count).map(|_| r.mark()).collect::<Result<_, _>>()?;
                Self::Marks { session, marks }
            }
            STEPS => {
                let session = r.u64()?;
                let count = r.count(MAX_STEPS)?;
                let mut steps = Vec::with_capacity(count);
                for _ in 0..count {
                    let (tick, number, by) = (r.u32()?, r.u8()?, r.u8()?);
                    if by != NOBODY && usize::from(by) >= MAX_PLAYERS {
                        return Err(Invalid::Malformed);
                    }
                    let place = r.vec3()?;
                    let name = r.text(Sound::MAX_NAME)?;
                    if !is_name(name, Sound::MAX_NAME) {
                        return Err(Invalid::Malformed);
                    }
                    steps.push(Step {
                        tick,
                        number,
                        by: (by != NOBODY).then_some(by),
                        place,
                        name: name.into(),
                    });
                }
                Self::Steps { session, steps }
            }
            CHEAT_ANSWER => Self::CheatAnswer {
                session: r.u64()?,
                number: r.u32()?,
                answer: match r.u8()? {
                    0 => CheatAnswer::Done,
                    1 => CheatAnswer::NotAllowed,
                    2 => CheatAnswer::NoRoom,
                    3 => CheatAnswer::NoEntity,
                    _ => return Err(Invalid::Malformed),
                },
            },
            OFFER => Self::Offer {
                nonce: r.u64()?,
                offer: match r.flags(1)? {
                    0 => None,
                    _ => Some(r.offer()?),
                },
            },
            PIECE => {
                let (nonce, id, index) = (r.u64()?, r.u64()?, r.u32()?);
                let length = usize::from(r.u16()?);
                let bytes = std::mem::take(&mut r.0).to_vec();
                if bytes.len() != length || !(1..=PIECE_BYTES).contains(&length) {
                    return Err(Invalid::Malformed);
                }
                Self::Piece {
                    nonce,
                    id,
                    index,
                    bytes,
                }
            }
            TALKED => {
                let (session, asked, first) = (r.u64()?, r.u32()?, r.u32()?);
                let count = r.count(MAX_TALK_TEXTS)?;
                let lines = (0..count).map(|_| r.talk_line());
                Self::Talked {
                    session,
                    asked,
                    first,
                    lines: lines.collect::<Result<_, _>>()?,
                }
            }
            ROWS => {
                let (session, after, upto) = (r.u64()?, r.u32()?, r.u32()?);
                let count = r.count(MAX_PLAYERS)?;
                let rows = (0..count).map(|_| r.row());
                Self::Rows {
                    session,
                    after,
                    upto,
                    rows: rows.collect::<Result<_, _>>()?,
                }
            }
            DELAYS => {
                let (session, tick) = (r.u64()?, r.u32()?);
                let (sent, lost) = (r.u32()?, r.percent()?);
                let count = r.count(MAX_PLAYERS)?;
                let delays = (0..count).map(|_| Ok((r.u8()?, r.u16()?)));
                Self::Delays {
                    session,
                    tick,
                    delays: delays.collect::<Result<_, _>>()?,
                    sent,
                    lost,
                }
            }
            ADMINISTERED => Self::Administered {
                nonce: r.u64()?,
                number: r.u32()?,
                answer: match r.u8()? {
                    0 => {
                        let (part, parts) = (r.u8()?, r.count(MAX_ANSWER_PARTS)? as u8);
                        if part >= parts {
                            return Err(Invalid::Malformed);
                        }
                        let text = r.long_text(MAX_ANSWER_PART)?.into();
                        Administered::Part { part, parts, text }
                    }
                    1 => Administered::Refused(NoAdministration::Off),
                    2 => Administered::Refused(NoAdministration::WrongPassword),
                    3 => Administered::Refused(NoAdministration::Wait),
                    _ => return Err(Invalid::Malformed),
                },
            },
            SERVER_BYE => Self::Bye {
                session: r.u64()?,
                reason: match r.u8()? {
                    0 => Farewell::Stopped,
                    1 => Farewell::Silent,
                    2 => Farewell::Kicked,
                    3 => Farewell::Banned,
                    4 => Farewell::NextMap,
                    _ => return Err(Invalid::Malformed),
                },
            },
            _ => return Err(Invalid::Malformed),
        };
        r.end(message)
    }
}

/// Splits the shapes of one round over its packets, the most important first. There is
/// always one packet, so that the client knows when there is nothing. What has no room in
/// [`MAX_SHAPE_PARTS`] is left out, and so is what no packet can hold.
pub fn shape_parts<'a>(
    session: u64,
    tick: u32,
    shapes: impl IntoIterator<Item = &'a Shape>,
) -> Vec<ToClient> {
    // The start of a packet, and what is before the shapes.
    const START: usize = 5 + 8 + 4 + 3;
    let mut parts: Vec<Vec<Shape>> = vec![Vec::new()];
    let mut size = START;
    for shape in shapes {
        let bytes = Writer(Vec::new()).shape(shape).0;
        if Reader(&bytes).shape().as_ref() != Ok(shape) {
            continue;
        }
        let is_full = parts
            .last()
            .is_some_and(|part| part.len() == usize::from(u8::MAX));
        if size + bytes.len() > MAX_PACKET || is_full {
            if parts.len() == MAX_SHAPE_PARTS {
                break;
            }
            parts.push(Vec::new());
            size = START;
        }
        size += bytes.len();
        if let Some(part) = parts.last_mut() {
            part.push(shape.clone());
        }
    }
    let count = parts.len() as u8;
    let parts = parts.into_iter().zip(0..);
    let packet = |(shapes, part)| ToClient::Shapes {
        session,
        tick,
        part,
        parts: count,
        shapes,
    };
    parts.map(packet).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::EulerRot;
    use world::{Channel, TalkText};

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
        }
    }

    fn to_server() -> Vec<ToServer> {
        vec![
            ToServer::Hello { nonce: 7 },
            ToServer::Join {
                nonce: 7,
                token: 9,
                password: "p".repeat(MAX_PASSWORD),
                name: PlayerName::new(&"n".repeat(PlayerName::MAX_BYTES)),
                previous: Some(u64::MAX),
            },
            ToServer::Administer {
                nonce: 7,
                token: 9,
                number: 2,
                password: "ä".repeat(MAX_PASSWORD / 2),
                order: "o".repeat(MAX_ORDER),
            },
            ToServer::Input {
                session: u64::MAX,
                seen: 5,
                last: 100,
                commands: (0..MAX_COMMANDS as u8).map(|n| given(command(n))).collect(),
            },
            cheat(Cheat::GoTo(Vec3::new(1.0, -2.0, 3.0))),
            cheat(Cheat::Activate("a".repeat(MAX_NAME))),
            cheat(Cheat::Activate("Hall Door é".into())),
            ToServer::Join {
                nonce: 7,
                token: 9,
                password: String::new(),
                name: None,
                previous: None,
            },
            ToServer::Show {
                session: 7,
                views: vec!["v".repeat(MAX_VIEW_NAME); MAX_VIEWS],
            },
            ToServer::Report {
                session: 7,
                sent: 99,
                lost: None,
                corrections: 3,
                farthest: 0.5,
            },
            ToServer::Report {
                session: 7,
                sent: 99,
                lost: Some(100),
                corrections: 0,
                farthest: 0.0,
            },
            ToServer::Talk {
                session: 3,
                heard: 4,
                listed: 5,
                ask: None,
            },
            ToServer::Talk {
                session: 3,
                heard: 4,
                listed: 5,
                ask: Some((
                    6,
                    TalkAsk::Say {
                        channel: Channel::default(),
                        text: TalkText::new(&"x".repeat(TalkText::MAX_BYTES)).unwrap(),
                    },
                )),
            },
            ToServer::Talk {
                session: 3,
                heard: 4,
                listed: 5,
                ask: Some((
                    6,
                    TalkAsk::Mute {
                        player: 9,
                        is_muted: true,
                    },
                )),
            },
            ToServer::Bye { session: 3 },
            ToServer::AskOffer { nonce: 7, token: 9 },
            ToServer::Fetch {
                nonce: 7,
                token: 9,
                id: 5,
                first: 100,
                wanted: 1 << 63 | 5,
            },
        ]
    }

    fn cheat(cheat: Cheat) -> ToServer {
        ToServer::Cheat {
            session: 3,
            number: u32::MAX,
            cheat,
        }
    }

    #[test]
    fn cheats_that_no_client_can_ask_for_are_refused() {
        let decode = |bad| ToServer::decode(&cheat(bad).encode());
        for place in [f32::NAN, f32::INFINITY, 1e9].map(|bad| Vec3::new(0.0, bad, 0.0)) {
            assert_eq!(decode(Cheat::GoTo(place)), Err(Invalid::Malformed));
        }
        for name in ["", "a\nb", &"a".repeat(MAX_NAME + 1)] {
            let result = decode(Cheat::Activate(name.into()));
            assert_eq!(result, Err(Invalid::Malformed), "{name}");
        }
        for good in to_server() {
            let longer = [good.encode(), vec![0]].concat();
            assert!(ToServer::decode(&longer).is_err(), "{good:?}");
        }
        let mut unknown = cheat(Cheat::GoTo(Vec3::ZERO)).encode();
        // After the start of a packet, the session and the number.
        unknown[5 + 8 + 4] = 2;
        assert_eq!(ToServer::decode(&unknown), Err(Invalid::Malformed));
    }

    fn cheat_answer(answer: CheatAnswer) -> ToClient {
        ToClient::CheatAnswer {
            session: 3,
            number: 7,
            answer,
        }
    }

    #[test]
    fn an_unknown_answer_to_a_cheat_is_refused() {
        let mut packet = cheat_answer(CheatAnswer::Done).encode();
        *packet.last_mut().unwrap() = 4;
        assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
    }

    /// As it arrives.
    fn rounded(limits: LookLimits) -> LookLimits {
        let round = |angle| Angle::new(angle).radians();
        LookLimits {
            yaw: round(limits.yaw),
            pitch: round(limits.pitch),
            aside: round(limits.aside).abs(),
            upward: round(limits.upward).abs(),
        }
    }

    #[test]
    fn a_look_can_go_straight_up_and_all_around() {
        for middle in [Vec3::Z, Vec3::NEG_Z, Vec3::NEG_X] {
            let limits = LookLimits::new(middle, PI, PI).unwrap();
            let control = Controlling {
                camera: None,
                limits: Some(limits),
            };
            let bytes = Writer(Vec::new()).control(Some(control), None).0;
            let (read, tilt) = Reader(&bytes).control().unwrap();
            let read = read.unwrap().limits.unwrap();
            assert_eq!((read, tilt), (rounded(limits), None), "{middle}");
            assert_eq!(read.limit(3.0, 1.0), (3.0, 1.0));
        }
        for (pitch, is_possible) in [(FRAC_PI_2, true), (-FRAC_PI_2, true), (1.6, false)] {
            let bytes = Writer(Vec::new()).control(None, Some((1, Angle::new(pitch))));
            assert_eq!(Reader(&bytes.0).control().is_ok(), is_possible, "{pitch}");
        }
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
            doing: Doing {
                act: Act {
                    action: 1,
                    number: id,
                },
                begun: 3,
            },
        };
        let motion = |id: u16| {
            let place = Pose::from(Vec3::new(0.0, -1.5, f32::from(id)));
            match id {
                0 => Motion::still(place),
                _ => Motion::line(place, Vec3::Z * 3.0, 100, 0.1),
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
                server: "s".repeat(MAX_SERVER_NAME),
                map: "é".repeat(MAX_NAME / 2),
                checksum: 3,
                yaw: 0.5,
                pitch: -0.25,
                allows_cheats: true,
                actions: vec!["a".repeat(MAX_ACTION_NAME); MAX_ACTIONS],
                goes_on: true,
            },
            ToClient::Snapshot {
                session: 1,
                snapshot: Snapshot {
                    tick: 5,
                    base: Some(3),
                    command: 6,
                    you,
                    jumps: 3,
                    turned: TAU,
                    fallen: true,
                    is_alone: true,
                    others: (1..MAX_PLAYERS as u8)
                        .map(|id| Change::new(None, &other(id)))
                        .collect(),
                    // The server adds only as many as fit.
                    motions: (0..2).map(|id| (id, Course::Own(motion(id)))).collect(),
                    shared: Vec::new(),
                    presses: (0..MAX_PRESSES as u16).map(|id| (id, 200)).collect(),
                    usable: Some(3),
                    carried: (0..MAX_CARRIED as u16).map(|id| (id, YOU)).collect(),
                    doing: Some((
                        Act {
                            action: 1,
                            number: 200,
                        },
                        255,
                    )),
                    item: Some(own_item()),
                    control: Some(Controlling {
                        camera: Some((Some(3), Vec3::X)),
                        limits: Some(rounded(LookLimits::new(Vec3::X, 1.0, 0.5).unwrap())),
                    }),
                    tilt: Some((255, Angle::new(-0.5))),
                },
            },
            ToClient::Snapshot {
                session: 1,
                snapshot: Snapshot {
                    tick: 5,
                    base: None,
                    command: 6,
                    you,
                    jumps: 0,
                    turned: 0.0,
                    fallen: true,
                    is_alone: false,
                    others: Vec::new(),
                    motions: (0..25)
                        .map(|id| (id, Course::Own(motion(id))))
                        .chain([(25, wagon())])
                        .collect(),
                    shared: vec![Shared::new("gate", "open", &true.into()).unwrap(); 10],
                    presses: Vec::new(),
                    usable: None,
                    carried: Vec::new(),
                    doing: None,
                    item: None,
                    control: Some(Controlling {
                        camera: Some((None, Vec3::Y)),
                        limits: None,
                    }),
                    tilt: None,
                },
            },
            ToClient::Sounds {
                session: 1,
                sounds: (0..MAX_SOUNDS as u8).map(played).collect(),
            },
            ToClient::Shapes {
                session: 1,
                tick: 7,
                part: 5,
                parts: 6,
                shapes: shapes(),
            },
            effects(vec![
                Effect::message(&"é".repeat(Effect::MAX_TEXT / 2), 60.0)
                    .unwrap();
                MAX_EFFECTS
            ]),
            effects(vec![
                Effect::flash([255, 0, 7], 0.5).unwrap(),
                Effect::cover([0, 9, 255], 60.0).unwrap(),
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
                taking: 255,
            },
            ToClient::Items {
                session: 1,
                tick: 7,
                items: Vec::new(),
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
            lamps(
                MAX_SWITCHED - MAX_LAMPS,
                vec![Shine::new(&"k".repeat(Shine::MAX_LENGTH)).unwrap(); MAX_LAMPS],
            ),
            lamps(0, vec![Shine::dark()]),
            strengths(vec![Strength::default()]),
            strengths(vec![
                Strength::new(-1.0, 0.3, u32::MAX, u16::MAX).unwrap();
                MAX_FLOWS
            ]),
            lights(vec![
                seen_light(Holder::Mover(7, Vec3::NEG_X));
                MAX_SEEN_LIGHTS
            ]),
            lights(
                [
                    Holder::Place(Vec3::X),
                    Holder::Player(YOU),
                    Holder::Flight(ProjectileId(u32::MAX)),
                ]
                .map(seen_light)
                .to_vec(),
            ),
            lights(vec![SeenLight {
                light: Light::new([1, 2, 3], 100.0, 50.0).unwrap(),
                holder: Holder::Player(3),
                since: 0,
                fades: None,
            }]),
            lights(Vec::new()),
            ongoing((0..MAX_SEEN_ONGOING as u32).map(seen_ongoing).collect()),
            ongoing(Vec::new()),
            sound_areas((0..MAX_SEEN_AREAS as u32).map(seen_area).collect()),
            sound_areas(Vec::new()),
            bodies::tests::full_packet(rigid_api::MAX_PARTS),
            bodies::tests::full_packet(1),
            bodies::tests::packet(1 << 47, Vec::new()),
            flights((0..MAX_FLIGHTS as u32).map(|_| flight()).collect()),
            flights(vec![Flight::End { tick: 7, part: 8 }]),
            bursts(MAX_BURSTS as u8),
            marks(MAX_MARKS as u8),
            steps(MAX_STEPS as u8),
            ToClient::Talked {
                session: 5,
                asked: 2,
                first: 9,
                lines: vec![talk::tests::line("hello"); MAX_TALK_TEXTS],
            },
            ToClient::Rows {
                session: 5,
                after: 0,
                upto: 7,
                rows: vec![(0, Some(talk::tests::row())), (31, None)],
            },
            ToClient::Delays {
                session: 5,
                tick: 7,
                delays: (0..MAX_PLAYERS as u8).map(|id| (id, 999)).collect(),
                sent: 99,
                lost: Some(100),
            },
            cheat_answer(CheatAnswer::Done),
            cheat_answer(CheatAnswer::NotAllowed),
            cheat_answer(CheatAnswer::NoRoom),
            cheat_answer(CheatAnswer::NoEntity),
            ToClient::Offer {
                nonce: 7,
                offer: None,
            },
            ToClient::Offer {
                nonce: 7,
                offer: Some(offer(MAX_DOWNLOAD)),
            },
            piece(1),
            piece(PIECE_BYTES),
            bye(Farewell::Stopped),
            bye(Farewell::Silent),
            bye(Farewell::Kicked),
            bye(Farewell::Banned),
            bye(Farewell::NextMap),
            administered(answer_part(MAX_ANSWER_PARTS as u8 - 1, MAX_ANSWER_PART)),
            administered(Administered::Refused(NoAdministration::Off)),
            administered(Administered::Refused(NoAdministration::WrongPassword)),
            administered(Administered::Refused(NoAdministration::Wait)),
        ]
    }

    fn shapes() -> Vec<Shape> {
        let turned = Quat::from_rotation_z(1.0);
        vec![
            Shape::line(Vec3::ZERO, Vec3::X).in_front(),
            Shape::cuboid(Vec3::ZERO, Vec3::ONE).color([1, 2, 3]),
            Shape::turned_box(Vec3::Y, Vec3::ONE, turned),
            Shape::sphere(Vec3::ONE, 2.0),
            Shape::label(Vec3::Z, &"é".repeat(MAX_LABEL / 2)),
        ]
    }

    #[test]
    fn shapes_for_debugging_fill_as_many_packets_as_they_need() {
        let of = |packets: Vec<ToClient>| -> Vec<Shape> {
            let count = packets.len();
            let all = packets.into_iter().zip(0..).flat_map(|(packet, number)| {
                let encoded = packet.encode();
                assert!(encoded.len() <= MAX_PACKET);
                assert_eq!(ToClient::decode(&encoded).as_ref(), Ok(&packet));
                let ToClient::Shapes {
                    part,
                    parts,
                    shapes,
                    ..
                } = packet
                else {
                    panic!("no shapes");
                };
                assert_eq!((part, usize::from(parts)), (number, count));
                shapes
            });
            all.collect()
        };
        assert_eq!(shape_parts(1, 2, []).len(), 1);
        let many: Vec<Shape> = (0..20).flat_map(|_| shapes()).collect();
        assert_eq!(of(shape_parts(1, 2, &many)), many);
        // The first ones are the most important.
        let all: Vec<Shape> = (0..900).flat_map(|_| shapes()).collect();
        let sent = of(shape_parts(1, 2, &all));
        assert!(sent.len() > 100 && all.starts_with(&sent));
        // What a client would refuse does not spoil the others.
        let wrong = [
            Shape::sphere(Vec3::ONE, 1e9),
            Shape::turned_box(Vec3::ZERO, Vec3::ONE, Quat::from_xyzw(2.0, 0.0, 0.0, 0.0)),
            Shape::line(Vec3::ZERO, Vec3::X),
        ];
        assert_eq!(of(shape_parts(1, 2, &wrong)), wrong[2..]);
    }

    fn lamps(first: usize, shines: Vec<Shine>) -> ToClient {
        ToClient::Lamps {
            session: 1,
            tick: 7,
            first: first as u8,
            shines,
        }
    }

    fn strengths(strengths: Vec<Strength>) -> ToClient {
        ToClient::Strengths {
            session: 1,
            tick: 7,
            strengths,
        }
    }

    fn ongoing(sounds: Vec<SeenOngoing>) -> ToClient {
        ToClient::Ongoing {
            session: 1,
            tick: 2,
            sounds,
        }
    }

    fn seen_ongoing(number: u32) -> SeenOngoing {
        let name = "h".repeat(Sound::MAX_NAME);
        let holders = [
            Holder::Mover(7, Vec3::ONE),
            Holder::Player(YOU),
            Holder::Place(Vec3::ONE),
            Holder::Flight(ProjectileId(5)),
        ];
        // The first kind is the longest, so that most of them have it.
        let kind = (number as usize + 4).saturating_sub(MAX_SEEN_ONGOING) % 4;
        SeenOngoing {
            number,
            sound: OngoingSound::new(&name, 20.0, 0.5, 1.5).unwrap(),
            holder: holders[kind],
        }
    }

    fn sound_areas(areas: Vec<(u32, SoundArea)>) -> ToClient {
        ToClient::SoundAreas {
            session: 1,
            tick: 2,
            areas,
        }
    }

    fn seen_area(number: u32) -> (u32, SoundArea) {
        let name = "r".repeat(Sound::MAX_NAME);
        let sound = (number > 0).then_some(&*name);
        let area = SoundArea::new([Vec3::ZERO, Vec3::ONE], sound, 0.5, 0.25, 2.0);
        (number, area.unwrap())
    }

    #[test]
    fn ongoing_sounds_that_no_server_can_send_are_refused() {
        let many = (0..MAX_SEEN_ONGOING as u32 + 1).map(seen_ongoing).collect();
        assert!(ToClient::decode(&ongoing(many).encode()).is_err());
        assert!(ToClient::decode(&ongoing(vec![seen_ongoing(1); 2]).encode()).is_err());
        let many = (0..MAX_SEEN_AREAS as u32 + 1).map(seen_area).collect();
        assert!(ToClient::decode(&sound_areas(many).encode()).is_err());
        assert!(ToClient::decode(&sound_areas(vec![seen_area(1); 2]).encode()).is_err());
        // The volume, which is before the time to fade and the holder.
        let mut packet = ongoing(vec![seen_ongoing(MAX_SEEN_ONGOING as u32 - 3)]).encode();
        let volume = packet.len() - 2 - 8;
        packet[volume..][..4].copy_from_slice(&1.5f32.to_le_bytes());
        assert!(ToClient::decode(&packet).is_err());
    }

    fn lights(lights: Vec<SeenLight>) -> ToClient {
        ToClient::Lights {
            session: 1,
            tick: 7,
            lights,
        }
    }

    /// With everything that a light can have.
    fn seen_light(holder: Holder) -> SeenLight {
        let light = Light::new([255, 0, 7], 2.5, 12.0).unwrap();
        let light = light.spot(60.0, Vec3::X).unwrap();
        let offset = match holder {
            Holder::Player(_) | Holder::Flight(_) => Vec3::new(0.25, -100.0, 100.0),
            _ => Vec3::ZERO,
        };
        SeenLight {
            light: light.at(offset).unwrap(),
            holder,
            since: u32::MAX,
            fades: Some(0.5),
        }
    }

    fn after_trip(seen: SeenLight) -> SeenLight {
        match ToClient::decode(&lights(vec![seen]).encode()) {
            Ok(ToClient::Lights { lights, .. }) => lights[0],
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn any_light_of_a_server_arrives_almost_as_it_is() {
        // Also the smallest ones, which must not be refused.
        for (brightness, radius, angle, fades) in
            [(1e-9, 0.1, 1.0, 1e-9), (99.99, 49.999, 169.999, 9.9999)]
        {
            for way in [Vec3::Z, Vec3::NEG_Z, Vec3::NEG_X, Vec3::new(-1.0, 2.0, 0.3)] {
                let light = Light::new([9; 3], brightness, radius).unwrap();
                let light = light.spot(angle, way).unwrap();
                let seen = SeenLight {
                    light: light.at(Vec3::new(1.0, 2.001, -99.999)).unwrap(),
                    holder: Holder::Player(1),
                    since: 9,
                    fades: Some(fades),
                };
                let arrived = after_trip(seen);
                assert_eq!(after_trip(arrived), arrived);
                let beam = arrived.light.beam().unwrap();
                assert!(beam.direction.dot(way.normalize()) > 1.0 - 1e-6, "{way}");
                assert!((beam.angle - angle).abs() < 0.01);
                assert!((arrived.light.brightness() - brightness).abs() < 0.01);
                assert!((arrived.light.radius() - radius).abs() < 0.01);
                assert!(arrived.light.offset().distance(seen.light.offset()) < 0.01);
                // What is carried by no player has one place.
                for holder in [Holder::Place(Vec3::Y), Holder::Mover(3, Vec3::Y)] {
                    let arrived = after_trip(SeenLight { holder, ..seen });
                    assert_eq!(arrived.light.offset(), Vec3::ZERO);
                    let (Holder::Place(at) | Holder::Mover(3, at)) = arrived.holder else {
                        panic!("{arrived:?}");
                    };
                    assert_eq!(at, Vec3::Y + seen.light.offset());
                }
            }
        }
    }

    #[test]
    fn lights_that_no_server_can_show_are_refused() {
        let good = lights(vec![seen_light(Holder::Player(1))]).encode();
        // After the start of a packet, the session, the tick and the count.
        let flags = 5 + 8 + 4 + 1;
        let brightness = flags + 1 + 3 + 4;
        let high = i16::MAX as u16;
        for (at, bad) in [
            (brightness, [0, 51_201]),
            (brightness + 2, [102, 51_201]),
            // The angle, and then straight up, but turned, and more than that.
            (brightness + 4, [255, 43_521]),
            (brightness + 8, [16_385, high]),
            (brightness + 10, [0, 40_961]),
            (brightness + 13, [25_601, high]),
        ] {
            for bad in bad {
                let mut packet = good.clone();
                packet[at..at + 2].copy_from_slice(&bad.to_le_bytes());
                assert!(ToClient::decode(&packet).is_err(), "{bad} at {at}");
            }
        }
        let mut turned = good.clone();
        turned[brightness + 6] = 1;
        assert!(ToClient::decode(&turned).is_ok());
        turned[brightness + 8..brightness + 10].copy_from_slice(&16_384u16.to_le_bytes());
        assert!(ToClient::decode(&turned).is_err());
        let mut packet = good.clone();
        packet[flags] |= 16;
        assert!(ToClient::decode(&packet).is_err());
        let mut packet = lights(vec![seen_light(Holder::Place(Vec3::X))]).encode();
        let at = packet.len() - 4;
        packet[at..].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(ToClient::decode(&packet).is_err());
        let many = vec![seen_light(Holder::Player(1)); MAX_SEEN_LIGHTS + 1];
        assert!(ToClient::decode(&lights(many).encode()).is_err());
    }

    fn administered(answer: Administered) -> ToClient {
        ToClient::Administered {
            nonce: 7,
            number: 2,
            answer,
        }
    }

    fn answer_part(part: u8, length: usize) -> Administered {
        Administered::Part {
            part,
            parts: MAX_ANSWER_PARTS as u8,
            text: "a".repeat(length),
        }
    }

    #[test]
    fn lamps_that_no_map_has_and_wrong_patterns_are_refused() {
        let decode = |packet: &[u8]| ToClient::decode(packet);
        let beyond = lamps(MAX_SWITCHED - 1, vec![Shine::dark(); 2]);
        assert_eq!(decode(&beyond.encode()), Err(Invalid::Malformed));
        let many = lamps(0, vec![Shine::dark(); MAX_LAMPS + 1]);
        assert_eq!(decode(&many.encode()), Err(Invalid::Malformed));
        let mut packet = lamps(0, vec![Shine::dark()]).encode();
        *packet.last_mut().unwrap() = b'A';
        assert_eq!(decode(&packet), Err(Invalid::Malformed));
    }

    #[test]
    fn strengths_that_nobody_can_have_are_refused() {
        let many = strengths(vec![Strength::default(); MAX_FLOWS + 1]);
        assert_eq!(ToClient::decode(&many.encode()), Err(Invalid::Malformed));
        let good = strengths(vec![Strength::default()]).encode();
        // The second strength, before its start and its length.
        let at = good.len() - 10;
        for wrong in [1.5, f32::NAN] {
            let mut packet = good.clone();
            packet[at..at + 4].copy_from_slice(&wrong.to_le_bytes());
            assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
        }
    }

    #[test]
    fn administration_that_nobody_can_send_is_refused() {
        let order = |password: usize, order: String| {
            let message = ToServer::Administer {
                nonce: 7,
                token: 9,
                number: 1,
                password: "p".repeat(password),
                order,
            };
            ToServer::decode(&message.encode()).is_ok()
        };
        assert!(order(MAX_PASSWORD, "kick 1".into()));
        assert!(!order(MAX_PASSWORD + 1, "kick 1".into()));
        assert!(!order(1, "a".repeat(MAX_ORDER + 1)));
        assert!(!order(1, "a\nb".into()));
        for (part, length) in [(MAX_ANSWER_PARTS as u8, 1), (0, MAX_ANSWER_PART + 1)] {
            let packet = administered(answer_part(part, length)).encode();
            assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
        }
    }

    #[test]
    fn the_name_of_a_server_has_no_control_characters() {
        let welcome = |server: &str| ToClient::Welcome {
            nonce: 1,
            session: 2,
            server: server.into(),
            map: "a".into(),
            checksum: 3,
            yaw: 0.0,
            pitch: 0.0,
            allows_cheats: false,
            actions: Vec::new(),
            goes_on: false,
        };
        assert!(ToClient::decode(&welcome("Friday night").encode()).is_ok());
        for name in ["a\nb", "\u{1b}[2J"] {
            let packet = welcome(name).encode();
            assert_eq!(ToClient::decode(&packet), Err(Invalid::Malformed));
        }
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

    fn offer(size: u64) -> Offer {
        let text = |letter: &str| letter.repeat(MAX_OFFER_TEXT);
        Offer {
            sha256: std::array::from_fn(|i| i as u8),
            size,
            name: text("n"),
            version: text("v"),
            author: text("a"),
            license: text("l"),
        }
    }

    #[test]
    fn games_and_pieces_that_no_server_can_offer_are_refused() {
        let decode = |size| {
            let offer = Some(offer(size));
            ToClient::decode(&ToClient::Offer { nonce: 1, offer }.encode())
        };
        for size in [1, MAX_DOWNLOAD] {
            decode(size).unwrap();
        }
        for size in [0, MAX_DOWNLOAD + 1, u64::MAX] {
            assert_eq!(decode(size), Err(Invalid::Malformed));
        }
        let pieces = |size| offer(size).pieces();
        assert_eq!([1, 1024, 1025].map(pieces), [1, 1, 2]);
        for (length, is_good) in [(0, false), (1, true), (PIECE_BYTES, true), (1025, false)] {
            let result = ToClient::decode(&piece(length).encode());
            assert_eq!(result.is_ok(), is_good, "{length}");
        }
    }

    fn piece(length: usize) -> ToClient {
        ToClient::Piece {
            nonce: 1,
            id: 2,
            index: 3,
            bytes: vec![7; length],
        }
    }

    fn bye(reason: Farewell) -> ToClient {
        ToClient::Bye { session: 3, reason }
    }

    #[test]
    fn a_farewell_for_an_unknown_reason_is_refused() {
        let mut packet = bye(Farewell::Silent).encode();
        *packet.last_mut().unwrap() = 200;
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

    fn marks(count: u8) -> ToClient {
        let mark = Mark::new(
            "scorch",
            Vec3::new(1.0, -2.0, 3.0),
            Vec3::Z,
            0.5,
            1.0,
            Some(2),
        )
        .unwrap();
        let shown = |number| ShownMark {
            tick: 7,
            number,
            mark: mark.clone(),
        };
        ToClient::Marks {
            session: 1,
            marks: (0..count).map(shown).collect(),
        }
    }

    #[test]
    fn marks_that_no_server_can_show_are_refused() {
        assert!(ToClient::decode(&marks(MAX_MARKS as u8 + 1).encode()).is_err());
        let mut bad_mover = marks(1).encode();
        *bad_mover.last_mut().unwrap() = 0;
        let flag = bad_mover.len() - 3;
        bad_mover[flag] = 2;
        assert!(ToClient::decode(&bad_mover).is_err());
    }

    fn steps(count: u8) -> ToClient {
        let step = |number| Step {
            tick: 7,
            number,
            by: number.checked_sub(1),
            place: Vec3::new(1.0, -2.0, 3.0),
            name: "s".repeat(Sound::MAX_NAME),
        };
        ToClient::Steps {
            session: 1,
            steps: (0..count).map(step).collect(),
        }
    }

    #[test]
    fn steps_that_no_server_can_hear_are_refused() {
        let good = steps(1).encode();
        // After the start of a packet, the session, the count, the tick, the number and the
        // player come the place, the length of the name and the name.
        let by = 5 + 8 + 1 + 4 + 1;
        let place = by + 1;
        let name = place + 12 + 1;
        let with = |at: usize, bytes: &[u8]| {
            let mut packet = good.clone();
            packet[at..at + bytes.len()].copy_from_slice(bytes);
            ToClient::decode(&packet)
        };
        assert!(with(name, b"b-2_c").is_ok());
        for bad in [&b"../"[..], b"/", b"A", b"-", b"\xff"] {
            assert_eq!(with(name, bad), Err(Invalid::Malformed), "{bad:?}");
        }
        for bad in [f32::NAN, 1e9] {
            let packet = with(place, &bad.to_le_bytes());
            assert_eq!(packet, Err(Invalid::Malformed), "{bad}");
        }
        assert!(with(by, &[MAX_PLAYERS as u8 - 1]).is_ok());
        assert_eq!(with(by, &[MAX_PLAYERS as u8]), Err(Invalid::Malformed));
        assert!(ToClient::decode(&steps(MAX_STEPS as u8 + 1).encode()).is_err());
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
            sound: sound.unwrap().on(&"A".repeat(Sound::MAX_MATERIAL)).unwrap(),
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
        let material = good.len() - Sound::MAX_MATERIAL;
        let range = material - 1 - 4;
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
        assert!(with(material, b"b-2_C").is_ok());
        for bad in [&b"../"[..], b"/", b" ", b"\xff"] {
            assert_eq!(with(material, bad), Err(Invalid::Malformed), "{bad:?}");
        }
        for length in [0, 1, Sound::MAX_MATERIAL as u8 + 1] {
            assert!(with(material - 1, &[length]).is_err(), "{length}");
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
        check(flash(), kind, &[3], true);
        check(flash(), kind, &[4], false);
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
    fn a_mover_takes_as_much_room_as_told() {
        for course in motions().into_iter().map(Course::Own).chain([wagon()]) {
            let size = Writer(Vec::new()).u16(1).course(course).0.len();
            assert_eq!(size, course.size(), "{course:?}");
        }
    }

    fn wagon() -> Course {
        Course::Behind {
            leader: 300,
            behind: Behind {
                distance: 20.0 / 3.0,
                home: -7.25,
                home_path: 3,
                axles: 4.5,
                faces: Faces::Sides,
            },
        }
    }

    #[test]
    fn a_wagon_that_nothing_can_be_is_refused() {
        let good = Writer(Vec::new()).course(wagon()).0;
        assert_eq!(Reader(&good).course(), Ok(wagon()));
        for length in 0..good.len() {
            assert!(Reader(&good[..length]).course().is_err());
        }
        for number in [f64::NAN, f64::INFINITY, -1e30] {
            for at in [3, 11] {
                let mut bad = good.clone();
                bad[at..at + 8].copy_from_slice(&number.to_le_bytes());
                assert!(Reader(&bad).course().is_err(), "{number} at {at}");
            }
        }
        for axles in [f32::NAN, f32::INFINITY, -1.0, 90_000.0] {
            let mut bad = good.clone();
            bad[21..25].copy_from_slice(&axles.to_le_bytes());
            assert!(Reader(&bad).course().is_err(), "{axles}");
        }
        let bad = [&good[..25], &[3]].concat();
        assert!(Reader(&bad).course().is_err());
    }

    #[test]
    fn a_player_is_turned_by_a_whole_turn_at_most() {
        let all = to_client().into_iter();
        let mut all = all.filter(|message| matches!(message, ToClient::Snapshot { .. }));
        let mut message = all.next().unwrap();
        for (by, is_fine) in [(0.0, true), (1.0, true), (-1.0, false), (7.0, false)] {
            if let ToClient::Snapshot { snapshot, .. } = &mut message {
                snapshot.turned = by;
            }
            let read = ToClient::decode(&message.encode());
            assert_eq!(read.as_ref() == Ok(&message), is_fine, "{by}: {read:?}");
        }
    }

    /// Every kind of way, turned and not.
    fn motions() -> Vec<Motion> {
        let turn = Quat::from_euler(EulerRot::ZYX, 1.0, -0.4, 0.2);
        let turned = Pose::new(Vec3::X, turn, Vec3::new(5.0, 6.0, 7.0)).unwrap();
        let mut motions = Vec::new();
        for pose in [Pose::from(Vec3::X), turned, Pose::HOME.around(Vec3::Y)] {
            motions.push(Motion::still(pose));
            motions.push(Motion::line(pose, Vec3::Z, 5, 0.1));
            motions.push(Motion::broken(pose, 9));
            let end = turned.moved(Vec3::Y).around(pose.pivot());
            motions.push(Motion::tumbling(pose, end, 5, 12).unwrap());
            for to in [-2.0, 1e30, f32::NEG_INFINITY] {
                let turn = physics_api::Turn {
                    base: pose,
                    axis: Vec3::new(1.0, 2.0, 3.0),
                    from: 0.5,
                    to,
                    start: 7,
                    speed: 0.02,
                };
                motions.push(Motion::turning(turn).unwrap());
            }
        }
        for faces in Faces::ALL {
            for to in [900_000.25, f64::INFINITY] {
                motions.push(Motion::from(Follow {
                    path: 300,
                    home: 1.0 / 3.0,
                    home_path: 299,
                    from: 200_000.1,
                    to,
                    start: 11,
                    enter: 0.03,
                    speed: 0.2,
                    gain: 0.001,
                    axles: 4.5,
                    faces,
                }));
            }
        }
        motions
    }

    #[test]
    fn every_way_to_move_survives_the_trip() {
        for motion in motions() {
            let bytes = Writer(Vec::new()).motion(motion).0;
            let mut reader = Reader(&bytes);
            assert_eq!(reader.motion(), Ok(motion));
            assert!(reader.0.is_empty());
            for length in 0..bytes.len() {
                assert!(Reader(&bytes[..length]).motion().is_err());
            }
        }
    }

    #[test]
    fn ways_that_nothing_can_go_are_refused() {
        let bytes = |motion| Writer(Vec::new()).motion(motion).0;
        let turned = Pose::new(Vec3::X, Quat::from_rotation_z(1.0), Vec3::ZERO).unwrap();
        let still = bytes(Motion::still(turned));
        // The place, a turn that is not 1 long, and the pivot.
        for at in [1, 25, 29] {
            let mut bad = still.clone();
            bad[at..at + 4].copy_from_slice(&90_000f32.to_le_bytes());
            assert!(Reader(&bad).motion().is_err(), "{at}");
        }
        for motion in motions() {
            let good = bytes(motion);
            for kind in [5, 7, 0x43, 0x83] {
                let bad = [&[kind], &good[1..]].concat();
                assert!(Reader(&bad).motion().is_err());
            }
            if let Way::Tumble(_) = motion.way() {
                // Its turn, and no time at all.
                let (turn, ticks) = (good.len() - 24, good.len() - 4);
                for (at, number) in [(turn, 9f32.to_le_bytes()), (ticks, [0; 4])] {
                    let mut bad = good.clone();
                    bad[at..at + 4].copy_from_slice(&number);
                    assert!(Reader(&bad).motion().is_err(), "{at}");
                }
            }
            if let Way::Follow(_) = motion.way() {
                let faces = good.len() - 1;
                let bad = [&good[..faces], &[3]].concat();
                assert!(Reader(&bad).motion().is_err());
                let bad = [&good[..3], &f64::NAN.to_le_bytes(), &good[11..]].concat();
                assert!(Reader(&bad).motion().is_err());
            }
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
            seen: 5,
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
                seen: 5,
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
                seen: 5,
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
                seen: 5,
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
