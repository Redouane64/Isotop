// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Keeps a device playing what a mixer calculates.
//!
//! A thread of its own opens the device, because that can take long. While there
//! is none, it asks the mixer for samples that nobody hears. So sounds still end
//! in time, and none waits to be heard late.
//!
//! The mixer is behind a lock, which the game holds only to change short lists.
//! Samples are copied before it and freed after it.

use crate::source::Source;
use crate::{Mixer, Sound, source};
use audio_api::*;
use glam::Vec3;
use std::any::Any;
use std::error::Error;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Until a device says otherwise.
const FIRST_RATE: u32 = 48_000;

/// How long closing waits for a sound library, which can get stuck.
const CLOSING: Duration = Duration::from_secs(2);

/// How often a stream is read. A second of it waits to be heard.
const READING: Duration = Duration::from_millis(100);

/// Opens the device that the player of the game wants to hear, and starts it. It
/// plays until the value that comes back is dropped.
pub type Open = Box<dyn FnMut(Feed) -> Result<Box<dyn Any>, Box<dyn Error>> + Send>;

enum Event {
    Failed(String),
    Closed,
}

/// Where a device gets its samples.
#[derive(Clone)]
pub struct Feed {
    mixer: Arc<Mutex<Mixer>>,
    events: Sender<Event>,
}

impl Feed {
    /// How many samples the device plays in a second.
    pub fn set_rate(&self, rate: u32) -> Result<(), AudioError> {
        self.mixer().set_rate(rate)
    }

    /// Fills `out` with the next samples, left and right, from -1 to 1.
    pub fn fill(&self, out: &mut [[f32; 2]]) {
        self.mixer().mix(out);
    }

    /// The device has stopped, for example because it was unplugged.
    pub fn fail(&self, why: impl ToString) {
        // Nobody listens once the player is gone.
        let _ = self.events.send(Event::Failed(why.to_string()));
    }

    fn mixer(&self) -> MutexGuard<'_, Mixer> {
        // A panic elsewhere must not reach the thread of a device.
        self.mixer.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The mixer together with a device. The device may be missing, refuse or
/// disappear; the game notices nothing of that.
pub struct Player {
    feed: Feed,
    /// Until the first use.
    unused: Option<Sender<()>>,
    thread: JoinHandle<()>,
}

impl Player {
    /// Opens the device when the game first sets a volume or has a sound, because many
    /// commands never do. After a failure, waits for `retry` before the next attempt.
    pub fn start(open: Open, retry: Duration) -> Result<Self, Box<dyn Error + Send + Sync>> {
        let (sender, events) = mpsc::channel();
        let feed = Feed {
            mixer: Arc::new(Mutex::new(Mixer::new(FIRST_RATE)?)),
            events: sender,
        };
        let theirs = feed.clone();
        let (unused, used) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                if used.recv().is_ok() {
                    run(open, &theirs, &events, retry);
                }
            })?;
        Ok(Self {
            feed,
            unused: Some(unused),
            thread,
        })
    }

    fn in_use(&mut self) -> &Feed {
        if let Some(unused) = self.unused.take() {
            // The thread waits until it is told, or until the player is closed.
            let _ = unused.send(());
        }
        &self.feed
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.unused = None;
        let _ = self.feed.events.send(Event::Closed);
        // Then nobody reads streams any more.
        self.feed.mixer().stop_all();
        // Programs should not end while a sound library still works.
        let start = Instant::now();
        while !self.thread.is_finished() {
            if start.elapsed() > CLOSING {
                tracing::warn!("the sound device does not close, so it is left alone");
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Returns when the stream has ended or was stopped.
fn read(feed: &Feed, mut source: Source) {
    loop {
        // In statements of their own, so that the device never waits for a file.
        let wanted = feed.mixer().wanted(source.id);
        let Some(wanted) = wanted else {
            return;
        };
        let is_complete = source.read(wanted);
        let next = source.next(wanted);
        feed.mixer().push(source.id, next, is_complete);
        if is_complete {
            return;
        }
        source.drop_next(wanted);
        std::thread::sleep(READING);
    }
}

/// Returns when the player is closed.
fn run(mut open: Open, feed: &Feed, events: &Receiver<Event>, retry: Duration) {
    // A device that fails again and again is reported once.
    let mut reported = false;
    loop {
        let mut worked = false;
        let problem = match open(feed.clone()) {
            Ok(device) => {
                let mut event = events.recv_timeout(retry);
                if event.is_err() {
                    worked = true;
                    reported = false;
                    tracing::info!("sound device ready");
                    event = events.recv().map_err(RecvTimeoutError::from);
                }
                drop(device);
                match event {
                    Ok(Event::Failed(why)) => why,
                    _ => return,
                }
            }
            Err(error) => error.to_string(),
        };
        if !reported {
            tracing::warn!(problem, "no sound device, so the game goes on silently");
            reported = true;
        }
        // Another device may be there already, when headphones are unplugged.
        let pause = if worked { Duration::ZERO } else { retry };
        if !go_on_silently(feed, events, pause) {
            return;
        }
    }
}

/// Lets sounds pass in their usual time. Returns false if the player is closed.
fn go_on_silently(feed: &Feed, events: &Receiver<Event>, duration: Duration) -> bool {
    const PAUSE: Duration = Duration::from_millis(20);
    let start = Instant::now();
    let mut mixed = 0;
    loop {
        // The device that is gone may have sent more failures.
        let closed = |event| matches!(event, Event::Closed);
        if events.try_iter().any(closed) {
            return false;
        }
        let passed = start.elapsed().min(duration);
        let due = (passed.as_secs_f64() * f64::from(feed.mixer().rate)) as usize;
        let mut nowhere = [[0.0; 2]; 256];
        while mixed < due {
            let count = nowhere.len().min(due - mixed);
            feed.fill(&mut nowhere[..count]);
            mixed += count;
        }
        if passed == duration {
            return true;
        }
        std::thread::sleep(PAUSE.min(duration - passed));
    }
}

impl Audio for Player {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        data.validate()?;
        let sound = Sound::copy(data);
        let mut mixer = self.in_use().mixer();
        let id = mixer.add(sound);
        let unused = mixer.take_unused();
        drop(mixer);
        drop(unused);
        Ok(id)
    }

    fn destroy_sound(&mut self, id: SoundId) {
        let mut mixer = self.feed.mixer();
        mixer.remove(id);
        let unused = mixer.take_unused();
        drop(mixer);
        drop(unused);
    }

    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        self.feed.mixer().play(play)
    }

    fn stop(&mut self, id: PlayingId) {
        self.feed.mixer().stop(id);
    }

    fn is_playing(&self, id: PlayingId) -> bool {
        self.feed.mixer().is_playing(id)
    }

    fn move_to(&mut self, id: PlayingId, position: Vec3) {
        self.feed.mixer().move_to(id, position);
    }

    fn muffle(&mut self, id: PlayingId, muffled: f32) {
        self.feed.mixer().muffle(id, muffled);
    }

    fn hold(&mut self, id: PlayingId, is_held: bool) {
        self.feed.mixer().hold(id, is_held);
    }

    fn play_stream(
        &mut self,
        stream: Box<dyn Stream>,
        group: Group,
        repeat: bool,
    ) -> Result<PlayingId, AudioError> {
        let rate = stream.rate();
        SoundData::check_rate(rate)?;
        let room = source::room(rate);
        let mut mixer = self.in_use().mixer();
        let id = mixer.begin_stream(rate, room, group);
        let unused = mixer.take_unused();
        drop(mixer);
        drop(unused);
        let feed = self.feed.clone();
        let source = Source::new(id, stream, repeat);
        let thread = std::thread::Builder::new().name("music".into());
        if let Err(error) = thread.spawn(move || read(&feed, source)) {
            tracing::warn!(%error, "no music");
            self.stop(id);
        }
        Ok(id)
    }

    fn set_listener(&mut self, listener: Listener) {
        self.feed.mixer().set_listener(listener);
    }

    fn set_volume(&mut self, group: Group, volume: f32) {
        self.in_use().mixer().set_volume(group, volume);
    }
}
