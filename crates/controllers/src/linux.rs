// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Linux: asks the kernel through `/dev/input`, without any library. The drivers of
//! common controllers all follow <https://docs.kernel.org/input/gamepad.html>, so no list
//! of controllers is needed. The system lets the person at the screen open them.

use crate::{Axis, Change, Report, send};
use platform_api::ControllerButton;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirEntryExt, OpenOptionsExt};
use std::path::Path;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const FOLDER: &str = "/dev/input";
/// How often to look for new ones.
const LOOKS_EVERY: Duration = Duration::from_secs(1);

// From linux/input-event-codes.h.
const EV_SYN: u16 = 0;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const SYN_DROPPED: u16 = 3;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const ABS_Z: u16 = 0x02;
const ABS_RX: u16 = 0x03;
const ABS_RY: u16 = 0x04;
const ABS_RZ: u16 = 0x05;
const ABS_GAS: u16 = 0x09;
const ABS_BRAKE: u16 = 0x0a;
const ABS_HAT0X: u16 = 0x10;
const ABS_HAT0Y: u16 = 0x11;
const BTN_SOUTH: u16 = 0x130;
const BTN_NORTH: u16 = 0x133;
const BTN_WEST: u16 = 0x134;
const BTN_TL2: u16 = 0x138;
const BTN_DPAD_UP: u16 = 0x220;

const KEYS: &[(u16, ControllerButton)] = &[
    (BTN_SOUTH, ControllerButton::South),
    (0x131, ControllerButton::East),
    (BTN_NORTH, ControllerButton::North),
    (BTN_WEST, ControllerButton::West),
    (0x136, ControllerButton::LeftShoulder),
    (0x137, ControllerButton::RightShoulder),
    (BTN_TL2, ControllerButton::LeftTrigger),
    (0x139, ControllerButton::RightTrigger),
    (0x13a, ControllerButton::Select),
    (0x13b, ControllerButton::Start),
    (0x13d, ControllerButton::LeftStick),
    (0x13e, ControllerButton::RightStick),
    (BTN_DPAD_UP, ControllerButton::Up),
    (0x221, ControllerButton::Down),
    (0x222, ControllerButton::Left),
    (0x223, ControllerButton::Right),
];

/// Those that say which button is on the left and which on top. All others go by the
/// letters of Xbox controllers, where the kernel has X and Y the wrong way around.
const DRIVERS_BY_PLACE: &[&str] = &["playstation", "sony", "nintendo"];

/// Goes on until nobody listens.
pub fn read(reports: &Sender<Report>) -> Result<(), String> {
    watch(Path::new(FOLDER), Layout::of, reports);
    Ok(())
}

struct Device {
    number: usize,
    file: File,
    layout: Layout,
}

/// `layout` returns nothing for a file that isn't a controller.
fn watch(folder: &Path, layout: fn(&File, &OsStr) -> Option<Layout>, reports: &Sender<Report>) {
    let mut devices: Vec<Device> = Vec::new();
    let mut known = HashMap::new();
    let mut count = 0;
    let mut next_look = Instant::now();
    loop {
        if Instant::now() >= next_look {
            next_look = Instant::now() + LOOKS_EVERY;
            for (file, name) in new_files(folder, &mut known) {
                let Some(layout) = layout(&file, &name) else {
                    continue;
                };
                tracing::info!(file = ?name, "game controller found");
                count += 1;
                let device = Device {
                    number: count,
                    file,
                    layout,
                };
                if !device.tell_all(reports) {
                    return;
                }
                devices.push(device);
            }
        }
        wait(&devices, next_look);
        let mut is_heard = true;
        devices.retain(|device| {
            let Some(changes) = device.read() else {
                tracing::info!("game controller removed");
                is_heard &= send(reports, device.number, Change::Removed);
                return false;
            };
            is_heard &= changes.into_iter().all(|c| send(reports, device.number, c));
            true
        });
        if !is_heard {
            return;
        }
    }
}

/// Those that weren't there before, by their name and number on the disk. A file that can't
/// be opened may be allowed a moment later, so it is tried again. `known` says which are open.
fn new_files(folder: &Path, known: &mut HashMap<(OsString, u64), bool>) -> Vec<(File, OsString)> {
    // Without this folder, there is nothing to read.
    let entries = folder.read_dir().into_iter().flatten().flatten();
    let there: HashSet<_> = entries
        .map(|entry| (entry.file_name(), entry.ino()))
        .filter(|(name, _)| name.as_encoded_bytes().starts_with(b"event"))
        .collect();
    known.retain(|entry, _| there.contains(entry));
    let mut files = Vec::new();
    for entry in there {
        let mut options = OpenOptions::new();
        options.read(true).custom_flags(libc::O_NONBLOCK);
        if known.get(&entry) == Some(&true) {
            continue;
        }
        match options.open(folder.join(&entry.0)) {
            Ok(file) => {
                files.push((file, entry.0.clone()));
                known.insert(entry, true);
            }
            // Most systems allow controllers, but not keyboards and mice, so this is no problem
            // by itself.
            Err(error) => {
                if !known.contains_key(&entry) {
                    tracing::debug!(name = ?entry.0, %error, "an input device can't be read");
                }
                known.insert(entry, false);
            }
        }
    }
    files
}

/// Until a controller has news, or it is time to look for others.
fn wait(devices: &[Device], until: Instant) {
    let poll = |device: &Device| libc::pollfd {
        fd: device.file.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let mut polls: Vec<_> = devices.iter().map(poll).collect();
    let left = until.saturating_duration_since(Instant::now());
    // Rounded up, or it would not wait at all in the last millisecond.
    let left = left.as_millis() as i32 + 1;
    // SAFETY: the pointer and the length belong to `polls`. An error only ends the wait.
    unsafe { libc::poll(polls.as_mut_ptr(), polls.len() as libc::nfds_t, left) };
}

impl Device {
    /// `None` if it is gone.
    fn read(&self) -> Option<Vec<Change>> {
        const EVENT: usize = size_of::<libc::input_event>();
        let mut changes = Vec::new();
        let mut buffer = [0; 64 * EVENT];
        loop {
            let length = match (&self.file).read(&mut buffer) {
                Ok(0) => return None,
                Ok(length) => length,
                Err(error) if error.kind() == ErrorKind::WouldBlock => return Some(changes),
                Err(error) if error.kind() == ErrorKind::Interrupted => continue,
                Err(_) => return None,
            };
            for event in buffer[..length].as_chunks::<EVENT>().0 {
                // Its last 8 bytes are the same on every system. The time comes before them.
                let &[.., a, b, c, d, e, f, g, h] = event;
                let kind = u16::from_ne_bytes([a, b]);
                let code = u16::from_ne_bytes([c, d]);
                let value = i32::from_ne_bytes([e, f, g, h]);
                if (kind, code) == (EV_SYN, SYN_DROPPED) {
                    // Some were lost, because we were too slow.
                    changes.extend(self.state());
                }
                changes.extend(self.layout.changes(kind, code, value));
            }
        }
    }

    fn tell_all(&self, reports: &Sender<Report>) -> bool {
        self.state()
            .into_iter()
            .all(|c| send(reports, self.number, c))
    }

    /// Everything about it as it is now.
    fn state(&self) -> Vec<Change> {
        let mut changes = Vec::new();
        if let Some(held) = held_keys(&self.file) {
            for &(code, _) in KEYS {
                let value = i32::from(has(&held, code));
                changes.extend(self.layout.changes(EV_KEY, code, value));
            }
        }
        for &AxisUse { code, .. } in &self.layout.axes {
            if let Some(axis) = axis(&self.file, code) {
                changes.extend(self.layout.changes(EV_ABS, code, axis.value));
            }
        }
        changes
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Stick(Axis),
    Trigger(ControllerButton),
    /// The directional pad, with the button at each end.
    Pad(ControllerButton, ControllerButton),
}

struct AxisUse {
    code: u16,
    with: Use,
    min: i32,
    max: i32,
}

/// What the numbers of a controller mean.
struct Layout {
    has_x_and_y_swapped: bool,
    axes: Vec<AxisUse>,
}

impl Layout {
    /// `None` if it isn't a controller. The name is that of the file.
    fn of(file: &File, name: &OsStr) -> Option<Self> {
        let keys: [u8; 96] = ask(file, 0x20 + u32::from(EV_KEY))?;
        let axes: [u8; 8] = ask(file, 0x20 + u32::from(EV_ABS))?;
        let device = Path::new("/sys/class/input").join(name);
        let driver = device.join("device/device/driver").read_link().ok();
        let driver = driver.as_deref().and_then(Path::file_name);
        Self::new(
            |code| has(&keys, code),
            |code| {
                let info = has(&axes, code).then(|| axis(file, code)).flatten()?;
                Some([info.minimum, info.maximum])
            },
            driver.and_then(OsStr::to_str),
        )
    }

    fn new(
        has_key: impl Fn(u16) -> bool,
        range: impl Fn(u16) -> Option<[i32; 2]>,
        driver: Option<&str>,
    ) -> Option<Self> {
        if !has_key(BTN_SOUTH) || range(ABS_X).is_none() {
            return None;
        }
        let mut uses = vec![
            (ABS_X, Use::Stick(Axis::LeftX)),
            (ABS_Y, Use::Stick(Axis::LeftY)),
        ];
        // Some have the right stick where others have the triggers.
        let triggers = if range(ABS_RX).is_some() {
            uses.push((ABS_RX, Use::Stick(Axis::RightX)));
            uses.push((ABS_RY, Use::Stick(Axis::RightY)));
            [ABS_Z, ABS_RZ]
        } else {
            uses.push((ABS_Z, Use::Stick(Axis::RightX)));
            uses.push((ABS_RZ, Use::Stick(Axis::RightY)));
            [ABS_BRAKE, ABS_GAS]
        };
        // Those that also have a button for each would say everything twice.
        if !has_key(BTN_TL2) {
            uses.push((triggers[0], Use::Trigger(ControllerButton::LeftTrigger)));
            uses.push((triggers[1], Use::Trigger(ControllerButton::RightTrigger)));
        }
        if !has_key(BTN_DPAD_UP) {
            let across = Use::Pad(ControllerButton::Left, ControllerButton::Right);
            let along = Use::Pad(ControllerButton::Up, ControllerButton::Down);
            uses.extend([(ABS_HAT0X, across), (ABS_HAT0Y, along)]);
        }
        let axes = uses.into_iter().filter_map(|(code, with)| {
            let [min, max] = range(code).filter(|[min, max]| min < max)?;
            Some(AxisUse {
                code,
                with,
                min,
                max,
            })
        });
        Some(Self {
            has_x_and_y_swapped: !driver.is_some_and(|d| DRIVERS_BY_PLACE.contains(&d)),
            axes: axes.collect(),
        })
    }

    fn changes(&self, kind: u16, code: u16, value: i32) -> Vec<Change> {
        match kind {
            EV_KEY => {
                let code = match code {
                    BTN_NORTH if self.has_x_and_y_swapped => BTN_WEST,
                    BTN_WEST if self.has_x_and_y_swapped => BTN_NORTH,
                    code => code,
                };
                let button = KEYS.iter().find(|(key, _)| *key == code);
                button
                    .map(|(_, button)| Change::Button(*button, value != 0))
                    .into_iter()
                    .collect()
            }
            EV_ABS => {
                let Some(axis) = self.axes.iter().find(|axis| axis.code == code) else {
                    return Vec::new();
                };
                let AxisUse { min, max, .. } = *axis;
                let [value, min, max] = [value, min, max].map(f64::from);
                let part = ((value - min) / (max - min)).clamp(0.0, 1.0) as f32;
                match axis.with {
                    Use::Stick(axis) => vec![Change::Axis(axis, part * 2.0 - 1.0)],
                    // A finger that isn't steady presses it only once.
                    Use::Trigger(_) if (0.4..=0.5).contains(&part) => vec![],
                    Use::Trigger(button) => vec![Change::Button(button, part > 0.5)],
                    Use::Pad(low, high) => vec![
                        Change::Button(low, part < 0.25),
                        Change::Button(high, part > 0.75),
                    ],
                }
            }
            _ => Vec::new(),
        }
    }
}

/// Whether the bit for this key or axis is set.
fn has(bits: &[u8], code: u16) -> bool {
    let byte = bits.get(usize::from(code / 8));
    byte.is_some_and(|byte| byte >> (code % 8) & 1 == 1)
}

fn held_keys(file: &File) -> Option<[u8; 96]> {
    ask(file, 0x18)
}

fn axis(file: &File, code: u16) -> Option<libc::input_absinfo> {
    ask(file, 0x40 + u32::from(code))
}

/// Data that is valid with any bytes in it.
trait Plain {}
impl<const N: usize> Plain for [u8; N] {}
impl Plain for libc::input_absinfo {}

/// Asks the driver one of the questions in linux/input.h. `None` if the file isn't an
/// input device.
fn ask<T: Plain>(file: &File, question: u32) -> Option<T> {
    // SAFETY: zeroes are valid for a `Plain`, and the kernel writes at most `size_of::<T>()`
    // bytes, which are a part of the request.
    unsafe {
        let mut answer: T = std::mem::zeroed();
        let request = libc::_IOR::<T>(u32::from(b'E'), question);
        (libc::ioctl(file.as_raw_fd(), request, &raw mut answer) >= 0).then_some(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;

    /// As the driver of Xbox controllers describes one.
    fn xbox() -> Layout {
        let axes = |code| match code {
            ABS_X | ABS_Y | ABS_RX | ABS_RY => Some([-32768, 32767]),
            ABS_Z | ABS_RZ => Some([0, 255]),
            ABS_HAT0X | ABS_HAT0Y => Some([-1, 1]),
            _ => None,
        };
        let keys = |code| (BTN_SOUTH..BTN_TL2).contains(&code) || code > 0x139 && code < 0x13f;
        Layout::new(keys, axes, Some("xpad")).unwrap()
    }

    /// The same for a DualSense.
    fn playstation() -> Layout {
        let axes = |code| match code {
            ABS_X | ABS_Y | ABS_Z | ABS_RX | ABS_RY | ABS_RZ => Some([0, 255]),
            ABS_HAT0X | ABS_HAT0Y => Some([-1, 1]),
            _ => None,
        };
        let keys = |code| (BTN_SOUTH..0x13f).contains(&code);
        Layout::new(keys, axes, Some("playstation")).unwrap()
    }

    #[test]
    fn buttons_go_by_their_place() {
        use ControllerButton::{LeftTrigger, North, South, West};
        let press = |layout: &Layout, code| layout.changes(EV_KEY, code, 1);
        for (layout, x, y) in [
            (xbox(), BTN_NORTH, BTN_WEST),
            (playstation(), BTN_WEST, BTN_NORTH),
        ] {
            assert_eq!(press(&layout, x), [Change::Button(West, true)]);
            assert_eq!(press(&layout, y), [Change::Button(North, true)]);
            assert_eq!(press(&layout, BTN_SOUTH), [Change::Button(South, true)]);
            // The one in the middle belongs to the system, and `a` is on a keyboard.
            assert_eq!(press(&layout, 0x13c), []);
            assert_eq!(press(&layout, 30), []);
        }
        let trigger = |layout: &Layout, value| layout.changes(EV_ABS, ABS_Z, value);
        assert_eq!(trigger(&xbox(), 200), [Change::Button(LeftTrigger, true)]);
        assert_eq!(trigger(&xbox(), 115), []);
        assert_eq!(trigger(&xbox(), 20), [Change::Button(LeftTrigger, false)]);
        assert_eq!(trigger(&playstation(), 200), []);
        let press = press(&playstation(), BTN_TL2);
        assert_eq!(press, [Change::Button(LeftTrigger, true)]);
    }

    #[test]
    fn axes_reach_their_ends_whatever_their_numbers() {
        use ControllerButton::{Down, Up};
        for (layout, min, max) in [(xbox(), -32768, 32767), (playstation(), 0, 255)] {
            let at = |value| match layout.changes(EV_ABS, ABS_RY, value)[..] {
                [Change::Axis(Axis::RightY, at)] => at,
                ref other => panic!("{other:?}"),
            };
            assert_eq!([at(min), at(max)], [-1.0, 1.0]);
            assert!(at(min + (max - min) / 2).abs() < 0.01);
            assert_eq!([at(i32::MIN), at(i32::MAX)], [-1.0, 1.0]);
            let pad = |value| layout.changes(EV_ABS, ABS_HAT0Y, value);
            let is = |up, down| [Change::Button(Up, up), Change::Button(Down, down)];
            assert_eq!(pad(-1), is(true, false));
            assert_eq!(pad(0), is(false, false));
            assert_eq!(pad(1), is(false, true));
        }
    }

    #[test]
    fn the_right_stick_can_be_where_others_have_the_triggers() {
        let axes = |code| matches!(code, 0..=2 | 5 | 9 | 10).then_some([0, 255]);
        let layout = Layout::new(|code| code == BTN_SOUTH, axes, None).unwrap();
        let change = |code| layout.changes(EV_ABS, code, 255);
        assert_eq!(change(ABS_RZ), [Change::Axis(Axis::RightY, 1.0)]);
        let right = Change::Button(ControllerButton::RightTrigger, true);
        assert_eq!(change(ABS_GAS), [right]);
    }

    #[test]
    fn other_devices_and_nonsense_are_left_alone() {
        let all = |_| true;
        assert!(Layout::new(|_| false, |_| Some([0, 1]), None).is_none());
        assert!(Layout::new(all, |_| None, None).is_none());
        for range in [[5, 5], [9, -9], [i32::MAX, i32::MIN]] {
            assert!(
                Layout::new(all, |_| Some(range), None)
                    .unwrap()
                    .axes
                    .is_empty()
            );
        }
        let file = File::open("/dev/null").unwrap();
        assert!(Layout::of(&file, OsStr::new("null")).is_none());
        assert!(!has(&[255], 8));
    }

    /// As linux/input.h makes them on common processors.
    #[test]
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    fn questions_have_the_numbers_of_the_kernel() {
        let ioctl = u32::from(b'E');
        assert_eq!(libc::_IOR::<libc::input_absinfo>(ioctl, 0x40), 0x8018_4540);
        assert_eq!(libc::_IOR::<[u8; 96]>(ioctl, 0x21), 0x8060_4521);
        assert_eq!(libc::_IOR::<[u8; 8]>(ioctl, 0x23), 0x8008_4523);
        assert_eq!(libc::_IOR::<[u8; 96]>(ioctl, 0x18), 0x8060_4518);
    }

    fn event(kind: u16, code: u16, value: i32) -> Vec<u8> {
        let mut bytes = vec![7; size_of::<libc::input_event>() - 8];
        bytes.extend(kind.to_ne_bytes());
        bytes.extend(code.to_ne_bytes());
        bytes.extend(value.to_ne_bytes());
        bytes
    }

    /// A pipe stands in for the device. Dropping what this returns removes the device.
    fn plug_in(folder: &Path, name: &str) -> File {
        // Nobody sees it before this side is open.
        let path = folder.join(format!("new-{name}"));
        let made = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(made.unwrap().success());
        // Opening it to read as well doesn't wait for the other side.
        let file = OpenOptions::new().read(true).write(true).open(&path);
        std::fs::rename(&path, folder.join(name)).unwrap();
        file.unwrap()
    }

    fn next(reports: &Receiver<Report>) -> (usize, Change) {
        let report = reports.recv_timeout(Duration::from_secs(20)).unwrap();
        (report.controller, report.change)
    }

    #[test]
    fn controllers_come_and_go_while_it_reads() {
        use ControllerButton::{East, South};
        let folder = std::env::temp_dir().join(format!("controllers-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (sender, reports) = channel();
        let watched = folder.clone();
        let layout = |_: &File, name: &OsStr| (name != "event1").then(xbox);
        let thread = thread::spawn(move || watch(&watched, layout, &sender));

        let _keyboard = plug_in(&folder, "event1");
        let _old = plug_in(&folder, "js0");
        let mut first = plug_in(&folder, "event2");
        // Two at once, and what follows them has no meaning here.
        let events = [
            event(EV_KEY, BTN_SOUTH, 1),
            event(EV_SYN, 0, 0),
            event(EV_KEY, BTN_SOUTH, 0),
            event(4, 4, 90001),
        ];
        first.write_all(&events.concat()).unwrap();
        assert_eq!(next(&reports), (1, Change::Button(South, true)));
        assert_eq!(next(&reports), (1, Change::Button(South, false)));

        let mut second = plug_in(&folder, "event3");
        second.write_all(&event(EV_KEY, 0x131, 1)).unwrap();
        assert_eq!(next(&reports), (2, Change::Button(East, true)));
        drop(first);
        assert_eq!(next(&reports), (1, Change::Removed));
        second.write_all(&event(EV_KEY, 0x131, 0)).unwrap();
        assert_eq!(next(&reports), (2, Change::Button(East, false)));

        drop(reports);
        drop(second);
        thread.join().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
