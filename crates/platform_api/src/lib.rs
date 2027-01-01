// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contract between the engine and whatever provides the window, the
//! keyboard, the mouse and the clock.
//!
//! The platform owns the main loop, because some systems insist on it. A program
//! implements [`App`] and hands it to [`Platform::run`].

use render_api::Target;
use std::cell::RefCell;
use std::error::Error;
use std::fmt;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// A key by its position, named after the US layout, so that WASD is in the
/// same place on every keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// `A` to `Z`, in upper case.
    Letter(char),
    /// `0` to `9`, above the letters.
    Digit(u8),
    /// `-`, `=`, `[`, `]`, `\`, `;`, `'`, `,`, `.` or `/`.
    Sign(char),
    /// `F1` to `F12`.
    Function(u8),
    /// `0` to `9`, `+`, `-`, `*`, `/` or `.` on the numeric pad.
    Numpad(char),
    NumpadEnter,
    Up,
    Down,
    Left,
    Right,
    Space,
    Shift,
    Control,
    Alt,
    Tab,
    Enter,
    Backspace,
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    /// The key that opens the console in Half-Life, left of `1`.
    Backquote,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    /// The two at the side of some mice.
    Back,
    Forward,
}

/// The buttons of a game controller by their place, because each maker has other names
/// for them. The one in the middle that opens the menu of the system is not among them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerButton {
    /// The directional pad.
    Up,
    Down,
    Left,
    Right,
    /// The four under the right thumb: the lower, right, left and upper one.
    South,
    East,
    West,
    North,
    LeftShoulder,
    RightShoulder,
    /// Pulled about halfway.
    LeftTrigger,
    RightTrigger,
    /// Pressing the stick itself down.
    LeftStick,
    RightStick,
    Start,
    Select,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ControllerStick {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    /// Never sent with a zero size, such as when the window is minimised.
    Resized {
        width: u32,
        height: u32,
    },
    /// Sent once per press; holding a key down does not repeat it.
    Key {
        key: Key,
        pressed: bool,
    },
    /// A character that a key types on this person's keyboard, for text fields.
    /// It repeats while the key is held, and comes besides `Key`. Backspace
    /// types `\u{8}`; there are no other control characters. Input methods send what they
    /// finished this way too, without a `Key`.
    Typed(char),
    /// A key that was pressed together with Control, or Command on macOS, by the letter on it, `A` to
    /// `Z`: on a German keyboard, `Z` is where [`Key`] has `Y`. Comes after `Key`.
    Shortcut(char),
    MouseButton {
        button: MouseButton,
        pressed: bool,
    },
    Controller {
        button: ControllerButton,
        pressed: bool,
    },
    /// Where a stick is, whenever that changes. Positive is right and down. It is never
    /// further than 1 from the middle, and exactly 0 near it.
    ControllerStick {
        stick: ControllerStick,
        x: f32,
        y: f32,
    },
    /// Where the pointer is, in pixels from the top left corner of the window.
    /// Not sent while the mouse is captured.
    PointerMoved {
        x: f32,
        y: f32,
    },
    /// The wheel or two fingers, in pixels. What is shown moves right and down if
    /// they are positive.
    Scrolled {
        dx: f32,
        dy: f32,
    },
    /// Raw movement, without the system's pointer acceleration where possible.
    /// Positive is right and down.
    MouseMoved {
        dx: f32,
        dy: f32,
    },
    /// Keys may be released without an event from now on.
    FocusLost,
    /// The last event if the system insists, as macOS does for Command+Q. It doesn't while
    /// [`Window::set_unsaved`] says that something would get lost.
    CloseRequested,
}

/// How the pointer looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PointerShape {
    #[default]
    Arrow,
    /// Over text that people can change or select.
    Text,
    /// Over something that people can drag.
    Grab,
    /// While they drag it.
    Grabbing,
    /// Over an edge that moves to the left and right.
    ResizeHorizontal,
    /// Over an edge that moves up and down.
    ResizeVertical,
}

pub trait Window {
    /// Where a renderer should draw to appear in this window.
    fn target(&self) -> Target;
    /// How much larger than usual the person wants text and buttons on this
    /// screen: 1.5 for 150%. It can change while the program runs.
    fn scale(&self) -> f32;
    fn set_title(&mut self, title: &str);
    /// Whether closing would lose something. Can be called for every frame. macOS shows it
    /// in the red button, and then doesn't end the program for Command+Q, the Dock or
    /// logging out, but sends [`Event::CloseRequested`] first.
    fn set_unsaved(&mut self, _is_unsaved: bool) {}
    /// What was said last. False in a window without a screen, except in tests.
    fn is_unsaved(&self) -> bool {
        false
    }
    /// Hides the pointer and keeps it in the window, for looking around.
    fn capture_mouse(&mut self, captured: bool);
    /// Can be called for every frame. A window without a screen does nothing.
    fn set_pointer(&mut self, _shape: PointerShape) {}
    /// Asks for the whole screen or a window. It can take a moment, and the system can
    /// refuse. A window without a screen does nothing.
    fn set_full_screen(&mut self, _is_on: bool) {}
    /// Whether it fills the screen now. That also changes without the app, by a key that
    /// the platform or the system has for it.
    fn is_full_screen(&self) -> bool {
        false
    }
    /// The text that was copied last, here or in another program. None if there is none.
    /// It can be very long and have any characters in it.
    fn clipboard(&mut self) -> Option<String> {
        None
    }
    fn set_clipboard(&mut self, _text: &str) {}
    /// Say in every frame where the caret of the text field with the focus is: left, top,
    /// right and bottom, in pixels. Input methods work only while there is one, and show
    /// their choices there. None if no text field has the focus, or they would take keys
    /// away from the game.
    fn set_caret(&mut self, _place: Option<[f32; 4]>) {}
    /// What an input method is putting together now. Show it at the caret, but it is not
    /// part of the text yet. When it is finished, its characters come as [`Event::Typed`].
    /// Until then, the keys that change it send no events.
    fn composing(&self) -> Option<Composing> {
        None
    }
}

/// See [`Window::composing`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Composing {
    /// Never empty.
    pub text: String,
    /// The part that changes next, in bytes of `text`, or the place of the caret if it is
    /// empty. Always between two characters. None if there is nothing to show.
    pub active: Option<Range<usize>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Exit,
}

/// Any error from an app ends the main loop and comes back out of `run`.
pub type AppResult<T> = Result<T, Box<dyn Error>>;

pub trait App {
    /// The window exists. Called once, before anything else.
    fn start(&mut self, window: &mut dyn Window) -> AppResult<()>;
    fn event(&mut self, window: &mut dyn Window, event: Event) -> AppResult<Flow>;
    /// Draw one frame. `now` only moves forward, from an arbitrary start.
    fn frame(&mut self, window: &mut dyn Window, now: Duration) -> AppResult<Flow>;
    /// Comes again and again instead of `frame` while nobody can see the window, such as a
    /// minimized one. Do what can't wait, such as the network, but draw nothing. The next
    /// `frame` says that the window can be seen again.
    fn unseen(&mut self, _window: &mut dyn Window, _now: Duration) -> AppResult<Flow> {
        Ok(Flow::Continue)
    }
    /// How long the last frame can stay, unless an event comes before that. Zero asks
    /// for a frame now, as games always do. A platform asks again when that time is
    /// over, so an app can look here for changes that no event tells it about.
    fn rest(&mut self, _now: Duration) -> AppResult<Duration> {
        Ok(Duration::ZERO)
    }
    /// Whether later frames depend on work that goes on beside them. A platform
    /// that plays a script holds the clock meanwhile, so that the result does not
    /// depend on how fast the computer is.
    fn is_loading(&self) -> bool {
        false
    }
}

#[derive(Clone, Debug)]
pub struct WindowOptions {
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// Not every system shows it.
    pub icon: Option<Icon>,
}

/// A small square picture.
#[derive(Clone, Debug)]
pub struct Icon {
    /// Its width and height, in pixels.
    pub size: u32,
    /// From top to bottom.
    pub rgba: Vec<u8>,
}

#[derive(Debug)]
pub enum PlatformError {
    /// There is no screen to open a window on, for example.
    Unavailable(String),
    /// The window was open, and the system took it away.
    Lost,
    App(Box<dyn Error>),
}

impl fmt::Display for PlatformError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(why) => write!(f, "cannot open a window: {why}"),
            Self::Lost => f.write_str("the connection to the screen was lost"),
            Self::App(error) => error.fmt(f),
        }
    }
}

impl Error for PlatformError {}

/// Reads game controllers. Several act as one.
pub trait ControllerReader {
    /// What happened since the last call. The platform calls it in every frame, so it must
    /// not wait for anything. While no window of the program has the focus, it returns
    /// nothing.
    fn poll(&mut self, has_focus: bool) -> Vec<Event>;
}

/// The readers that a program includes. All copies are the same list, so a platform
/// can take one before the other modules have added theirs.
#[derive(Clone, Default)]
pub struct ControllerReaders(Rc<RefCell<Vec<Box<dyn ControllerReader>>>>);

impl ControllerReaders {
    pub fn add(&self, reader: Box<dyn ControllerReader>) {
        self.0.borrow_mut().push(reader);
    }

    /// See [`ControllerReader::poll`].
    pub fn poll(&self, has_focus: bool) -> Vec<Event> {
        let mut readers = self.0.borrow_mut();
        readers.iter_mut().flat_map(|r| r.poll(has_focus)).collect()
    }
}

pub trait Platform {
    /// Returns when the app asks to exit or fails. macOS may end the program
    /// instead, after [`Event::CloseRequested`]. Call this on the main thread.
    fn run(self: Box<Self>, options: WindowOptions, app: &mut dyn App)
    -> Result<(), PlatformError>;
}
