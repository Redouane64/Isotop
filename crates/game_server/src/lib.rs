// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server decides everything. Clients only say which keys they press.

mod abuse;
mod bodies;
mod bursts;
mod cheats;
mod connection;
mod control;
mod delay;
mod downloads;
mod effects;
mod falling;
mod flights;
mod gone;
mod introduction;
mod items;
mod known;
mod lamps;
mod lights;
mod luggage;
mod marks;
mod moderation;
mod movers;
mod mutes;
mod next_map;
mod ongoing;
mod orders;
mod outbox;
mod passwords;
mod recording;
mod replaying;
mod rows;
mod saving;
mod sharing;
mod showing;
mod sight;
mod sightlines;
mod sounds;
mod steps;
mod talk;
mod told;
mod tumbling;
mod used;

use abuse::{Dropped, Wave};
use animations::{Act, Acts, AnimationSet};
use assets::Live;
use bodies::ToldBodies;
use bursts::Bursts;
use cheats::Cheats;
use connection::{Connection, Report};
use debug_shapes::Board;
use delay::Delay;
use downloads::Downloads;
use effects::Effects;
use falling::Falling;
use flights::Flights;
use game_shared::gait::{Footing, Gait};
use game_shared::health::Types;
use game_shared::protocol::*;
use game_shared::seen::Seen;
use game_shared::{
    Figure, MAX_REWIND, TICK_SECONDS, TICKS_PER_SECOND, TICKS_PER_SNAPSHOT, USE_REACH, tick_time,
};
use glam::Vec3;
use gone::AllGone;
use hitboxes::{Body as PlayerBody, Hit};
use introduction::Introduction;
use item_scripts::{ItemScripts, ItemState};
use known::{Known, Sent};
use lamps::{Switches, ToldLamps};
use lights::Lights;
use luggage::AllLuggage;
use map_api::Map;
use map_visibility::Visibility;
use marks::Marks;
use moderation::Moderation;
use movers::{Moved, Movers};
use net_api::limit::{Allowance, Limit, Rate, owner};
use net_api::{MAX_PACKET, Transport};
use orders::Orders;
use outbox::Outbox;
use paths::Paths;
use physics_api::{Bounds, Command, Motion, Physics, PlayerState, Way};
use recording::Recorder;
use recordings::Event;
use replaying::{NOBODY, Replay};
use rows::{RowNews, Rows};
use saving::Newcomer;
use sharing::Sharing;
use showing::Showing;
use sight::{Target, figure, targets, trace_targets};
use sightlines::{Sightlines, Someone};
use siphasher::sip::SipHasher24;
use sounds::Sounds;
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::f32::consts::FRAC_PI_2;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;
use steps::Unseen;
use talk::{Gone, Talk};
use told::Told;
use world::{
    Actions, Ask, Body, EntityId, EntityType, EntityTypes, Item, MAX_PUSH, MapEntity, MapWarnings,
    PlayerId, PlayerName, ScreenPlace, ScreenText, SharedPhysics, SoundArea, Strength, Track,
    World,
};

pub use downloads::Download;
pub use items::ItemLuggage;
pub use moderation::{Ban, BanError, PlayerInfo, TextError};
pub use orders::Order;
pub use recording::{About, RecordError};
pub use replaying::{Difference, Differs, Progress, ReplayError, doubts};
pub use saving::{SaveError, Traveler, Traveling};
pub use used::Used;

/// A client that stays silent for this long is gone.
const TIMEOUT: Duration = Duration::from_secs(10);
/// Without an update for this long, the server itself was stopped, and nobody could be heard
/// meanwhile. That time is not held against the players.
const PAUSE: Duration = Duration::from_secs(1);
/// A challenge is good for at least one of these and at most two.
const TOKEN_LIFETIME: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// Packets handled in one update. The rest waits, so that a flood cannot stop
/// the world.
const MAX_PACKETS: usize = 2048;
/// After a pause, the world skips ahead instead of rushing through more ticks.
const MAX_CATCH_UP: u32 = 10;
/// How far from the look the use key still finds something: 45 degrees, as in
/// Half-Life. This is the cosine.
const USE_AIM: f32 = 0.7;
/// How many things near the look are checked for walls in front of them.
const USE_CHOICES: usize = 8;
/// Commands waiting for their tick. More than this only adds delay.
const MAX_QUEUE: usize = 16;
/// Every tick lets a client run one command, and a little more so that clocks
/// may differ slightly. What it does not use is saved up to a limit, to make up
/// for packets that come in bunches. This is what stops a client from moving
/// faster by sending more commands.
const CREDIT_PER_TICK: u32 = 102;
const COMMAND_COST: u32 = 100;
const MAX_CREDIT: u32 = 8 * COMMAND_COST;
/// Snapshots after which to forget where a player was. One more than the time that a
/// look can go back, because both ends count.
const REMEMBERED: usize =
    (MAX_REWIND * TICKS_PER_SECOND as f64) as usize / TICKS_PER_SNAPSHOT as usize + 1;
/// A real client stops long before it is this many commands ahead, which is 10
/// seconds.
const MAX_AHEAD: u32 = 10 * TICKS_PER_SECOND;
/// Input packets of one player. A real client sends one for every tick.
const INPUTS: Rate = Rate {
    burst: 120.0,
    per_second: 2.0 * TICKS_PER_SECOND as f32,
};
/// Answers to greetings, whose address may be forged. A client that waits sends
/// about 3 per second.
const GREETINGS: Rate = Rate {
    burst: 32.0,
    per_second: 10.0,
};
const ALL_GREETINGS: Rate = Rate {
    burst: 1000.0,
    per_second: 10_000.0,
};
/// Joins from addresses that are confirmed.
const JOINS: Rate = Rate {
    burst: 16.0,
    per_second: 1.0,
};
const ALL_JOINS: Rate = Rate {
    burst: 64.0,
    per_second: 32.0,
};
/// Unless the program chose another number, one address may take half of the places,
/// but at least this many, so that friends behind one router can play together.
const MIN_PLACES_PER_ADDRESS: usize = 4;
/// Whoever joins gets snapshots for this long before any input has arrived, so
/// that the game starts at once. Longer would let a repeated old packet send
/// someone a stream of them.
const HEAD_START: Duration = Duration::from_secs(1);
/// Someone heard from this lately is still playing.
const ACTIVE: Duration = Duration::from_secs(2);
/// Dropping more packets than this in one update means a flood. The system only
/// keeps a few hundred, or a handful of large ones, so for a while the server
/// then looks more often, or it would lose those of the players.
const FLOOD: usize = 2;
const FLOOD_WATCH: Duration = Duration::from_secs(1);
const FLOOD_WAIT: Duration = Duration::from_millis(1);

pub struct Config<'a> {
    pub map: &'a Map,
    pub map_name: String,
    /// From `game_shared::checksum`.
    pub map_checksum: u64,
    pub max_players: usize,
    /// What the entities of the map can be.
    pub entity_types: EntityTypes,
}

#[derive(Debug)]
pub enum SetupError {
    MaxPlayers,
    MapName,
    NoSpawn,
    Random(getrandom::Error),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MaxPlayers => write!(f, "the number of players must be from 1 to {MAX_PLAYERS}"),
            Self::MapName => write!(f, "the map's name is longer than {MAX_NAME} bytes"),
            Self::NoSpawn => write!(f, "the map has no spawn"),
            Self::Random(e) => write!(f, "the system has no random numbers: {e}"),
        }
    }
}

impl std::error::Error for SetupError {}

/// Where a player can begin, and how they look then.
#[derive(Clone, Copy)]
struct Start {
    position: Vec3,
    yaw: f32,
    pitch: f32,
}

struct Player {
    /// For the logic of the world, which never sees an address.
    id: PlayerId,
    /// For people and their games. It stays the same on the next maps, and nobody else gets
    /// it.
    number: u32,
    address: SocketAddr,
    nonce: u64,
    session: u64,
    /// The sessions with which they claimed what belongs to them from the last map, or none.
    claimed: Vec<u64>,
    /// Nobody else here has it.
    name: PlayerName,
    /// The one that they asked for.
    wanted: Option<PlayerName>,
    state: PlayerState,
    yaw: f32,
    pitch: f32,
    /// As in `Snapshot`. It is part of `yaw`, but not of the commands.
    turned: f32,
    /// As in `Snapshot`.
    tilt: Option<(u8, Angle)>,
    /// The tick of the last tilt, and the first command that was given with it in mind, or
    /// else `u32::MAX`.
    tilted: u32,
    knows_tilt: u32,
    /// How fast the player wants to go forward and to the right, as in a command.
    walk: [i8; 2],
    /// The game's own actions, with short presses too, and those of the last command.
    actions: Actions,
    actions_held: u16,
    /// Using something needs a new press.
    use_held: bool,
    /// What the player pressed and still holds.
    using: Option<EntityId>,
    /// What the last press reached, until a program asks.
    used: Option<Used>,
    /// Commands that have arrived but not run, oldest first.
    queue: VecDeque<(u32, Given)>,
    last_received: u32,
    last_run: u32,
    /// The moment at which this player saw the others at the last command that ran, in
    /// seconds.
    view: f64,
    credit: u32,
    joined: Duration,
    last_heard: Duration,
    /// Input has arrived.
    playing: bool,
    inputs: Allowance,
    cheats: Cheats,
    talk: Talk,
    rows: Rows,
    delay: Delay,
    /// What logic knows of it, in milliseconds.
    listed_delay: u16,
    connection: Connection,
    showing: Showing,
    /// The tick at which they were told the delays of all players.
    delays_told: u32,
    /// How others saw this player in the last snapshots, oldest first.
    track: Rc<VecDeque<Seen>>,
    /// `None` until the first snapshot.
    gait: Option<Gait>,
    /// As in `Other`.
    jumps: u8,
    /// What the player does on top of moving. It begins with a snapshot, because
    /// clients know nothing about the ticks in between.
    acts: Acts,
    known: Known,
    unseen: Unseen,
    texts: Told<Vec<(ScreenPlace, ScreenText)>>,
    items: Told<Held>,
    music: Told<Option<Track>>,
    lamps: ToldLamps,
    strengths: Told<Vec<Strength>>,
    lights: Told<Vec<SeenLight>>,
    ongoing: Told<Vec<SeenOngoing>>,
    sound_areas: Told<Vec<(u32, SoundArea)>>,
    bodies: ToldBodies,
    outbox: Outbox,
    /// Of what the player holds, if that has a script.
    item: Option<ItemState>,
    /// How often the player got or lost what they hold. It starts again after 255.
    takings: u8,
}

/// What everyone holds, and `Player::takings`, as in `ToClient::Items`.
type Held = (Vec<(u8, Item)>, u8);

/// What a line hit first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerHit {
    pub player: PlayerId,
    pub hit: Hit,
}

pub struct Server {
    transport: Box<dyn Transport>,
    /// The world only looks around in it.
    physics: SharedPhysics,
    world: World,
    movers: Movers,
    falling: Falling,
    lamps: Switches,
    /// Those of forces and currents.
    flows: Switches,
    lights: Lights,
    sounds: Sounds,
    effects: Effects,
    item_scripts: ItemScripts,
    flights: Flights,
    bursts: Bursts,
    marks: Marks,
    sharing: Sharing,
    /// `None` if everyone sees everyone.
    sightlines: Option<Sightlines>,
    /// What a line can hit of players.
    body: Arc<PlayerBody>,
    /// Where `body` comes from, and which version of it that is.
    look: Option<(Live<hitboxes::Player>, u64)>,
    spawns: Vec<Start>,
    next_spawn: usize,
    /// Where those with these names begin instead.
    own_starts: Vec<(PlayerName, Start)>,
    /// Whoever joins next goes on as this player. The world waits for them.
    expected: Option<Newcomer>,
    /// For people.
    name: String,
    map_name: String,
    map_checksum: u64,
    /// Of the entities of the map.
    types: Arc<Types>,
    /// Makes tokens that nobody else can.
    secret: [u8; 16],
    players: Vec<Option<Player>>,
    gone: AllGone,
    /// Of those who have not come back since the map changed.
    luggage: AllLuggage,
    /// How many have ever joined on this map.
    joined: u64,
    /// The last number that a player got, on this map or an earlier one.
    numbered: u32,
    /// A player wrote something since the last tick.
    has_said: bool,
    /// Those who left last.
    left: VecDeque<Gone>,
    greetings: Limit,
    joins: Limit,
    moderation: Moderation,
    introduction: Introduction,
    allows_cheats: bool,
    /// Whether it keeps what presses of the use key reached: see [`Server::explain_use`].
    explains_use: bool,
    /// The shapes of all views that players ask for.
    board: Board,
    downloads: Downloads,
    orders: Orders,
    malformed: u64,
    wave: Wave,
    flood_until: Duration,
    tick: u32,
    now: Duration,
    /// When the next tick is due. `None` until the first update.
    next_tick: Option<Duration>,
    /// Of the random numbers of the world.
    seed: u64,
    recorder: Recorder,
    replay: Option<Replay>,
}

impl Server {
    pub fn new(
        transport: Box<dyn Transport>,
        physics: physics_api::Backend,
        config: Config,
    ) -> Result<Self, SetupError> {
        if !(1..=MAX_PLAYERS).contains(&config.max_players) {
            return Err(SetupError::MaxPlayers);
        }
        if config.map_name.len() > MAX_NAME {
            return Err(SetupError::MapName);
        }
        if config.map.spawns.is_empty() {
            return Err(SetupError::NoSpawn);
        }
        let mut secret = [0; 16];
        getrandom::fill(&mut secret).map_err(SetupError::Random)?;
        let mut password_key = [0; 16];
        getrandom::fill(&mut password_key).map_err(SetupError::Random)?;
        let mut world = World::new(config.entity_types, TICK);
        let seed = getrandom::u64().map_err(SetupError::Random)?;
        world.seed_random(seed);
        create_entities(&mut world, config.map);
        let shared: SharedPhysics = Rc::new(RefCell::new((physics.create)(config.map)));
        world.set_physics(shared.clone());
        let flows = Switches::new(&world, config.map, config.map.flows());
        // Who switches them says only in the first step how strong they are. Until then they move
        // nothing.
        let strength = |id: &Option<EntityId>| if id.is_some() { 0.0 } else { 1.0 };
        let strengths: Vec<f32> = flows.0.iter().map(strength).collect();
        shared.borrow_mut().set_strengths(&strengths);
        let spawns = config.map.spawns.iter().map(|spawn| Start {
            position: spawn.position,
            yaw: spawn.yaw,
            pitch: 0.0,
        });
        tracing::info!(
            map = config.map_name,
            max_players = config.max_players,
            physics = physics.name,
            "server ready"
        );
        Ok(Self {
            movers: Movers::new(&world),
            falling: Falling::default(),
            lamps: Switches::new(&world, config.map, config.map.switched()),
            flows,
            lights: Lights::default(),
            sounds: Sounds::default(),
            effects: Effects::default(),
            item_scripts: ItemScripts::default(),
            flights: Flights::default(),
            bursts: Bursts::default(),
            marks: Marks::default(),
            sharing: Sharing::default(),
            transport,
            physics: shared,
            world,
            sightlines: None,
            body: Arc::default(),
            look: None,
            spawns: spawns.collect(),
            next_spawn: 0,
            own_starts: Vec::new(),
            expected: None,
            name: String::new(),
            map_name: config.map_name,
            map_checksum: config.map_checksum,
            types: Arc::new(Types::of(config.map)),
            secret,
            players: (0..config.max_players).map(|_| None).collect(),
            gone: AllGone::default(),
            luggage: AllLuggage::default(),
            joined: 0,
            numbered: 0,
            has_said: false,
            left: VecDeque::new(),
            greetings: Limit::new(GREETINGS, ALL_GREETINGS),
            joins: Limit::new(JOINS, ALL_JOINS),
            moderation: Moderation::new(password_key),
            introduction: Introduction::default(),
            allows_cheats: false,
            explains_use: false,
            board: Board::default(),
            downloads: Downloads::default(),
            orders: Orders::new(secret),
            malformed: 0,
            wave: Wave::default(),
            flood_until: Duration::ZERO,
            tick: 0,
            now: Duration::ZERO,
            next_tick: None,
            seed,
            recorder: Recorder::default(),
            replay: None,
        })
    }

    /// From now on, players are told nothing about others who are behind walls. `reach` is
    /// how far their cameras can be from their eyes, in metres. If it isn't finite,
    /// everyone sees everyone, as without this.
    pub fn hide_unseen(&mut self, visibility: Visibility, reach: f32) {
        self.sightlines = Some(Sightlines::new(visibility, reach));
    }

    /// Says what the players look like. Until then, they are simple figures.
    pub fn set_player_body(&mut self, body: impl Into<Arc<PlayerBody>>) {
        self.stop_recording_changed();
        let old = std::mem::replace(&mut self.body, body.into());
        self.refit_ragdolls(&old);
        for player in self.players.iter_mut().flatten() {
            player.acts.forget();
            if let Some(gait) = &mut player.gait {
                gait.use_set(self.body.animations());
            }
        }
    }

    /// The same, and it changes with its files.
    pub fn follow_player(&mut self, look: Live<hitboxes::Player>) {
        self.look = Some((look, 0));
        self.refresh();
    }

    fn refresh(&mut self) {
        let look = self.look.as_mut();
        if let Some(new) = look.and_then(|(look, seen)| look.changed(seen)) {
            self.set_player_body(Arc::clone(&new.body));
        }
    }

    /// The names of the actions that only the game knows, for logic and the clients. Call
    /// this before anyone joins.
    pub fn set_actions(&mut self, names: impl IntoIterator<Item = String>) {
        self.world.set_actions(names.into_iter().collect());
    }

    /// Sets a rule for the scripts of the game, or forgets it: see
    /// [`World::set_rule`](world::World::set_rule).
    pub fn set_rule(
        &mut self,
        name: &str,
        value: Option<world::Value>,
    ) -> Result<(), world::Error> {
        self.world.set_rule(name, value.clone())?;
        self.recorder.add(|| Event::Rule {
            name: name.into(),
            value,
        });
        Ok(())
    }

    /// Lets the first player look from here, or stand on the floor if that is less than
    /// their height below. Returns whether there is room; if not, nothing changes.
    pub fn start_first(&mut self, eye: Vec3, yaw: f32, pitch: f32) -> bool {
        let start = self.start_at(eye, yaw, pitch);
        if let Some(start) = start {
            self.spawns.insert(0, start);
            self.recorder.add(|| Event::Start { eye, yaw, pitch });
        }
        start.is_some()
    }

    /// The same for whoever joins with this name. They appear at a spawn if someone is in the
    /// way then. A recording can't contain this, and ends.
    pub fn start_named(&mut self, name: PlayerName, eye: Vec3, yaw: f32, pitch: f32) -> bool {
        let Some(start) = self.start_at(eye, yaw, pitch) else {
            return false;
        };
        self.stop_recording_changed();
        self.own_starts.retain(|(other, _)| *other != name);
        self.own_starts.push((name, start));
        true
    }

    fn start_at(&self, eye: Vec3, yaw: f32, pitch: f32) -> Option<Start> {
        let is_in_map = eye.abs().max_element() <= map_api::MAX_COORDINATE;
        if !is_in_map || eye.is_nan() || !yaw.is_finite() || !pitch.is_finite() {
            return None;
        }
        let physics = self.physics.borrow();
        let down = Vec3::NEG_Z * PlayerState::at(eye).eye_height();
        let floor = physics.trace(eye, down);
        let position = eye + down * floor.map_or(1.0, |floor| floor.share);
        let has_room = physics.check_start(position).is_ok();
        has_room.then_some(Start {
            position,
            yaw,
            pitch: pitch.clamp(-FRAC_PI_2, FRAC_PI_2),
        })
    }

    /// Lets the logic of the world get the same random numbers each time. Call it before
    /// anything else happens.
    pub fn seed_random(&mut self, seed: u64) {
        self.seed = seed;
        self.world.seed_random(seed);
    }

    /// Every player as others will see them, at the time of the last snapshot,
    /// which is less than two ticks ago. Clients know nothing about the ticks in
    /// between, so this is also what a look finds.
    pub fn figures(&self) -> impl Iterator<Item = (PlayerId, Figure)> {
        let time = tick_time(self.tick - self.tick % TICKS_PER_SNAPSHOT);
        self.figures_at(time, |seen| {
            (seen.player.position, seen.player.yaw.radians())
        })
    }

    fn figures_at(
        &self,
        time: f64,
        carried: impl Fn(&Seen) -> (Vec3, f32),
    ) -> impl Iterator<Item = (PlayerId, Figure)> {
        self.players.iter().flatten().filter_map(move |player| {
            let held = self.world.held(player.id);
            let (track, acts) = (&player.track, &player.acts);
            let figure = figure(&self.body, track, acts, held, time, &carried)?;
            Some((player.id, figure))
        })
    }

    /// The first player on the straight way from `from` to `to`, among
    /// [`Self::figures`]. Walls are not in the way. `except` is who looks.
    pub fn trace_players(
        &self,
        from: Vec3,
        to: Vec3,
        except: Option<PlayerId>,
    ) -> Option<PlayerHit> {
        let others = self.figures().filter(|(id, _)| Some(*id) != except);
        let physics = self.physics.borrow();
        trace_targets(
            &self.body,
            &targets(others),
            Some(physics.as_ref()),
            from,
            to,
        )
    }

    /// The same, but with the others where this player saw them at the last command
    /// that ran, at most `MAX_REWIND` ago. So a line hits what the player aimed at,
    /// however long packets take. `None` also if there is no such player.
    pub fn trace_players_as_seen_by(
        &self,
        player: PlayerId,
        from: Vec3,
        to: Vec3,
    ) -> Option<PlayerHit> {
        let mut players = self.players.iter().flatten();
        let view = players.find(|p| p.id == player)?.view;
        let targets = self.targets_as_seen(player, view);
        let physics = self.physics.borrow();
        trace_targets(&self.body, &targets, Some(physics.as_ref()), from, to)
    }

    /// The others where this player saw them at `view`.
    fn targets_as_seen(&self, player: PlayerId, view: f64) -> Vec<Target> {
        // Clients show movers where they are when the command runs, and those on
        // them there too.
        let pose = |mover| self.movers.pose(mover).unwrap_or_default();
        let figures = self.figures_at(view, |seen| seen.carried(pose));
        targets(figures.filter(|(id, _)| *id != player))
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    /// The name of the map, and the checksum of its file.
    pub fn map(&self) -> (&str, u64) {
        (&self.map_name, self.map_checksum)
    }

    pub fn player_count(&self) -> usize {
        self.players.iter().flatten().count()
    }

    /// How many packets made no sense and were dropped.
    pub fn malformed_packets(&self) -> u64 {
        self.malformed
    }

    /// Handles what has arrived and runs the ticks that are due. `now` counts
    /// from any fixed moment. Returns how long to wait before the next call, which
    /// is until the next tick, or less during a flood or download and after logic has asked
    /// the program for something: see [`take_asks`](Self::take_asks).
    pub fn update(&mut self, now: Duration) -> Duration {
        let _time = measurements::time("game_server");
        let stopped = now.saturating_sub(self.now).saturating_sub(PAUSE);
        for player in self.players.iter_mut().flatten() {
            player.last_heard += stopped;
        }
        self.now = now;
        self.downloads.start_update();
        for player in self.players.iter_mut().flatten() {
            player.connection.meter.update(now);
        }
        self.refresh();
        self.update_introduction();
        if self.receive() > FLOOD {
            self.flood_until = now + FLOOD_WATCH;
        }
        self.drop_silent();
        self.drop_old_luggage();
        self.wave.report_if_over(now);
        let mut next = self.next_tick.unwrap_or(now);
        if now > next + TICK * MAX_CATCH_UP {
            tracing::warn!(late = ?(now - next), "the server cannot keep up");
            next = now;
        }
        if self.expected.is_some() && self.replay.is_none() {
            next = now + TICK;
        }
        while next <= now {
            let asked = self.world.asks().len();
            if !self.feed() {
                next = now + TICK;
                break;
            }
            self.run_tick();
            self.finish_tick();
            next += TICK;
            if self.world.asks().len() > asked {
                // Before anything else happens. The next call makes up for it.
                break;
            }
        }
        self.next_tick = Some(next);
        measurements::set(measurements::ENTITIES, self.world.count() as u64);
        let flood_wait = (now < self.flood_until).then_some(FLOOD_WAIT);
        let waits = [flood_wait, self.downloads.pause()];
        let wait = next.saturating_sub(now);
        waits.into_iter().flatten().fold(wait, Duration::min)
    }

    /// When the next tick is due, by the clock of [`update`](Self::update). `None` before the
    /// first one.
    pub fn next_tick(&self) -> Option<Duration> {
        self.next_tick
    }

    /// Lets changed types, such as those of a changed script, take the place of those with
    /// their names, or adds them. See [`World::change_type`].
    pub fn change_entity_types(&mut self, types: Vec<EntityType>) {
        self.stop_recording_changed();
        for entity_type in types {
            if let Err(error) = self.world.change_type(entity_type) {
                tracing::warn!(%error, "a type of entity stays as it was");
            }
        }
    }

    /// What logic asks the program to do, such as saving the game. Call it after each
    /// [`update`](Self::update), which ends right after the step that asked.
    pub fn take_asks(&mut self) -> Vec<Ask> {
        self.world.take_asks()
    }

    /// Tells everyone that the server is closing.
    pub fn close(&mut self) {
        self.dismiss_watcher();
        for index in 0..self.players.len() {
            self.dismiss(index, Farewell::Stopped);
        }
        self.wave.report();
    }

    fn send(&mut self, to: SocketAddr, message: &ToClient) {
        self.send_packet(to, &message.encode());
    }

    fn send_packet(&mut self, to: SocketAddr, packet: &[u8]) {
        if to == NOBODY {
            return;
        }
        if self.transport.send(to, packet).is_err() {
            self.wave.count(Dropped::Unsent, self.now);
        }
    }

    /// Returns how many packets it dropped.
    fn receive(&mut self) -> usize {
        let mut buffer = [0; MAX_PACKET + 1];
        let mut dropped = 0;
        for _ in 0..MAX_PACKETS {
            let (size, from) = match self.transport.receive(&mut buffer) {
                Ok(Some(received)) => received,
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, "receiving failed");
                    break;
                }
            };
            let result = match ToServer::decode(&buffer[..size]) {
                Ok(message) => {
                    self.count_arrived(from, &message, size);
                    self.handle(from, message)
                }
                Err(Invalid::OtherVersion { nonce }) => {
                    let reason = Refusal::Version;
                    self.greet(from, &ToClient::Refused { nonce, reason })
                }
                Err(Invalid::Malformed) => {
                    self.malformed += 1;
                    Err(Dropped::Malformed)
                }
            };
            if let Err(reason) = result {
                self.wave.count(reason, self.now);
                dropped += 1;
            }
        }
        dropped
    }

    fn handle(&mut self, from: SocketAddr, message: ToServer) -> Result<(), Dropped> {
        let message = match &self.replay {
            Some(_) => match self.handle_watcher(from, message)? {
                Some(message) => message,
                None => return Ok(()),
            },
            None => message,
        };
        match message {
            ToServer::Hello { nonce } => {
                let token = self.token(from, nonce, self.token_period());
                self.greet(from, &ToClient::Challenge { nonce, token })
            }
            ToServer::Join {
                nonce,
                token,
                password,
                name,
                previous,
            } => {
                self.check_token(from, nonce, token)?;
                self.join(from, nonce, &password, name, previous)
            }
            ToServer::Talk {
                session,
                heard,
                listed,
                ask,
            } => self.talk(from, session, [heard, listed], ask),
            // Nor is this.
            ToServer::Show { session, views } => self.show(from, session, views),
            // It is no input, so whoever only sends these is silent.
            ToServer::Report {
                session,
                sent,
                lost,
                corrections,
                farthest,
            } => {
                let Ok(index) = self.find(from, session) else {
                    return self.say_goodbye_again(from, session);
                };
                let Some(player) = &mut self.players[index] else {
                    return Err(Dropped::Unknown);
                };
                let report = Report {
                    sent,
                    lost,
                    corrections,
                    farthest,
                };
                player.connection.take_report(report, self.now)
            }
            ToServer::Administer {
                nonce,
                token,
                number,
                password,
                order,
            } => {
                self.check_token(from, nonce, token)?;
                self.administer((from, nonce), number, &password, order)
            }
            ToServer::AskOffer { nonce, token } => {
                self.check_token(from, nonce, token)?;
                self.answer_offer(from, nonce)
            }
            ToServer::Fetch {
                nonce,
                token,
                id,
                first,
                wanted,
            } => {
                self.check_token(from, nonce, token)?;
                self.fetch(from, nonce, id, first, wanted)
            }
            ToServer::Input {
                session,
                seen,
                last,
                commands,
            } => {
                let Ok(index) = self.find(from, session) else {
                    return self.say_goodbye_again(from, session);
                };
                let Some(player) = &mut self.players[index] else {
                    return Err(Dropped::Unknown);
                };
                if !player.inputs.take(INPUTS, self.now) {
                    return Err(Dropped::Excessive);
                }
                let before = player.last_received;
                player.accept(last, commands)?;
                for &(number, given) in player.queue.iter().filter(|(n, _)| *n > before) {
                    self.recorder.add(|| Event::Command {
                        place: index as u8,
                        number,
                        given,
                    });
                }
                if player.confirm_tilt(seen, last) {
                    self.recorder.add(|| Event::KnowsPitch {
                        place: index as u8,
                        number: last,
                    });
                }
                player.known.confirm(seen);
                player.delay.confirm(seen, self.now);
                player.last_heard = self.now;
                player.playing = true;
                Ok(())
            }
            ToServer::Cheat {
                session,
                number,
                cheat,
            } => {
                let Ok(index) = self.find(from, session) else {
                    return self.say_goodbye_again(from, session);
                };
                let Some(mut player) = self.players[index].take() else {
                    return Err(Dropped::Unknown);
                };
                let result = player.cheats.accept(number, cheat, self.now);
                if let (Ok(None), Some(cheat)) = (&result, &player.cheats.waiting) {
                    self.recorder.add(|| Event::Cheat {
                        place: index as u8,
                        cheat: cheat.clone(),
                    });
                }
                if let Ok(Some(answer)) = result {
                    self.answer_cheat(&mut player, answer);
                }
                self.players[index] = Some(player);
                result.map(|_| ())
            }
            ToServer::Bye { session } => {
                let index = self.find(from, session)?;
                self.remove(index, "left");
                Ok(())
            }
        }
    }

    /// Answers someone whose address may be forged. The limit keeps the server
    /// from bothering whoever really has that address.
    fn greet(&mut self, to: SocketAddr, answer: &ToClient) -> Result<(), Dropped> {
        if !self.greetings.take(to.ip(), self.now) {
            return Err(Dropped::Excessive);
        }
        self.send(to, answer);
        Ok(())
    }

    /// For someone who may not know yet that the next map has come.
    fn say_goodbye_again(&mut self, to: SocketAddr, session: u64) -> Result<(), Dropped> {
        if self.gone.hear(to, session, self.now)? {
            let reason = Farewell::NextMap;
            self.send(to, &ToClient::Bye { session, reason });
        }
        Ok(())
    }

    /// Both must match: the session cannot be guessed, and the address was checked.
    fn find(&self, address: SocketAddr, session: u64) -> Result<usize, Dropped> {
        let index = self.players.iter().position(|p| {
            p.as_ref()
                .is_some_and(|p| p.address == address && p.session == session)
        });
        index.ok_or(Dropped::Unknown)
    }

    fn token_period(&self) -> u64 {
        self.now.as_secs() / TOKEN_LIFETIME.as_secs()
    }

    /// Proves that whoever sends it back receives packets at this address.
    fn token(&self, address: SocketAddr, nonce: u64, period: u64) -> u64 {
        let mut hasher = SipHasher24::new_with_key(&self.secret);
        (address, nonce, period).hash(&mut hasher);
        hasher.finish()
    }

    fn check_token(&self, from: SocketAddr, nonce: u64, token: u64) -> Result<(), Dropped> {
        let period = self.token_period();
        let valid = [Some(period), period.checked_sub(1)]
            .into_iter()
            .flatten()
            .any(|period| self.token(from, nonce, period) == token);
        match valid {
            true => Ok(()),
            false => Err(Dropped::Unknown),
        }
    }

    /// For someone whose token is valid.
    fn join(
        &mut self,
        from: SocketAddr,
        nonce: u64,
        password: &str,
        name: Option<PlayerName>,
        previous: Option<u64>,
    ) -> Result<(), Dropped> {
        let mut players = self.players.iter();
        let same_address = players.position(|p| p.as_ref().is_some_and(|p| p.address == from));
        let same = same_address.and_then(|index| self.players[index].as_ref());
        let waiting = same.filter(|p| p.nonce == nonce && !p.playing);
        // Our welcome was lost.
        let welcome_again = waiting.map(|p| (p.session, [p.yaw - p.turned, p.pitch]));
        let active = |p: &Player| self.now.saturating_sub(p.last_heard) < ACTIVE;
        if welcome_again.is_none() && same.is_some_and(|p| p.nonce == nonce || active(p)) {
            return Err(Dropped::Unknown); // An old packet, repeated.
        }
        // Only now, so that forged and old packets cannot use up someone's joins.
        if !self.joins.take(from.ip(), self.now) {
            return Err(Dropped::Excessive);
        }
        if let Some((session, look)) = welcome_again {
            self.welcome(from, nonce, session, look);
            return Ok(());
        }
        if let Some(reason) = self.turns_away((from, nonce), password) {
            self.send(from, &ToClient::Refused { nonce, reason });
            return Ok(());
        }
        if let Some(index) = same_address {
            self.remove(index, "joined again");
        }
        let free = self.players.iter().position(Option::is_none);
        let Some(index) = free.filter(|_| !self.has_enough_places(from)) else {
            let reason = Refusal::Full;
            self.send(from, &ToClient::Refused { nonce, reason });
            return Ok(());
        };
        let mut session = [0; 8];
        if let Err(error) = getrandom::fill(&mut session) {
            tracing::error!(%error, "the system has no random numbers");
            return Ok(());
        }
        let session = u64::from_le_bytes(session);
        let look = self.seat(index, (from, nonce, session), name, previous);
        tracing::info!(player = index, players = self.player_count(), "joined");
        self.welcome(from, nonce, session, look);
        Ok(())
    }

    /// Lets someone play at this place, which is free. Returns how they look. With the
    /// session that they had before the map changed, they go on as the same player.
    fn seat(
        &mut self,
        index: usize,
        (address, nonce, session): (SocketAddr, u64, u64),
        wanted: Option<PlayerName>,
        previous: Option<u64>,
    ) -> [f32; 2] {
        let newcomer = self.expected.take().unwrap_or_else(|| {
            self.joined += 1;
            Newcomer::new(
                PlayerId::from_bits(self.joined),
                self.choose_start(wanted.as_ref()),
            )
        });
        let luggage = previous.and_then(|previous| self.luggage.claim(address, previous));
        let same = luggage.as_ref().filter(|luggage| luggage.wanted == wanted);
        let name = match same {
            Some(luggage) => luggage.owner.name.clone(),
            None => self.free_name(wanted.clone()),
        };
        // A replay knows nothing of the last map, nor which names are kept for others.
        let playing = self.players.iter().flatten().map(|player| &player.name);
        let usual = talk::free_name(None, &playing.collect::<Vec<_>>());
        let has_name = wanted.is_some() || name != usual;
        let mut player = self.new_player(&newcomer, (address, nonce, session), name);
        player.wanted = wanted;
        match luggage {
            Some(luggage) => {
                let before = luggage.owner.who;
                if before.address != address {
                    self.moderation.mutes.moved(before.address, address);
                }
                player.number = before.number;
                player.claimed = luggage.sessions;
                player.talk = luggage.talk.unpack();
            }
            None => {
                self.numbered += 1;
                player.number = self.numbered;
            }
        }
        self.moderation.mutes.joined(player.someone());
        self.recorder.join(index, has_name.then_some(&player.name));
        self.players[index] = Some(player);
        self.gone.forget(address);
        [newcomer.yaw, newcomer.pitch]
    }

    fn new_player(
        &self,
        newcomer: &Newcomer,
        (address, nonce, session): (SocketAddr, u64, u64),
        name: PlayerName,
    ) -> Player {
        let item = self.unpack_item(newcomer.id, newcomer.item.as_ref());
        Player {
            id: newcomer.id,
            number: 0,
            address,
            nonce,
            session,
            claimed: Vec::new(),
            name,
            wanted: None,
            state: newcomer.state,
            yaw: newcomer.yaw,
            pitch: newcomer.pitch,
            turned: 0.0,
            tilt: None,
            tilted: 0,
            knows_tilt: 0,
            walk: newcomer.walk,
            actions: Actions::default(),
            actions_held: 0,
            acts: Acts::default(),
            use_held: newcomer.use_held,
            using: newcomer.using,
            used: None,
            queue: VecDeque::new(),
            last_received: 0,
            last_run: 0,
            view: tick_time(self.tick),
            credit: 0,
            joined: self.now,
            last_heard: self.now,
            playing: false,
            inputs: Allowance::new(INPUTS, self.now),
            cheats: Cheats::new(self.now),
            talk: Talk::new(self.now),
            rows: Rows::default(),
            delay: Delay::default(),
            listed_delay: 0,
            connection: Connection::new(self.types.clone(), self.now),
            showing: Showing::new(self.now),
            delays_told: self.tick,
            track: Rc::default(),
            gait: None,
            // Others may still remember who had this place before.
            jumps: (self.joined % 4) as u8,
            known: Known::default(),
            unseen: Unseen::default(),
            texts: Told::default(),
            items: Told::default(),
            music: Told::default(),
            lamps: ToldLamps::new(&self.lamps),
            strengths: Told::knowing(vec![Strength::default(); self.flows.0.len()]),
            lights: Told::default(),
            ongoing: Told::default(),
            sound_areas: Told::default(),
            bodies: ToldBodies::default(),
            outbox: Outbox::new(self.now),
            item,
            takings: 0,
        }
    }

    /// Whether one address, or one customer's part of IPv6, already has as many
    /// players as it may. Programs on this computer are not limited.
    fn has_enough_places(&self, address: SocketAddr) -> bool {
        let owner_of = |address: SocketAddr| owner(address.ip());
        let players = self.players.iter().flatten();
        let taken = players.filter(|p| owner_of(p.address) == owner_of(address));
        let usual = (self.players.len() / 2).max(MIN_PLACES_PER_ADDRESS);
        let allowed = self.moderation.places_per_address.unwrap_or(usual);
        !address.ip().to_canonical().is_loopback() && taken.count() >= allowed
    }

    fn welcome(&mut self, to: SocketAddr, nonce: u64, session: u64, [yaw, pitch]: [f32; 2]) {
        let index = self.find(to, session).ok();
        let player = index.and_then(|index| self.players[index].as_ref());
        let goes_on = player.is_some_and(|player| !player.claimed.is_empty());
        let message = ToClient::Welcome {
            nonce,
            session,
            server: self.name.clone(),
            map: self.map_name.clone(),
            checksum: self.map_checksum,
            yaw,
            pitch,
            allows_cheats: self.allows_cheats,
            goes_on,
            actions: self.world.actions().to_vec(),
        };
        self.send(to, &message);
    }

    /// Where someone who joins with this name begins.
    fn choose_start(&mut self, name: Option<&PlayerName>) -> Start {
        let mut own = self.own_starts.iter();
        let own = own.find(|(other, _)| Some(other) == name);
        let own = own.filter(|(_, start)| self.is_free(start));
        own.map(|(_, start)| *start)
            .unwrap_or_else(|| self.choose_spawn())
    }

    /// The next spawn that nothing is in the way of, or just the next one.
    fn choose_spawn(&mut self) -> Start {
        let count = self.spawns.len();
        let index = (0..count)
            .map(|i| (self.next_spawn + i) % count)
            .find(|&i| self.is_free(&self.spawns[i]))
            .unwrap_or(self.next_spawn);
        self.next_spawn = (index + 1) % count;
        self.spawns[index]
    }

    fn is_free(&self, start: &Start) -> bool {
        let bounds = PlayerState::at(start.position).bounds();
        let mut players = self.standing();
        // A door or lift may have moved there.
        !players.any(|p| p.state.bounds().overlaps(&bounds))
            && self.physics.borrow().check_start(start.position).is_ok()
    }

    /// Removes a player who doesn't expect it. Says so a few times, because packets
    /// get lost.
    fn dismiss(&mut self, index: usize, reason: Farewell) {
        let Some(player) = &self.players[index] else {
            return;
        };
        let (address, session) = (player.address, player.session);
        for _ in 0..3 {
            self.send(address, &ToClient::Bye { session, reason });
        }
        let why = match reason {
            Farewell::Stopped => "server closed",
            Farewell::Silent => "timed out",
            Farewell::Kicked => "kicked",
            Farewell::Banned => "banned",
            Farewell::NextMap => "next map",
        };
        if reason != Farewell::NextMap {
            self.remove(index, why);
        } else if let Some(player) = self.take_out(index, why) {
            self.keep_luggage(&player);
        }
    }

    fn remove(&mut self, index: usize, reason: &'static str) {
        let Some(player) = self.take_out(index, reason) else {
            return;
        };
        if player.has_unopened_luggage() {
            // They may only lack the map, or an old request came late that claimed what
            // another one asks for.
            self.keep_luggage(&player);
            return;
        }
        self.forget_mutes_by(player.address);
        self.remember(Gone {
            who: player.someone(),
            id: Some(player.id),
            name: player.name.clone(),
            numbered: self.numbered,
        });
    }

    /// Ends the game of a player, who can have things to come back to.
    fn take_out(&mut self, index: usize, reason: &'static str) -> Option<Player> {
        let player = self.players[index].take()?;
        self.recorder.add(|| Event::Left(index as u8));
        self.release(player.using);
        self.falling.forget(player.id);
        tracing::info!(
            player = index,
            players = self.player_count(),
            reason,
            "left"
        );
        Some(player)
    }

    fn drop_silent(&mut self) {
        if self.replay.is_some() {
            // The recording says who left.
            return;
        }
        for index in 0..self.players.len() {
            let silent = self.players[index]
                .as_ref()
                .is_some_and(|p| self.now.saturating_sub(p.last_heard) > TIMEOUT);
            if silent {
                self.dismiss(index, Farewell::Silent);
            }
        }
    }

    fn run_tick(&mut self) {
        let mut board = self.take_board();
        board.collect(|| self.run_rest_of_tick());
        self.send_shapes(&board);
        self.board = board;
    }

    fn run_rest_of_tick(&mut self) {
        let sight = self.sight();
        // A client can set the other bits too.
        let known_actions = !u16::MAX
            .checked_shl(self.world.actions().len() as u32)
            .unwrap_or(0);
        self.tick = self.tick.wrapping_add(1);
        let players = self.players.iter().flatten().map(Player::for_logic);
        self.world.set_players(players.collect());
        self.list_players();
        self.world.set_sight(Some(sight));
        self.world.step();
        self.has_said = false;
        self.flows
            .apply(&self.world, self.physics.borrow_mut().as_mut());
        // It shares what this tick will change.
        self.world.set_sight(None);
        self.show_said();
        self.sounds.step(self.tick, &self.world);
        self.effects.step(self.tick, &self.world);
        self.flights.step(self.tick, &self.world);
        self.bursts.step(self.tick, &self.world);
        self.marks.step(self.tick, &self.world);
        self.lights.step(&self.world);
        self.act();
        self.hand_out_items();
        self.item_scripts.begin(self.now);
        self.put_players();
        self.let_players_fall();
        for player in self.players.iter_mut().flatten() {
            if let Some(known) = self.world.player(player.id)
                && !self.falling.is_fallen(player.id)
            {
                // The physics limits it too, but only when the player's commands
                // arrive, and a client refuses numbers that are far too high.
                let most = Vec3::splat(MAX_PUSH);
                let velocity = player.state.velocity + known.push;
                player.state.velocity = velocity.clamp(-most, most);
            }
        }
        let players = self.players.iter_mut().flatten();
        let players = players.filter(|player| !self.falling.is_fallen(player.id));
        let mut players: Vec<_> = players.map(|p| &mut p.state).collect();
        self.movers.step(
            self.tick,
            &mut self.world,
            self.physics.borrow_mut().as_mut(),
            &mut players,
        );
        self.move_ragdolls();
        let players = self.players.iter().enumerate();
        let present = players.filter_map(|(index, player)| player.as_ref().map(|_| index));
        let mut order: Vec<usize> = present.collect();
        // Item scripts share their time, so everyone comes first in turn.
        let first = self.tick as usize % order.len().max(1);
        order.rotate_left(first);
        for index in order {
            let Some(mut player) = self.players[index].take() else {
                continue;
            };
            let others: Vec<Bounds> = self.standing().map(|p| p.state.bounds()).collect();
            self.cheat(index, &mut player, &others);
            player.credit = (player.credit + CREDIT_PER_TICK).min(MAX_CREDIT);
            // Any that wait run now.
            player.actions = Actions {
                held: if player.queue.is_empty() {
                    player.actions_held
                } else {
                    0
                },
                pressed: 0,
            };
            while player.credit >= COMMAND_COST
                && let Some((number, given)) = player.queue.pop_front()
            {
                let Given {
                    command,
                    view,
                    actions,
                } = given;
                let command = Command {
                    yaw: command.yaw + player.turned,
                    pitch: player.pitch_of(number, &command),
                    ..command
                };
                let (command, moves) = self.allowed(&player, command);
                player.credit -= COMMAND_COST;
                self.move_player(&mut player, &moves);
                player.last_run = number;
                player.view = view.seconds(tick_time(self.tick));
                (player.yaw, player.pitch) = (command.yaw, command.pitch);
                player.walk = [command.forward, command.side];
                let actions = actions & known_actions;
                player.actions.held |= actions;
                player.actions.pressed |= actions & !player.actions_held;
                player.actions_held = actions;
                self.use_item(&mut player, actions);
                self.use_things(&mut player, &command);
            }
            if player.state.position.z < -2.0 * map_api::MAX_COORDINATE {
                // Fell out of a map that has a hole.
                player.appear(PlayerState::at(self.choose_spawn().position));
            }
            self.players[index] = Some(player);
        }
        self.hand_out_texts();
        if self.tick.is_multiple_of(TICKS_PER_SNAPSHOT) {
            self.send_snapshots();
        }
    }

    /// Moves a player by one command, and who stands on them too.
    fn move_player(&mut self, player: &mut Player, moves: &Command) {
        if self.falling.is_fallen(player.id) {
            // A held key is no new press when they stand again.
            player.state.jump_held = moves.jump;
            return;
        }
        let others: Vec<Bounds> = self.standing().map(|p| p.state.bounds()).collect();
        let before = player.state;
        let physics = self.physics.borrow();
        physics.move_player(&mut player.state, moves, &others, TICK_SECONDS);
        let by = player.state.position - before.position;
        if player.state.on_ground && by != Vec3::ZERO {
            let others = self.players.iter_mut().flatten();
            let others = others.filter(|other| !self.falling.is_fallen(other.id));
            let mut others: Vec<_> = others.map(|p| &mut p.state).collect();
            physics.carry(&before.bounds(), by, &mut others);
        }
    }

    /// Takes over whom logic put somewhere else.
    fn put_players(&mut self) {
        for index in 0..self.players.len() {
            let Some(player) = &mut self.players[index] else {
                continue;
            };
            let known = self.world.player(player.id);
            let Some(known) = known.copied() else {
                continue;
            };
            if known.was_turned {
                player.tilt_to(known.pitch(), self.tick);
            }
            if known.was_turned || known.was_put {
                player.turn_to(known.yaw);
            }
            if !known.was_put {
                continue;
            }
            player.appear(known.state);
            let using = player.using.take();
            self.release(using);
            // Who saw them a moment ago must not learn where they are now.
            if let Some(sightlines) = &mut self.sightlines {
                sightlines.forget(known.id);
            }
        }
    }

    /// Uses what the player looks at, or nearly, from where the server has them,
    /// until they release the key, look away or get out of reach.
    fn use_things(&mut self, player: &mut Player, command: &Command) {
        let pressed = command.use_key && !player.use_held;
        player.use_held = command.use_key;
        if self.falling.is_fallen(player.id) {
            if pressed {
                player.used = self.explains_use.then_some(Used::Fallen);
            }
            return;
        }
        if self.use_controlled(player, pressed) {
            if pressed && self.explains_use {
                let controlled = self.world.controlled(player.id);
                player.used = controlled.map(|control| Used::Reached(control.entity));
            }
            // What they pressed before stays so until they let go of the key.
            if !command.use_key {
                self.release(player.using.take());
            }
            return;
        }
        if pressed && let Some(id) = self.carried(player.id) {
            // It is not where a look could find it.
            let _ = self.world.press(id, player.id);
            let _ = self.world.release(id);
            player.used = self.explains_use.then_some(Used::Reached(id));
            return;
        }
        if !pressed && player.using.is_none() {
            return;
        }
        let (eye, direction) = (player.state.eye(), command.direction());
        let target = match command.use_key {
            true => self.find_used(eye, direction),
            false => None,
        };
        if pressed {
            player.using = target.filter(|id| self.world.press(*id, player.id).is_ok());
            if self.explains_use {
                player.used = Some(match player.using {
                    Some(id) => Used::Reached(id),
                    None => self.unused(eye, direction),
                });
            }
        } else if player.using != target {
            self.release(player.using.take());
        }
    }

    fn carried(&self, player: PlayerId) -> Option<EntityId> {
        let mut carried = self.movers.carried(&self.world);
        let (mover, _) = carried.find(|(_, by)| *by == player)?;
        self.movers.entity(mover.into())
    }

    /// The mover to tell a player about, because it can be used from here.
    fn usable(&self, player: &Player) -> Option<u16> {
        if self.world.controlled(player.id).is_some() || self.falling.is_fallen(player.id) {
            return None;
        }
        let command = Command {
            yaw: player.yaw,
            pitch: player.pitch,
            ..Command::default()
        };
        let found = || self.find_used(player.state.eye(), command.direction());
        let id = player.using.or_else(found)?;
        let says = self.world.get::<bool>(id, "use").ok()?;
        says.then(|| self.world.body(id).ok()?.mover.try_into().ok())?
    }

    /// What the use key reaches: what the player looks at, or else what is
    /// closest to that and says `use true`. Small buttons would otherwise need
    /// a careful aim.
    fn find_used(&self, eye: Vec3, direction: Vec3) -> Option<EntityId> {
        let seen = |to: Vec3| {
            let mover = self.physics.borrow().looked_at(eye, to)?;
            self.movers.entity(mover)
        };
        let says = |id| self.world.get::<bool>(id, "use").ok();
        let ahead = seen(direction * USE_REACH);
        if ahead.and_then(says) == Some(true) {
            return ahead;
        }
        let mut near: Vec<(f32, EntityId, [Vec3; 2])> = self
            .movers
            .places(&self.world)
            .filter(|(id, ..)| says(*id) == Some(true))
            .filter_map(|(id, bounds, pose)| {
                // The box fits something turned only where the map puts it.
                let (from, ahead) = (pose.undo(eye), pose.turn().inverse() * direction);
                let way = pose.apply(closest_to_look(&bounds, from, ahead)) - eye;
                let straight = way.normalize_or_zero().dot(direction);
                let reached = way.length() <= USE_REACH && straight >= USE_AIM;
                // Who looks between the spokes of a wheel means the wheel.
                let middle = pose.apply((bounds.min + bounds.max) / 2.0) - eye;
                reached.then_some((straight, id, [way, middle]))
            })
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        let sees = |id, way: Vec3| way.length() <= USE_REACH && seen(way) == Some(id);
        near.into_iter()
            .take(USE_CHOICES)
            .find(|(_, id, ways)| ways.iter().any(|way| sees(*id, *way)))
            .map(|(_, id, _)| id)
            // Types without the property may react in their own way.
            .or(ahead.filter(|id| says(*id).is_none()))
    }

    fn release(&mut self, using: Option<EntityId>) {
        if let Some(id) = using {
            // What was removed meanwhile has nothing to react with.
            let _ = self.world.release(id);
        }
    }

    /// Begins what logic lets players do, and ends what takes no longer.
    fn act(&mut self) {
        let set = Arc::clone(self.body.animations());
        let time = self.next_snapshot();
        for (id, name) in self.world.doings() {
            let action = match name {
                Some(name) => action_number(&set, name),
                None => Some(0),
            };
            let Some(action) = action else { continue };
            let mut players = self.players.iter_mut().flatten();
            if let Some(player) = players.find(|player| player.id == *id) {
                player.begin(action, time);
            }
        }
        let carriers: Vec<PlayerId> = self.movers.carried(&self.world).map(|(_, by)| by).collect();
        for player in self.players.iter_mut().flatten() {
            // What the hands do while there is nothing else to do.
            let hands = if carriers.contains(&player.id) {
                set.action_number("carry")
            } else if self.world.held(player.id).is_some() {
                set.action_number("hold")
            } else {
                None
            };
            let hands = hands.unwrap_or(0);
            let (act, begun) = player.acts.last().unwrap_or_default();
            let is_over = match set.action(act.action) {
                Some(action) if action.name == "carry" || action.name == "hold" => true,
                Some(action) => action.ends_after().is_some_and(|end| time >= begun + end),
                None => true,
            };
            if is_over && act.action != hands {
                player.begin(hands, time);
            }
        }
    }

    /// Begins one of the actions beside the model of the players.
    fn begin(&self, player: &mut Player, name: &str) {
        if let Some(action) = action_number(self.body.animations(), name) {
            player.begin(action, self.next_snapshot());
        }
    }

    /// When it is, in seconds.
    fn next_snapshot(&self) -> f64 {
        tick_time(self.tick.next_multiple_of(TICKS_PER_SNAPSHOT))
    }

    /// Chooses the animation of every player.
    fn look_at_players(&mut self) {
        let ids: Vec<_> = self.players.iter().map(|p| Some(p.as_ref()?.id)).collect();
        let slot = |id| ids.iter().position(|other| *other == Some(id));
        self.falling.look(|id| Some(slot(id)? as u8));
        let physics = self.physics.borrow();
        let time = tick_time(self.tick);
        let all: Vec<Option<PlayerState>> = self
            .players
            .iter()
            .map(|p| Some(p.as_ref().filter(|p| !self.falling.is_fallen(p.id))?.state))
            .collect();
        for (index, player) in self.players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            let state = &player.state;
            let limp = self.falling.seen(player.id).cloned();
            let others = all.iter().enumerate().filter(|(other, _)| *other != index);
            let others: Vec<Bounds> = others
                .filter_map(|(_, p)| Some(p.as_ref()?.bounds()))
                .collect();
            let footing = Footing::find(physics.as_ref(), state, &others);
            let riding = find_ridden(physics.as_ref(), state, &all);
            let riding = riding.filter(|_| limp.is_none());
            let riding = riding.and_then(|mover| Some((mover, self.movers.pose(mover)?)));
            let gait = match (&player.gait, player.track.back()) {
                (Some(gait), Some(last)) => {
                    let before = last.player.position;
                    let carried = match (last.riding, riding) {
                        (Some((a, from)), Some((b, to))) if a == b => from.carry_by(to, before),
                        _ => Vec3::ZERO,
                    };
                    let stays = last.player.jumps == player.jumps && limp.is_none();
                    let by = match stays {
                        true => state.position - before - carried,
                        // Nobody hears steps on the way.
                        false => Vec3::ZERO,
                    };
                    gait.next(footing, state.ducked, by, player.yaw, time)
                }
                _ => Gait::new(self.body.animations(), footing, state.ducked, time),
            };
            let doing = player.acts.last().map(|(act, begun)| Doing {
                act,
                begun: (begun * f64::from(TICKS_PER_SECOND)).round() as u32,
            });
            let track = Rc::make_mut(&mut player.track);
            if track.len() == REMEMBERED {
                track.pop_front();
            }
            track.push_back(Seen {
                time,
                player: Other {
                    id: index as u8,
                    position: state.position,
                    yaw: Angle::new(player.yaw),
                    pitch: Angle::new(player.pitch),
                    ducked: state.ducked,
                    jumps: player.jumps,
                    riding: riding.map(|(mover, _)| mover as u16),
                    stride: gait.stride(),
                    doing: doing.unwrap_or_default(),
                },
                riding,
                animations: gait.animations().clone(),
                limp,
            });
            player.gait = Some(gait);
        }
    }

    /// The other players that each one can see, with a bit for each place in `players`.
    fn seen_by_each(&mut self) -> Vec<u32> {
        let cameras = self.players.iter().flatten();
        let cameras = cameras.filter_map(|p| Some((p.id, self.camera_bounds(p)?)));
        let cameras: BTreeMap<PlayerId, Bounds> = cameras.collect();
        let Some(sightlines) = &mut self.sightlines else {
            return (0..self.players.len() as u32)
                // A watcher has the place after all others.
                .map(|viewer| !1u32.checked_shl(viewer).unwrap_or(0))
                .collect();
        };
        let carried = self.movers.carried(&self.world);
        let carried = carried.filter_map(|(mover, by)| {
            let body = self.world.body(self.movers.entity(mover.into())?).ok()?;
            let pose = body.motion.end(self.world.paths());
            Some((by, pose.bounds(body.bounds)))
        });
        let carried: Vec<(PlayerId, Bounds)> = carried.collect();
        let someone = |player: &Player| {
            let carried = carried.iter().find(|(by, _)| *by == player.id);
            Someone::new(
                player.id,
                &player.state,
                sightlines::velocity(player.track.iter()),
                self.world.held(player.id).is_some(),
                carried.map(|(_, bounds)| *bounds),
                sightlines::has_appeared(player.track.iter()),
            )
            .lying(self.world.fallen(player.id), player.state.velocity)
            .looking_from(cameras.get(&player.id).copied())
        };
        let players = self.players.iter();
        let players: Vec<_> = players.map(|p| p.as_ref().map(someone)).collect();
        sightlines.find(self.tick, &players)
    }

    /// The sounds in the animations of all players since the last snapshot, and whose they
    /// are.
    fn steps(&self) -> Vec<(u8, Step)> {
        let set = self.body.animations();
        let mut steps = Vec::new();
        for (id, player) in self.players.iter().enumerate() {
            let Some((player, gait)) = player.as_ref().and_then(|p| Some((p, p.gait.as_ref()?)))
            else {
                continue;
            };
            let sounds = steps::sounds(gait, &player.acts, set, self.tick);
            // Nobody could tell more of them apart.
            for name in sounds.take(usize::from(u8::MAX) - steps.len()) {
                let step = Step {
                    tick: self.tick,
                    number: steps.len() as u8,
                    by: None,
                    place: player.state.position,
                    name: name.into(),
                };
                steps.push((id as u8, step));
            }
        }
        steps
    }

    fn send_snapshots(&mut self) {
        self.look_at_players();
        if self.replay.is_none() {
            return self.send_to(0);
        }
        // Nobody else is there to get any.
        if let Some(watcher) = self.take_watcher() {
            self.players.push(Some(watcher));
            self.send_to(self.players.len() - 1);
            self.put_watcher_back();
        }
    }

    /// Tells the players from this place on.
    fn send_to(&mut self, first: usize) {
        self.look_at_rows();
        let delays = self.delays();
        let everyone: Vec<Other> = self
            .players
            .iter()
            .flatten()
            .filter_map(|player| Some(player.track.back()?.player))
            .collect();
        let moved: Vec<Moved> = self.movers.moved(&self.world).collect();
        let presses = self.movers.presses(self.tick, &self.world);
        let players = self.players.iter().enumerate();
        let ids: Vec<(PlayerId, u8)> = players
            .filter_map(|(i, p)| Some((p.as_ref()?.id, i as u8)))
            .collect();
        let carried: Vec<(u16, u8)> = self
            .movers
            .carried(&self.world)
            .filter_map(|(mover, by)| Some((mover, ids.iter().find(|(id, _)| *id == by)?.1)))
            .collect();
        let usable: Vec<Option<u16>> = self
            .players
            .iter()
            .map(|p| self.usable(p.as_ref()?))
            .collect();
        let held: Vec<(u8, Item)> = ids
            .iter()
            .filter_map(|(player, id)| Some((*id, self.world.held(*player)?.clone())))
            .collect();
        let controls = self.players.iter().flatten();
        let controls = controls.map(|p| Some((p.id, self.controlling(p)?)));
        let controls: BTreeMap<_, _> = controls.flatten().collect();
        let controlled = |p: &Option<Player>| self.controlled_mover(p.as_ref()?);
        let controlled: Vec<Option<u16>> = self.players.iter().map(controlled).collect();
        let seen = self.seen_by_each();
        let steps = self.steps();
        let flights = self.flights.news(self.tick, &self.world);
        let bursts = self.bursts.news();
        let marks = self.marks.news();
        self.sharing.look(&self.world);
        let mut packets = Vec::new();
        let eyes = self.players.iter();
        let eyes: Vec<Vec3> = eyes
            .map(|player| player.as_ref().map_or(Vec3::ZERO, |p| p.state.eye()))
            .collect();
        let shines = self.lamps.shines(&self.world);
        let strengths = self.flows.strengths(&self.world);
        let lights = self.lights.now(&self.world, &self.movers, &ids, &eyes);
        let ongoing = ongoing::now(&self.world, &self.movers, &ids, &eyes);
        for (id, player) in self.players.iter_mut().enumerate().skip(first) {
            let Some(player) = player else { continue };
            let index = id;
            if !player.playing && self.now.saturating_sub(player.last_heard) > HEAD_START {
                continue;
            }
            let sees = |other: u8| seen[id] & 1 << other != 0;
            let others = everyone.iter().filter(|other| sees(other.id));
            let others: Vec<Other> = others.copied().collect();
            let shown = carried_by(&carried, id as u8, sees);
            // Not those that only have no room in `carried`.
            let hidden = carried.iter();
            let hidden = hidden.filter(|(_, by)| usize::from(*by) != id && !sees(*by));
            let hidden: Vec<u16> = hidden.map(|(mover, _)| *mover).collect();
            let base = player.known.base(self.tick);
            let arrived = base.map(|base| base.tick);
            let before = |id| base?.others.iter().find(|other| other.id == id);
            let changes = others.iter().map(|now| Change::new(before(now.id), now));
            let mut snapshot = Snapshot {
                tick: self.tick,
                base: base.map(|base| base.tick),
                command: player.last_run,
                you: player.state,
                jumps: player.jumps,
                turned: player.turned,
                fallen: self.falling.is_fallen(player.id),
                is_alone: everyone.len() == 1 || first > 0,
                others: changes.collect(),
                motions: Vec::new(),
                shared: Vec::new(),
                presses: presses.clone(),
                usable: usable[id],
                carried: shown,
                doing: player.last_doing(self.tick),
                item: player.item.map(|state| OwnItem {
                    state,
                    taking: player.takings,
                }),
                control: controls.get(&player.id).copied(),
                tilt: player.tilt,
            };
            let mut news = player.shared_news(&self.sharing, self.tick);
            // Neither these nor the movers can keep the others from being sent.
            player.add_shared(&mut snapshot, &mut news, 4);
            let paths = self.world.paths();
            player.add_motions(&mut snapshot, &moved, &hidden, controlled[id], paths);
            player.add_shared(&mut snapshot, &mut news, 1);
            let known = others.iter().fold(0, |known, other| known | 1 << other.id);
            player.known.send(Sent {
                tick: self.tick,
                others,
                motions: snapshot.motions.iter().map(|(mover, _)| *mover).collect(),
                shared: news.sent,
            });
            let message = ToClient::Snapshot {
                session: player.session,
                snapshot,
            };
            let (session, eye) = (player.session, player.state.eye());
            let outbox = &mut player.outbox;
            outbox.count(&message, self.now);
            player.delay.sent(self.tick, self.now);
            packets.push((index, message));
            outbox.add_effects(session, &self.effects.shown_to(player.id));
            outbox.add_sounds(session, self.sounds.heard_by(player.id, eye));
            let by_others = steps.iter().filter(|(by, _)| usize::from(*by) != index);
            let steps = player
                .unseen
                .hear(self.tick, eye, known, arrived, by_others);
            outbox.add_steps(session, &steps, eye);
            let bodies = self.falling.all_seen().filter_map(|body| {
                let is_own = body.of == Some(id as u8);
                let of = if is_own { Some(YOU) } else { body.of };
                let is_seen = is_own || body.of.is_none_or(sees);
                is_seen.then(|| SeenBody {
                    of,
                    ..SeenBody::clone(body)
                })
            });
            outbox.add_bodies(
                player
                    .bodies
                    .news((session, self.tick), bodies.collect(), eye),
            );
            outbox.add_flights(session, &flights, self.tick, eye);
            outbox.add_bursts(session, bursts, eye);
            outbox.add_marks(session, marks, eye, |shown| {
                let mark = &shown.mark;
                mark.mover()
                    .and_then(|mover| self.movers.pose(mover))
                    .map_or(mark.place(), |pose| pose.apply(mark.place()))
            });
            if let Some(texts) = player.texts.news(self.tick, self.world.written(player.id)) {
                let message = ToClient::Texts {
                    session,
                    tick: self.tick,
                    texts,
                };
                outbox.add(message);
            }
            if let Some(track) = player.music.news(self.tick, self.world.music().cloned()) {
                let message = ToClient::Music {
                    session,
                    tick: self.tick,
                    track,
                };
                outbox.add(message);
            }
            for message in player.lamps.news(session, self.tick, &shines) {
                outbox.add(message);
            }
            if let Some(strengths) = player.strengths.news(self.tick, strengths.clone()) {
                outbox.add(ToClient::Strengths {
                    session,
                    tick: self.tick,
                    strengths,
                });
            }
            let lights = lights::seen_by(&lights, index as u8, eye, sees);
            if let Some(lights) = player.lights.news(self.tick, lights) {
                outbox.add(ToClient::Lights {
                    session,
                    tick: self.tick,
                    lights,
                });
            }
            let sounds = ongoing::heard_by(&ongoing, index as u8, eye, sees);
            if let Some(sounds) = player.ongoing.rarer_news(self.tick, sounds) {
                outbox.add(ToClient::Ongoing {
                    session,
                    tick: self.tick,
                    sounds,
                });
            }
            let areas = ongoing::areas_near(&self.world, eye);
            if let Some(areas) = player.sound_areas.rarer_news(self.tick, areas) {
                outbox.add(ToClient::SoundAreas {
                    session,
                    tick: self.tick,
                    areas,
                });
            }
            let own = |id: u8| if usize::from(id) == index { YOU } else { id };
            let held = held
                .iter()
                .filter(|(id, _)| usize::from(*id) == index || sees(*id));
            let held = held.map(|(id, item)| (own(*id), item.clone()));
            let held = (held.collect(), player.takings);
            if let Some((items, taking)) = player.items.news(self.tick, held) {
                let message = ToClient::Items {
                    session,
                    tick: self.tick,
                    items,
                    taking,
                };
                outbox.add(message);
            }
            if let Some((first, lines)) = player.talk.news(self.tick) {
                let asked = player.talk.asked();
                outbox.add(ToClient::Talked {
                    session,
                    asked,
                    first,
                    lines,
                });
            }
            if let Some(RowNews { after, upto, rows }) = player.rows.news(self.tick) {
                outbox.add(ToClient::Rows {
                    session,
                    after,
                    upto,
                    rows,
                });
            }
            let waited = self.tick.wrapping_sub(player.delays_told);
            if waited >= TICKS_PER_SECOND {
                outbox.add(ToClient::Delays {
                    session,
                    tick: self.tick,
                    delays: delays.clone(),
                    // `Player::pack` fills these in.
                    sent: 0,
                    lost: None,
                });
            }
            for message in outbox.take(self.tick) {
                match &message {
                    ToClient::Talked { first, lines, .. } => {
                        player.talk.sent(*first, lines.len(), self.tick);
                    }
                    ToClient::Rows { upto, .. } => player.rows.sent(*upto, self.tick),
                    ToClient::Delays { .. } => player.delays_told = self.tick,
                    ToClient::Texts { .. } => player.texts.sent(),
                    ToClient::Items { .. } => player.items.sent(),
                    ToClient::Music { .. } => player.music.sent(),
                    ToClient::Lamps { first, .. } => player.lamps.sent(*first),
                    ToClient::Strengths { .. } => player.strengths.sent(),
                    ToClient::Lights { .. } => player.lights.sent(),
                    ToClient::Ongoing { .. } => player.ongoing.sent(),
                    ToClient::SoundAreas { .. } => player.sound_areas.sent(),
                    ToClient::Bodies { bodies, .. } => player.bodies.sent(self.tick, bodies),
                    _ => {}
                }
                packets.push((index, message));
            }
        }
        for (index, message) in packets {
            if let Some(player) = &mut self.players[index] {
                let (address, packet) = player.pack(message);
                self.send_packet(address, &packet);
            }
        }
    }
}

fn action_number(set: &AnimationSet, name: &str) -> Option<u8> {
    let number = set.action_number(name);
    if number.is_none() {
        tracing::debug!(name, "the model of the players has no such action");
    }
    number
}

/// The mover that a player stands on, or that carries whoever is under them.
fn find_ridden(
    physics: &dyn Physics,
    player: &PlayerState,
    all: &[Option<PlayerState>],
) -> Option<usize> {
    let mut lowest = *player;
    for _ in all {
        let ridden = physics.ridden(&lowest);
        if ridden.is_some() {
            return ridden;
        }
        let mut others = all.iter().flatten();
        lowest = *others.find(|other| physics.stands_on(&lowest, &other.bounds()))?;
    }
    None
}

/// What players carry, for one of them: their own first, and then as many as fit of those
/// whom the player sees.
fn carried_by(carried: &[(u16, u8)], player: u8, sees: impl Fn(u8) -> bool) -> Vec<(u16, u8)> {
    let own = carried.iter().filter(|(_, by)| *by == player);
    let others = carried.iter().filter(|(_, by)| *by != player && sees(*by));
    own.map(|(mover, _)| (*mover, YOU))
        .chain(others.copied())
        .take(MAX_CARRIED)
        .collect()
}

/// Bytes that can still be added to a snapshot.
fn room_in(snapshot: &Snapshot) -> usize {
    let message = ToClient::Snapshot {
        session: 0,
        snapshot: snapshot.clone(),
    };
    MAX_PACKET.saturating_sub(message.encode().len())
}

/// Of a box from a point, in metres.
fn distance(bounds: &Bounds, from: Vec3) -> f32 {
    from.distance(from.max(bounds.min).min(bounds.max))
}

/// The point of a box that a look passes closest to, or almost, and a little
/// inside so that another look can hit it.
fn closest_to_look(bounds: &Bounds, eye: Vec3, direction: Vec3) -> Vec3 {
    let inside = ((bounds.max - bounds.min) / 4.0).min(Vec3::splat(0.02));
    let (min, max) = (bounds.min + inside, bounds.max - inside);
    let mut point = (min + max) / 2.0;
    // Between the look and the box in turns, which comes closer each time.
    for _ in 0..8 {
        let along = (point - eye).dot(direction).clamp(0.0, USE_REACH);
        point = (eye + direction * along).max(min).min(max);
    }
    point
}

/// Puts the entities of a map in the world, and logs what it skipped. A mistake
/// in an entity only skips that part, because the modules it was made for may
/// not be in this program.
pub fn create_entities(world: &mut World, map: &Map) -> MapWarnings {
    let mut entities: Vec<MapEntity> = map
        .entities
        .iter()
        .map(|entity| {
            let properties = entity.properties.iter();
            MapEntity {
                type_name: &entity.type_name,
                properties: properties.map(|(n, v)| (n.as_str(), v.as_str())).collect(),
                body: None,
            }
        })
        .collect();
    for (i, mover) in map.movers.iter().enumerate() {
        let bounds = map.mover_bounds(i);
        let body = bounds.map(|(min, max)| Body::new(i, Bounds { min, max }));
        entities[mover.entity].body = body;
    }
    world.set_paths(map.numbered_paths());
    world.set_textures(map.textures.clone());
    let warnings = world.create_from_map(&entities);
    for warning in &warnings.first {
        let line = map.entities[warning.entity].line;
        tracing::warn!(line, error = %warning.error, "skipped a part of the map");
    }
    tracing::info!(
        entities = world.ids().count(),
        warnings = warnings.total,
        "map entities created"
    );
    warnings
}

impl Player {
    /// Is somewhere else at once, and nobody sees a way to there.
    fn appear(&mut self, state: PlayerState) {
        self.state = state;
        self.jumps = (self.jumps + 1) % 4;
    }

    /// Does something from a time on, or nothing more if this is 0.
    fn begin(&mut self, action: u8, time: f64) {
        let last = self.acts.last().map(|(act, _)| act).unwrap_or_default();
        if action != 0 || last.action != 0 {
            let number = last.number.wrapping_add(1);
            self.acts.begin(Act { action, number }, time);
        }
    }

    /// As in [`Snapshot::doing`].
    fn last_doing(&self, tick: u32) -> Option<(Act, u8)> {
        let (act, begun) = self.acts.last()?;
        let ticks = (tick_time(tick) - begun) * f64::from(TICKS_PER_SECOND);
        Some((act, (ticks / f64::from(TICKS_PER_SNAPSHOT)).round() as u8))
    }

    /// Fills the room that is left with the movers that the player doesn't know about, the
    /// nearest first. The longer ago they were sent, the nearer they count, so that each has
    /// its turn even if the client never says what arrived. `hidden` are carried by someone
    /// whom the player doesn't see.
    fn add_motions(
        &mut self,
        snapshot: &mut Snapshot,
        moved: &[Moved],
        hidden: &[u16],
        controlled: Option<u16>,
        paths: &Paths,
    ) {
        let tick = snapshot.tick;
        let is_carried = |index: u16| snapshot.carried.iter().any(|(mover, _)| *mover == index);
        let mut news: Vec<(f32, u16, Course)> = Vec::new();
        let from = self.state.eye();
        // Never nothing, or those that are gone would come first however long the others
        // wait. What the player controls matters most to them, wherever it is.
        let away = |moved: &Moved| {
            let bounds = moved.bounds.filter(|_| controlled != Some(moved.index));
            1.0 + bounds.map_or(0.0, |bounds| distance(&bounds, from))
        };
        for this in moved {
            let Moved { index, course, .. } = this;
            if is_carried(*index) {
                continue;
            }
            let gone = Course::Own(Motion::gone());
            let course = if hidden.contains(index) {
                &gone
            } else {
                course
            };
            if let Some(waited) = self.known.motions.waits(index, course, tick) {
                // What leads others counts as near as the nearest of them.
                let leads = matches!(course, Course::Own(m) if matches!(m.way(), Way::Follow(_)));
                let others = moved.iter().filter(|other| {
                    leads
                        && matches!(other.course, Course::Behind { leader, .. } if leader == *index)
                });
                let away = others.map(away).fold(away(this), f32::min);
                let turns = 1 + waited / TICKS_PER_SNAPSHOT;
                news.push((away / turns as f32, *index, *course));
            }
        }
        news.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut room = room_in(snapshot);
        for (_, index, course) in news.into_iter().take(MAX_MOTIONS) {
            let told = match course {
                Course::Own(motion) => Course::Own(motion.since(tick, paths)),
                behind => behind,
            };
            let Some(left) = room.checked_sub(told.size()) else {
                break;
            };
            room = left;
            snapshot.motions.push((index, told));
            self.known.motions.tell(index, course, tick);
        }
    }

    fn for_logic(&self) -> world::Player {
        let look = Command {
            yaw: self.yaw,
            pitch: self.pitch,
            ..Command::default()
        };
        let (sin, cos) = self.yaw.sin_cos();
        let [forward, side] = self.walk.map(|speed| f32::from(speed) / 127.0);
        let ahead = Vec3::new(cos, sin, 0.0) * forward + Vec3::new(sin, -cos, 0.0) * side;
        world::Player {
            wish: ahead.clamp_length_max(1.0),
            actions: self.actions,
            yaw: self.yaw,
            ..world::Player::new(self.id, self.state, look.direction())
        }
    }

    /// Takes the commands that have not been seen yet.
    fn accept(&mut self, last: u32, commands: Vec<Given>) -> Result<(), Dropped> {
        // Taking such a number would make the player ignore all later commands.
        if last > self.last_run.saturating_add(MAX_AHEAD) {
            return Err(Dropped::Impossible);
        }
        let count = commands.len() as u32;
        for (i, given) in (0..count).zip(commands) {
            let Some(number) = last.checked_sub(count - 1 - i) else {
                continue;
            };
            if number > self.last_received && self.queue.len() < MAX_QUEUE {
                self.last_received = number;
                self.queue.push_back((number, given));
            }
        }
        Ok(())
    }
}
