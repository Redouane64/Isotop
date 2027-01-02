// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contents of a file. Every number is little-endian.
//!
//! | Bytes | |
//! | --- | --- |
//! | 8 | [`MAGIC`] |
//! | 4 | [`FORMAT`] |
//! | 4 | Length of the info |
//! | 8 | Length of the state |
//! | | The info: a [`save_format::Info`] |
//! | 32 | SHA-256 of everything above |
//! | | The state: a [`State`] |
//! | 32 | SHA-256 of everything above |
//!
//! No later format may change the first two.

use std::fmt;
use std::time::{Duration, SystemTime};

use project::{Checked, Line, Rule};
use save_format::{FORMAT, Node, OLDEST, Pixels, State};
use sha2::{Digest, Sha256};

use crate::{Error, Info, MAX_BYTES, MAX_TEXT, MAX_VALUES, Picture, Save, Value};

const MAGIC: &[u8; 8] = b"ISO-SAVE";
/// What comes before the info.
const START: usize = 24;
/// Enough for the largest picture and all values.
const MAX_ENCODED_INFO: usize = 256 << 10;
const CHECKSUM: usize = 32;
/// Where the state begins at the latest.
pub const MAX_INFO: usize = START + MAX_ENCODED_INFO + CHECKSUM;
/// Characters that tell why a part can't be read.
const MAX_REASON: usize = 200;

/// The file of a saved game of `project`.
pub fn encode(project: &Line, info: &Info, state: &State) -> Result<Vec<u8>, Error> {
    check(info).map_err(Error::Refused)?;
    let refused = |error: save_format::Error| Error::Refused(error.to_string());
    let info = save_format::encode(&to_format(project, info)).map_err(refused)?;
    let state = save_format::encode(state).map_err(refused)?;
    if START + info.len() + CHECKSUM + state.len() + CHECKSUM > MAX_BYTES {
        let message = format!("it would need more than {} MB", MAX_BYTES >> 20);
        return Err(Error::Refused(message));
    }

    let mut file = MAGIC.to_vec();
    file.extend(FORMAT.to_le_bytes());
    file.extend((info.len() as u32).to_le_bytes());
    file.extend((state.len() as u64).to_le_bytes());
    for part in [info, state] {
        file.extend(part);
        let checksum = Sha256::digest(&file);
        file.extend(&checksum[..]);
    }
    Ok(file)
}

/// Reads a whole file. It can come from a stranger.
pub fn decode(file: &[u8], project: &Line) -> Result<Save, Error> {
    let start = Start::read(file, file.len() as u64)?;
    let info = start.info(project)?;
    let state = save_format::read_state(start.state(file)?, start.format);
    Ok(Save {
        info,
        state: state.map_err(|error| unreadable("state", error))?,
    })
}

/// Reads only what a list needs. `start` is the beginning of a file of `length` bytes.
/// The rest can still be damaged.
pub fn decode_info(start: &[u8], length: u64, project: &Line) -> Result<Info, Error> {
    Start::read(start, length)?.info(project)
}

/// What a file says, without making it fit this version.
#[derive(Clone, Debug, PartialEq)]
pub struct Inspected<'a> {
    pub format: u32,
    /// A [`save_format::Info`] of that format.
    pub info: Node<'a>,
    /// A [`State`] of that format.
    pub state: Node<'a>,
}

/// Shows what is in a whole file of any project, also if its format is older. Only its
/// lengths and checksums are checked.
pub fn inspect(file: &[u8]) -> Result<Inspected<'_>, Error> {
    let start = Start::read(file, file.len() as u64)?;
    let parse = |part, bytes| Node::parse(bytes).map_err(|error| unreadable(part, error));
    Ok(Inspected {
        format: start.format,
        info: parse("info", start.info)?,
        state: parse("state", start.state(file)?)?,
    })
}

/// The file as far as the checksum of the info, which is right.
struct Start<'a> {
    format: u32,
    info: &'a [u8],
    /// Where the state begins.
    end: usize,
}

impl<'a> Start<'a> {
    /// A file of this length has room for exactly the state and its checksum.
    fn read(start: &'a [u8], length: u64) -> Result<Self, Error> {
        let mut r = Reader(start);
        if r.array()? != *MAGIC {
            return Err(damaged("it is not a saved game"));
        }
        let format = u32::from_le_bytes(r.array()?);
        match format {
            0 => return Err(damaged("its version is wrong")),
            OLDEST..=FORMAT => {}
            _ if format < OLDEST => return Err(Error::Older),
            _ => return Err(Error::Newer),
        }
        let info = u32::from_le_bytes(r.array()?) as usize;
        let state = u64::from_le_bytes(r.array()?);
        if info > MAX_ENCODED_INFO {
            return Err(damaged("its info is too long"));
        }
        let info = r.bytes(info)?;
        let before = &start[..START + info.len()];
        if Sha256::digest(before)[..] != *r.bytes(CHECKSUM)? {
            return Err(damaged("the checksum of its info is wrong"));
        }
        let end = before.len() + CHECKSUM;
        let after = (length.checked_sub(end as u64)).and_then(|rest| rest.checked_sub(state));
        if after != Some(CHECKSUM as u64) {
            return Err(damaged("its length is wrong"));
        }
        Ok(Self { format, info, end })
    }

    fn info(&self, project: &Line) -> Result<Info, Error> {
        let info = save_format::read_info(self.info, self.format);
        from_format(info.map_err(|error| unreadable("info", error))?, project)
    }

    /// Takes the whole file, of the length that was checked.
    fn state(&self, file: &'a [u8]) -> Result<&'a [u8], Error> {
        let (before, checksum) = file.split_at(file.len() - CHECKSUM);
        if Sha256::digest(before)[..] != *checksum {
            return Err(damaged("its checksum is wrong"));
        }
        Ok(&before[self.end..])
    }
}

fn to_format(project: &Line, info: &Info) -> save_format::Info {
    // A clock can be wrong by decades, but the game should be saved all the same.
    let saved = info.saved.duration_since(SystemTime::UNIX_EPOCH);
    let values = info.values.iter().map(|(name, value)| {
        let value = match value {
            Value::Bool(value) => save_format::Value::Bool(*value),
            Value::Number(number) => save_format::Value::Number(*number),
            Value::Text(text) => save_format::Value::Text(text.clone()),
            Value::Vector(vector) => save_format::Value::Vector(*vector),
        };
        (name.to_string(), value)
    });
    save_format::Info {
        project: project.to_string(),
        project_version: info.project_version.to_string(),
        engine: info.engine.to_string(),
        map: info.map.to_string(),
        saved: milliseconds(saved.unwrap_or_default()),
        played: milliseconds(info.played),
        picture: info.picture.as_ref().map(|picture| save_format::Picture {
            width: picture.width,
            height: picture.height,
            pixels: Pixels(picture.pixels.clone()),
        }),
        kept: values.collect(),
    }
}

fn from_format(info: save_format::Info, project: &Line) -> Result<Info, Error> {
    let name = checked(&info.project)?;
    if name != *project {
        return Err(Error::OtherProject(name));
    }
    let values = info.kept.into_iter().map(|(name, value)| {
        let value = match value {
            save_format::Value::Bool(value) => Value::Bool(value),
            save_format::Value::Number(number) => Value::Number(number),
            save_format::Value::Text(text) => Value::Text(text),
            save_format::Value::Vector(vector) => Value::Vector(vector),
            save_format::Value::Entity(_) => return Err(damaged("it keeps an entity")),
        };
        Ok((checked(&name)?, value))
    });
    let info = Info {
        project_version: checked(&info.project_version)?,
        engine: checked(&info.engine)?,
        map: checked(&info.map)?,
        saved: SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_millis(info.saved))
            .ok_or_else(|| damaged("its time is wrong"))?,
        played: Duration::from_millis(info.played),
        picture: info.picture.map(|picture| Picture {
            width: picture.width,
            height: picture.height,
            pixels: picture.pixels.0,
        }),
        values: values.collect::<Result<_, _>>()?,
    };
    check(&info).map_err(Error::Damaged)?;
    Ok(info)
}

fn check(info: &Info) -> Result<(), String> {
    if let Some(picture) = &info.picture {
        let (width, height) = (picture.width, picture.height);
        if !(1..=Picture::MAX_WIDTH).contains(&width)
            || !(1..=Picture::MAX_HEIGHT).contains(&height)
            || picture.pixels.len() != picture_bytes(width, height)
        {
            return Err(format!(
                "its picture can have up to {} x {} pixels of three bytes",
                Picture::MAX_WIDTH,
                Picture::MAX_HEIGHT
            ));
        }
    }
    if info.values.len() > MAX_VALUES {
        return Err(format!("it can keep at most {MAX_VALUES} values"));
    }
    for (name, value) in &info.values {
        let wrong = match value {
            Value::Bool(_) => None,
            Value::Number(number) => (!number.is_finite()).then_some("is not a finite number"),
            Value::Vector(vector) => {
                let is_finite = vector.iter().all(|number| number.is_finite());
                (!is_finite).then_some("has a number that is not finite")
            }
            Value::Text(text) => (text.len() > MAX_TEXT).then_some("is too long a text"),
        };
        if let Some(wrong) = wrong {
            return Err(format!("the value {:?} {wrong}", &**name));
        }
    }
    Ok(())
}

fn picture_bytes(width: u32, height: u32) -> usize {
    (width * height * 3) as usize
}

fn milliseconds(time: Duration) -> u64 {
    time.as_millis().try_into().unwrap_or(u64::MAX)
}

fn checked<R: Rule>(text: &str) -> Result<Checked<R>, Error> {
    Checked::new(text).ok_or_else(|| damaged("a name or version is wrong"))
}

pub fn damaged(why: impl fmt::Display) -> Error {
    Error::Damaged(why.to_string())
}

/// The place can have names from the file, which can be anything, so only the end of a long
/// one is kept.
fn unreadable(part: &str, error: save_format::Error) -> Error {
    let text = error.inside(part).to_string();
    let too_many = text.chars().count().saturating_sub(MAX_REASON);
    let text = text.chars().skip(too_many);
    damaged(text.filter(|c| !c.is_control()).collect::<String>())
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let split = self.0.split_at_checked(count);
        let (bytes, rest) = split.ok_or_else(|| damaged("it is cut off"))?;
        self.0 = rest;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        array.copy_from_slice(self.bytes(N)?);
        Ok(array)
    }
}
