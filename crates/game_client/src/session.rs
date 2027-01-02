// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player's connection to a server, without the picture.
//!
//! Waiting for the server would make every key feel late. So the client moves
//! its own player at once, with the same physics as the server, and keeps the
//! commands that the server has not confirmed yet. When the server's answer
//! arrives, the client starts from that and applies those commands again.
//! Other players are shown a moment in the past, between two known positions.
//! Those on a lift are the exception: they are shown where the lift is.

use crate::bodies::Bodies;
use crate::burst::{Bursts, SeenBurst};
use crate::carried_lights::{CarriedLights, HeardLight};
use crate::control::Controls;
use crate::flights::{Flights, Projectile};
use crate::glide::Glide;
use crate::health::{Connection, Second, session_of};
use crate::items::{Confirmed, Items, SAME};
use crate::movers::{Break, Movers};
use crate::neighbors::Neighbor;
use crate::news::{Newest, News};
use crate::ongoing::Humming;
use crate::scene::Figure;
use crate::sharing::Sharing;
use crate::showing::Asked;
pub use crate::talk::Past;
use crate::talk::Talk;
use crate::turning::Turning;
use crate::{Companion, LoadMap};
use animations::{Act, Acts, AnimationSet, Ground};
use debug_shapes::Shape;
use game_shared::gait::{Animations, Footing, Gait};
use game_shared::health::{Health, Types};
use game_shared::protocol::*;
use game_shared::seen::{self, Seen};
use game_shared::{MapGround, TICK_SECONDS, TICKS_PER_SECOND, TICKS_PER_SNAPSHOT, tick_time};
use glam::{Quat, Vec2, Vec3};
use item_scripts::{ItemScripts, Kick, Turn};
use map_api::{MAX_COORDINATE, Map, VolumeKind};
use net_api::slow::{Endpoint, Faults};
use net_api::{MAX_PACKET, Transport, Untrusted};
use physics_api::{Bounds, Command, Physics, PlayerState, Pose, Touched, carried_place};
use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use view_scripts::SharedValues;
use world::{
    Channel, HeardText, Item, ListedPlayer, PlayerName, ScreenPlace, ScreenText, SoundArea,
    TalkText,
};

pub(crate) const RESEND: Duration = Duration::from_millis(300);
pub(crate) const TIMEOUT: Duration = Duration::from_secs(10);
/// How long to wait for the answer to a cheat before asking again.
const REPEAT_CHEAT: Duration = Duration::from_millis(200);
/// Why a cheat was not sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheatError {
    /// What the server would answer.
    Refused(CheatAnswer),
    TooMany,
}

impl From<CheatAnswer> for CheatError {
    fn from(answer: CheatAnswer) -> Self {
        Self::Refused(answer)
    }
}

impl std::fmt::Display for CheatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(answer) => answer.fmt(f),
            Self::TooMany => f.write_str("too many others wait for the answer of the server"),
        }
    }
}

/// Cheats that wait for their turn.
const MAX_CHEATS: usize = 16;
/// A server skips what it missed if it is later than so many ticks, and one in the same
/// program has to do that together with the client.
const MAX_CATCH_UP: u32 = 10;
/// When a confirmation is overdue by this long, the player stops moving until it
/// arrives. A packet only repeats commands for about as long, so the server would
/// never hear of most that came later, and the player would jump back.
const PATIENCE: Duration = Duration::from_millis(300);
/// A confirmation is never expected to take longer than this.
const MAX_TRIP: Duration = Duration::from_secs(1);
/// Without an update for this long, the program was paused. The server then gets
/// as much time to answer before the connection is lost.
pub(crate) const PAUSE: Duration = Duration::from_secs(1);
/// Commands to apply again to every snapshot, whatever the server confirms.
const MAX_UNCONFIRMED: usize = 2 * TICKS_PER_SECOND as usize;
/// Snapshots to remember, because later ones say what changed since one of them. A server
/// goes back 30.
const REMEMBERED: usize = 32;
/// How far in the past other players are shown, in seconds. It covers one lost
/// snapshot in a row and some unevenness.
const VIEW_DELAY: f64 = 0.1;
/// For how long others go on without news, in seconds. It covers two more lost snapshots.
const MAX_GUESS: f64 = 0.07;
/// A change in height within one tick that must be a step and not a ramp.
const STEP: f32 = 0.14;
const MAX_PACKETS: usize = 256;
/// Stands for a player who has fallen where nothing should reach them: outside of every map.
const AWAY: Vec3 = Vec3::splat(-4.0 * MAX_COORDINATE);

/// Ends one game, but not the program that plays it.
#[derive(Debug)]
pub enum SessionError {
    NoAnswer,
    Refused(Refusal),
    Map(Box<dyn Error>),
    OtherMap(String),
    /// The map can't be prepared.
    Loading(String),
    Untrusted(Untrusted),
    Lost,
    Stopped,
    Kicked,
    /// Joining again leads to it.
    NextMap,
    /// During a download. See [`Transfer`](crate::transfer::Transfer).
    OtherOffer,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => write!(f, "the server does not answer"),
            Self::Refused(Refusal::Full) => write!(f, "the server is full"),
            Self::Refused(Refusal::Version) => {
                write!(f, "the server runs another version of the game")
            }
            Self::Refused(Refusal::Password) => write!(f, "the server asks for a password"),
            Self::Refused(Refusal::WrongPassword) => write!(f, "the password is wrong"),
            Self::Refused(Refusal::Wait) => {
                write!(
                    f,
                    "there were too many wrong passwords; try again in a minute"
                )
            }
            Self::Refused(Refusal::Banned) => write!(f, "you are banned from this server"),
            Self::Map(e) => write!(f, "cannot load the server's map: {e}"),
            Self::OtherMap(name) => write!(f, "the server has another version of the map {name:?}"),
            Self::Loading(problem) => f.write_str(problem),
            Self::Untrusted(e) => write!(f, "{e}"),
            Self::Lost => write!(f, "the connection to the server was lost"),
            Self::Stopped => write!(f, "the server was stopped"),
            Self::Kicked => write!(f, "you were removed from the server"),
            Self::NextMap => write!(f, "the server goes on with another map"),
            Self::OtherOffer => write!(f, "the server now offers another game"),
        }
    }
}

impl Error for SessionError {}

/// A sound in the animation of a player, such as a step.
#[derive(Clone, Debug, PartialEq)]
pub struct Stepped {
    pub sound: String,
    pub place: Vec3,
    /// What they stand on or wade through, as in [`Touched::ground`].
    pub ground: Option<usize>,
}

/// A server that a session talked to. Another session can go on with it, which costs the
/// server less than another connection.
pub struct Contact {
    pub transport: Box<dyn Transport>,
    pub server: SocketAddr,
    /// `None` if the player is not known there.
    past: Option<Past>,
}

impl Contact {
    pub fn new(transport: Box<dyn Transport>, server: SocketAddr) -> Self {
        Self {
            transport,
            server,
            past: None,
        }
    }
}

pub struct Session {
    transport: Endpoint,
    server: SocketAddr,
    physics: physics_api::Backend,
    load_map: LoadMap,
    /// Marks the answers to this session's own request.
    nonce: u64,
    /// For the server. Empty if the player knows of none.
    password: String,
    name: Option<PlayerName>,
    token: Option<u64>,
    started: Option<Duration>,
    next_send: Duration,
    world: Option<World>,
    /// Until `world` has it.
    past: Option<Past>,
    left: bool,
    animations: Arc<AnimationSet>,
    /// The body of the player model.
    body: Arc<hitboxes::Body>,
    /// Until `world` has them.
    item_scripts: ItemScripts,
    /// Of a server that allows cheats.
    shapes: Asked,
}

struct World {
    session: u64,
    /// What the server is called.
    server: String,
    /// Of the map.
    name: String,
    map: Arc<Map>,
    first_look: [f32; 2],
    /// The game's own actions, as the server numbers them.
    actions: Vec<String>,
    /// Which of these the player holds.
    held: u16,
    physics: Box<dyn Physics>,
    /// When the server last confirmed what this player sent.
    confirmed: Duration,
    /// How long the last confirmed command took to be confirmed.
    trip: Duration,
    updated: Duration,
    /// When to repeat the last commands to a silent server.
    next_repeat: Duration,
    /// The last command before the player had to wait, until a later one is
    /// confirmed.
    waited_after: Option<u32>,
    /// `None` until the first snapshot.
    player: Option<Predicted>,
    /// Sent but not confirmed, oldest first.
    commands: VecDeque<Sent>,
    last_command: u32,
    next_tick: Duration,
    snapshot_tick: u32,
    /// The others in the last snapshots, by tick, oldest first.
    seen: VecDeque<(u32, Vec<Other>)>,
    is_alone: bool,
    /// The server's clock minus ours, in seconds.
    clock: f64,
    /// The moment at which the others were shown last, by the server's clock.
    shown: f64,
    others: BTreeMap<u8, Track>,
    /// Who was in two snapshots that arrived one after the other, and their ticks. All steps
    /// in between are known. Oldest first.
    followed: VecDeque<(u8, [u32; 2])>,
    /// Where these will be when the server runs the last command.
    neighbors: Vec<Neighbor>,
    movers: Movers,
    /// How far what the player stands on has turned since `take_turn` was called last, and
    /// how much of that in the last tick. To the left, in radians.
    turned: (f32, f32),
    /// `Snapshot::jumps` and `Snapshot::turned`, as the server said last.
    put: (u8, f32),
    /// How movers are turned because of who carries them, or did.
    turning: Turning,
    /// With the command of this player that caused it, as in `Played`.
    sounds: News<(Option<u32>, world::Sound)>,
    effects: News<world::Effect>,
    usable: Option<usize>,
    /// Where the player looks, with a length of 1.
    look: Vec3,
    yaw: f32,
    /// What the last command said that the server confirmed.
    told_yaw: f32,
    set: Arc<AnimationSet>,
    /// What others did on top of moving, by their numbers.
    acts: BTreeMap<u8, Doings>,
    /// What happens in animations, and when.
    steps: VecDeque<(f64, Maker, String)>,
    /// Which of the steps are new that only the server knows.
    told_steps: News<Step>,
    /// What stays on the screen, and the tick from which this is known.
    texts: (u32, Vec<(ScreenPlace, ScreenText)>),
    /// What each player holds, and the tick from which this is known.
    items: (u32, Vec<(u8, Item)>),
    own_item: Items,
    controls: Controls,
    /// What the camera has beside the eyes now, and had at the last confirmed command, as in
    /// `Controls`.
    beside: Vec2,
    confirmed_beside: Vec2,
    /// What music plays, and the tick from which this is known.
    music: (u32, Option<world::Track>),
    /// How each of `Map::switched` shines, and the tick from which this is known.
    lamps: Vec<(u32, world::Shine)>,
    lights: CarriedLights,
    ongoing: Newest<SeenOngoing>,
    sound_areas: Newest<(u32, SoundArea)>,
    flights: Flights,
    bursts: Bursts,
    marks: Vec<ShownMark>,
    bodies: Bodies,
    sharing: Sharing,
    cheats: Cheats,
    talk: Talk,
    connection: Connection,
}

/// What this player asked the server for, oldest first. The next one is sent once the first
/// one has its answer.
struct Cheats {
    are_allowed: bool,
    waiting: VecDeque<Cheat>,
    /// Of the first one that waits.
    number: u32,
    next_send: Duration,
    answers: Vec<CheatAnswer>,
}

struct Sent {
    number: u32,
    given: Given,
    at: Duration,
    /// What the camera had beside the eyes then.
    beside: Vec2,
}

/// Whose sound it is.
enum Maker {
    /// By their number, or `YOU`.
    Player(u8),
    /// Someone who is not seen, or no longer, was here.
    Unseen(Vec3),
}

/// What a player did on top of moving.
#[derive(Default)]
struct Doings {
    acts: Acts,
    /// Up to when `take` has told what happened.
    told: f64,
}

impl Doings {
    /// It began at a time. `now` is the time that is shown.
    fn begin(&mut self, act: Act, time: f64, now: f64) {
        /// In seconds. What is older is no news any more, as for those who join.
        const LATE: f64 = 0.5;
        let is_new = self.acts.last().is_none_or(|(last, _)| last != act);
        self.acts.begin(act, time);
        if is_new && time > now - LATE {
            // Including what happens at its start.
            self.told = self.told.min(time - 0.001);
        }
    }

    /// Whether something began that has not been ended early.
    fn is_busy(&self) -> bool {
        self.acts.last().is_some_and(|(act, _)| act.action != 0)
    }

    /// The sounds of what happened up to a time, which can go back a little.
    fn take(&mut self, set: &AnimationSet, time: f64) -> Vec<String> {
        let until = self.told.max(time);
        let sounds = self.acts.events(set, self.told, until);
        self.told = until;
        sounds.into_iter().map(Into::into).collect()
    }
}

struct Predicted {
    state: PlayerState,
    touched: Touched,
    eye: Glide,
    feet: Glide,
    gait: Gait,
    acts: Doings,
    /// The last command that began something in `acts` before the server said so.
    foretold: Option<u32>,
    /// What the server said last that this player does.
    told: Act,
    /// The times of the last two ticks, for the animations. They are the same
    /// while the player waits for the server.
    times: (f64, f64),
}

/// Where another player was.
type Track = VecDeque<Seen>;

/// What has arrived from the server with the size of each packet, without what makes no
/// sense.
pub(crate) fn messages_from(
    transport: &mut dyn Transport,
    server: SocketAddr,
) -> Result<Vec<(ToClient, usize)>, SessionError> {
    let mut messages = Vec::new();
    let mut buffer = [0; MAX_PACKET + 1];
    for _ in 0..MAX_PACKETS {
        let (size, from) = match transport.receive(&mut buffer) {
            Ok(Some(received)) => received,
            Ok(None) => break,
            Err(error) => match error.downcast() {
                Ok(untrusted) => return Err(SessionError::Untrusted(untrusted)),
                Err(error) => {
                    tracing::warn!(%error, "receiving failed");
                    break;
                }
            },
        };
        if from == server {
            let message = ToClient::decode(&buffer[..size]);
            messages.extend(message.map(|message| (message, size)));
        }
    }
    Ok(messages)
}

impl Session {
    pub fn new(
        transport: Box<dyn Transport>,
        server: SocketAddr,
        physics: physics_api::Backend,
        load_map: LoadMap,
    ) -> Result<Self, getrandom::Error> {
        Self::with(Contact::new(transport, server), physics, load_map)
    }

    /// As [`new`](Self::new). After [`SessionError::NextMap`], the player goes on writing and
    /// reading where the last session ended, if it is soon. Use the same clock.
    pub fn with(
        contact: Contact,
        physics: physics_api::Backend,
        load_map: LoadMap,
    ) -> Result<Self, getrandom::Error> {
        let Contact {
            transport,
            server,
            past,
        } = contact;
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce)?;
        Ok(Self {
            transport: Endpoint::new(transport),
            server,
            physics,
            load_map,
            nonce: u64::from_le_bytes(nonce),
            password: String::new(),
            name: None,
            token: None,
            started: None,
            next_send: Duration::ZERO,
            world: None,
            past,
            left: false,
            animations: Arc::default(),
            body: Arc::default(),
            item_scripts: ItemScripts::default(),
            shapes: Asked::default(),
        })
    }

    /// What others should call this player. Call it before joining. The server may change it.
    pub fn set_name(&mut self, name: Option<PlayerName>) {
        self.name = name;
    }

    /// Everyone in the game, sorted by number.
    pub fn players(&self) -> Arc<Vec<ListedPlayer>> {
        let world = self.world.as_ref();
        world.map_or_else(Arc::default, |w| Arc::clone(w.talk.players()))
    }

    /// The last texts that arrived, the newest last, also those from earlier maps of the
    /// server.
    pub fn heard(&self) -> Arc<Vec<HeardText>> {
        self.talk()
            .map_or_else(Arc::default, |talk| Arc::clone(talk.heard()))
    }

    /// How many texts came before the first of [`Self::heard`] and are gone.
    pub fn forgotten_texts(&self) -> u64 {
        self.talk().map_or(0, Talk::forgotten)
    }

    /// [`ListedPlayer::number`] of everyone whom this player muted, also of those who have
    /// left since.
    pub fn muted(&self) -> Arc<Vec<u32>> {
        self.talk()
            .map_or_else(Arc::default, |talk| Arc::clone(talk.muted()))
    }

    fn talk(&self) -> Option<&Talk> {
        let past = self.past.as_ref().map(|past| &past.talk);
        self.world.as_ref().map(|world| &world.talk).or(past)
    }

    /// Writes to others. Returns `false` without a game, or if too many still wait.
    pub fn say(&mut self, channel: Channel, text: TalkText) -> bool {
        self.ask(TalkAsk::Say { channel, text })
    }

    /// How many texts and other things that this player asked for the server has not taken
    /// yet. It takes a text from each player about once a second.
    pub fn waiting_asks(&self) -> usize {
        self.talk().map_or(0, Talk::waiting)
    }

    /// Asks the server for no more texts from a player, by their number, or for them again.
    /// [`players`](Self::players) says so once the server has done it. Returns `false` as
    /// [`say`](Self::say) does.
    pub fn mute(&mut self, player: u32, is_muted: bool) -> bool {
        self.ask(TalkAsk::Mute { player, is_muted })
    }

    pub(crate) fn controls(&self) -> Option<&Controls> {
        self.world.as_ref().map(|world| &world.controls)
    }

    pub(crate) fn controls_mut(&mut self) -> Option<&mut Controls> {
        self.world.as_mut().map(|world| &mut world.controls)
    }

    fn ask(&mut self, ask: TalkAsk) -> bool {
        self.world.as_mut().is_some_and(|w| w.talk.ask(ask))
    }

    /// What the server wants to hear before it lets this player in, at most
    /// [`MAX_PASSWORD`] bytes.
    pub fn set_password(&mut self, password: String) {
        self.password = password;
    }

    /// For a [new session](Self::with) with the same server. The
    /// [faults](Self::set_faults) don't come along.
    pub fn into_contact(self) -> Contact {
        let past = self.past();
        Contact {
            transport: self.transport.into_inner(),
            server: self.server,
            past,
        }
    }

    /// For a new session that goes on with the same server, but through another connection.
    /// See [`go_on_from`](Self::go_on_from).
    pub fn past(&self) -> Option<Past> {
        let world = self.world.as_ref().map(|world| Past {
            session: world.session,
            talk: world.talk.clone(),
        });
        world.or(self.past.clone())
    }

    /// As with a [contact](Self::with) from that session. Call it before joining.
    pub fn go_on_from(&mut self, past: Past) {
        self.past = Some(past);
    }

    /// Makes the connection worse than it is, to test with, until this is called again.
    /// Delays follow the clock of [`update`](Self::update). Only for this session.
    pub fn set_faults(&mut self, faults: Faults) {
        self.transport.faults = faults;
    }

    /// The scripts of the project's items, to know at once what the player's own does. They
    /// can have any actions, because those of the server count. Of an item without a script,
    /// the player hears from the server.
    pub fn set_item_scripts(&mut self, mut scripts: ItemScripts) {
        match &mut self.world {
            Some(world) => {
                scripts.set_actions(&world.actions);
                world.own_item.set_scripts(scripts);
            }
            None => self.item_scripts = scripts,
        }
    }

    /// Takes over what changed in their files while the game runs. See [`ItemScripts::reload`].
    pub fn reload_item_scripts(&mut self, files: Vec<(String, String)>) -> Vec<script_api::Error> {
        let Some(world) = &mut self.world else {
            return self.item_scripts.reload(files);
        };
        let errors = world.own_item.reload(files);
        world.run_item_again(world.updated);
        errors
    }

    /// Says how the model of the players moves. The server has to use the same. While
    /// that stays the same, this does nothing.
    pub fn set_animations(&mut self, animations: Arc<AnimationSet>) {
        if Arc::ptr_eq(&self.animations, &animations) {
            return;
        }
        if let Some(world) = &mut self.world {
            world.use_set(&animations);
        }
        self.animations = animations;
    }

    /// Says where the parts of the player model are, for those who have fallen. The server has
    /// to use the same.
    pub fn set_body(&mut self, body: &Arc<hitboxes::Body>) {
        if let Some(world) = &mut self.world {
            world.bodies.set_model(body);
        }
        self.body = Arc::clone(body);
    }

    /// The map to show, and the yaw and pitch to look at first, once joined.
    pub fn map(&self) -> Option<(&Arc<Map>, [f32; 2])> {
        self.world.as_ref().map(|w| (&w.map, w.first_look))
    }

    /// What the server calls the map, once joined.
    pub fn map_name(&self) -> Option<&str> {
        self.world.as_ref().map(|w| &*w.name)
    }

    /// What the server is called, for people. `None` until joined, or if it has no name.
    pub fn server_name(&self) -> Option<&str> {
        let name = self.world.as_ref().map(|w| &*w.server);
        name.filter(|name| !name.is_empty())
    }

    /// This player, as predicted. `None` until the server has answered.
    pub fn player(&self) -> Option<&PlayerState> {
        Some(&self.world.as_ref()?.player.as_ref()?.state)
    }

    /// What this player stands on, as its position in the map's textures.
    pub fn ground(&self) -> Option<usize> {
        self.world.as_ref()?.player.as_ref()?.touched.ground
    }

    /// How good the connection is, once joined.
    pub fn health(&self) -> Option<Health> {
        let world = self.world.as_ref()?;
        Some(world.connection.health(world.delay()))
    }

    /// What the last seconds of the connection were like, oldest first.
    pub(crate) fn seconds(&self) -> impl Iterator<Item = Second> {
        let world = self.world.iter();
        world.flat_map(|world| world.connection.seconds())
    }

    /// Whether nobody else was in the game at the last word of the server.
    pub fn is_alone(&self) -> bool {
        self.world.as_ref().is_none_or(|w| w.is_alone)
    }

    /// Whether the connection is so bad that the player cannot move for now.
    pub fn is_waiting(&self, now: Duration) -> bool {
        self.world.as_ref().is_some_and(|w| w.is_waiting(now))
    }

    /// Whether that was so at the last update.
    pub(crate) fn was_waiting(&self) -> bool {
        let world = self.world.as_ref();
        world.is_some_and(|world| world.is_waiting(world.updated))
    }

    /// What [`set_faults`](Self::set_faults) got.
    pub(crate) fn faults(&self) -> Faults {
        self.transport.faults
    }

    /// Says which of the game's own actions the player holds, from the next command on.
    /// The server's files count, so it hears nothing of those that it doesn't have.
    pub fn hold(&mut self, actions: &[&str]) {
        if let Some(world) = &mut self.world {
            let names = world.actions.iter().enumerate();
            world.held = names.fold(0, |held, (number, name)| {
                held | u16::from(actions.contains(&&**name)) << number
            });
        }
    }

    /// The same as [`update`](Self::update) for a server in the same program, which
    /// `companion` updates. Both go through every tick one after the other, so that each
    /// command arrives in time for the tick it was made for. A frame that comes early or late
    /// would otherwise move what the player rides on by a tick more on one side.
    pub(crate) fn update_beside(
        &mut self,
        now: Duration,
        command: Command,
        companion: &mut Companion,
    ) -> Result<(), SessionError> {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        if let Some(world) = &mut self.world
            && now > world.next_tick + tick * MAX_CATCH_UP
        {
            world.skip_to(now);
        }
        let first = self.world.as_ref().map(|world| world.next_tick);
        let due = std::iter::successors(first, |at| Some(*at + tick));
        for at in due.take_while(|at| *at < now).chain([now]) {
            self.update(at, command)?;
            let next = companion(at);
            if let Some((world, next)) = self.world.as_mut().zip(next)
                && next > at
            {
                world.next_tick = next;
            }
        }
        Ok(())
    }

    /// Call every frame, with a clock that starts anywhere.
    pub fn update(&mut self, now: Duration, command: Command) -> Result<(), SessionError> {
        let _time = measurements::time("session");
        let started = *self.started.get_or_insert(now);
        if let Some(world) = &mut self.world {
            if now.saturating_sub(world.updated) > PAUSE {
                world.confirmed = world.confirmed.max(now.saturating_sub(TIMEOUT - PAUSE));
            }
            world.updated = now;
            world.connection.update(now);
        }
        self.transport.set_time(now);
        for (message, size) in messages_from(&mut self.transport, self.server)? {
            if let Some(world) = &mut self.world
                && session_of(&message) == Some(world.session)
            {
                world.connection.arrived(&message, size);
            }
            self.handle(now, message)?;
        }
        let Some(world) = &mut self.world else {
            if now.saturating_sub(started) > TIMEOUT {
                return Err(SessionError::NoAnswer);
            }
            if now >= self.next_send {
                self.next_send = now + RESEND;
                let nonce = self.nonce;
                self.send(&match self.token {
                    Some(token) => ToServer::Join {
                        nonce,
                        token,
                        password: self.password.clone(),
                        name: self.name.clone(),
                        previous: self.past.as_ref().map(|past| past.session),
                    },
                    None => ToServer::Hello { nonce },
                });
            }
            return Ok(());
        };
        if now.saturating_sub(world.confirmed) > TIMEOUT {
            return Err(SessionError::Lost);
        }
        let mut packets = world.run_ticks(now, command);
        packets.extend(world.next_cheat(now));
        packets.extend(world.talk.update(now, world.session));
        if world.cheats.are_allowed {
            packets.extend(self.shapes.next(now, world.session));
        }
        world.shown = world.view_time(now);
        for packet in packets {
            self.send(&packet);
        }
        let report = self.world.as_mut().and_then(|world| {
            let delay = world.delay();
            world.connection.next_report(now, world.session, delay)
        });
        if let Some(report) = report {
            self.send(&report);
        }
        Ok(())
    }

    /// Whether the server does what [`cheat`](Self::cheat) asks for. Also `false` until this
    /// player has joined.
    pub fn allows_cheats(&self) -> bool {
        self.world.as_ref().is_some_and(|w| w.cheats.are_allowed)
    }

    /// Asks the server for something that the rules don't allow. Its answer comes with
    /// [`take_cheat_answers`](Self::take_cheat_answers), unless it is clear at once that
    /// it will refuse.
    pub fn cheat(&mut self, cheat: Cheat) -> Result<(), CheatError> {
        let world = self.world.as_mut().filter(|w| w.cheats.are_allowed);
        let cheats = &mut world.ok_or(CheatAnswer::NotAllowed)?.cheats;
        // The server drops packets with what is impossible, and would never answer.
        let (is_possible, otherwise) = match &cheat {
            Cheat::GoTo(place) => {
                let most = Vec3::splat(MAX_COORDINATE);
                (place.abs().cmple(most).all(), CheatAnswer::NoRoom)
            }
            Cheat::Activate(name) => (is_cheat_name(name), CheatAnswer::NoEntity),
        };
        if !is_possible {
            return Err(otherwise.into());
        }
        if cheats.waiting.len() >= MAX_CHEATS {
            return Err(CheatError::TooMany);
        }
        cheats.waiting.push_back(cheat);
        Ok(())
    }

    /// The answers of the server since the last call, in the order of the cheats.
    pub fn take_cheat_answers(&mut self) -> Vec<CheatAnswer> {
        let world = self.world.as_mut();
        world.map_or_else(Vec::new, |w| std::mem::take(&mut w.cheats.answers))
    }

    /// Asks the server for the shapes of these debugging views, instead of those before. One
    /// that doesn't allow cheats hears nothing of it.
    pub fn show_shapes(&mut self, views: impl IntoIterator<Item = String>) {
        self.shapes.show(views);
    }

    /// The shapes that the server sent last for the views that it was asked for.
    pub fn shapes(&self) -> impl Iterator<Item = &Shape> {
        self.shapes.shapes().into_iter().flatten()
    }

    /// Whether the server has sent shapes, even if there is nothing in the views.
    pub fn has_shapes(&self) -> bool {
        self.shapes.shapes().is_some()
    }

    /// Tells the server, a few times because packets get lost.
    pub fn leave(&mut self) {
        if let Some(world) = &self.world
            && !self.left
        {
            self.say_bye(world.session);
            self.left = true;
        }
    }

    fn say_bye(&mut self, session: u64) {
        // Nobody would be there to send it later.
        self.set_faults(Faults::default());
        for _ in 0..3 {
            self.send(&ToServer::Bye { session });
        }
    }

    fn send(&mut self, message: &ToServer) {
        let packet = message.encode();
        if let Some(world) = &mut self.world {
            world.connection.sent(packet.len());
        }
        if let Err(error) = self.transport.send(self.server, &packet) {
            tracing::debug!(%error, "a packet could not be sent");
        }
    }

    fn handle(&mut self, now: Duration, message: ToClient) -> Result<(), SessionError> {
        match (message, &mut self.world) {
            (ToClient::Challenge { nonce, token }, None) if nonce == self.nonce => {
                self.token = Some(token);
                self.next_send = now;
            }
            (ToClient::Refused { nonce, reason }, None) if nonce == self.nonce => {
                return Err(SessionError::Refused(reason));
            }
            (
                ToClient::Welcome {
                    nonce,
                    session,
                    server,
                    map: name,
                    checksum,
                    yaw,
                    pitch,
                    allows_cheats,
                    goes_on,
                    actions,
                },
                None,
            ) if nonce == self.nonce => {
                let map = match (self.load_map)(&name) {
                    Ok((map, ours)) if ours == checksum => Ok(map),
                    Ok(_) => Err(SessionError::OtherMap(name.clone())),
                    Err(error) => Err(SessionError::Map(error)),
                };
                // The server has already given this player a place, which others may want.
                let map = map.inspect_err(|_| self.say_bye(session))?;
                tracing::info!(map = name, "joined");
                self.item_scripts.set_actions(&actions);
                let movers = Movers::new(map.movers.len(), map.numbered_paths());
                let mut own_item = Items::default();
                own_item.set_scripts(std::mem::take(&mut self.item_scripts));
                // A server that doesn't know them gives the same numbers to others.
                let past = self.past.take().filter(|_| goes_on);
                self.world = Some(World {
                    connection: Connection::new(Types::of(&map), now),
                    session,
                    server,
                    name,
                    first_look: [yaw, pitch],
                    actions,
                    held: 0,
                    physics: (self.physics.create)(&map),
                    lamps: vec![Default::default(); map.switched().len()],
                    map: Arc::new(map),
                    confirmed: now,
                    // Joining takes two trips or more.
                    trip: now
                        .saturating_sub(self.started.unwrap_or(now))
                        .min(MAX_TRIP),
                    updated: now,
                    next_repeat: now,
                    waited_after: None,
                    player: None,
                    commands: VecDeque::new(),
                    last_command: 0,
                    next_tick: now,
                    snapshot_tick: 0,
                    seen: VecDeque::new(),
                    is_alone: true,
                    clock: 0.0,
                    shown: 0.0,
                    others: BTreeMap::new(),
                    followed: VecDeque::new(),
                    neighbors: Vec::new(),
                    movers,
                    turned: (0.0, 0.0),
                    put: (0, 0.0),
                    turning: Turning::default(),
                    sounds: News::default(),
                    effects: News::default(),
                    usable: None,
                    look: Vec3::X,
                    yaw,
                    told_yaw: yaw,
                    bodies: Bodies::of(&self.body),
                    set: Arc::clone(&self.animations),
                    acts: BTreeMap::new(),
                    steps: VecDeque::new(),
                    told_steps: News::default(),
                    texts: Default::default(),
                    items: Default::default(),
                    own_item,
                    controls: Controls::default(),
                    beside: Vec2::ZERO,
                    confirmed_beside: Vec2::ZERO,
                    music: Default::default(),
                    lights: CarriedLights::default(),
                    ongoing: Newest::default(),
                    sound_areas: Newest::default(),
                    flights: Flights::default(),
                    bursts: Bursts::default(),
                    marks: Vec::new(),
                    sharing: Sharing::default(),
                    cheats: Cheats {
                        are_allowed: allows_cheats,
                        waiting: VecDeque::new(),
                        number: 1,
                        next_send: now,
                        answers: Vec::new(),
                    },
                    talk: past.map_or_else(Talk::default, |past| past.talk.go_on()),
                });
            }
            (
                ToClient::Shapes {
                    session,
                    tick,
                    part,
                    parts,
                    shapes,
                },
                Some(world),
            ) if session == world.session && world.cheats.are_allowed => {
                self.shapes.arrived(now, tick, [part, parts], shapes);
            }
            (ToClient::Snapshot { session, snapshot }, Some(world)) if session == world.session => {
                world.apply(now, snapshot);
            }
            (ToClient::Sounds { session, sounds }, Some(world)) if session == world.session => {
                for Played {
                    tick,
                    number,
                    command,
                    sound,
                } in sounds
                {
                    let sound = (command, sound);
                    world.sounds.hear(world.snapshot_tick, tick, number, sound);
                }
            }
            (ToClient::Effects { session, effects }, Some(world)) if session == world.session => {
                for shown in effects {
                    let (tick, number) = (shown.tick, shown.number);
                    world
                        .effects
                        .hear(world.snapshot_tick, tick, number, shown.effect);
                }
            }
            (
                ToClient::Texts {
                    session,
                    tick,
                    texts,
                },
                Some(world),
            ) if session == world.session && tick >= world.texts.0 => {
                world.texts = (tick, texts);
            }
            (
                ToClient::Items {
                    session,
                    tick,
                    items,
                    taking,
                    ..
                },
                Some(world),
            ) if session == world.session && tick >= world.items.0 => {
                world.items = (tick, items);
                let name = world.item(YOU).map(|item| item.name().into());
                if world.own_item.hold(name, taking) {
                    world.run_item_again(now);
                }
            }
            (
                ToClient::Music {
                    session,
                    tick,
                    track,
                },
                Some(world),
            ) if session == world.session && tick >= world.music.0 => {
                world.music = (tick, track);
            }
            (
                ToClient::Lamps {
                    session,
                    tick,
                    first,
                    shines,
                },
                Some(world),
            ) if session == world.session => {
                let lamps = world.lamps.iter_mut().skip(first.into());
                for (lamp, shine) in lamps.zip(shines).filter(|(lamp, _)| tick >= lamp.0) {
                    *lamp = (tick, shine);
                }
            }
            (
                ToClient::Strengths {
                    session,
                    tick,
                    strengths,
                },
                Some(world),
            ) if session == world.session => world.movers.hear_strengths(tick, strengths),
            (
                ToClient::Lights {
                    session,
                    tick,
                    lights,
                },
                Some(world),
            ) if session == world.session => world.lights.hear(tick, lights),
            (
                ToClient::Ongoing {
                    session,
                    tick,
                    sounds,
                },
                Some(world),
            ) if session == world.session => world.ongoing.hear(tick, sounds),
            (
                ToClient::SoundAreas {
                    session,
                    tick,
                    areas,
                },
                Some(world),
            ) if session == world.session => world.sound_areas.hear(tick, areas),
            (ToClient::Flights { session, flights }, Some(world)) if session == world.session => {
                for (id, flight) in flights {
                    world.flights.hear(world.snapshot_tick, id, flight);
                }
            }
            (ToClient::Bursts { session, bursts }, Some(world)) if session == world.session => {
                bursts
                    .into_iter()
                    .for_each(|shown| world.bursts.hear(shown));
            }
            (ToClient::Marks { session, marks }, Some(world)) if session == world.session => {
                const MAX_QUEUED_MARKS: usize = 256;
                for shown in marks {
                    if world.marks.len() < MAX_QUEUED_MARKS {
                        world.marks.push(shown);
                    }
                }
            }
            (
                ToClient::Bodies {
                    session,
                    tick,
                    all,
                    bodies,
                },
                Some(world),
            ) if session == world.session => world.bodies.hear(tick, all, bodies),
            (ToClient::Steps { session, steps }, Some(world)) if session == world.session => {
                for step in steps {
                    let (tick, number) = (step.tick, step.number);
                    let now = world.snapshot_tick;
                    // Without this snapshot, nobody knows yet. It comes again.
                    if step
                        .by
                        .is_some_and(|by| tick > now || world.has_followed(by, tick))
                    {
                        continue;
                    }
                    world.told_steps.hear(now, tick, number, step);
                }
                // They are heard as late as others are shown, so that nobody seems to
                // hurry when they go out of sight.
                let news = world.told_steps.take().into_iter();
                let news = news.map(
                    |Step {
                         tick, place, name, ..
                     }| { (tick_time(tick), Maker::Unseen(place), name) },
                );
                remember(&mut world.steps, news);
            }
            (
                ToClient::CheatAnswer {
                    session,
                    number,
                    answer,
                },
                Some(world),
            ) if session == world.session && number == world.cheats.number => {
                let cheats = &mut world.cheats;
                if cheats.waiting.pop_front().is_some() {
                    cheats.number += 1;
                    cheats.next_send = now;
                    cheats.answers.push(answer);
                }
            }
            (
                ToClient::Talked {
                    session,
                    asked,
                    first,
                    lines,
                },
                Some(world),
            ) if session == world.session => world.talk.hear(now, asked, first, lines),
            (
                ToClient::Rows {
                    session,
                    after,
                    upto,
                    rows,
                },
                Some(world),
            ) if session == world.session => world.talk.list(after, upto, rows),
            (
                ToClient::Delays {
                    session,
                    tick,
                    delays,
                    ..
                },
                Some(world),
            ) if session == world.session => world.talk.set_delays(tick, delays),
            (ToClient::Bye { session, reason }, Some(world)) if session == world.session => {
                // The server has forgotten this player.
                self.left = true;
                return Err(match reason {
                    Farewell::Stopped => SessionError::Stopped,
                    Farewell::Silent => SessionError::Lost,
                    Farewell::Kicked => SessionError::Kicked,
                    Farewell::Banned => SessionError::Refused(Refusal::Banned),
                    Farewell::NextMap => SessionError::NextMap,
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// Leaves out what was to be heard and seen, for someone who can do neither yet.
    pub(crate) fn forget_news(&mut self, now: Duration) {
        self.take_sounds();
        self.take_steps(now);
        self.take_breaks();
        self.take_effects();
        self.take_marks();
    }

    /// Where this player's eyes are at this moment, between two ticks.
    pub fn eye(&self, now: Duration) -> Option<Vec3> {
        self.world.as_ref()?.eye(now)
    }

    /// Where a player who is shown like this sees from.
    pub(crate) fn eye_of(&self, figure: &Figure) -> Option<Vec3> {
        self.world.as_ref().map(|world| world.eye_of(figure))
    }

    /// Tells what the look of the camera has beside the one of the next command, to the left
    /// and up, in radians. Without this, it is nothing.
    pub fn look_beside(&mut self, beside: Vec2) {
        if let Some(world) = &mut self.world {
            world.beside = beside;
        }
    }

    /// How far to turn the camera to the left, in radians, because what they stand on has
    /// turned on the screen since the last call, or because the server put them somewhere.
    /// The commands that [`update`](Self::update) sends already count what is still to come.
    pub fn take_turn(&mut self, now: Duration) -> f32 {
        let Some(world) = &mut self.world else {
            return 0.0;
        };
        let later = world.turned.1 * world.left(now);
        let turn = world.turned.0 - later;
        world.turned.0 = later;
        world.yaw += turn;
        world.look = Quat::from_rotation_z(turn) * world.look;
        turn
    }

    /// Where the movers of the map should be drawn now.
    pub fn movers(&self, now: Duration) -> Vec<Pose> {
        let Some(world) = &self.world else {
            return Vec::new();
        };
        let mut poses = world.movers.view(world.left(now));
        let time = world.view_time(now);
        for &(mover, by) in world.movers.carried() {
            let holder = match by {
                YOU => world.holder(now),
                _ => {
                    let track = world.others.get(&by);
                    track.and_then(|track| holder(track, time, &poses))
                }
            };
            let shapes = world.map.mover_bounds(mover);
            if let (Some((player, look)), Some((min, max))) = (holder, shapes)
                && let Some(pose) = poses.get_mut(mover)
            {
                let half = (max - min) / 2.0;
                let held = carried_place(world.physics.as_ref(), &player, look, half);
                *pose = (held - (min + max) / 2.0).into();
            }
        }
        poses
    }

    /// The same as `movers` for the picture, in which things turn with whoever carries
    /// them.
    pub fn shown_movers(&self, now: Duration) -> Vec<Pose> {
        let Some(world) = &self.world else {
            return Vec::new();
        };
        let mut shown = self.movers(now);
        for (mover, angle) in world.turning.at(now, |player| world.shown_yaw(player, now)) {
            if angle != 0.0
                && let Some(shown) = shown.get_mut(mover)
                && !shown.is_gone()
                && let Some((min, max)) = world.map.mover_bounds(mover)
            {
                let pose = shown.around((min + max) / 2.0);
                // Around its own axis, along which its shape is the same after such a turn,
                // also once it has tipped over.
                let turn = pose.turn() * Quat::from_rotation_z(angle);
                *shown = Pose::new(pose.place(), turn, pose.pivot()).unwrap_or(*shown);
            }
        }
        shown
    }

    /// The map and what moves in it, for sounds.
    pub(crate) fn machines(&self) -> Option<(&Map, &Movers)> {
        self.world.as_ref().map(|w| (&*w.map, &w.movers))
    }

    /// What this player hears since the last call, besides what follows from the movers:
    /// their own item at once, and the rest when the server says so.
    pub fn take_sounds(&mut self) -> Vec<world::Sound> {
        let Some(world) = &mut self.world else {
            return Vec::new();
        };
        let mut sounds = world.sounds.take();
        sounds.retain(|(command, sound)| {
            command.is_none_or(|command| !world.own_item.has_sounded(command, sound.name()))
        });
        sounds.into_iter().map(|(_, sound)| sound).collect()
    }

    /// What the server showed this player since the last call.
    pub fn take_effects(&mut self) -> Vec<world::Effect> {
        let world = self.world.as_mut();
        world.map_or_else(Vec::new, |world| world.effects.take())
    }

    /// The mover that the use key would reach, by its position in `Map::movers`, as
    /// the server said last.
    pub fn usable(&self) -> Option<usize> {
        let world = self.world.as_ref()?;
        world.usable.filter(|_| !world.bodies.has_fallen())
    }

    /// What logic on the server keeps on the screen of this player.
    pub fn texts(&self) -> &[(ScreenPlace, ScreenText)] {
        self.world.as_ref().map_or(&[], |world| &world.texts.1)
    }

    /// A property of the entity with this name, as the server said last. `None` until then,
    /// once it is gone, and if its type doesn't share it.
    pub fn shared(&self, entity: &str, property: &str) -> Option<&world::Value> {
        self.world.as_ref()?.sharing.get(entity, property)
    }

    /// All of them.
    pub(crate) fn shared_values(&self) -> Arc<SharedValues> {
        let world = self.world.as_ref();
        world.map_or_else(Arc::default, |world| Arc::clone(world.sharing.values()))
    }

    /// What this player holds, as the server said last.
    pub fn held(&self) -> Option<Item> {
        self.world.as_ref()?.item(YOU)
    }

    /// The item with a script that this player holds, and its numbers by name, as predicted.
    /// If this client doesn't have the script, there are no numbers.
    pub fn own_item(&self) -> Option<(&str, Vec<(&str, f32)>)> {
        self.world.as_ref()?.own_item.own()
    }

    /// Whether the player holds an item with a script, and a key of the game that it may
    /// react to. Also right after they let go of it.
    pub fn uses_item(&self) -> bool {
        let world = self.world.as_ref();
        world.is_some_and(|world| world.own_item.may_react(world.held))
    }

    /// How the script of the item turned it in the player's own view: for a moment, if it
    /// did since the last call, and until it changes that again.
    pub fn take_item_turns(&mut self) -> (Option<Kick>, Turn) {
        let own = self.world.as_mut().map(|world| &mut world.own_item);
        own.map_or_else(Default::default, |own| (own.take_kick(), own.tilt()))
    }

    /// The number of the last command that this player gave. An update doesn't always
    /// need one.
    pub fn last_command(&self) -> u32 {
        self.world.as_ref().map_or(0, |world| world.last_command)
    }

    /// The music that plays now.
    pub fn music(&self) -> Option<&world::Track> {
        self.world.as_ref()?.music.1.as_ref()
    }

    /// The share of their light that the lamps of the map give now, from 0 to 1, by position in
    /// `Map::switched`. They flicker with the movers, which is the same for everyone.
    pub fn lamps(&self) -> Vec<f32> {
        let Some(world) = &self.world else {
            return Vec::new();
        };
        let time = tick_time(world.movers.tick());
        let lamps = world.lamps.iter();
        lamps.map(|(_, shine)| shine.at(time)).collect()
    }

    /// How strong the forces and currents of the map are that something switches, by position
    /// in `Map::flows`.
    pub fn strengths(&self) -> Vec<f32> {
        let world = self.world.as_ref();
        world.map_or_else(Vec::new, |world| world.movers.strengths())
    }

    /// Things that fly, where they should be drawn now.
    pub fn projectiles(&self, now: Duration) -> Vec<Projectile> {
        let world = self.world.as_ref();
        world.map_or_else(Vec::new, |world| world.flights.at(world.view_time(now)))
    }

    /// The lights that move, where they shine now. `look` is how far this player looks to the
    /// left and up now, in radians, which is newer than any command.
    pub fn lights(&self, now: Duration, look: [f32; 2]) -> Vec<HeardLight> {
        let world = self.world.as_ref();
        let Some(world) = world.filter(|world| !world.lights.is_empty()) else {
            return Vec::new();
        };
        let time = world.view_time(now);
        // What this player carries isn't shown in the past.
        let times = [time + VIEW_DELAY, time];
        world.lights.at(times, self.holders(world, now, look))
    }

    /// The sounds that go on, where they are now.
    pub fn ongoing(&self, now: Duration) -> Vec<Humming<'_>> {
        let world = self.world.as_ref();
        let Some(world) = world.filter(|world| !world.ongoing.list().is_empty()) else {
            return Vec::new();
        };
        let holder = self.holders(world, now, [0.0; 2]);
        let sounds = world.ongoing.list().iter().map(|seen| Humming {
            number: seen.number,
            sound: &seen.sound,
            place: holder(&seen.holder).map(|(place, _)| place),
            mover: match seen.holder {
                Holder::Mover(mover, _) => Some(mover.into()),
                _ => None,
            },
        });
        sounds.collect()
    }

    /// The areas with a sound or an echo, each with its number.
    pub fn sound_areas(&self) -> &[(u32, SoundArea)] {
        let world = self.world.as_ref();
        world.map_or(&[], |world| world.sound_areas.list())
    }

    /// Finds where what carries something is now, and how it is turned. `look` is as for
    /// [`lights`](Self::lights).
    fn holders(
        &self,
        world: &World,
        now: Duration,
        look: [f32; 2],
    ) -> impl Fn(&Holder) -> Option<(Vec3, Quat)> {
        let time = world.view_time(now);
        let ridden = world.movers.view(world.left(now));
        // Those that players carry are shown elsewhere.
        let movers = self.movers(now);
        let flights = world.flights.at(time);
        move |holder: &Holder| match *holder {
            Holder::Place(at) => Some((at, Quat::IDENTITY)),
            Holder::Player(YOU) => Some((self.eye(now)?, turned_as(look))),
            Holder::Player(id) => {
                let track = world.others.get(&id)?;
                let figure = between(track, time, &ridden)?;
                let figure = world.bodies.show(id, figure, time, None);
                Some((world.eye_of(&figure), turned_as([figure.yaw, figure.pitch])))
            }
            Holder::Mover(mover, point) => {
                let pose = movers.get(usize::from(mover))?;
                (!pose.is_gone()).then(|| (pose.apply(point), pose.turn()))
            }
            Holder::Flight(id) => {
                let flying = flights.iter().find(|flying| flying.id == id)?;
                Some((flying.position, Quat::IDENTITY))
            }
        }
    }

    /// The bursts that can be seen now.
    pub fn bursts(&self, now: Duration) -> Vec<SeenBurst> {
        let world = self.world.as_ref();
        world.map_or_else(Vec::new, |world| world.bursts.at(world.view_time(now)))
    }

    /// Surface marks heard from the server since the last call.
    pub fn take_marks(&mut self) -> Vec<ShownMark> {
        let world = self.world.as_mut();
        world.map_or_else(Vec::new, |world| std::mem::take(&mut world.marks))
    }

    /// What broke since the last call, and since this player joined.
    pub fn take_breaks(&mut self) -> Vec<Break> {
        let world = self.world.as_mut();
        world.map_or_else(Vec::new, |world| world.movers.take_breaks())
    }

    /// What broken pieces bump into, as it is after the last tick.
    pub fn physics(&self) -> Option<&dyn Physics> {
        self.world.as_ref().map(|world| world.physics.as_ref())
    }

    /// What is below the players at this moment, for their poses.
    pub fn map_ground(&self, now: Duration) -> Option<MapGround<'_>> {
        self.world.as_ref().map(|world| world.ground(now))
    }

    /// This player as others would see them, at this moment between two ticks.
    /// `yaw` and `pitch` are where the player looks.
    pub fn own_figure(&self, now: Duration, yaw: f32, pitch: f32) -> Option<Figure> {
        self.world.as_ref()?.own_figure(now, yaw, pitch)
    }

    /// The moment at which the other players are shown, in seconds by the
    /// server's clock.
    pub fn view_time(&self, now: Duration) -> Option<f64> {
        self.world.as_ref().map(|world| world.view_time(now))
    }

    /// The other players as they should be drawn now, and then the bodies that were left
    /// behind.
    pub fn figures(&self, now: Duration) -> Vec<Figure> {
        let Some(world) = &self.world else {
            return Vec::new();
        };
        let mut figures = world.figures(now, world.others.iter());
        figures.extend(world.bodies.left(world.view_time(now)));
        figures
    }

    /// The numbers of the other players, the lowest first.
    pub(crate) fn others(&self) -> impl Iterator<Item = u8> {
        let worlds = self.world.iter();
        worlds.flat_map(|world| world.others.keys().copied())
    }

    /// One of these in [`figures`](Self::figures).
    pub(crate) fn figure(&self, other: u8, now: Duration) -> Option<Figure> {
        let world = self.world.as_ref()?;
        let track = world.others.get_key_value(&other);
        world.figures(now, track.into_iter()).pop()
    }

    /// The sounds of what happened in the animations of players since the last call,
    /// such as steps. Each comes once, however seldom this is called.
    pub fn take_steps(&mut self, now: Duration) -> Vec<Stepped> {
        let Some(world) = &mut self.world else {
            return Vec::new();
        };
        let time = world.view_time(now);
        let mut found = Vec::new();
        for (when, maker, sound) in std::mem::take(&mut world.steps) {
            match matches!(maker, Maker::Player(YOU)) || when <= time {
                true => found.push((maker, sound)),
                false => world.steps.push_back((when, maker, sound)),
            }
        }
        for (id, acts) in &mut world.acts {
            let sounds = acts.take(&world.set, time).into_iter();
            found.extend(sounds.map(|sound| (Maker::Player(*id), sound)));
        }
        if let Some(player) = &mut world.player {
            let sounds = player.acts.take(&world.set, player.times.1).into_iter();
            found.extend(sounds.map(|sound| (Maker::Player(YOU), sound)));
        }
        let movers = world.movers.view(world.left(now));
        let solid = world.movers.poses();
        let heard = |(maker, sound)| {
            let (place, ground) = match maker {
                Maker::Player(YOU) => {
                    let player = world.player.as_ref()?;
                    let place = player.state.position;
                    (place, world.water_at(place).or(player.touched.ground))
                }
                Maker::Player(id) => {
                    let track = world.others.get(&id)?;
                    // The physics has the movers where they are for this player.
                    let on_solid = between(track, time, &solid)?.position;
                    let place = between(track, time, &movers)?.position;
                    (place, world.ground_at(on_solid))
                }
                Maker::Unseen(place) => (place, world.ground_at(place)),
            };
            Some(Stepped {
                sound,
                place,
                ground,
            })
        };
        found.into_iter().filter_map(heard).collect()
    }
}

/// Another player at a time. `movers` are where the movers are shown.
fn between(track: &Track, time: f64, movers: &[Pose]) -> Option<Figure> {
    let at = |time| seen::between(track, time, |seen| seen.carried(|mover| movers[mover]));
    let mut figure = at(time)?;
    let mut latest = track.iter().rev();
    if let (Some(last), Some(before)) = (latest.next(), latest.next())
        && time > last.time
        && last.player.jumps == before.player.jumps
    {
        // Snapshots got lost. The player goes on for a moment instead of stopping and
        // jumping ahead, but not down through the floor.
        let way = figure.position - at(before.time)?.position;
        let share = (time - last.time).min(MAX_GUESS) / (last.time - before.time);
        figure.position += way.with_z(0.0) * share as f32;
    }
    Some(figure)
}

/// Another player who carries something, and where they look.
fn holder(track: &Track, time: f64, movers: &[Pose]) -> Option<(PlayerState, Vec3)> {
    let figure = between(track, time, movers)?;
    let look = Command {
        yaw: figure.yaw,
        pitch: track.back()?.player.pitch.radians(),
        ..Command::default()
    };
    let player = PlayerState {
        ducked: figure.ducked,
        ..PlayerState::at(figure.position)
    };
    Some((player, look.direction()))
}

/// From forward, left and up of someone who looks so far to the left and up to the
/// directions of the map.
fn turned_as([yaw, pitch]: [f32; 2]) -> Quat {
    Quat::from_rotation_z(yaw) * Quat::from_rotation_y(-pitch)
}

/// Notes what happens. If nobody asks for it, the oldest is forgotten.
fn remember(
    steps: &mut VecDeque<(f64, Maker, String)>,
    news: impl Iterator<Item = (f64, Maker, String)>,
) {
    const MOST: usize = 256;
    steps.extend(news);
    steps.drain(..steps.len().saturating_sub(MOST));
}

/// What happens on the way to the last known place of a player.
fn events(animations: &Animations, player: u8) -> impl Iterator<Item = (f64, Maker, String)> {
    let events = animations.events().into_iter();
    events.map(move |(time, sound)| (time, Maker::Player(player), sound.into()))
}

/// A command as the server runs it, for a player whom it has turned so far.
fn turned(command: Command, by: f32) -> Command {
    Command {
        yaw: command.yaw + by,
        ..command
    }
}

fn obstacles(others: &[Neighbor]) -> Vec<Bounds> {
    others.iter().map(|other| other.state.bounds()).collect()
}

impl World {
    /// The server repeats what players do, so that is heard again with the next snapshot.
    fn use_set(&mut self, set: &Arc<AnimationSet>) {
        self.set = Arc::clone(set);
        self.acts.clear();
        for seen in self
            .others
            .values_mut()
            .filter_map(|track| track.back_mut())
        {
            seen.animations.use_set(set);
        }
        if let Some(player) = &mut self.player {
            player.gait.use_set(set);
            player.acts = Doings {
                told: player.times.1,
                ..Doings::default()
            };
            player.foretold = None;
        }
    }

    fn item(&self, player: u8) -> Option<Item> {
        let found = self.items.1.iter().find(|(id, _)| *id == player)?;
        Some(found.1.clone())
    }

    /// This player, as shown now, and where they look.
    fn holder(&self, now: Duration) -> Option<(PlayerState, Vec3)> {
        let player = self.player.as_ref()?;
        let state = PlayerState {
            position: player.feet.at(self.left(now)),
            ..player.state
        };
        Some((state, self.look))
    }

    /// Where a player is shown to look.
    fn shown_yaw(&self, player: u8, now: Duration) -> Option<f32> {
        if player == YOU {
            return Some(self.yaw);
        }
        let track = self.others.get(&player)?;
        let movers = self.movers.view(self.left(now));
        Some(between(track, self.view_time(now), &movers)?.yaw)
    }

    /// The share of the current tick that is still to come.
    fn left(&self, now: Duration) -> f32 {
        let left = self.next_tick.saturating_sub(now).as_secs_f32() / TICK_SECONDS;
        left.clamp(0.0, 1.0)
    }

    fn view_time(&self, now: Duration) -> f64 {
        now.as_secs_f64() + self.clock - VIEW_DELAY
    }

    /// Whether the player has to stand still until the server answers.
    fn is_waiting(&self, now: Duration) -> bool {
        // After joining or waiting, nothing can be confirmed until the first new
        // command has been to the server and back.
        let expected = self.commands.front().map(|oldest| oldest.at + self.trip);
        let expected = expected.unwrap_or_default().max(self.confirmed);
        now.saturating_sub(expected) > PATIENCE || self.commands.len() >= MAX_UNCONFIRMED
    }

    /// The program was paused.
    fn skip_to(&mut self, now: Duration) {
        self.next_tick = now;
        self.waited_after = Some(self.last_command);
    }

    /// Moves the player for every tick that is due, and says what to send.
    fn run_ticks(&mut self, now: Duration, command: Command) -> Vec<ToServer> {
        (self.look, self.yaw) = (command.direction(), command.yaw);
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        if now > self.next_tick + tick * MAX_COMMANDS as u32 {
            self.skip_to(now);
        }
        let mut packets = Vec::new();
        self.own_item.begin(now);
        while self.next_tick <= now {
            self.next_tick += tick;
            if self.is_waiting(now) {
                self.waited_after = Some(self.last_command);
                self.turned.1 = 0.0;
                // The view still catches up with corrections.
                if let Some(player) = &mut self.player {
                    let state = player.state;
                    player.advance_view(&state);
                    player.times.0 = player.times.1;
                    self.movers.advance_view();
                }
                if now >= self.next_repeat {
                    self.next_repeat = now + RESEND;
                    packets.push(self.input());
                }
                continue;
            }
            let Some(player) = &mut self.player else {
                // Tells the server that the welcome arrived.
                packets.push(self.input());
                continue;
            };
            self.last_command += 1;
            let has_fallen = self.bodies.has_fallen();
            let mut away = PlayerState::at(AWAY);
            let moved = match has_fallen {
                true => &mut away,
                false => &mut player.state,
            };
            let ridden = self.physics.ridden(moved);
            let before = ridden.and_then(|mover| self.movers.pose(mover));
            let others = &mut self.neighbors;
            let physics = self.physics.as_mut();
            self.movers
                .advance(physics, self.last_command, moved, others);
            let after = ridden.and_then(|mover| self.movers.pose(mover));
            let ways = before.zip(after);
            let turn = ways.map_or(0.0, |(before, after)| before.yaw_to(after));
            self.turned = (self.turned.0 + turn, turn);
            let given = Command {
                yaw: command.yaw + self.turned.0 - self.put.1,
                pitch: self.controls.tilt().unwrap_or(command.pitch),
                ..command
            };
            // The player aimed at what was on the screen before this command.
            let view = Moment::new(self.shown);
            self.commands.push_back(Sent {
                number: self.last_command,
                given: Given {
                    command: given,
                    view,
                    actions: self.held,
                },
                at: now,
                beside: self.beside,
            });
            // With the same rounding as on the server.
            let command = turned(given, self.put.1);
            let moves = self.controls.allow(command, &player.state);
            self.movers.advance_view();
            let before = player.state;
            for other in others.iter_mut() {
                let player = if has_fallen { &away } else { &player.state };
                other.walk(self.physics.as_ref(), player);
            }
            let obstacles = obstacles(others);
            player.touched = match has_fallen {
                true => Touched::default(),
                false => {
                    let state = &mut player.state;
                    (self.physics).move_player(state, &moves, &obstacles, TICK_SECONDS)
                }
            };
            player.advance_view(&before);
            let state = &player.state;
            let time = tick_time(self.last_command);
            player.times = (player.times.1, time);
            if !has_fallen {
                let footing = Footing::find(self.physics.as_ref(), state, &obstacles);
                let by = state.position - before.position;
                player.gait = (player.gait).next(footing, state.ducked, by, command.yaw, time);
                remember(&mut self.steps, events(player.gait.animations(), YOU));
            }
            let outcome = self.own_item.foretell(self.last_command, self.held);
            for sound in outcome.sounds {
                let eye = player.state.eye();
                if let Ok(sound) = world::Sound::new(&sound.name, eye, sound.distance) {
                    self.sounds.add((None, sound));
                }
            }
            let action = outcome.act.and_then(|act| match act {
                item_scripts::Act::Begin(name) => self.set.action_number(&name),
                item_scripts::Act::End => player.acts.is_busy().then_some(0),
            });
            if let Some(action) = action {
                player.foretell(action, self.last_command);
            }
            packets.push(self.input());
        }
        packets
    }

    /// The cheat to send now, if it is time for the first or another attempt.
    fn next_cheat(&mut self, now: Duration) -> Option<ToServer> {
        let cheats = &mut self.cheats;
        let cheat = cheats.waiting.front().filter(|_| now >= cheats.next_send)?;
        cheats.next_send = now + REPEAT_CHEAT;
        Some(ToServer::Cheat {
            session: self.session,
            number: cheats.number,
            cheat: cheat.clone(),
        })
    }

    /// How long packets take to the server and back, as it said last.
    fn delay(&self) -> Option<Duration> {
        let you = self.talk.players().iter().find(|player| player.is_you)?;
        you.delay.map(Duration::from_secs_f32)
    }

    fn input(&self) -> ToServer {
        let skip = self.commands.len().saturating_sub(MAX_COMMANDS);
        ToServer::Input {
            session: self.session,
            seen: self.snapshot_tick,
            last: self.last_command,
            commands: self
                .commands
                .iter()
                .skip(skip)
                .map(|sent| sent.given)
                .collect(),
        }
    }

    fn figures<'a>(
        &self,
        now: Duration,
        tracks: impl Iterator<Item = (&'a u8, &'a Track)>,
    ) -> Vec<Figure> {
        let time = self.view_time(now);
        let movers = self.movers.view(self.left(now));
        let ground = self.ground(now);
        let figures = tracks.filter_map(|(id, track)| {
            let acts = self.acts.get(id);
            let acting = acts.map_or_else(Vec::new, |acts| acts.acts.at(&self.set, time));
            let figure = Figure {
                acting,
                item: self.item(*id),
                ..between(track, time, &movers)?
            };
            Some(self.bodies.show(*id, figure, time, Some(&ground)))
        });
        figures.collect()
    }

    /// The texture of the water or the floor at the feet of someone who stands here.
    fn ground_at(&self, feet: Vec3) -> Option<usize> {
        const ABOVE: f32 = 0.25;
        // Someone at the edge of a step has the middle of their feet in front of it.
        const BELOW: f32 = 0.5;
        self.water_at(feet).or_else(|| {
            let down = Vec3::NEG_Z * (ABOVE + BELOW);
            self.physics.trace(feet + Vec3::Z * ABOVE, down)?.texture
        })
    }

    fn water_at(&self, feet: Vec3) -> Option<usize> {
        let wet = self.physics.wet(&PlayerState::at(feet))?;
        match self.map.volumes.get(wet.volume)?.kind {
            VolumeKind::Water { paint, .. } => Some(paint.texture),
            _ => None,
        }
    }

    fn ground(&self, now: Duration) -> MapGround<'_> {
        let shown = self.movers.view(self.left(now));
        MapGround::shown(self.physics.as_ref(), self.movers.poses(), shown)
    }

    fn eye(&self, now: Duration) -> Option<Vec3> {
        let eye = self.player.as_ref()?.eye.at(self.left(now));
        let (time, physics) = (self.view_time(now), self.physics.as_ref());
        Some(self.bodies.eye(eye, now, time, physics))
    }

    fn eye_of(&self, figure: &Figure) -> Vec3 {
        self.bodies.eye_of(figure, self.physics.as_ref())
    }

    fn own_figure(&self, now: Duration, yaw: f32, pitch: f32) -> Option<Figure> {
        let player = self.player.as_ref()?;
        let left = self.left(now);
        let (before, after) = player.times;
        let time = after + (before - after) * f64::from(left);
        let figure = Figure {
            position: player.feet.at(left),
            yaw,
            pitch,
            ducked: player.state.ducked,
            animations: player.gait.animations().playing(time),
            acting: player.acts.acts.at(&self.set, time),
            item: self.item(YOU),
            limp: None,
        };
        let (shown, ground) = (self.view_time(now), self.ground(now));
        let ground: &dyn Ground = &ground;
        Some(self.bodies.show_own(figure, now, shown, Some(ground)))
    }

    /// The other players, as last heard.
    fn others_now(&self) -> Vec<Neighbor> {
        let pose = |mover| self.movers.pose(mover).unwrap_or_default();
        let in_the_way = self
            .others
            .iter()
            .filter(|(id, _)| !self.bodies.is_down(**id));
        in_the_way
            .filter_map(|(_, track)| Neighbor::new(track, pose))
            .collect()
    }

    fn apply(&mut self, now: Duration, snapshot: Snapshot) {
        if snapshot.tick <= self.snapshot_tick || snapshot.command > self.last_command {
            return; // Overtaken by a newer one, or nonsense.
        }
        let Some(others) = self.others_in(&snapshot) else {
            return;
        };
        let has_fallen = snapshot.fallen;
        let fell_or_rose = has_fallen != self.bodies.has_fallen();
        if fell_or_rose {
            let pitch = self.look.z.clamp(-1.0, 1.0).asin();
            let seen = self.eye(now).zip(self.own_figure(now, self.yaw, pitch));
            self.bodies.change(now, self.view_time(now), seen);
        }
        self.snapshot_tick = snapshot.tick;
        self.is_alone = snapshot.is_alone;
        self.flights.forget(snapshot.tick);
        self.bursts.forget(snapshot.tick);
        self.usable = snapshot.usable.map(usize::from);
        self.sharing.hear(&snapshot.shared);
        if let Some(last) = self.waited_after {
            self.movers.forget_leads();
            self.waited_after = (snapshot.command <= last).then_some(last);
        }
        let poses = self.movers.poses();
        // Before anyone is forgotten who has left.
        let angles = self.turning.at(now, |player| self.shown_yaw(player, now));
        let physics = self.physics.as_mut();
        self.movers.apply(physics, &snapshot);
        let carries = self.movers.carried().iter().any(|(_, by)| *by == YOU);
        self.own_item.confirm(Confirmed {
            tick: snapshot.tick,
            command: snapshot.command,
            item: snapshot.item,
            hands_free: !carries && snapshot.control.is_none() && !has_fallen,
        });
        self.lose_sight(now, &others);
        self.track(now, snapshot.tick, &others);
        self.act(now, &snapshot, &others);
        if self.seen.len() == REMEMBERED {
            self.seen.pop_front();
        }
        self.seen.push_back((snapshot.tick, others));

        if self.commands.is_empty() {
            self.confirmed = now;
        }
        let is_confirmed = |sent: &mut Sent| sent.number <= snapshot.command;
        while let Some(sent) = self.commands.pop_front_if(is_confirmed) {
            self.confirmed = now;
            self.trip = now.saturating_sub(sent.at).min(MAX_TRIP);
            self.confirmed_beside = sent.beside;
            self.told_yaw = sent.given.command.yaw;
        }
        let (control, tilt) = (snapshot.control, snapshot.tilt);
        let aside = (self.controls).hear(control, tilt, self.confirmed_beside);
        // The camera turns away from what was given before.
        self.confirmed_beside += aside;
        for sent in &mut self.commands {
            sent.beside += aside;
            // As the server takes it.
            let pitch = &mut sent.given.command.pitch;
            *pitch = self.controls.tilt().unwrap_or(*pitch);
        }
        // Nothing that fell was foretold.
        let was_put = snapshot.jumps != self.put.0 || has_fallen || fell_or_rose;
        // The shorter way around.
        let turn = (snapshot.turned - self.put.1 + PI).rem_euclid(TAU) - PI;
        self.turned.0 += turn + aside.x;
        self.put = (snapshot.jumps, snapshot.turned);
        self.turn(now, angles);
        let mut state = snapshot.you;
        // Who has fallen is in nobody's way, and only the server moves them.
        let mut away = PlayerState::at(AWAY);
        let mut others = self.others_now();
        for sent in &self.commands {
            let physics = self.physics.as_mut();
            let state = if has_fallen { &mut away } else { &mut state };
            self.movers
                .advance(physics, sent.number, state, &mut others);
            for other in &mut others {
                other.walk(self.physics.as_ref(), state);
            }
            if has_fallen {
                continue;
            }
            let obstacles = obstacles(&others);
            let command = turned(sent.given.command, self.put.1);
            let command = self.controls.allow(command, state);
            self.physics
                .move_player(state, &command, &obstacles, TICK_SECONDS);
        }
        self.neighbors = others;
        self.run_item_again(now);
        match &mut self.player {
            Some(player) => {
                // Also for someone who jumps.
                let floor = self.physics.trace(state.eye(), Vec3::NEG_Z * 4.0);
                let floor = floor.and_then(|floor| floor.mover);
                let is_floor_there = self.movers.correct_view(&poses, floor);
                let is_there = match was_put {
                    true => {
                        if fell_or_rose {
                            let (footing, time) = (Footing::Ground, player.times.1);
                            player.gait = Gait::new(&self.set, footing, state.ducked, time);
                        }
                        player.appear(state);
                        true
                    }
                    false => {
                        let metres = player.state.position.distance(state.position);
                        self.connection.corrected(metres);
                        player.correct(state)
                    }
                };
                // Or the player would be shown beside what they ride on.
                if floor.is_some() && is_floor_there != is_there {
                    player.appear(state);
                    self.movers.show();
                }
            }
            None => {
                let eye = Glide::new(Predicted::eye_of(&state));
                let time = tick_time(self.last_command);
                self.player = Some(Predicted {
                    state,
                    touched: Touched::default(),
                    eye,
                    feet: Glide::new(state.position),
                    gait: Gait::new(&self.set, Footing::Ground, state.ducked, time),
                    times: (time, time),
                    acts: Doings::default(),
                    foretold: None,
                    told: Act::default(),
                });
                self.movers.show();
            }
        }
    }

    /// The other players in a snapshot. `None` if it begins with one that never arrived.
    fn others_in(&self, snapshot: &Snapshot) -> Option<Vec<Other>> {
        let before = match snapshot.base {
            Some(base) => &self.seen.iter().find(|(tick, _)| *tick == base)?.1[..],
            None => &[],
        };
        let others = snapshot.others.iter().map(|change| {
            let before = before.iter().find(|other| other.id == change.id);
            change.apply(before)
        });
        Some(others.collect())
    }

    /// Turns what is carried now, and what no longer is. `before` is how far everything
    /// was turned until now.
    fn turn(&mut self, now: Duration, before: BTreeMap<usize, f32>) {
        let mut turning = std::mem::take(&mut self.turning);
        let others = self.seen.back().map_or(&[][..], |(_, others)| others);
        let told = |player| match player {
            YOU => Some(self.told_yaw + self.put.1),
            _ => {
                let other = others.iter().find(|other| other.id == player)?;
                Some(other.yaw.radians())
            }
        };
        turning.follow(
            &self.map,
            now,
            self.movers.carried(),
            self.player.is_some().then_some(&before),
            told,
            |player| self.shown_yaw(player, now),
        );
        self.turning = turning;
    }

    /// Finds out what the script of the item does with all that the server has not
    /// confirmed.
    fn run_item_again(&mut self, now: Duration) {
        let commands = self.commands.iter();
        let commands = commands.map(|sent| (sent.number, sent.given.actions));
        self.own_item.run_again(now, commands);
    }

    /// Hears what players do on top of moving.
    fn act(&mut self, now: Duration, snapshot: &Snapshot, others: &[Other]) {
        if let (Some((act, ago)), Some(player)) = (snapshot.doing, &mut self.player) {
            let ago = f64::from(u32::from(ago) * TICKS_PER_SNAPSHOT) * f64::from(TICK_SECONDS);
            let time = tick_time(snapshot.command) - ago;
            player.hear(act, time, snapshot.command);
        }
        let shown = self.view_time(now);
        let last = self.seen.back().map_or(&[][..], |(_, others)| others);
        for other in others {
            if other.doing == Doing::default() {
                // Whoever had this number before may have done something.
                self.acts.remove(&other.id);
                continue;
            }
            // The server told what was heard before someone came into sight.
            let is_new = last.iter().all(|before| before.id != other.id);
            let told = if is_new {
                tick_time(snapshot.tick)
            } else {
                shown
            };
            let acts = self.acts.entry(other.id).or_insert_with(|| Doings {
                told,
                ..Doings::default()
            });
            let (act, begun) = (other.doing.act, tick_time(other.doing.begun));
            match is_new {
                true => acts.acts.begin(act, begun),
                false => acts.begin(act, begun, shown),
            }
        }
    }

    /// Forgets players who are not in the newest snapshot. What they did until then is
    /// still to be heard, because they are shown a moment in the past.
    fn lose_sight(&mut self, now: Duration, others: &[Other]) {
        let movers = self.movers.view(self.left(now));
        let is_seen = |id: &u8| others.iter().any(|other| other.id == *id);
        for (id, track) in self.others.extract_if(.., |id, _| !is_seen(id)) {
            let place = |time| between(&track, time, &movers).map(|figure| figure.position);
            for (when, maker, _) in &mut self.steps {
                if matches!(maker, Maker::Player(player) if *player == id)
                    && let Some(place) = place(*when)
                {
                    *maker = Maker::Unseen(place);
                }
            }
            let Some(last) = track.back() else { continue };
            if let (Some(mut acts), Some(place)) = (self.acts.remove(&id), place(last.time)) {
                let sounds = acts.take(&self.set, last.time).into_iter();
                let sounds = sounds.map(|sound| (last.time, Maker::Unseen(place), sound));
                remember(&mut self.steps, sounds);
            }
        }
    }

    /// Whether the step of a player at this tick is known from the snapshots.
    fn has_followed(&self, player: u8, tick: u32) -> bool {
        let mut followed = self.followed.iter();
        followed.any(|(id, [after, upto])| *id == player && (after + 1..=*upto).contains(&tick))
    }

    fn track(&mut self, now: Duration, tick: u32, others: &[Other]) {
        /// The server repeats steps for less, in ticks.
        const REPEATED: u32 = TICKS_PER_SECOND;
        let is_old = |(_, [_, upto]): &mut (u8, [u32; 2])| tick - *upto > REPEATED;
        while self.followed.pop_front_if(is_old).is_some() {}
        let before = self.seen.back().map_or(0, |(tick, _)| *tick);
        let time = tick_time(tick);
        let clock = time - now.as_secs_f64();
        if self.player.is_none() || (clock - self.clock).abs() > 0.25 {
            self.clock = clock;
        } else {
            // Packets arrive unevenly, so follow the average.
            self.clock += (clock - self.clock) * 0.1;
        }
        for other in others {
            let riding = other.riding.map(usize::from);
            let riding = riding.and_then(|mover| Some((mover, self.movers.pose(mover)?)));
            let track = self.others.entry(other.id).or_default();
            if track.len() == 32 {
                track.pop_front();
            }
            let animations = match track.back() {
                Some(last) => {
                    self.followed.push_back((other.id, [before, tick]));
                    last.animations.next(other.stride, time)
                }
                None => Animations::new(&self.set, other.stride, time),
            };
            remember(&mut self.steps, events(&animations, other.id));
            track.push_back(Seen {
                time,
                player: *other,
                riding,
                animations,
                limp: None,
            });
        }
    }
}

impl Predicted {
    /// Begins an action with a command, before the server says so.
    fn foretell(&mut self, action: u8, command: u32) {
        let last = self.acts.acts.last().map(|(act, _)| act);
        let number = last.unwrap_or_default().number.wrapping_add(1);
        let time = self.times.1;
        self.acts.begin(Act { action, number }, time, time);
        self.foretold = Some(command);
    }

    /// The server says what this player did last, until this command.
    fn hear(&mut self, act: Act, time: f64, command: u32) {
        let is_new = act != std::mem::replace(&mut self.told, act);
        if let Some(foretold) = self.foretold {
            // The server can run it a little later than expected.
            if command < foretold || !is_new && command < foretold + SAME {
                return;
            }
            self.foretold = None;
            let last = self.acts.acts.last().map(|(act, _)| act.action);
            if last == Some(act.action) {
                self.acts.acts.renumber(act.number);
                return;
            }
        }
        self.acts.begin(act, time, self.times.1);
    }

    fn eye_of(state: &PlayerState) -> Vec3 {
        state.position + Vec3::Z * state.eye_height()
    }

    /// After a tick: glide over steps and into a crouch instead of jumping.
    fn advance_view(&mut self, before: &PlayerState) {
        let after = &self.state;
        let climbed = (after.position.z - before.position.z).abs();
        let stepped = before.on_ground && after.on_ground && climbed > STEP;
        let eye = Self::eye_of(after);
        if stepped || before.ducked != after.ducked {
            let height = Self::eye_of(before).z;
            self.eye.correct(eye.with_z(height), eye);
        }
        // Ducking in the air pulls up the feet.
        if stepped || (before.ducked != after.ducked && climbed > STEP) {
            let feet = after.position;
            self.feet.correct(feet.with_z(before.position.z), feet);
        }
        self.eye.advance(eye);
        self.feet.advance(after.position);
    }

    /// The server put the player there, and nobody sees a way to there.
    fn appear(&mut self, state: PlayerState) {
        self.eye = Glide::new(Self::eye_of(&state));
        self.feet = Glide::new(state.position);
        self.state = state;
    }

    /// The server disagreed: be there at once, but let the view follow gently. Returns
    /// whether that was too far for the view.
    fn correct(&mut self, state: PlayerState) -> bool {
        let (before, after) = (Self::eye_of(&self.state), Self::eye_of(&state));
        self.feet.correct(self.state.position, state.position);
        self.state = state;
        if before.distance(after) > 0.001 {
            tracing::debug!(metres = before.distance(after), "position corrected");
        }
        self.eye.correct(before, after)
    }
}
