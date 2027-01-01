// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where a package comes from: a Git repository, and a folder in it.

use std::ops::Deref;

use serde::de::{Deserialize, Deserializer, Error};

const MAX_BYTES: usize = 300;

/// The address of a Git repository, with the folder of the project in it if that is not
/// at the top, such as `https://example.com/ada/props#packages/city`.
///
/// Projects keep it for everybody to see. So it never holds a password, and no message
/// of this type repeats a wrong one. Nothing in it can be taken for an option of a
/// program or for a pattern.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Address(String);

impl Address {
    pub const EXPECTED: &str = "the address of a Git repository of up to 300 characters, such as \
        https://example.com/ada/props or ssh://git@example.com/ada/props, without a password, \
        and with #folder/inside if the project is not at its top";

    /// `None` if it is not written exactly as it should be.
    pub fn new(text: &str) -> Option<Self> {
        is_address(text).then(|| Self(text.into()))
    }

    /// What a person types or pastes: also `git@example.com:ada/props.git`, and with
    /// spaces around it or a slash at the end.
    pub fn typed(text: &str) -> Option<Self> {
        let (repository, folder) = split(text.trim());
        let repository = repository.trim_end_matches('/');
        let mut address = match short_ssh(repository) {
            Some((host, path)) => format!("ssh://{host}/{}", path.trim_start_matches('/')),
            None => repository.into(),
        };
        if let Some(folder) = folder {
            address = address + "#" + folder.trim_end_matches('/');
        }
        Self::new(&address)
    }

    /// The address without the folder, for Git.
    pub fn repository(&self) -> &str {
        split(&self.0).0
    }

    /// The folder of the project in the repository. `None` if it is at the top.
    pub fn folder(&self) -> Option<&str> {
        split(&self.0).1
    }
}

impl Deref for Address {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl<'de> Deserialize<'de> for Address {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let wrong = || {
            let expected = Self::EXPECTED;
            D::Error::custom(format!("this address is not allowed, expected {expected}"))
        };
        Self::new(&text).ok_or_else(wrong)
    }
}

/// Whether a person means an address and not a file, also if [`Address::typed`] refuses it.
pub fn looks_like_one(text: &str) -> bool {
    text.contains("://") || short_ssh(text.trim()).is_some()
}

fn split(text: &str) -> (&str, Option<&str>) {
    match text.split_once('#') {
        Some((repository, folder)) => (repository, Some(folder)),
        None => (text, None),
    }
}

/// The user with the host, and the path, of `git@example.com:ada/props.git`.
fn short_ssh(text: &str) -> Option<(&str, &str)> {
    if text.contains("://") {
        return None;
    }
    let start = text.split('/').next()?;
    let user = start.find('@')?;
    // After the host, so that a password before it stays in front, and is refused.
    let end = user + start[user..].find(':')?;
    Some((&text[..end], &text[end + 1..]))
}

fn is_address(text: &str) -> bool {
    let is_plain = |b: u8| b.is_ascii_graphic() && !br#""'`\?"#.contains(&b);
    if text.len() > MAX_BYTES || !text.bytes().all(is_plain) {
        return false;
    }
    let (repository, folder) = split(text);
    let (rest, can_have_user) = match repository.split_once("://") {
        Some(("https", rest)) => (rest, false),
        Some(("ssh", rest)) => (rest, true),
        _ => return false,
    };
    let Some((server, path)) = rest.split_once('/') else {
        return false;
    };
    let host = match server.split_once('@') {
        Some((user, host)) if can_have_user && is_name(user) => host,
        Some(_) => return false,
        None => server,
    };
    let (host, port) = match host.split_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host, None),
    };
    is_name(host)
        && port.is_none_or(is_port)
        && path.split('/').all(is_part)
        && has_plain_codes(path)
        && folder.is_none_or(is_folder)
}

/// The name of a user or a host.
fn is_name(text: &str) -> bool {
    let is_allowed = |b: u8| b.is_ascii_alphanumeric() || b"-._".contains(&b);
    !text.is_empty() && !text.starts_with(['-', '.']) && text.bytes().all(is_allowed)
}

fn is_port(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_digit()) && text.parse::<u16>().is_ok_and(|port| port > 0)
}

fn is_part(part: &str) -> bool {
    !["", ".", ".."].contains(&part)
}

/// Git turns codes such as `%20` into characters. Those must not be control characters.
fn has_plain_codes(path: &str) -> bool {
    path.split('%').skip(1).all(|after| {
        let code = after.get(..2).filter(|code| !code.starts_with('+'));
        let code = code.and_then(|code| u8::from_str_radix(code, 16).ok());
        code.is_some_and(|code| !code.is_ascii_control())
    })
}

/// It also becomes part of the names of tags, where Git gives some characters a meaning.
fn is_folder(text: &str) -> bool {
    text.split('/')
        .all(|part| is_part(part) && !part.starts_with('-'))
        && !text.contains(['#', ':', '*', '[', '~', '^'])
}
