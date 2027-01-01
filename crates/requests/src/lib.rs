// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a game can ask the program around it to do, such as opening one of its menus
//! or saving. The game writes it as a short text, the same one in a menu, for a key
//! and in a script: `save quick`. The engine never asks for any of this by itself.

use project::{Checked, MapPath, ShortName};
use serde::de::{Deserialize, Deserializer, Error, Visitor};
use std::fmt;
use std::str::FromStr;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Shows a menu of the game above what is open.
    Open(ShortName),
    /// Closes the menu on top.
    Back,
    /// Closes all menus.
    Close,
    /// Starts anew in this map, or else in the one that opens first.
    Play(Option<MapPath>),
    /// Joins a server.
    Join(String),
    /// Ends the running game but not the program.
    Leave,
    /// Ends the program.
    Quit,
    /// Saves the running game under this name, in place of an older one.
    Save(ShortName),
    /// Goes on from a saved game, or else from the newest.
    Load(Option<ShortName>),
    Delete(ShortName),
    /// Presses and releases the key of an action, whether or not it has one.
    Press(ShortName),
    /// Gives all keys, or all settings, the values that the game chose.
    ResetControls,
    ResetSettings,
    /// Keeps the setting that is only being tried out.
    KeepSettings,
    /// Shows or hides where the time of the last frames went.
    ShowPerformance,
    /// Shows or hides how good the connection to the server is.
    ShowNetwork,
    /// Opens or closes the console, if the game has one.
    ShowConsole,
    /// Shows or hides the shapes of this debugging view, where the server allows cheats.
    ShowShapes(ShortName),
}

impl Request {
    /// Bytes in the address of a server, with its port and fingerprint.
    pub const MAX_ADDRESS: usize = 400;

    pub const EXPECTED: &str = "`open MENU`, `back`, `close`, `play`, `play maps/NAME.map`, \
        `join ADDRESS`, `leave`, `quit`, `save NAME`, `load`, `load NAME`, `delete NAME`, \
        `press ACTION`, `reset controls`, `reset settings`, `keep settings`, \
        `show performance`, `show network`, `show console` or `show shapes VIEW`";
}

/// It is none of the requests.
#[derive(Clone, Debug, PartialEq)]
pub struct Unknown;

impl fmt::Display for Unknown {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "a request is {}", Request::EXPECTED)
    }
}

impl std::error::Error for Unknown {}

fn checked<R: project::Rule>(text: &str) -> Result<Checked<R>, Unknown> {
    Checked::new(text).ok_or(Unknown)
}

impl FromStr for Request {
    type Err = Unknown;

    fn from_str(text: &str) -> Result<Self, Unknown> {
        let (verb, what) = match text.split_once(' ') {
            Some((verb, what)) => (verb, Some(what)),
            None => (text, None),
        };
        Ok(match (verb, what) {
            ("open", Some(menu)) => Self::Open(checked(menu)?),
            ("back", None) => Self::Back,
            ("close", None) => Self::Close,
            ("play", map) => Self::Play(map.map(checked).transpose()?),
            ("join", Some(address)) => {
                let is_plain = !address.contains(|c: char| c.is_whitespace() || c.is_control());
                match is_plain && (1..=Self::MAX_ADDRESS).contains(&address.len()) {
                    true => Self::Join(address.into()),
                    false => return Err(Unknown),
                }
            }
            ("leave", None) => Self::Leave,
            ("quit", None) => Self::Quit,
            ("save", Some(name)) => Self::Save(checked(name)?),
            ("load", name) => Self::Load(name.map(checked).transpose()?),
            ("delete", Some(name)) => Self::Delete(checked(name)?),
            ("press", Some(action)) => Self::Press(checked(action)?),
            ("reset", Some("controls")) => Self::ResetControls,
            ("reset", Some("settings")) => Self::ResetSettings,
            ("keep", Some("settings")) => Self::KeepSettings,
            ("show", Some("performance")) => Self::ShowPerformance,
            ("show", Some("network")) => Self::ShowNetwork,
            ("show", Some("console")) => Self::ShowConsole,
            ("show", Some(what)) => {
                let view = what.strip_prefix("shapes ").ok_or(Unknown)?;
                Self::ShowShapes(checked(view)?)
            }
            _ => return Err(Unknown),
        })
    }
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Open(menu) => write!(f, "open {}", &**menu),
            Self::Back => write!(f, "back"),
            Self::Close => write!(f, "close"),
            Self::Play(None) => write!(f, "play"),
            Self::Play(Some(map)) => write!(f, "play {}", &**map),
            Self::Join(address) => write!(f, "join {address}"),
            Self::Leave => write!(f, "leave"),
            Self::Quit => write!(f, "quit"),
            Self::Save(name) => write!(f, "save {}", &**name),
            Self::Load(None) => write!(f, "load"),
            Self::Load(Some(name)) => write!(f, "load {}", &**name),
            Self::Delete(name) => write!(f, "delete {}", &**name),
            Self::Press(action) => write!(f, "press {}", &**action),
            Self::ResetControls => write!(f, "reset controls"),
            Self::ResetSettings => write!(f, "reset settings"),
            Self::KeepSettings => write!(f, "keep settings"),
            Self::ShowPerformance => write!(f, "show performance"),
            Self::ShowNetwork => write!(f, "show network"),
            Self::ShowConsole => write!(f, "show console"),
            Self::ShowShapes(view) => write!(f, "show shapes {}", &**view),
        }
    }
}

impl<'de> Deserialize<'de> for Request {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text;
        impl Visitor<'_> for Text {
            type Value = Request;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str(Request::EXPECTED)
            }

            fn visit_str<E: Error>(self, text: &str) -> Result<Request, E> {
                text.parse()
                    .map_err(|_| E::invalid_value(serde::de::Unexpected::Str(text), &self))
            }
        }
        deserializer.deserialize_str(Text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_reads_as_it_is_written() {
        let texts = "open main,back,close,play,play maps/start.map,join [::1]:27500#ab,leave,quit,\
            save quick,load,load quick,delete quick,press open-map,reset controls,reset settings,\
            keep settings,show performance,show network,show console,\
            show shapes collision";
        for text in texts.split(',') {
            let request: Request = text.parse().unwrap();
            assert_eq!(request.to_string(), text);
        }
    }

    #[test]
    fn anything_else_is_refused() {
        for text in [
            "",
            "open",
            "open ",
            "open a b",
            "open ../a",
            "back main",
            "play ../start.map",
            "play  maps/a.map",
            "join a b",
            "join ",
            "save",
            "save A",
            "reset",
            "keep",
            "keep controls",
            "show",
            "show fps",
            "show shapes",
            "show shapes ",
            "show shapes a b",
            "show shapesa",
            "Quit",
            " quit",
        ] {
            assert_eq!(text.parse::<Request>(), Err(Unknown), "{text:?}");
        }
        assert!(
            format!("join {}", "a".repeat(401))
                .parse::<Request>()
                .is_err()
        );
    }
}
