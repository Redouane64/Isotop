// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Plays what a mixer calculates, until nobody wants to hear it any more.
//!
//! What waits to be heard makes a sound late. So the program is asked to keep little, the
//! pipe to it is as small as possible, and the mixer calculates only what fits into it.

use crate::{CHECK, Errors, Playing, try_each};
use audio_api::{Feed, Speakers};
use rustix::io::ioctl_fionbio;
use rustix::pipe::fcntl_setpipe_size;
use std::io::{ErrorKind, Write};
use std::path::PathBuf;
use std::process::ChildStdin;
use std::sync::Arc;
use std::thread::{self, JoinHandle};

const RATE: u32 = 48_000;

/// Samples that are calculated at once, about 5 ms.
const PIECE: usize = 256;

/// The smallest pipe there is, in bytes: 21 ms. Systems with larger pages make it one page.
const PIPE: usize = 4096;

/// A program that took this many samples, for 2 seconds, was heard. What ends it later has
/// other reasons, such as a sound system that starts again.
const WORKED: usize = 2 * RATE as usize;

/// `folders` is where to look for the programs, each time anew.
pub fn speakers(folders: Vec<PathBuf>) -> Speakers {
    Speakers(Box::new(move |feed| {
        feed.set_rate(RATE)?;
        let playing = Arc::new(Playing::default());
        let (theirs, folders) = (Arc::clone(&playing), folders.clone());
        let work = move || {
            if let Err(problem) = play(&theirs, &folders, &*feed) {
                feed.fail(&problem);
            }
        };
        let thread = thread::Builder::new().name("speakers".into()).spawn(work)?;
        Ok(Box::new(Open {
            playing,
            thread: Some(thread),
        }))
    }))
}

struct Open {
    playing: Arc<Playing>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Open {
    fn drop(&mut self) {
        self.playing.stop();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Returns when it was stopped. Fails if no program works, or if one stops that has worked.
fn play(playing: &Playing, folders: &[PathBuf], feed: &dyn Feed) -> Result<(), String> {
    let mut stopped = None;
    try_each(folders, |program, path| {
        let options = [program.options, &[program.soon]].concat();
        let mut taken = 0;
        let write = |input, errors: &mut Errors| write(playing, input, errors, feed, &mut taken);
        let result = playing.play_with(path, &options, RATE, write);
        if taken < WORKED {
            return result;
        }
        // The search starts again with the first.
        stopped = result.err();
        Ok(())
    })?;
    match stopped {
        Some(problem) => Err(format!("the program for sound has stopped: {problem}")),
        None => Ok(()),
    }
}

/// Returns when it was stopped. Fails if the program ends. `taken` counts the samples.
fn write(
    playing: &Playing,
    mut input: ChildStdin,
    errors: &mut Errors,
    feed: &dyn Feed,
    taken: &mut usize,
) -> std::io::Result<()> {
    // Where this is not allowed, sounds are late.
    let _ = fcntl_setpipe_size(&input, PIPE);
    // What the program has started can keep the pipe open after its end. So this never waits
    // for long.
    ioctl_fionbio(&input, true)?;
    loop {
        let mut samples = [[0.0; 2]; PIECE];
        feed.fill(&mut samples);
        let samples = samples.as_flattened().iter();
        let bytes = samples.flat_map(|sample| ((sample * 32767.0) as i16).to_le_bytes());
        let bytes: Vec<u8> = bytes.collect();
        let mut left = &bytes[..];
        while !left.is_empty() {
            if playing.state().is_stopped {
                return Ok(());
            }
            match input.write(left) {
                Ok(count) => left = &left[count..],
                Err(error) if error.kind() == ErrorKind::WouldBlock => {
                    errors.wait(Some(&input), CHECK);
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        *taken += PIECE;
    }
}
