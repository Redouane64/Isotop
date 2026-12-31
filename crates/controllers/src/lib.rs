// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Game controllers. A thread of its own waits for them, because opening and closing one
//! can take longer than a frame.
//!
//! On Windows and macOS, `gilrs` reads them. On Linux it links `libudev`, which not every
//! system has, so there the module `linux` asks the kernel instead.

use modules::{Module, Provides, RegisterError, Registry};
use platform_api::{ControllerButton, ControllerReader, ControllerReaders, Event};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use together::Together;

#[cfg(any(windows, target_os = "macos"))]
#[path = "gilrs.rs"]
mod system;
#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
mod together;

pub struct ControllersModule;

impl Module for ControllersModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "controllers",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("controllers")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let reader = Box::new(Reader::default());
        registry.slot::<ControllerReaders>().add(reader);
        Ok(())
    }
}

/// What one controller did.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Report {
    /// No other one that is there now has the same number.
    controller: usize,
    change: Change,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Button(ControllerButton, bool),
    /// From -1, left or up, to 1.
    Axis(Axis, f32),
    Removed,
}

/// The numbers are places in `together::Sticks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    LeftX = 0,
    LeftY = 1,
    RightX = 2,
    RightY = 3,
}

/// Starts to read at the first [`poll`](ControllerReader::poll), so a program that opens
/// no window has no thread for it.
#[derive(Default)]
struct Reader {
    reports: Option<Receiver<Report>>,
    together: Together,
}

impl ControllerReader for Reader {
    fn poll(&mut self, has_focus: bool) -> Vec<Event> {
        let reports = self.reports.get_or_insert_with(start);
        self.together.take(reports.try_iter(), has_focus)
    }
}

/// The thread ends when it has something to say and nobody listens.
fn start() -> Receiver<Report> {
    let (sender, reports) = channel();
    let thread = thread::Builder::new().name("controllers".into());
    let started = thread.spawn(move || {
        if let Err(error) = system::read(&sender) {
            tracing::warn!(error, "game controllers don't work");
        }
    });
    if let Err(error) = started {
        tracing::warn!(%error, "game controllers don't work");
    }
    reports
}

/// Returns `false` once nobody listens.
fn send(reports: &Sender<Report>, controller: usize, change: Change) -> bool {
    reports.send(Report { controller, change }).is_ok()
}
