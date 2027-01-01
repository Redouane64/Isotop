// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The clipboard on Wayland, which only a program with the focus can use, through the same
//! connection as its window. A thread answers other programs that ask for what was copied
//! here, also while the game is busy. Nothing here waits long for another program.

use std::error::Error;
use std::ffi::c_void;
use std::fs::File;
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use wayland_client::backend::{Backend, WaylandError};
use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::WlDataDeviceManager;
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_data_source::{self, WlDataSource};
use wayland_client::protocol::wl_keyboard::{self, WlKeyboard};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
use wayland_client::{delegate_noop, event_created_child};

/// What programs call text in UTF-8, the best one first.
const KINDS: [&str; 5] = [
    "text/plain;charset=utf-8",
    "text/plain;charset=UTF-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
];
/// How long another program has to send all of its text.
const PATIENCE: Duration = Duration::from_secs(1);
/// More than anyone writes, in bytes.
const MOST: usize = 64 << 20;

pub struct WaylandClipboard {
    connection: Connection,
    queue: QueueHandle<State>,
    manager: WlDataDeviceManager,
    state: Arc<Mutex<State>>,
    /// Dropping it ends the thread.
    stop: Option<PipeWriter>,
    thread: Option<JoinHandle<()>>,
}

impl WaylandClipboard {
    /// # Safety
    ///
    /// `display` is a `wl_display` that stays open until this is dropped.
    pub unsafe fn new(display: *mut c_void) -> Result<Self, Box<dyn Error>> {
        // SAFETY: the same is asked of the caller.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        Self::connect(Connection::from_backend(backend))
    }

    fn connect(connection: Connection) -> Result<Self, Box<dyn Error>> {
        let (globals, mut events) = registry_queue_init::<State>(&connection)?;
        let queue = events.handle();
        let manager: WlDataDeviceManager = globals.bind(&queue, 1..=3, ())?;
        let mut state = State::default();
        let seats = globals.contents().clone_list();
        for seat in seats.iter().filter(|g| g.interface == "wl_seat") {
            let version = seat.version.min(5);
            let seat: WlSeat = globals.registry().bind(seat.name, version, &queue, ());
            let device = manager.get_data_device(&seat, &queue, ());
            state.seats.push(Seat {
                seat,
                device,
                keyboard: None,
            });
        }
        state.globals = Some(globals);
        // First, the seats say that they have a keyboard. Then comes who has the focus, and
        // what was copied.
        for _ in 0..2 {
            events.roundtrip(&mut state)?;
        }
        let state = Arc::new(Mutex::new(state));
        let (stopped, stop) = io::pipe()?;
        let shared = state.clone();
        let thread = std::thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || {
                if let Err(error) = listen(events, &shared, &stopped) {
                    tracing::warn!(%error, "the clipboard stopped");
                }
            })?;
        Ok(Self {
            connection,
            queue,
            manager,
            state,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// `None` if nothing was copied, or no text.
    pub fn text(&self) -> Result<Option<String>, Box<dyn Error>> {
        let (text, writer) = {
            let state = lock(&self.state);
            if let Some((_, own)) = &state.copied {
                return Ok(Some(own.to_string()));
            }
            let Some((offer, kind)) = state.offer.as_ref().and_then(|offer| {
                let kind = *lock(offer.data::<BestKind>()?);
                Some((offer, KINDS[kind?]))
            }) else {
                return Ok(None);
            };
            let (text, writer) = io::pipe()?;
            offer.receive(kind.into(), writer.as_fd());
            (text, writer)
        };
        self.connection.flush()?;
        // The other program has its own now. The text ends when that is closed too.
        drop(writer);
        let bytes = read_all(text, PATIENCE, MOST)?;
        Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
    }

    pub fn set_text(&self, text: &str) -> Result<(), Box<dyn Error>> {
        let mut state = lock(&self.state);
        let Some((device, serial)) = state.last_input.clone() else {
            return Err("the window has no keyboard".into());
        };
        let source = self.manager.create_data_source(&self.queue, ());
        for kind in KINDS {
            source.offer(kind.into());
        }
        device.set_selection(Some(&source), serial);
        if let Some((old, _)) = state.copied.replace((source, text.into())) {
            old.destroy();
        }
        Ok(self.connection.flush()?)
    }
}

impl Drop for WaylandClipboard {
    fn drop(&mut self) {
        if std::thread::panicking() {
            // The connection may be closed already, so nothing may touch it. The program
            // ends anyway.
            std::mem::forget((self.stop.take(), self.thread.take()));
            return;
        }
        self.stop = None;
        if self
            .thread
            .take()
            .is_some_and(|thread| thread.join().is_err())
        {
            tracing::warn!("the thread of the clipboard panicked");
        }
        lock(&self.state).destroy();
        let _ = self.connection.flush();
    }
}

/// Which of `KINDS` a program offers.
type BestKind = Mutex<Option<usize>>;

#[derive(Default)]
struct State {
    globals: Option<GlobalList>,
    seats: Vec<Seat>,
    /// Which keyboard was used last, and the number of its last event. Copying needs them,
    /// as a proof that a person did something in this program.
    last_input: Option<(WlDataDevice, u32)>,
    /// What another program has copied, or this one.
    offer: Option<WlDataOffer>,
    /// What this program has copied, until another one does.
    copied: Option<(WlDataSource, Arc<str>)>,
}

struct Seat {
    seat: WlSeat,
    device: WlDataDevice,
    keyboard: Option<WlKeyboard>,
}

impl State {
    fn destroy(&mut self) {
        if let Some((source, _)) = self.copied.take() {
            source.destroy();
        }
        if let Some(offer) = self.offer.take() {
            offer.destroy();
        }
        for seat in self.seats.drain(..) {
            if let Some(keyboard) = seat.keyboard {
                release_keyboard(&keyboard);
            }
            if seat.device.version() >= 2 {
                seat.device.release();
            }
            if seat.seat.version() >= 5 {
                seat.seat.release();
            }
        }
        if let Some(globals) = self.globals.take() {
            globals.destroy();
        }
    }
}

/// A panic elsewhere leaves nothing half done here.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn release_keyboard(keyboard: &WlKeyboard) {
    if keyboard.version() >= 3 {
        keyboard.release();
    }
}

/// Hands events to the state until `stop` is closed. winit reads from the same connection,
/// and each finds only its own events.
fn listen(
    mut events: EventQueue<State>,
    state: &Mutex<State>,
    stop: &PipeReader,
) -> Result<(), Box<dyn Error>> {
    loop {
        events.dispatch_pending(&mut lock(state))?;
        events.flush()?;
        let Some(reading) = events.prepare_read() else {
            continue;
        };
        let connection = reading.connection_fd();
        let [has_events, is_over] = wait([connection, stop.as_fd()], None)?;
        if is_over {
            return Ok(());
        }
        if has_events {
            match reading.read() {
                // winit was faster.
                Err(WaylandError::Io(error)) if error.kind() == io::ErrorKind::WouldBlock => {}
                result => drop(result?),
            }
        }
    }
}

/// Waits until some of the files have something to read, or are closed.
pub fn wait<const N: usize>(
    files: [BorrowedFd; N],
    patience: Option<Duration>,
) -> io::Result<[bool; N]> {
    let mut polled = files.map(|file| libc::pollfd {
        fd: file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    });
    let patience = patience.map_or(-1, |time| time.as_millis() as libc::c_int);
    // SAFETY: the list is as long as it says, and the files are open while it waits.
    if unsafe { libc::poll(polled.as_mut_ptr(), N as libc::nfds_t, patience) } < 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
        return Ok([false; N]);
    }
    Ok(polled.map(|file| file.revents != 0))
}

/// Everything until the other end is closed.
fn read_all(mut from: PipeReader, patience: Duration, most: usize) -> io::Result<Vec<u8>> {
    let end = Instant::now() + patience;
    let mut bytes = Vec::new();
    let mut part = vec![0; 1 << 16];
    loop {
        let rest = end.saturating_duration_since(Instant::now());
        if rest.is_zero() {
            return Err(io::ErrorKind::TimedOut.into());
        }
        // Less than a millisecond would be no time at all.
        let [is_ready] = wait([from.as_fd()], Some(rest.max(Duration::from_millis(1))))?;
        if !is_ready {
            continue;
        }
        match from.read(&mut part)? {
            0 => return Ok(bytes),
            count => bytes.extend_from_slice(&part[..count]),
        }
        if bytes.len() > most {
            return Err(io::ErrorKind::FileTooLarge.into());
        }
    }
}

/// Another program may take its time to read, so this has a thread of its own.
fn send(text: Arc<str>, mut to: File) {
    let write = move || {
        // SAFETY: the file is open. Some programs hand over one that doesn't wait.
        unsafe { libc::fcntl(to.as_raw_fd(), libc::F_SETFL, 0) };
        if let Err(error) = to.write_all(text.as_bytes()) {
            tracing::debug!(%error, "another program didn't read all of the clipboard");
        }
    };
    let thread = std::thread::Builder::new().name("clipboard text".into());
    if let Err(error) = thread.spawn(write) {
        tracing::warn!(%error, "another program can't read the clipboard");
    }
}

/// The place in `KINDS` of the better one.
fn better_kind(best: Option<usize>, offered: &str) -> Option<usize> {
    let kind = KINDS.iter().position(|kind| *kind == offered);
    best.into_iter().chain(kind).min()
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(capabilities),
        } = event
        else {
            return;
        };
        let Some(known) = state.seats.iter_mut().find(|known| known.seat == *seat) else {
            return;
        };
        if !capabilities.contains(wl_seat::Capability::Keyboard) {
            if let Some(keyboard) = known.keyboard.take() {
                release_keyboard(&keyboard);
            }
        } else if known.keyboard.is_none() {
            known.keyboard = Some(seat.get_keyboard(queue, known.device.clone()));
        }
    }
}

impl Dispatch<WlKeyboard, WlDataDevice> for State {
    fn event(
        state: &mut Self,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        device: &WlDataDevice,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use wl_keyboard::Event::{Enter, Key, Modifiers};
        if let Enter { serial, .. } | Key { serial, .. } | Modifiers { serial, .. } = event {
            state.last_input = Some((device.clone(), serial));
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(
        state: &mut Self,
        _: &WlDataDevice,
        event: wl_data_device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_data_device::Event::Selection { id } => {
                if let Some(old) = std::mem::replace(&mut state.offer, id) {
                    old.destroy();
                }
            }
            // Something is dragged over the window, which isn't for the clipboard.
            wl_data_device::Event::Enter { id: Some(id), .. } => id.destroy(),
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, BestKind::default()),
    ]);
}

impl Dispatch<WlDataOffer, BestKind> for State {
    fn event(
        _: &mut Self,
        _: &WlDataOffer,
        event: wl_data_offer::Event,
        best: &BestKind,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            let mut best = lock(best);
            *best = better_kind(*best, &mime_type);
        }
    }
}

impl Dispatch<WlDataSource, ()> for State {
    fn event(
        state: &mut Self,
        source: &WlDataSource,
        event: wl_data_source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some((_, text)) = state.copied.as_ref().filter(|(own, _)| own == source) else {
            return;
        };
        match event {
            wl_data_source::Event::Send { fd, .. } => send(text.clone(), fd.into()),
            // Another program has copied something.
            wl_data_source::Event::Cancelled => {
                state.copied = None;
                source.destroy();
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(State: WlDataDeviceManager);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_best_kind_of_text_is_taken() {
        let best = |offered: &[&str]| offered.iter().fold(None, |b, kind| better_kind(b, kind));
        assert_eq!(best(&["image/png", "text/html"]), None);
        assert_eq!(best(&["TEXT", "UTF8_STRING", "text/plain"]), Some(2));
        assert_eq!(best(&["text/plain;charset=utf-8", "text/plain"]), Some(0));
    }

    #[test]
    fn long_text_arrives_whole() {
        let text: Arc<str> = "é".repeat(200_000).into();
        let (from, to) = io::pipe().unwrap();
        send(text.clone(), File::from(std::os::fd::OwnedFd::from(to)));
        let bytes = read_all(from, Duration::from_secs(60), MOST).unwrap();
        assert!(bytes == text.as_bytes());
    }

    #[test]
    fn a_program_that_hangs_or_never_stops_is_left_alone() {
        let (from, _to) = io::pipe().unwrap();
        let error = read_all(from, Duration::from_millis(5), MOST).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let (from, to) = io::pipe().unwrap();
        send(
            "too long".into(),
            File::from(std::os::fd::OwnedFd::from(to)),
        );
        let error = read_all(from, Duration::from_secs(60), 5).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::FileTooLarge);
    }
}
