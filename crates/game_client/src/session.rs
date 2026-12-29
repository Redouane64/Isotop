// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A player's connection to a server, without the picture.
//!
//! Waiting for the server would make every key feel late. So the client moves
//! its own player at once, with the same physics as the server, and keeps the
//! commands that the server has not confirmed yet. When the server's answer
//! arrives, the client starts from that and applies those commands again.
//! Other players are shown a moment in the past, between two known positions.

use crate::LoadMap;
use crate::scene::Figure;
use game_shared::protocol::*;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use glam::Vec3;
use map_api::Map;
use net_api::{MAX_PACKET, Transport};
use physics_api::{Bounds, Command, Physics, PlayerState, Touched};
use std::collections::{BTreeMap, VecDeque};
use std::error::Error;
use std::f32::consts::{PI, TAU};
use std::fmt;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

const RESEND: Duration = Duration::from_millis(300);
const TIMEOUT: Duration = Duration::from_secs(10);
/// Without news from the server for this many ticks, the player stops moving.
const MAX_UNCONFIRMED: usize = 2 * TICKS_PER_SECOND as usize;
/// How far in the past other players are shown, in seconds. It covers one lost
/// snapshot in a row and some unevenness.
const VIEW_DELAY: f64 = 0.1;
/// The server's correction is spread out unless it is larger than this.
const MAX_SMOOTHED: f32 = 2.0;
/// A change in height within one tick that must be a step and not a ramp.
const STEP: f32 = 0.14;
/// How fast corrections and steps fade from the view: the part left after a second.
const FADE: f32 = 1e-5;
const MAX_PACKETS: usize = 256;

#[derive(Debug)]
pub enum SessionError {
    NoAnswer,
    Refused(Refusal),
    Map(Box<dyn Error>),
    OtherMap(String),
    Lost,
    Closed,
}

impl fmt::Display for SessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAnswer => write!(f, "the server does not answer"),
            Self::Refused(Refusal::Full) => write!(f, "the server is full"),
            Self::Refused(Refusal::Version) => {
                write!(f, "the server runs another version of the game")
            }
            Self::Map(e) => write!(f, "cannot load the server's map: {e}"),
            Self::OtherMap(name) => write!(f, "the server has another version of the map {name:?}"),
            Self::Lost => write!(f, "the connection to the server was lost"),
            Self::Closed => write!(f, "the server closed the connection"),
        }
    }
}

impl Error for SessionError {}

pub struct Session {
    transport: Box<dyn Transport>,
    server: SocketAddr,
    physics: physics_api::Backend,
    load_map: LoadMap,
    /// Marks the answers to this session's own request.
    nonce: u64,
    token: Option<u64>,
    started: Option<Duration>,
    next_send: Duration,
    world: Option<World>,
    left: bool,
}

struct World {
    session: u64,
    map: Arc<Map>,
    yaw: f32,
    physics: Box<dyn Physics>,
    last_heard: Duration,
    /// `None` until the first snapshot.
    player: Option<Predicted>,
    /// Sent but not confirmed, oldest first.
    commands: VecDeque<(u32, Command)>,
    last_command: u32,
    next_tick: Duration,
    snapshot_tick: u32,
    /// The server's clock minus ours, in seconds.
    clock: f64,
    others: BTreeMap<u8, Track>,
}

struct Predicted {
    state: PlayerState,
    touched: Touched,
    eye_before: Vec3,
    eye: Vec3,
    /// What the view still has to catch up with.
    offset: Vec3,
}

/// Where another player was, by the server's clock in seconds.
type Track = VecDeque<(f64, Other)>;

impl Session {
    pub fn new(
        transport: Box<dyn Transport>,
        server: SocketAddr,
        physics: physics_api::Backend,
        load_map: LoadMap,
    ) -> Result<Self, getrandom::Error> {
        let mut nonce = [0; 8];
        getrandom::fill(&mut nonce)?;
        Ok(Self {
            transport,
            server,
            physics,
            load_map,
            nonce: u64::from_le_bytes(nonce),
            token: None,
            started: None,
            next_send: Duration::ZERO,
            world: None,
            left: false,
        })
    }

    /// The map to show and which way to look at first, once joined.
    pub fn map(&self) -> Option<(&Arc<Map>, f32)> {
        self.world.as_ref().map(|w| (&w.map, w.yaw))
    }

    /// This player, as predicted. `None` until the server has answered.
    pub fn player(&self) -> Option<&PlayerState> {
        Some(&self.world.as_ref()?.player.as_ref()?.state)
    }

    /// What this player stands on, as its position in the map's textures.
    pub fn ground(&self) -> Option<usize> {
        self.world.as_ref()?.player.as_ref()?.touched.ground
    }

    /// Call every frame, with a clock that starts anywhere.
    pub fn update(&mut self, now: Duration, command: Command) -> Result<(), SessionError> {
        let started = *self.started.get_or_insert(now);
        self.receive(now)?;
        let Some(world) = &mut self.world else {
            if now.saturating_sub(started) > TIMEOUT {
                return Err(SessionError::NoAnswer);
            }
            if now >= self.next_send {
                self.next_send = now + RESEND;
                let nonce = self.nonce;
                self.send(&match self.token {
                    Some(token) => ToServer::Join { nonce, token },
                    None => ToServer::Hello { nonce },
                });
            }
            return Ok(());
        };
        if now.saturating_sub(world.last_heard) > TIMEOUT {
            return Err(SessionError::Lost);
        }
        let packets = world.run_ticks(now, command);
        for packet in packets {
            self.send(&packet);
        }
        Ok(())
    }

    /// Tells the server, a few times because packets get lost.
    pub fn leave(&mut self) {
        if let Some(world) = &self.world
            && !self.left
        {
            let session = world.session;
            for _ in 0..3 {
                self.send(&ToServer::Bye { session });
            }
            self.left = true;
        }
    }

    fn send(&mut self, message: &ToServer) {
        if let Err(error) = self.transport.send(self.server, &message.encode()) {
            tracing::debug!(%error, "a packet could not be sent");
        }
    }

    fn receive(&mut self, now: Duration) -> Result<(), SessionError> {
        let mut buffer = [0; MAX_PACKET + 1];
        for _ in 0..MAX_PACKETS {
            let (size, from) = match self.transport.receive(&mut buffer) {
                Ok(Some(received)) => received,
                Ok(None) => break,
                Err(error) => {
                    tracing::warn!(%error, "receiving failed");
                    break;
                }
            };
            if from != self.server {
                continue;
            }
            if let Ok(message) = ToClient::decode(&buffer[..size]) {
                self.handle(now, message)?;
            }
        }
        Ok(())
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
                    map: name,
                    checksum,
                    yaw,
                },
                None,
            ) if nonce == self.nonce => {
                let (map, ours) = (self.load_map)(&name).map_err(SessionError::Map)?;
                if ours != checksum {
                    return Err(SessionError::OtherMap(name));
                }
                tracing::info!(map = name, "joined");
                self.world = Some(World {
                    session,
                    yaw,
                    physics: (self.physics.create)(&map),
                    map: Arc::new(map),
                    last_heard: now,
                    player: None,
                    commands: VecDeque::new(),
                    last_command: 0,
                    next_tick: now,
                    snapshot_tick: 0,
                    clock: 0.0,
                    others: BTreeMap::new(),
                });
            }
            (ToClient::Snapshot { session, snapshot }, Some(world)) if session == world.session => {
                world.last_heard = now;
                world.apply(now, snapshot);
            }
            (ToClient::Bye { session }, Some(world)) if session == world.session => {
                return Err(SessionError::Closed);
            }
            _ => {}
        }
        Ok(())
    }

    /// Where this player's eyes are at this moment, between two ticks.
    pub fn eye(&self, now: Duration) -> Option<Vec3> {
        let world = self.world.as_ref()?;
        let player = world.player.as_ref()?;
        let left = world.next_tick.saturating_sub(now).as_secs_f32() / TICK_SECONDS;
        Some(player.eye.lerp(player.eye_before, left.clamp(0.0, 1.0)))
    }

    /// The other players as they should be drawn now.
    pub fn figures(&self, now: Duration) -> Vec<Figure> {
        let Some(world) = &self.world else {
            return Vec::new();
        };
        let time = now.as_secs_f64() + world.clock - VIEW_DELAY;
        let tracks = world.others.values();
        tracks.filter_map(|track| between(track, time)).collect()
    }
}

/// A player's position at a time, between the two known ones around it.
fn between(track: &Track, time: f64) -> Option<Figure> {
    let after = track
        .iter()
        .position(|(t, _)| *t > time)
        .unwrap_or(track.len());
    let first = track.get(after.saturating_sub(1))?;
    let ((t0, a), (t1, b)) = (first, track.get(after).unwrap_or(first));
    let share = if t1 > t0 {
        ((time - t0) / (t1 - t0)).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    // The short way around.
    let turn = (b.yaw - a.yaw + PI).rem_euclid(TAU) - PI;
    Some(Figure {
        position: a.position.lerp(b.position, share),
        yaw: a.yaw + turn * share,
        ducked: a.ducked,
    })
}

impl World {
    /// Moves the player for every tick that is due, and says what to send.
    fn run_ticks(&mut self, now: Duration, command: Command) -> Vec<ToServer> {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        if now > self.next_tick + tick * MAX_COMMANDS as u32 {
            self.next_tick = now; // The program was paused.
        }
        let mut packets = Vec::new();
        while self.next_tick <= now {
            self.next_tick += tick;
            if self.commands.len() >= MAX_UNCONFIRMED {
                continue;
            }
            let obstacles = self.obstacles();
            let Some(player) = &mut self.player else {
                // Tells the server that the welcome arrived.
                packets.push(self.input());
                continue;
            };
            self.last_command += 1;
            self.commands.push_back((self.last_command, command));
            let before = player.state;
            player.touched =
                self.physics
                    .move_player(&mut player.state, &command, &obstacles, TICK_SECONDS);
            player.advance_view(&before);
            packets.push(self.input());
        }
        packets
    }

    fn input(&self) -> ToServer {
        let skip = self.commands.len().saturating_sub(MAX_COMMANDS);
        ToServer::Input {
            session: self.session,
            last: self.last_command,
            commands: self.commands.iter().skip(skip).map(|(_, c)| *c).collect(),
        }
    }

    /// The other players, as last heard.
    fn obstacles(&self) -> Vec<Bounds> {
        let latest = self.others.values().filter_map(|t| t.back());
        latest
            .map(|(_, o)| {
                let ducked = o.ducked;
                PlayerState {
                    ducked,
                    ..PlayerState::at(o.position)
                }
                .bounds()
            })
            .collect()
    }

    fn apply(&mut self, now: Duration, snapshot: Snapshot) {
        if snapshot.tick <= self.snapshot_tick || snapshot.command > self.last_command {
            return; // Overtaken by a newer one, or nonsense.
        }
        self.snapshot_tick = snapshot.tick;
        self.track(now, &snapshot);

        while self
            .commands
            .front()
            .is_some_and(|(number, _)| *number <= snapshot.command)
        {
            self.commands.pop_front();
        }
        let mut state = snapshot.you;
        let obstacles = self.obstacles();
        for (_, command) in &self.commands {
            self.physics
                .move_player(&mut state, command, &obstacles, TICK_SECONDS);
        }
        match &mut self.player {
            Some(player) => player.correct(state),
            None => {
                let eye = state.position + Vec3::Z * state.eye_height();
                self.player = Some(Predicted {
                    state,
                    touched: Touched::default(),
                    eye_before: eye,
                    eye,
                    offset: Vec3::ZERO,
                });
            }
        }
    }

    fn track(&mut self, now: Duration, snapshot: &Snapshot) {
        let time = f64::from(snapshot.tick) / f64::from(TICKS_PER_SECOND);
        let clock = time - now.as_secs_f64();
        if self.player.is_none() || (clock - self.clock).abs() > 0.25 {
            self.clock = clock;
        } else {
            // Packets arrive unevenly, so follow the average.
            self.clock += (clock - self.clock) * 0.1;
        }
        self.others
            .retain(|id, _| snapshot.others.iter().any(|o| o.id == *id));
        for other in &snapshot.others {
            let track = self.others.entry(other.id).or_default();
            if track.len() == 32 {
                track.pop_front();
            }
            track.push_back((time, *other));
        }
    }
}

impl Predicted {
    fn eye_of(state: &PlayerState) -> Vec3 {
        state.position + Vec3::Z * state.eye_height()
    }

    /// After a tick: glide over steps and into a crouch instead of jumping.
    fn advance_view(&mut self, before: &PlayerState) {
        let after = &self.state;
        let climbed = (after.position.z - before.position.z).abs();
        let stepped = before.on_ground && after.on_ground && climbed > STEP;
        if stepped || before.ducked != after.ducked {
            self.offset.z += Self::eye_of(before).z - Self::eye_of(after).z;
        }
        self.offset *= FADE.powf(TICK_SECONDS);
        self.eye_before = self.eye;
        self.eye = Self::eye_of(after) + self.offset;
    }

    /// The server disagreed: be there at once, but let the view follow gently.
    fn correct(&mut self, state: PlayerState) {
        let by = Self::eye_of(&self.state) - Self::eye_of(&state);
        self.state = state;
        if by.length() > 0.001 {
            tracing::debug!(metres = by.length(), "position corrected");
        }
        self.offset += by;
        if self.offset.length() > MAX_SMOOTHED {
            self.offset = Vec3::ZERO;
            self.eye = Self::eye_of(&state);
            self.eye_before = self.eye;
        }
    }
}
