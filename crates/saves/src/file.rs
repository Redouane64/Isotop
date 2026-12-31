// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The contents of a file. Every number is little-endian.
//!
//! | Bytes | |
//! | --- | --- |
//! | 8 | [`MAGIC`] |
//! | 4 | [`FORMAT`] |
//! | 4 | Length of the header |
//! | | The header: everything in [`Info`], and the length of the state |
//! | 32 | SHA-256 of everything above |
//! | | The state |
//! | 32 | SHA-256 of everything above |
//!
//! No later format may change the first two.

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use project::{Checked, Line, Rule, ShortName};
use sha2::{Digest, Sha256};

use crate::{Error, Info, MAX_BYTES, MAX_TEXT, MAX_VALUES, Picture, Save, Value};

const MAGIC: &[u8; 8] = b"ISO-SAVE";
/// Raised when older programs can't read new files any more.
const FORMAT: u32 = 1;
/// What comes before the header.
const START: usize = 16;
/// Enough for the largest picture and all values.
const MAX_HEADER: usize = 256 << 10;
const CHECKSUM: usize = 32;
/// Where the state begins at the latest.
pub const MAX_INFO: usize = START + MAX_HEADER + CHECKSUM;

/// The file of a saved game of `project`.
pub fn encode(project: &Line, info: &Info, state: &[u8]) -> Result<Vec<u8>, Error> {
    check(info).map_err(Error::Refused)?;
    let mut header = Writer(Vec::new());
    header.text(project);
    header.text(&info.project_version);
    header.text(&info.engine);
    header.text(&info.map);
    header.u64(info.map_checksum);
    // A clock can be wrong by decades, but the game should be saved all the same.
    let saved = info.saved.duration_since(SystemTime::UNIX_EPOCH);
    header.time(saved.unwrap_or_default());
    header.time(info.played);
    header.0.push(info.picture.is_some().into());
    if let Some(picture) = &info.picture {
        header.u32(picture.width);
        header.u32(picture.height);
        header.0.extend(&picture.pixels);
    }
    header.u32(info.values.len() as u32);
    for (name, value) in &info.values {
        header.text(name);
        header.value(value);
    }
    header.u64(state.len() as u64);
    let header = header.0;

    let mut file = Writer(MAGIC.to_vec());
    file.u32(FORMAT);
    file.u32(header.len() as u32);
    file.0.extend(header);
    file.checksum();
    if file.0.len() + state.len() + CHECKSUM > MAX_BYTES {
        let message = format!("it would need more than {} MB", MAX_BYTES >> 20);
        return Err(Error::Refused(message));
    }
    file.0.extend(state);
    file.checksum();
    Ok(file.0)
}

/// Reads a whole file. It can come from a stranger.
pub fn decode(file: &[u8], project: &Line) -> Result<Save, Error> {
    let (info, state) = read_header(file, file.len() as u64, project)?;
    let (before, checksum) = file.split_at(file.len() - CHECKSUM);
    if Sha256::digest(before)[..] != *checksum {
        return Err(Error::Damaged("its checksum is wrong"));
    }
    Ok(Save {
        info,
        state: before[state..].into(),
    })
}

/// Reads only what a list needs. `start` is the beginning of a file of `length` bytes.
/// The rest can still be damaged.
pub fn decode_info(start: &[u8], length: u64, project: &Line) -> Result<Info, Error> {
    Ok(read_header(start, length, project)?.0)
}

/// Also returns where the state begins. A file of this length has room for the
/// state and its checksum.
fn read_header(start: &[u8], length: u64, project: &Line) -> Result<(Info, usize), Error> {
    let mut r = Reader(start);
    if r.array()? != *MAGIC {
        return Err(Error::Damaged("it is not a saved game"));
    }
    match r.u32()? {
        FORMAT => {}
        0 => return Err(Error::Damaged("its version is wrong")),
        _ => return Err(Error::Newer),
    }
    let header = r.u32()? as usize;
    if header > MAX_HEADER {
        return Err(Error::Damaged("its header is too long"));
    }
    let mut header = Reader(r.bytes(header)?);
    let end = start.len() - r.0.len();
    if Sha256::digest(&start[..end])[..] != *r.bytes(CHECKSUM)? {
        return Err(Error::Damaged("the checksum of its header is wrong"));
    }

    let name = header.checked()?;
    if name != *project {
        return Err(Error::OtherProject(name));
    }
    let info = Info {
        project_version: header.checked()?,
        engine: header.checked()?,
        map: header.checked()?,
        map_checksum: header.u64()?,
        saved: SystemTime::UNIX_EPOCH
            .checked_add(header.time()?)
            .ok_or(Error::Damaged("its time is wrong"))?,
        played: header.time()?,
        picture: match header.bool()? {
            true => Some(header.picture()?),
            false => None,
        },
        values: header.values()?,
    };
    check(&info).map_err(|_| Error::Damaged("a value or its picture is wrong"))?;
    let state = header.u64()?;
    if !header.0.is_empty() {
        return Err(Error::Damaged("its header is too long"));
    }
    let begin = end + CHECKSUM;
    let after = (length.checked_sub(begin as u64)).and_then(|rest| rest.checked_sub(state));
    if after != Some(CHECKSUM as u64) {
        return Err(Error::Damaged("its length is wrong"));
    }
    Ok((info, begin))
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

struct Writer(Vec<u8>);

impl Writer {
    fn u32(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }
    fn u64(&mut self, value: u64) {
        self.0.extend(value.to_le_bytes());
    }
    fn time(&mut self, time: Duration) {
        self.u64(time.as_millis().try_into().unwrap_or(u64::MAX));
    }
    fn text(&mut self, text: &str) {
        self.u32(text.len() as u32);
        self.0.extend(text.as_bytes());
    }
    fn value(&mut self, value: &Value) {
        match value {
            Value::Bool(value) => self.0.extend([0, (*value).into()]),
            Value::Number(number) => {
                self.0.push(1);
                self.0.extend(number.to_le_bytes());
            }
            Value::Text(text) => {
                self.0.push(2);
                self.text(text);
            }
            Value::Vector(vector) => {
                self.0.push(3);
                self.0.extend(vector.map(f32::to_le_bytes).as_flattened());
            }
        }
    }
    fn checksum(&mut self) {
        let checksum = Sha256::digest(&self.0);
        self.0.extend(&checksum[..]);
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn bytes(&mut self, count: usize) -> Result<&'a [u8], Error> {
        let split = self.0.split_at_checked(count);
        let (bytes, rest) = split.ok_or(Error::Damaged("it is cut off"))?;
        self.0 = rest;
        Ok(bytes)
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], Error> {
        let mut array = [0; N];
        array.copy_from_slice(self.bytes(N)?);
        Ok(array)
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(self.array()?))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(self.array()?))
    }
    fn f32(&mut self) -> Result<f32, Error> {
        Ok(f32::from_le_bytes(self.array()?))
    }
    fn bool(&mut self) -> Result<bool, Error> {
        match self.array()? {
            [0] => Ok(false),
            [1] => Ok(true),
            _ => Err(Error::Damaged("a yes or no is neither")),
        }
    }
    fn time(&mut self) -> Result<Duration, Error> {
        Ok(Duration::from_millis(self.u64()?))
    }
    fn text(&mut self) -> Result<&'a str, Error> {
        let length = self.u32()? as usize;
        let text = str::from_utf8(self.bytes(length)?);
        text.map_err(|_| Error::Damaged("a text is not UTF-8"))
    }
    fn checked<R: Rule>(&mut self) -> Result<Checked<R>, Error> {
        Checked::new(self.text()?).ok_or(Error::Damaged("a name or version is wrong"))
    }
    fn picture(&mut self) -> Result<Picture, Error> {
        let (width, height) = (self.u32()?, self.u32()?);
        if width > Picture::MAX_WIDTH || height > Picture::MAX_HEIGHT {
            return Err(Error::Damaged("its picture is too large"));
        }
        Ok(Picture {
            width,
            height,
            pixels: self.bytes(picture_bytes(width, height))?.into(),
        })
    }
    fn values(&mut self) -> Result<BTreeMap<ShortName, Value>, Error> {
        let mut values = BTreeMap::new();
        for _ in 0..self.u32()? {
            let name = self.checked()?;
            if values
                .last_key_value()
                .is_some_and(|(last, _)| *last >= name)
            {
                return Err(Error::Damaged("its values are out of order"));
            }
            values.insert(name, self.value()?);
        }
        Ok(values)
    }
    fn value(&mut self) -> Result<Value, Error> {
        Ok(match self.array()? {
            [0] => Value::Bool(self.bool()?),
            [1] => Value::Number(f64::from_le_bytes(self.array()?)),
            [2] => Value::Text(self.text()?.into()),
            [3] => Value::Vector([self.f32()?, self.f32()?, self.f32()?]),
            _ => return Err(Error::Damaged("a value is of no known kind")),
        })
    }
}
