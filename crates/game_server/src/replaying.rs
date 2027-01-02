// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays a recorded game again. Its players get their commands from the recording, and
//! someone else can watch.

use crate::abuse::Dropped;
use crate::recording::{Recorder, system};
use crate::saving::Newcomer;
use crate::{MAX_QUEUE, Player, SaveError, Server, Start};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::{Farewell, Refusal, ToClient, ToServer, VERSION};
use glam::Vec3;
use physics_api::PlayerState;
use recordings::{Event, Header, Recording};
use std::fmt;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use world::{PlayerId, Said};

/// The address of the players in a recording.
pub(crate) const NOBODY: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
/// Places to start and saved games, before the first tick.
const MAX_STARTS: u32 = 8;
/// Whoever watches. No player has this id.
pub(crate) const WATCHER: PlayerId = PlayerId::from_bits(0);

pub(crate) struct Replay {
    recording: Recording,
    watcher: Option<Player>,
    progress: Progress,
}

/// How far a replay is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// Those that ran, and those that the recording has.
    pub tick: u32,
    pub ticks: u32,
    /// The first moment that was not as in the recording.
    pub difference: Option<Difference>,
    /// How far a player was at most from where they were in the recording, in metres. This
    /// is compared once a second. Infinite if someone was missing.
    pub farthest: f32,
    /// Texts of players that the recording leaves out. Scripts may have read them.
    pub left_out: u32,
    /// Players whose names the recording leaves out. They have other ones here.
    pub names_left_out: u32,
}

impl Progress {
    pub fn has_ended(&self) -> bool {
        self.tick == self.ticks
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The first one is 1.
    pub tick: u32,
    pub what: Differs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Differs {
    /// Where a player is or looks, the random numbers, or how many entities there are.
    Players,
    /// Something else in the world, in the second before.
    World,
}

/// Why a recording can't be played with this server.
#[derive(Clone, Debug, PartialEq)]
pub enum ReplayError {
    /// The server has already run.
    NotNew,
    /// No program does so much before a game begins.
    TooMuch,
    /// These rules of the game are no longer the same.
    OtherVersion {
        engine: String,
    },
    OtherMap(String),
    OtherPlaces(u8),
    Saved(SaveError),
    World(world::Error),
}

impl fmt::Display for ReplayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotNew => f.write_str("this only works before a game has begun"),
            Self::TooMuch => f.write_str("the recorded game is damaged"),
            Self::OtherVersion { engine } => write!(
                f,
                "this game was recorded with version {engine} of the engine, where players \
                 and packets follow other rules"
            ),
            Self::OtherMap(map) => write!(
                f,
                "the map {map:?} is not the same any more as when this game was recorded"
            ),
            Self::OtherPlaces(places) => {
                write!(f, "the game was recorded with {places} places for players")
            }
            Self::Saved(error) => error.fmt(f),
            Self::World(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for ReplayError {}

/// What is different between a program and the recording, but need not matter.
pub fn doubts(header: &Header, content: u64) -> Vec<String> {
    let mut doubts = Vec::new();
    if header.content != content {
        doubts.push("the scripts of the game are not the same any more".into());
    }
    if header.system != system() {
        let (then, now) = (&header.system, system());
        doubts.push(format!(
            "it was recorded on {then}, and {now} can calculate a little differently"
        ));
    }
    doubts
}

impl Server {
    /// Plays a recorded game instead of one with new players. This server must be new, of
    /// the same map and with as many places, and needs everything else that it had then,
    /// such as actions and scripts. Call this last, and then [`update`](Self::update) as
    /// always. Whoever joins only watches: see [`watch_from`](Self::watch_from).
    pub fn replay(&mut self, recording: Recording) -> Result<(), ReplayError> {
        if self.tick != 0 || self.joined != 0 {
            return Err(ReplayError::NotNew);
        }
        let header = &recording.header;
        if header.protocol != VERSION {
            return Err(ReplayError::OtherVersion {
                engine: header.engine.clone(),
            });
        }
        if (&*header.map, header.map_checksum) != (&*self.map_name, self.map_checksum) {
            return Err(ReplayError::OtherMap(header.map.clone()));
        }
        if usize::from(header.max_players) != self.players.len() {
            return Err(ReplayError::OtherPlaces(header.max_players));
        }
        self.seed = header.seed;
        self.world.seed_random(header.seed);
        self.recorder = Recorder::Off;
        let mut replay = Replay {
            progress: Progress {
                ticks: recording.ticks(),
                ..Progress::default()
            },
            recording,
            watcher: None,
        };
        // Each makes those before it useless, and takes longer than the last.
        let mut starts = 0;
        while let Some(event) = replay.recording.peek() {
            starts += u32::from(matches!(event, Event::Start { .. } | Event::Restored(_)));
            if starts > MAX_STARTS {
                return Err(ReplayError::TooMuch);
            }
            match event {
                Event::Rule { name, value } => {
                    self.set_rule(&name, value).map_err(ReplayError::World)?;
                }
                Event::Keep { name, value } => {
                    self.keep(&name, value).map_err(ReplayError::World)?;
                }
                Event::AllowCheats(allowed) => self.allow_cheats(allowed),
                Event::Start { eye, yaw, pitch } => {
                    self.start_first(eye, yaw, pitch);
                }
                Event::NextSpawn(next) => {
                    self.next_spawn = usize::from(next) % self.spawns.len();
                }
                Event::Restored(saved) => {
                    let saved = save_format::read_state(&saved, save_format::FORMAT);
                    let saved = saved.map_err(SaveError::Unreadable);
                    let restored = saved.and_then(|saved| self.restore(&saved));
                    restored.map_err(ReplayError::Saved)?;
                }
                _ => break,
            }
            replay.recording.next_event();
        }
        self.replay = Some(replay);
        Ok(())
    }

    /// How far the replay is. `None` without one.
    pub fn progress(&self) -> Option<&Progress> {
        self.replay.as_ref().map(|replay| &replay.progress)
    }

    /// Where whoever watches a replay is, which decides what they hear.
    pub fn watch_from(&mut self, place: Vec3) {
        let replay = self.replay.as_mut();
        if let Some(watcher) = replay.and_then(|replay| replay.watcher.as_mut()) {
            watcher.state = PlayerState::at(place);
        }
    }

    /// Takes what came in before the next tick from the recording, if this is a replay.
    /// Returns `false` at its end.
    pub(crate) fn feed(&mut self) -> bool {
        loop {
            let Some(replay) = &mut self.replay else {
                return true;
            };
            match replay.recording.peek() {
                None => return false,
                Some(Event::Tick(_)) => return true,
                Some(event) => {
                    replay.recording.next_event();
                    self.repeat(event);
                }
            }
        }
    }

    fn repeat(&mut self, event: Event) {
        match event {
            Event::Joined { place, name } => {
                let place = usize::from(place);
                self.remove(place, "joined again");
                self.seat(place, (NOBODY, 0, 0), name, None);
            }
            Event::Left(place) => self.remove(place.into(), "left"),
            Event::Command {
                place,
                number,
                given,
            } => {
                // More never wait, whatever a file says.
                let player = self.player_at(place);
                if let Some(player) = player.filter(|player| player.queue.len() < MAX_QUEUE) {
                    player.last_received = number;
                    player.queue.push_back((number, given));
                }
            }
            Event::Cheat { place, cheat } => {
                if let Some(player) = self.player_at(place) {
                    player.cheats.waiting = Some(cheat);
                }
            }
            Event::Said {
                place,
                channel,
                text,
            } => {
                if let Some(player) = self.player_at(place).map(|player| player.id) {
                    self.world.add_said(Said {
                        player,
                        channel,
                        text,
                    });
                }
            }
            Event::HadName => {
                if let Some(replay) = &mut self.replay {
                    replay.progress.names_left_out += 1;
                }
            }
            Event::SaidSomething => {
                if let Some(replay) = &mut self.replay {
                    replay.progress.left_out += 1;
                }
            }
            Event::Delay { place, delay } => {
                if let Some(player) = self.player_at(place) {
                    player.listed_delay = delay;
                }
            }
            Event::KnowsPitch { place, number } => {
                if let Some(player) = self.player_at(place) {
                    player.knows_tilt = number;
                }
            }
            Event::Rule { name, value } => {
                if let Err(error) = self.set_rule(&name, value) {
                    tracing::warn!(%error, "a rule in the recording is wrong");
                }
            }
            Event::Keep { name, value } => {
                if let Err(error) = self.keep(&name, value) {
                    tracing::warn!(%error, "a value in the recording is wrong");
                }
            }
            Event::AllowCheats(allowed) => self.allow_cheats(allowed),
            // No server writes these after its first tick.
            Event::Start { .. } | Event::Restored(_) | Event::NextSpawn(_) => {}
            // Of a file that someone has made by hand.
            Event::Check { .. } | Event::Tick(_) => {}
        }
    }

    fn player_at(&mut self, place: u8) -> Option<&mut Player> {
        self.players.get_mut(usize::from(place))?.as_mut()
    }

    /// Finds out whether the last tick was as in the recording.
    pub(crate) fn compare(&mut self) {
        let Some(replay) = &mut self.replay else {
            return;
        };
        let Some(Event::Tick(expected)) = replay.recording.next_event() else {
            return;
        };
        let check = match replay.recording.peek() {
            Some(Event::Check { world, players }) => {
                replay.recording.next_event();
                Some((world, players))
            }
            _ => None,
        };
        // What the world wants from the program was done then, or not.
        self.world.take_asks();
        let has_same_players = self.checksum() == expected;
        let found = check.and_then(|expected| Some((expected, self.check()?)));
        let Some(Replay { progress, .. }) = &mut self.replay else {
            return;
        };
        progress.tick += 1;
        let mut what = (!has_same_players).then_some(Differs::Players);
        if let Some((
            (world, players),
            Event::Check {
                world: now,
                players: there,
            },
        )) = found
        {
            if world != now {
                what = what.or(Some(Differs::World));
            }
            progress.farthest = progress.farthest.max(farthest(&players, &there));
        }
        if let Some(what) = what.filter(|_| progress.difference.is_none()) {
            let tick = progress.tick;
            let seconds = f64::from(tick) / f64::from(TICKS_PER_SECOND);
            tracing::warn!(
                tick,
                seconds,
                ?what,
                "the replay is no longer as the recording"
            );
            progress.difference = Some(Difference { tick, what });
        }
    }

    /// Answers whoever watches. Returns what means the same in any game.
    pub(crate) fn handle_watcher(
        &mut self,
        from: SocketAddr,
        message: ToServer,
    ) -> Result<Option<ToServer>, Dropped> {
        let now = self.now;
        let replay = self.replay.as_mut();
        let watcher = replay.and_then(|replay| replay.watcher.as_mut());
        match message {
            ToServer::Hello { .. } => return Ok(Some(message)),
            ToServer::Join { nonce, token, .. } => {
                let old = watcher.map(|w| ((w.address, w.nonce), w.session, [w.yaw, w.pitch]));
                self.check_token(from, nonce, token)?;
                match old {
                    // Our welcome was lost.
                    Some((who, session, look)) if who == (from, nonce) => {
                        self.welcome(from, nonce, session, look);
                    }
                    Some(_) => {
                        let reason = Refusal::Full;
                        self.send(from, &ToClient::Refused { nonce, reason });
                    }
                    None => self.join_watcher(from, nonce)?,
                }
            }
            ToServer::Input {
                session,
                seen,
                last,
                ..
            } => {
                let watcher = watcher.filter(|w| (w.address, w.session) == (from, session));
                let watcher = watcher.ok_or(Dropped::Unknown)?;
                watcher.known.confirm(seen);
                watcher.last_run = last;
                watcher.last_heard = now;
                watcher.playing = true;
            }
            ToServer::Talk {
                session, listed, ..
            } => {
                let watcher = watcher.filter(|w| (w.address, w.session) == (from, session));
                watcher.ok_or(Dropped::Unknown)?.rows.confirm(listed);
            }
            ToServer::Bye { session } => {
                let replay = self.replay.as_mut().ok_or(Dropped::Unknown)?;
                let is_theirs = |w: &mut Player| (w.address, w.session) == (from, session);
                replay.watcher.take_if(is_theirs).ok_or(Dropped::Unknown)?;
            }
            _ => return Err(Dropped::Unknown),
        }
        Ok(None)
    }

    fn join_watcher(&mut self, from: SocketAddr, nonce: u64) -> Result<(), Dropped> {
        let Ok(session) = getrandom::u64() else {
            return Err(Dropped::Unknown);
        };
        let start = self.spawns[0];
        let newcomer = Newcomer::new(WATCHER, start);
        let name = self.free_name(None);
        let watcher = self.new_player(&newcomer, (from, nonce, session), name);
        self.watch(watcher);
        let Start { yaw, pitch, .. } = start;
        self.welcome(from, nonce, session, [yaw, pitch]);
        Ok(())
    }

    pub(crate) fn take_watcher(&mut self) -> Option<Player> {
        self.replay.as_mut()?.watcher.take()
    }

    fn watch(&mut self, watcher: Player) {
        if let Some(replay) = &mut self.replay {
            replay.watcher = Some(watcher);
        }
    }

    /// After they had the last place for a moment.
    pub(crate) fn put_watcher_back(&mut self) {
        if let Some(watcher) = self.players.pop().flatten() {
            self.watch(watcher);
        }
    }

    /// Says so to whoever watches.
    pub(crate) fn dismiss_watcher(&mut self) {
        if let Some(watcher) = self.take_watcher() {
            let (session, reason) = (watcher.session, Farewell::Stopped);
            self.send(watcher.address, &ToClient::Bye { session, reason });
        }
    }
}

/// How far someone is at most from where they were.
fn farthest(then: &[(u8, Vec3)], now: &[(u8, Vec3)]) -> f32 {
    let places = |list: &[(u8, Vec3)]| list.iter().map(|(place, _)| *place).collect::<Vec<_>>();
    if places(then) != places(now) {
        return f32::INFINITY;
    }
    let pairs = then.iter().zip(now);
    let distances = pairs.map(|((_, a), (_, b))| a.distance(*b));
    distances.fold(0.0, f32::max)
}
