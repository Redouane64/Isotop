// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Recorded games, which people give to others, and the servers that play them again.

use super::saves::{join, new_server, play};
use crate::{Shape, Target};
use game_server::About;
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::Duration;

/// More take too long, and find nothing new.
const MAX_TICKS: u32 = 60;

#[derive(Clone, Default)]
struct File(Rc<RefCell<Vec<u8>>>);

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn recorded(has_talk: bool) -> Vec<u8> {
    let (mut server, mut client) = new_server();
    let file = File::default();
    let about = About {
        content: 1,
        has_talk,
    };
    server.record(Box::new(file.clone()), about).unwrap();
    play(&mut server, &mut client);
    drop(server);
    file.0.take()
}

pub const RECORDING: Target = Target {
    name: "recording",
    readers: &["recordings::files::open"],
    shape: Shape::Packet,
    seeds: || vec![recorded(false), recorded(true)],
    max_len: 64 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        let Ok(recording) = recordings::open(input) else {
            return false;
        };
        let (mut server, mut client) = new_server();
        if server.replay(recording).is_err() {
            return false;
        }
        for tick in 1..=MAX_TICKS {
            server.update(Duration::from_secs(tick.into()) / 60);
            if server
                .progress()
                .is_none_or(|progress| progress.has_ended())
            {
                break;
            }
        }
        // Someone can watch even nonsense.
        join(&mut server, &mut client, MAX_TICKS + 1);
        true
    },
};
