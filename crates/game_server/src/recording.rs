// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Writes down what comes into the server from outside, so that the same game can be
//! played again. What the world makes of it follows by itself.

use crate::{Player, Server};
use game_shared::TICKS_PER_SECOND;
use game_shared::protocol::VERSION;
use recordings::{Event, Header, Writer};
use siphasher::sip::SipHasher13;
use std::error::Error;
use std::fmt;
use std::hash::Hasher;
use std::io::Write;
use std::path::{Path, PathBuf};
use world::{Channel, PlayerName, TalkText};

/// What a program says about its recording.
pub struct About {
    /// See [`Header::content`].
    pub content: u64,
    /// Whether to record the names of players and what they write. Ask them first.
    pub has_talk: bool,
}

/// The game has already begun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RecordError;

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a game can only be recorded from its start")
    }
}

impl Error for RecordError {}

pub(crate) enum Recorder {
    /// Nobody has joined yet. Someone may still ask for a recording, and these belong to
    /// it.
    Waits(Vec<Event>),
    Off,
    On(Box<On>),
}

pub(crate) struct On {
    writer: Writer,
    to: Box<dyn Write>,
    has_talk: bool,
}

impl Default for Recorder {
    fn default() -> Self {
        Self::Waits(Vec::new())
    }
}

impl Recorder {
    pub fn add(&mut self, event: impl FnOnce() -> Event) {
        match self {
            Self::Waits(events) => events.push(event()),
            Self::Off => {}
            Self::On(on) => on.writer.add(&event()),
        }
    }

    /// `name` is the one that the player chose.
    pub fn join(&mut self, place: usize, name: Option<&PlayerName>) {
        if matches!(self, Self::Waits(_)) {
            *self = Self::Off;
        }
        let Self::On(on) = self else { return };
        on.writer.add(&Event::Joined {
            place: place as u8,
            name: name.filter(|_| on.has_talk).cloned(),
        });
        if name.is_some() && !on.has_talk {
            on.writer.add(&Event::HadName);
        }
    }

    pub fn say(&mut self, place: Option<usize>, channel: &Channel, text: &TalkText) {
        let Self::On(on) = self else { return };
        let event = match place.filter(|_| on.has_talk) {
            Some(place) => Event::Said {
                place: place as u8,
                channel: channel.clone(),
                text: text.clone(),
            },
            None => Event::SaidSomething,
        };
        on.writer.add(&event);
    }

    /// Gives the file what it doesn't have yet.
    fn flush(&mut self) {
        let Self::On(on) = self else { return };
        let bytes = on.writer.take();
        if let Err(error) = on.to.write_all(&bytes).and_then(|()| on.to.flush()) {
            tracing::warn!(%error, "the recording ends here, because it can't be written");
            *self = Self::Off;
        }
    }
}

impl Drop for On {
    fn drop(&mut self) {
        let bytes = self.writer.take();
        if let Err(error) = self.to.write_all(&bytes).and_then(|()| self.to.flush()) {
            tracing::warn!(%error, "the end of the recording is missing");
        }
    }
}

impl Server {
    /// Records the game from its start until the server is gone or goes on with another
    /// map. It gets the bytes of a file about once a second. Call this before anyone joins.
    /// The recording also has what was done with this server before, such as restoring a
    /// saved game.
    ///
    /// Without [`About::has_talk`] it has nothing that says who played: no names, texts or
    /// addresses.
    pub fn record(&mut self, to: Box<dyn Write>, about: About) -> Result<(), RecordError> {
        let Recorder::Waits(events) = &mut self.recorder else {
            return Err(RecordError);
        };
        let has_talk = about.has_talk;
        let mut writer = Writer::new(&Header {
            engine: env!("CARGO_PKG_VERSION").into(),
            protocol: VERSION,
            system: system(),
            map: self.map_name.clone(),
            map_checksum: self.map_checksum,
            content: about.content,
            max_players: self.players.len() as u8,
            seed: self.seed,
            has_talk,
        });
        for event in events {
            writer.add(event);
        }
        self.recorder = Recorder::On(Box::new(On {
            writer,
            to,
            has_talk,
        }));
        Ok(())
    }

    /// The same into a new file in this folder, which the log names.
    pub fn record_in(&mut self, folder: &Path, about: About) -> Result<PathBuf, Box<dyn Error>> {
        let made = recordings::create(folder, &self.map_name);
        let (path, file) = made.map_err(|error| format!("the game can't be recorded: {error}"))?;
        self.record(Box::new(file), about)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        tracing::info!(file = &*name, "the game is recorded");
        Ok(path)
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.recorder, Recorder::On(_))
    }

    /// Ends the recording, because something changes that it can't contain.
    pub(crate) fn stop_recording_changed(&mut self) {
        if self.is_recording() {
            tracing::warn!("the recording ends here, because files of the game have changed");
            self.recorder = Recorder::Off;
        }
    }

    /// Writes down what became of the tick, or compares it with a recording.
    pub(crate) fn finish_tick(&mut self) {
        if let Recorder::Waits(_) = self.recorder {
            self.recorder = Recorder::Off;
        }
        if self.is_recording() {
            let (checksum, check) = (self.checksum(), self.check());
            self.recorder.add(|| Event::Tick(checksum));
            if let Some(check) = check {
                self.recorder.add(|| check);
                self.recorder.flush();
            }
        }
        self.compare();
    }

    /// Of what is most important, for every tick.
    pub(crate) fn checksum(&self) -> u16 {
        let mut hasher = SipHasher13::new();
        for (place, player) in self.players.iter().enumerate() {
            let Some(player) = player else { continue };
            hasher.write_u8(place as u8);
            player.hash_state(&mut hasher);
        }
        hasher.write_u64(self.world.random_state());
        hasher.write_usize(self.world.count());
        hasher.finish() as u16
    }

    /// Of everything, once a second.
    pub(crate) fn check(&self) -> Option<Event> {
        if !self.tick.is_multiple_of(TICKS_PER_SECOND) {
            return None;
        }
        let present = self.players.iter().flatten();
        let present: Vec<_> = present.map(|player| (player.id, player.using)).collect();
        let mut hasher = SipHasher13::new();
        let world = save_format::encode(&self.world.save_with(&present));
        hasher.write(&world.unwrap_or_default());
        self.falling.hash(&mut hasher);
        let players = self.players.iter().enumerate();
        let players =
            players.filter_map(|(place, p)| Some((place as u8, p.as_ref()?.state.position)));
        Some(Event::Check {
            world: hasher.finish() as u32,
            players: players.collect(),
        })
    }
}

impl Player {
    fn hash_state(&self, hasher: &mut SipHasher13) {
        let state = &self.state;
        let numbers = [state.position, state.velocity].map(|vector| vector.to_array());
        for number in numbers.concat().iter().chain(&[self.yaw, self.pitch]) {
            hasher.write_u32(number.to_bits());
        }
        let flags = [
            state.on_ground,
            state.ducked,
            state.jump_held,
            state.off_ladder,
        ];
        hasher.write(&flags.map(u8::from));
    }
}

/// The one that this program was made for.
pub(crate) fn system() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}
