// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fmt;

use serde::de::{Deserialize, Deserializer, Error};

/// Something that a player can press, by its name. Those of the keyboard go by their
/// place on the US layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key(&'static str);

/// Escape is not among them, so that nobody is trapped in a game. F3 shows the debug
/// view, and F11 switches full screen on some systems.
#[rustfmt::skip]
const KEYS: &[&str] = &[
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M",
    "N", "O", "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z",
    "0", "1", "2", "3", "4", "5", "6", "7", "8", "9",
    "-", "=", "[", "]", "\\", ";", "'", ",", ".", "/",
    "F1", "F2", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F12",
    "Up", "Down", "Left", "Right",
    "Space", "Shift", "Control", "Alt", "Tab", "Enter", "Backspace", "Backquote",
    "Insert", "Delete", "Home", "End", "PageUp", "PageDown",
    "numpad 0", "numpad 1", "numpad 2", "numpad 3", "numpad 4",
    "numpad 5", "numpad 6", "numpad 7", "numpad 8", "numpad 9",
    "numpad +", "numpad -", "numpad *", "numpad /", "numpad .", "numpad enter",
    "mouse left", "mouse right", "mouse middle", "mouse back", "mouse forward",
    "wheel up", "wheel down",
    "controller up", "controller down", "controller left", "controller right",
    "controller south", "controller east", "controller west", "controller north",
    "controller left shoulder", "controller right shoulder",
    "controller left trigger", "controller right trigger",
    "controller left stick", "controller right stick",
    "controller start", "controller select",
];

impl Key {
    pub const EXPECTED: &str = "the name of a key, such as \"W\", \"Space\", \"mouse left\" or \
        \"controller south\"; Escape, F3 and F11 are taken";

    /// `None` if there is no such key, or if no action can have it.
    pub fn new(name: &str) -> Option<Self> {
        KEYS.iter().find(|key| **key == name).map(|key| Self(key))
    }

    pub fn all() -> impl Iterator<Item = Self> {
        KEYS.iter().map(|key| Self(key))
    }

    pub fn name(self) -> &'static str {
        self.0
    }

    pub fn is_controller(self) -> bool {
        self.0.starts_with("controller ")
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(self.0)
    }
}

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let name = String::deserialize(deserializer)?;
        Self::new(&name).ok_or_else(|| {
            let expected = Self::EXPECTED;
            D::Error::custom(format!("{name:?} can't be used, expected {expected}"))
        })
    }
}
