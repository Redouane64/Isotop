// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The server decides everything. Clients only say which keys they press.

mod movers;

use game_shared::protocol::*;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND, USE_REACH};
use glam::Vec3;
use map_api::{Map, Spawn};
use movers::Movers;
use net_api::{MAX_PACKET, Transport};
use physics_api::{Bounds, Command, Physics, PlayerState};
use siphasher::sip::SipHasher24;
use std::collections::VecDeque;
use std::fmt;
use std::hash::{Hash, Hasher};
use std::net::SocketAddr;
use std::time::Duration;
use world::{Body, EntityId, EntityTypes, MapEntity, MapWarnings, World};

/// A client that stays silent for this long is gone.
const TIMEOUT: Duration = Duration::from_secs(10);
/// A challenge is good for at least one of these and at most two.
const TOKEN_LIFETIME: Duration = Duration::from_secs(10);
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const TICKS_PER_SNAPSHOT: u32 = 2;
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

struct Player {
    address: SocketAddr,
    nonce: u64,
    session: u64,
    state: PlayerState,
    yaw: f32,
    pitch: f32,
    /// Using something needs a new press.
    use_held: bool,
    /// What the player pressed and still holds.
    using: Option<EntityId>,
    /// Commands that have arrived but not run, oldest first.
    queue: VecDeque<(u32, Command)>,
    last_received: u32,
    last_run: u32,
    credit: u32,
    last_heard: Duration,
}

pub struct Server {
    transport: Box<dyn Transport>,
    physics: Box<dyn Physics>,
    world: World,
    movers: Movers,
    spawns: Vec<Spawn>,
    next_spawn: usize,
    map_name: String,
    map_checksum: u64,
    /// Makes tokens that nobody else can.
    secret: [u8; 16],
    players: Vec<Option<Player>>,
    malformed: u64,
    tick: u32,
    now: Duration,
    /// When the next tick is due. `None` until the first update.
    next_tick: Option<Duration>,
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
        let mut world = World::new(config.entity_types, TICK);
        world.seed_random(getrandom::u64().map_err(SetupError::Random)?);
        create_entities(&mut world, config.map);
        tracing::info!(
            map = config.map_name,
            max_players = config.max_players,
            physics = physics.name,
            "server ready"
        );
        Ok(Self {
            movers: Movers::new(&world),
            transport,
            physics: (physics.create)(config.map),
            world,
            spawns: config.map.spawns.clone(),
            next_spawn: 0,
            map_name: config.map_name,
            map_checksum: config.map_checksum,
            secret,
            players: (0..config.max_players).map(|_| None).collect(),
            malformed: 0,
            tick: 0,
            now: Duration::ZERO,
            next_tick: None,
        })
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn player_count(&self) -> usize {
        self.players.iter().flatten().count()
    }

    /// How many packets made no sense and were dropped.
    pub fn malformed_packets(&self) -> u64 {
        self.malformed
    }

    /// Handles what has arrived and runs the ticks that are due. `now` counts
    /// from any fixed moment. Returns how long until the next tick.
    pub fn update(&mut self, now: Duration) -> Duration {
        self.now = now;
        self.receive();
        self.drop_silent();
        let mut next = self.next_tick.unwrap_or(now);
        if now > next + TICK * MAX_CATCH_UP {
            tracing::warn!(late = ?(now - next), "the server cannot keep up");
            next = now;
        }
        while next <= now {
            self.run_tick();
            next += TICK;
        }
        self.next_tick = Some(next);
        next - now
    }

    /// Tells everyone that the server is closing.
    pub fn close(&mut self) {
        for index in 0..self.players.len() {
            self.remove(index, "server closed");
        }
    }

    fn send(&mut self, to: SocketAddr, message: &ToClient) {
        if let Err(error) = self.transport.send(to, &message.encode()) {
            tracing::debug!(%error, "a packet could not be sent");
        }
    }

    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..MAX_PACKETS {
            let (size, from) = match self.transport.receive(&mut buffer) {
                Ok(Some(received)) => received,
                Ok(None) => return,
                Err(error) => {
                    tracing::warn!(%error, "receiving failed");
                    return;
                }
            };
            match ToServer::decode(&buffer[..size]) {
                Ok(message) => self.handle(from, message),
                Err(Invalid::OtherVersion { nonce }) => {
                    let reason = Refusal::Version;
                    self.send(from, &ToClient::Refused { nonce, reason });
                }
                Err(Invalid::Malformed) => {
                    self.malformed += 1;
                    // Ever more rarely, so that a flood does not fill the log.
                    if self.malformed.is_power_of_two() {
                        tracing::warn!(total = self.malformed, "dropped malformed packets");
                    }
                }
            }
        }
    }

    fn handle(&mut self, from: SocketAddr, message: ToServer) {
        match message {
            ToServer::Hello { nonce } => {
                let token = self.token(from, nonce, self.token_period());
                self.send(from, &ToClient::Challenge { nonce, token });
            }
            ToServer::Join { nonce, token } => self.join(from, nonce, token),
            ToServer::Input {
                session,
                last,
                commands,
            } => {
                let now = self.now;
                if let Some(player) = self.find(from, session).map(|i| &mut self.players[i])
                    && let Some(player) = player
                {
                    player.last_heard = now;
                    player.accept(last, commands);
                }
            }
            ToServer::Bye { session } => {
                if let Some(index) = self.find(from, session) {
                    self.remove(index, "left");
                }
            }
        }
    }

    /// Both must match: the session cannot be guessed, and the address was checked.
    fn find(&self, address: SocketAddr, session: u64) -> Option<usize> {
        self.players.iter().position(|p| {
            p.as_ref()
                .is_some_and(|p| p.address == address && p.session == session)
        })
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

    fn join(&mut self, from: SocketAddr, nonce: u64, token: u64) {
        let period = self.token_period();
        let valid = [Some(period), period.checked_sub(1)]
            .into_iter()
            .flatten()
            .any(|period| self.token(from, nonce, period) == token);
        if !valid {
            return;
        }
        let same_address = self
            .players
            .iter()
            .position(|p| p.as_ref().is_some_and(|p| p.address == from));
        if let Some(index) = same_address {
            if let Some(player) = &self.players[index]
                && player.nonce == nonce
            {
                // Our welcome was lost.
                let (session, yaw) = (player.session, player.yaw);
                return self.welcome(from, nonce, session, yaw);
            }
            self.remove(index, "joined again");
        }
        let Some(index) = self.players.iter().position(Option::is_none) else {
            let reason = Refusal::Full;
            return self.send(from, &ToClient::Refused { nonce, reason });
        };
        let mut session = [0; 8];
        if let Err(error) = getrandom::fill(&mut session) {
            tracing::error!(%error, "the system has no random numbers");
            return;
        }
        let session = u64::from_le_bytes(session);
        let spawn = self.choose_spawn();
        self.players[index] = Some(Player {
            address: from,
            nonce,
            session,
            state: PlayerState::at(spawn.position),
            yaw: spawn.yaw,
            pitch: 0.0,
            use_held: false,
            using: None,
            queue: VecDeque::new(),
            last_received: 0,
            last_run: 0,
            credit: 0,
            last_heard: self.now,
        });
        tracing::info!(player = index, players = self.player_count(), "joined");
        self.welcome(from, nonce, session, spawn.yaw);
    }

    fn welcome(&mut self, to: SocketAddr, nonce: u64, session: u64, yaw: f32) {
        let message = ToClient::Welcome {
            nonce,
            session,
            map: self.map_name.clone(),
            checksum: self.map_checksum,
            yaw,
        };
        self.send(to, &message);
    }

    /// The next spawn that nothing is in the way of, or just the next one.
    fn choose_spawn(&mut self) -> Spawn {
        let count = self.spawns.len();
        let is_free = |spawn: &Spawn| {
            let bounds = PlayerState::at(spawn.position).bounds();
            let mut players = self.players.iter().flatten();
            // A door or lift may have moved there.
            !players.any(|p| p.state.bounds().overlaps(&bounds))
                && self.physics.check_start(spawn.position).is_ok()
        };
        let index = (0..count)
            .map(|i| (self.next_spawn + i) % count)
            .find(|&i| is_free(&self.spawns[i]))
            .unwrap_or(self.next_spawn);
        self.next_spawn = (index + 1) % count;
        self.spawns[index]
    }

    fn remove(&mut self, index: usize, reason: &'static str) {
        if let Some(player) = self.players[index].take() {
            self.release(player.using);
            let session = player.session;
            self.send(player.address, &ToClient::Bye { session });
            tracing::info!(
                player = index,
                players = self.player_count(),
                reason,
                "left"
            );
        }
    }

    fn drop_silent(&mut self) {
        for index in 0..self.players.len() {
            let silent = self.players[index]
                .as_ref()
                .is_some_and(|p| self.now.saturating_sub(p.last_heard) > TIMEOUT);
            if silent {
                self.remove(index, "timed out");
            }
        }
    }

    fn run_tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        let players = self.players.iter().flatten();
        self.world
            .set_players(players.map(|p| p.state.bounds()).collect());
        self.world.step();
        let players = self.players.iter_mut().flatten();
        let mut players: Vec<_> = players.map(|p| &mut p.state).collect();
        self.movers.step(
            self.tick,
            &mut self.world,
            self.physics.as_mut(),
            &mut players,
        );
        for index in 0..self.players.len() {
            let Some(mut player) = self.players[index].take() else {
                continue;
            };
            let others: Vec<Bounds> = self
                .players
                .iter()
                .flatten()
                .map(|p| p.state.bounds())
                .collect();
            player.credit = (player.credit + CREDIT_PER_TICK).min(MAX_CREDIT);
            while player.credit >= COMMAND_COST
                && let Some((number, command)) = player.queue.pop_front()
            {
                player.credit -= COMMAND_COST;
                self.physics
                    .move_player(&mut player.state, &command, &others, TICK_SECONDS);
                player.last_run = number;
                (player.yaw, player.pitch) = (command.yaw, command.pitch);
                self.use_things(&mut player, &command);
            }
            if player.state.position.z < -2.0 * map_api::MAX_COORDINATE {
                // Fell out of a map that has a hole.
                player.state = PlayerState::at(self.spawns[0].position);
            }
            self.players[index] = Some(player);
        }
        if self.tick.is_multiple_of(TICKS_PER_SNAPSHOT) {
            self.send_snapshots();
        }
    }

    /// Uses what the player looks at, or nearly, from where the server has them,
    /// until they release the key, look away or get out of reach.
    fn use_things(&mut self, player: &mut Player, command: &Command) {
        let pressed = command.use_key && !player.use_held;
        player.use_held = command.use_key;
        if !pressed && player.using.is_none() {
            return;
        }
        let target = match command.use_key {
            true => self.find_used(player.state.eye(), command.direction()),
            false => None,
        };
        if pressed {
            player.using = target.filter(|id| self.world.press(*id).is_ok());
        } else if player.using != target {
            self.release(player.using.take());
        }
    }

    /// What the use key reaches: what the player looks at, or else what is
    /// closest to that and says `use true`. Small buttons would otherwise need
    /// a careful aim.
    fn find_used(&self, eye: Vec3, direction: Vec3) -> Option<EntityId> {
        let seen = |to: Vec3| {
            let mover = self.physics.looked_at(eye, to)?;
            self.movers.entity(mover)
        };
        let says = |id| self.world.get::<bool>(id, "use").ok();
        let ahead = seen(direction * USE_REACH);
        if ahead.and_then(says) == Some(true) {
            return ahead;
        }
        let mut near: Vec<(f32, EntityId, Vec3)> = self
            .movers
            .places(&self.world)
            .filter(|(id, _)| says(*id) == Some(true))
            .filter_map(|(id, bounds)| {
                let way = closest_to_look(&bounds, eye, direction) - eye;
                let straight = way.normalize_or_zero().dot(direction);
                let reached = way.length() <= USE_REACH && straight >= USE_AIM;
                reached.then_some((straight, id, way))
            })
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        near.into_iter()
            .take(USE_CHOICES)
            .find(|(_, id, way)| seen(*way) == Some(*id))
            .map(|(_, id, _)| id)
            // Types without the property may react in their own way.
            .or(ahead)
    }

    fn release(&mut self, using: Option<EntityId>) {
        if let Some(id) = using {
            // What was removed meanwhile has nothing to react with.
            let _ = self.world.release(id);
        }
    }

    fn send_snapshots(&mut self) {
        let everyone: Vec<Other> = self
            .players
            .iter()
            .enumerate()
            .filter_map(|(id, p)| {
                let p = p.as_ref()?;
                Some(Other {
                    id: id as u8,
                    position: p.state.position,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    ducked: p.state.ducked,
                    riding: self.physics.ridden(&p.state).map(|mover| mover as u16),
                })
            })
            .collect();
        let motions = self.movers.news(self.tick);
        let presses = self.movers.presses(self.tick, &self.world);
        let mut packets = Vec::new();
        for (id, player) in self.players.iter().enumerate() {
            let Some(player) = player else { continue };
            let others = everyone.iter().filter(|o| usize::from(o.id) != id);
            let message = ToClient::Snapshot {
                session: player.session,
                snapshot: Snapshot {
                    tick: self.tick,
                    command: player.last_run,
                    you: player.state,
                    others: others.copied().collect(),
                    motions: motions.clone(),
                    presses: presses.clone(),
                },
            };
            packets.push((player.address, message));
        }
        for (address, message) in packets {
            self.send(address, &message);
        }
    }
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
        let (min, max) = mover.bounds();
        entities[mover.entity].body = Some(Body::new(i, Bounds { min, max }));
    }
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
    /// Takes the commands that have not been seen yet.
    fn accept(&mut self, last: u32, commands: Vec<Command>) {
        let count = commands.len() as u32;
        for (i, command) in (0..count).zip(commands) {
            let Some(number) = last.checked_sub(count - 1 - i) else {
                continue;
            };
            if number > self.last_received && self.queue.len() < MAX_QUEUE {
                self.last_received = number;
                self.queue.push_back((number, command));
            }
        }
    }
}
