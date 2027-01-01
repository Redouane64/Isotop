// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which agents are there, for the person to see. The helper of an agent holds a
//! connection open for as long as the agent runs, so the system says when it is gone.

use std::mem;
use std::net::{Shutdown, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use serde_json::Value;

use crate::MAX_PRESENT;
use crate::http::Refused;
use crate::question::is_harmless;

/// Of the name of an agent, this many characters are shown.
pub const MAX_NAME: usize = 40;

#[derive(Clone, Default)]
pub struct Present(Arc<Mutex<Room>>);

#[derive(Default)]
struct Room {
    /// The server is gone, and nobody may enter.
    is_over: bool,
    here: Vec<(String, Arc<TcpStream>)>,
}

impl Present {
    /// As the agents call themselves, short and without characters that can't be seen. Each
    /// name is there once for each agent.
    pub fn names(&self) -> Vec<String> {
        let room = self.room();
        room.here.iter().map(|(name, _)| name.clone()).collect()
    }

    /// The agent is there until the result is dropped.
    pub(crate) fn enter(&self, body: &[u8], stream: Arc<TcpStream>) -> Result<Here, Refused> {
        let refuse = |status, why| Err(Refused { status, why });
        let Some(name) = read_name(body) else {
            return refuse(400, "the body must be a JSON object with a name");
        };
        let mut room = self.room();
        if room.is_over {
            return refuse(503, "the connection was turned off");
        }
        if room.here.len() >= MAX_PRESENT {
            return refuse(503, "too many agents at once");
        }
        room.here.push((name, stream.clone()));
        Ok(Here {
            present: self.clone(),
            stream,
        })
    }

    /// Closes all connections, which ends their threads.
    pub(crate) fn end(&self) {
        let mut room = self.room();
        room.is_over = true;
        for (_, stream) in mem::take(&mut room.here) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }

    fn room(&self) -> MutexGuard<'_, Room> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) struct Here {
    present: Present,
    stream: Arc<TcpStream>,
}

impl Drop for Here {
    fn drop(&mut self) {
        let mut room = self.present.room();
        room.here
            .retain(|(_, stream)| !Arc::ptr_eq(stream, &self.stream));
    }
}

/// The name in `{"name": "..."}`, safe to show.
pub fn read_name(body: &[u8]) -> Option<String> {
    let body: Value = serde_json::from_slice(body).ok()?;
    let name = body.get("name")?.as_str()?;
    let name: String = name.chars().filter(|c| is_harmless(*c)).collect();
    let name: String = name.trim().chars().take(MAX_NAME).collect();
    Some(match name.is_empty() {
        true => "unnamed agent".into(),
        false => name,
    })
}
