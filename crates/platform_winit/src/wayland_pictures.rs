// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Keeps pace with the screen on Wayland, which says when it has shown a picture.
//!
//! The next picture is drawn at once, and only handing it over waits for that. If drawing
//! waited too, a picture that takes a little long would miss the next refresh of the screen.
//! Drivers wait the same way for vertical sync, but forever while nobody sees the window.

use crate::wayland_clipboard::{lock, wait};
use std::error::Error;
use std::ffi::c_void;
use std::io;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use wayland_client::backend::{Backend, ObjectId, WaylandError};
use wayland_client::protocol::wl_callback::{self, WlCallback};
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};

/// If the last picture isn't shown after this long, nobody sees the window. Longer than
/// between two pictures on any screen, and short enough for the network.
const PATIENCE: Duration = Duration::from_millis(100);

pub struct WaylandPictures(Mutex<Pictures>);

struct Pictures {
    connection: Connection,
    surface: WlSurface,
    events: EventQueue<State>,
    state: State,
}

#[derive(Default)]
struct State {
    /// Answered when the screen has shown the last picture, or is about to.
    awaited: Option<WlCallback>,
    /// Waiting for that took too long.
    is_late: bool,
}

impl WaylandPictures {
    /// # Safety
    ///
    /// `display` is a `wl_display` and `surface` one of its `wl_surface`s. Both stay until
    /// this is dropped.
    pub unsafe fn new(display: *mut c_void, surface: *mut c_void) -> Result<Self, Box<dyn Error>> {
        // SAFETY: the same is asked of the caller.
        let (backend, id) = unsafe {
            (
                Backend::from_foreign_display(display.cast()),
                ObjectId::from_ptr(WlSurface::interface(), surface.cast())?,
            )
        };
        let connection = Connection::from_backend(backend);
        Ok(Self(Mutex::new(Pictures {
            surface: WlSurface::from_id(&connection, id)?,
            events: connection.new_event_queue(),
            connection,
            state: State::default(),
        })))
    }

    /// Call this right before handing over a picture. Waits until the one before is shown,
    /// but not long if nobody sees the window.
    pub fn before_present(&self) {
        let mut pictures = lock(&self.0);
        let patience = match pictures.state.is_late {
            true => Duration::ZERO,
            false => PATIENCE,
        };
        // If the connection is lost, winit finds out too and ends the program.
        if let Err(error) = pictures.wait(patience) {
            tracing::debug!(%error, "the screen doesn't answer");
        }
        pictures.ask();
    }

    /// Whether nobody sees the window, so that another picture would be for nothing.
    pub fn is_hidden(&self) -> bool {
        let mut pictures = lock(&self.0);
        pictures.state.is_late && pictures.wait(Duration::ZERO).is_ok() && pictures.state.is_late
    }
}

impl Pictures {
    /// Asks to hear when the picture that comes next is shown.
    fn ask(&mut self) {
        if self.state.awaited.is_none() {
            let callback = self.surface.frame(&self.events.handle(), ());
            self.state.awaited = Some(callback);
        }
    }

    fn wait(&mut self, patience: Duration) -> Result<(), Box<dyn Error>> {
        let end = Instant::now() + patience;
        loop {
            self.events.dispatch_pending(&mut self.state)?;
            if self.state.awaited.is_none() {
                return Ok(());
            }
            self.events.flush()?;
            let Some(reading) = self.events.prepare_read() else {
                continue;
            };
            let rest = end.saturating_duration_since(Instant::now());
            let [has_events] = wait([reading.connection_fd()], Some(rest))?;
            if has_events {
                match reading.read() {
                    // The thread of the clipboard was faster.
                    Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                    result => drop(result?),
                }
            } else if rest < Duration::from_millis(1) {
                self.state.is_late = true;
                return Ok(());
            }
        }
    }
}

impl Drop for Pictures {
    fn drop(&mut self) {
        // Otherwise an answer could still come for a queue that is gone.
        if let Some(callback) = self.state.awaited.take() {
            let _ = self.connection.backend().destroy_object(&callback.id());
        }
    }
}

impl Dispatch<WlCallback, ()> for State {
    fn event(
        state: &mut Self,
        callback: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_callback::Event::Done { .. } = event
            && state.awaited.as_ref() == Some(callback)
        {
            *state = Self::default();
        }
    }
}
