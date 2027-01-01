// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Where recordings are, for programs.

use crate::{ENDING, Error, MAX_BYTES, Recording};
use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// More than this many that begin in the same second get no name.
const MAX_TRIES: u32 = 100;

/// Makes the folder if it is missing, and a new file there. Its name has that of the map and
/// the time in UTC, such as `start-2027-01-31-183000.recording`.
pub fn create(folder: &Path, map: &str) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(folder)?;
    let start = format!("{}-{}", short(map), stamp(SystemTime::now()));
    for number in 1..=MAX_TRIES {
        let name = match number {
            1 => format!("{start}.{ENDING}"),
            _ => format!("{start}-{number}.{ENDING}"),
        };
        let path = folder.join(name);
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// Reads a whole recording.
pub fn open(file: impl Read) -> Result<Recording, OpenError> {
    let mut bytes = Vec::new();
    let read = file.take(MAX_BYTES + 1).read_to_end(&mut bytes);
    read.map_err(OpenError::File)?;
    Recording::read(bytes).map_err(OpenError::Recording)
}

/// Why a recording can't be opened.
#[derive(Debug)]
pub enum OpenError {
    File(io::Error),
    Recording(Error),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::File(error) => write!(f, "it can't be read: {error}"),
            Self::Recording(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for OpenError {}

/// The name of a map without what no file can have in its name.
fn short(map: &str) -> String {
    let name = map.rsplit('/').next().unwrap_or(map);
    let name = name.split('.').next().unwrap_or(name);
    let name = name.chars().take(40);
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let name: String = name.map(|c| if is_plain(c) { c } else { '-' }).collect();
    if name.is_empty() { "map".into() } else { name }
}

fn stamp(now: SystemTime) -> String {
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let [year, month, day] = date(seconds / 86_400);
    let (hours, minutes, seconds) = (seconds / 3600 % 24, seconds / 60 % 60, seconds % 60);
    format!("{year:04}-{month:02}-{day:02}-{hours:02}{minutes:02}{seconds:02}")
}

/// Of so many days after the first of January 1970.
fn date(mut days: u64) -> [u64; 3] {
    let is_leap = |year: u64| {
        year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400))
    };
    let mut year = 1970;
    loop {
        let length = if is_leap(year) { 366 } else { 365 };
        if days < length {
            break;
        }
        days -= length;
        year += 1;
    }
    let february = if is_leap(year) { 29 } else { 28 };
    let months = [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut month = 0;
    while days >= months[month] {
        days -= months[month];
        month += 1;
    }
    [year, month as u64 + 1, days + 1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_file_is_named_after_its_map_and_the_time() {
        for (seconds, expected) in [
            (0, "1970-01-01-000000"),
            (951_782_399, "2000-02-28-235959"),
            (951_782_400, "2000-02-29-000000"),
            (1_798_761_599, "2026-12-31-235959"),
            (1_798_761_600, "2027-01-01-000000"),
        ] {
            let time = UNIX_EPOCH + Duration::from_secs(seconds);
            assert_eq!(stamp(time), expected);
        }
        assert_eq!(short("maps/old/The hall.map"), "The-hall");
        assert_eq!(short(""), "map");
    }

    #[test]
    fn two_in_a_second_get_two_files() {
        let folder = format!("isotope-recordings-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder).join("deep");
        let paths = [(); 3].map(|()| create(&folder, "maps/a.map").unwrap().0);
        assert!(paths[0] != paths[1] && paths[1] != paths[2] && paths[0] != paths[2]);
        fs::remove_dir_all(folder.parent().unwrap()).unwrap();
    }
}
