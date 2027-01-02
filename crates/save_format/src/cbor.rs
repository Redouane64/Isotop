// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The part of CBOR that files use: whole numbers, floating point numbers, texts, bytes,
//! lists, maps with texts as names, yes, no and nothing. All have their length in front.

use std::borrow::Cow;
use std::fmt;

use crate::Error;

/// Lists and maps in each other. None of a saved game gets that deep.
pub const MAX_DEPTH: usize = 24;
/// Values in one part of a file. Each takes more memory than room in the file.
pub const MAX_ITEMS: usize = 8 << 20;

const WHOLE: u8 = 0;
const NEGATIVE: u8 = 1;
const BYTES: u8 = 2;
const TEXT: u8 = 3;
const LIST: u8 = 4;
const MAP: u8 = 5;
const OTHER: u8 = 7;

/// A value of any kind, as the file has it.
#[derive(Clone, Debug, PartialEq)]
pub enum Node<'a> {
    Nothing,
    Bool(bool),
    Whole(u64),
    /// -1 minus this.
    Negative(u64),
    Float(f64),
    Bytes(Cow<'a, [u8]>),
    Text(Cow<'a, str>),
    List(Vec<Node<'a>>),
    /// In the order of the file. A name can be there twice, which readers refuse.
    Map(Vec<(Cow<'a, str>, Node<'a>)>),
}

impl<'a> Node<'a> {
    /// The bytes can come from a stranger.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, Error> {
        let mut r = Reader {
            bytes,
            left: MAX_ITEMS,
        };
        let node = r.node(MAX_DEPTH)?;
        match r.bytes.is_empty() {
            true => Ok(node),
            false => Err(Error::new("something follows after its end")),
        }
    }

    /// The value with this name in a map.
    pub fn get(&self, name: &str) -> Option<&Self> {
        let Self::Map(values) = self else { return None };
        let mut values = values.iter();
        values.find(|(other, _)| other == name).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Self> {
        let Self::Map(values) = self else { return None };
        let mut values = values.iter_mut();
        values.find(|(other, _)| other == name).map(|(_, v)| v)
    }

    /// Takes a value out of a map.
    pub fn take(&mut self, name: &str) -> Option<Self> {
        let Self::Map(values) = self else { return None };
        let place = values.iter().position(|(other, _)| other == name)?;
        Some(values.remove(place).1)
    }

    /// Adds or replaces a value of a map.
    pub fn set(&mut self, name: &'static str, value: Self) {
        self.take(name);
        if let Self::Map(values) = self {
            values.push((name.into(), value));
        }
    }

    /// What is in a list. Nothing for anything else.
    pub fn items_mut(&mut self) -> &mut [Self] {
        match self {
            Self::List(items) => items,
            _ => &mut [],
        }
    }
}

/// As JSON, apart from numbers that it doesn't have, and bytes, of which it says how many
/// there are.
impl fmt::Display for Node<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("null"),
            Self::Bool(value) => write!(f, "{value}"),
            Self::Whole(value) => write!(f, "{value}"),
            Self::Negative(value) => write!(f, "{}", -1 - i128::from(*value)),
            Self::Float(value) => write!(f, "{value:?}"),
            Self::Bytes(bytes) => write!(f, "\"{} bytes\"", bytes.len()),
            Self::Text(text) => write!(f, "{text:?}"),
            Self::List(items) => {
                f.write_str("[")?;
                for (i, item) in items.iter().enumerate() {
                    write!(f, "{}{item}", if i == 0 { "" } else { ", " })?;
                }
                f.write_str("]")
            }
            Self::Map(values) => {
                f.write_str("{")?;
                for (i, (name, value)) in values.iter().enumerate() {
                    write!(f, "{}{name:?}: {value}", if i == 0 { "" } else { ", " })?;
                }
                f.write_str("}")
            }
        }
    }
}

struct Reader<'a> {
    bytes: &'a [u8],
    /// How many more values there can be.
    left: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: u64) -> Result<&'a [u8], Error> {
        let count = usize::try_from(count).ok();
        let split = count.and_then(|count| self.bytes.split_at_checked(count));
        let (bytes, rest) = split.ok_or(Error::new("it is cut off"))?;
        self.bytes = rest;
        Ok(bytes)
    }

    /// The kind of the next value, and its number or length with how many bytes that took.
    fn head(&mut self) -> Result<(u8, u64, usize), Error> {
        let first = self.take(1)?[0];
        let size = match first & 31 {
            small @ 0..24 => return Ok((first >> 5, small.into(), 0)),
            size @ 24..=27 => 1 << (size - 24),
            _ => return Err(Error::new("a value has no length")),
        };
        let bytes = self.take(size)?.iter();
        let number = bytes.fold(0, |number, byte| number << 8 | u64::from(*byte));
        Ok((first >> 5, number, size as usize))
    }

    fn text(&mut self, length: u64) -> Result<Cow<'a, str>, Error> {
        let text = str::from_utf8(self.take(length)?);
        let text = text.map_err(|_| Error::new("a text is not UTF-8"))?;
        Ok(text.into())
    }

    fn node(&mut self, depth: usize) -> Result<Node<'a>, Error> {
        self.left = (self.left.checked_sub(1)).ok_or(Error::new("it has too many values"))?;
        let inner = || (depth.checked_sub(1)).ok_or(Error::new("its parts are too deep"));
        let (kind, number, size) = self.head()?;
        // Each value needs a byte or more. Lists in lists could still ask for a lot.
        let room = number.min(64) as usize;
        Ok(match (kind, size) {
            (WHOLE, _) => Node::Whole(number),
            (NEGATIVE, _) => Node::Negative(number),
            (BYTES, _) => Node::Bytes(self.take(number)?.into()),
            (TEXT, _) => Node::Text(self.text(number)?),
            (LIST, _) => {
                let depth = inner()?;
                let mut items = Vec::with_capacity(room);
                for _ in 0..number {
                    items.push(self.node(depth)?);
                }
                Node::List(items)
            }
            (MAP, _) => {
                let depth = inner()?;
                let mut values = Vec::with_capacity(room);
                for _ in 0..number {
                    let (TEXT, length, _) = self.head()? else {
                        return Err(Error::new("a name is not a text"));
                    };
                    values.push((self.text(length)?, self.node(depth)?));
                }
                Node::Map(values)
            }
            (OTHER, 0) => match number {
                20 => Node::Bool(false),
                21 => Node::Bool(true),
                22 => Node::Nothing,
                _ => return Err(Error::new("a value is of no known kind")),
            },
            (OTHER, 2) => Node::Float(from_half(number as u16).into()),
            (OTHER, 4) => Node::Float(f32::from_bits(number as u32).into()),
            (OTHER, 8) => Node::Float(f64::from_bits(number)),
            _ => return Err(Error::new("a value is of no known kind")),
        })
    }
}

/// Writes values one after the other, without checking that they fit together.
#[derive(Default)]
pub struct Writer {
    bytes: Vec<u8>,
    items: usize,
}

impl Writer {
    pub(crate) fn finish(self) -> Result<Vec<u8>, Error> {
        match self.items <= MAX_ITEMS {
            true => Ok(self.bytes),
            false => Err(Error::new("it has too many values")),
        }
    }

    fn head(&mut self, kind: u8, number: u64) {
        let kind = kind << 5;
        let all = number.to_be_bytes();
        match number {
            0..24 => self.bytes.push(kind | number as u8),
            24..0x100 => self.bytes.extend([kind | 24, number as u8]),
            0x100..0x1_0000 => {
                self.bytes.push(kind | 25);
                self.bytes.extend(&all[6..]);
            }
            0x1_0000..0x1_0000_0000 => {
                self.bytes.push(kind | 26);
                self.bytes.extend(&all[4..]);
            }
            _ => {
                self.bytes.push(kind | 27);
                self.bytes.extend(all);
            }
        }
    }

    fn start(&mut self, kind: u8, number: u64) {
        self.items += 1;
        self.head(kind, number);
    }

    pub fn nothing(&mut self) {
        self.start(OTHER, 22);
    }

    pub fn bool(&mut self, value: bool) {
        self.start(OTHER, 20 + u64::from(value));
    }

    pub fn whole(&mut self, value: u64) {
        self.start(WHOLE, value);
    }

    pub fn signed(&mut self, value: i64) {
        match u64::try_from(value) {
            Ok(value) => self.whole(value),
            Err(_) => self.start(NEGATIVE, !value as u64),
        }
    }

    /// In as few bytes as hold it exactly. All that are not a number are the same one.
    pub fn float(&mut self, value: f64) {
        self.items += 1;
        let small = value as f32;
        if value.is_nan() {
            self.bytes.extend([0xf9, 0x7e, 0]);
        } else if f64::from(small) != value {
            self.bytes.push(0xfb);
            self.bytes.extend(value.to_be_bytes());
        } else if let Some(half) = to_half(small) {
            self.bytes.push(0xf9);
            self.bytes.extend(half.to_be_bytes());
        } else {
            self.bytes.push(0xfa);
            self.bytes.extend(small.to_be_bytes());
        }
    }

    pub fn text(&mut self, text: &str) {
        self.items += 1;
        self.name(text);
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        self.start(BYTES, bytes.len() as u64);
        self.bytes.extend(bytes);
    }

    /// Before as many values.
    pub fn list(&mut self, count: usize) {
        self.start(LIST, count as u64);
    }

    /// Before as many values, each after its [`name`](Self::name).
    pub fn map(&mut self, count: usize) {
        self.start(MAP, count as u64);
    }

    pub fn name(&mut self, name: &str) {
        self.head(TEXT, name.len() as u64);
        self.bytes.extend(name.as_bytes());
    }
}

/// `None` if it doesn't fit exactly. The smallest ones, without a leading 1, are left out.
fn to_half(value: f32) -> Option<u16> {
    let bits = value.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let (exponent, digits) = ((bits >> 23) as i32 & 0xff, bits & 0x7f_ffff);
    if digits & 0x1fff != 0 {
        return None;
    }
    let digits = (digits >> 13) as u16;
    match exponent {
        0 if digits == 0 => Some(sign),
        0xff => Some(sign | 0x7c00 | digits),
        113..=142 => Some(sign | ((exponent - 112) as u16) << 10 | digits),
        _ => None,
    }
}

fn from_half(half: u16) -> f32 {
    let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
    let (exponent, digits) = (i32::from(half >> 10 & 31), f32::from(half & 0x3ff));
    sign * match (exponent, half & 0x3ff) {
        (0, _) => digits * 2f32.powi(-24),
        (31, 0) => f32::INFINITY,
        (31, _) => f32::NAN,
        _ => (1024.0 + digits) * 2f32.powi(exponent - 25),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(hex: &str) -> Vec<u8> {
        let digit = |c: &u8| (*c as char).to_digit(16).unwrap() as u8;
        let pairs = hex.as_bytes().chunks(2);
        pairs.map(|p| digit(&p[0]) << 4 | digit(&p[1])).collect()
    }

    fn float(value: f64) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.float(value);
        writer.finish().unwrap()
    }

    /// From appendix A of RFC 8949.
    #[test]
    fn the_examples_of_the_standard_are_read_and_written() {
        for (hex, value) in [
            ("f90000", 0.0),
            ("f98000", -0.0),
            ("f93c00", 1.0),
            ("fb3ff199999999999a", 1.1),
            ("f93e00", 1.5),
            ("f97bff", 65504.0),
            ("fa47c35000", 100_000.0),
            ("fa7f7fffff", 3.402_823_466_385_288_6e38),
            ("fb7e37e43c8800759c", 1e300),
            ("f90400", 0.000_061_035_156_25),
            ("f9c400", -4.0),
            ("fbc010666666666666", -4.1),
            ("f97c00", f64::INFINITY),
            ("f9fc00", f64::NEG_INFINITY),
        ] {
            assert_eq!(float(value), bytes(hex), "{value}");
            let Ok(Node::Float(read)) = Node::parse(&bytes(hex)) else {
                panic!("{hex}");
            };
            assert_eq!(read.to_bits(), value.to_bits(), "{hex}");
        }
        assert_eq!(float(f64::NAN), bytes("f97e00"));
        for (hex, text) in [
            ("00", "0"),
            ("1818", "24"),
            ("1903e8", "1000"),
            ("1bffffffffffffffff", "18446744073709551615"),
            ("3bffffffffffffffff", "-18446744073709551616"),
            ("3903e7", "-1000"),
            ("f90001", "5.960464477539063e-8"),
            ("f4", "false"),
            ("f6", "null"),
            ("4401020304", "\"4 bytes\""),
            ("62c3bc", "\"ü\""),
            ("8301820203820405", "[1, [2, 3], [4, 5]]"),
            ("a26161016162820203", "{\"a\": 1, \"b\": [2, 3]}"),
        ] {
            assert_eq!(Node::parse(&bytes(hex)).unwrap().to_string(), text, "{hex}");
        }
    }

    #[test]
    fn whole_numbers_come_back() {
        for value in [
            0,
            23,
            24,
            255,
            256,
            65535,
            65536,
            1 << 32,
            i64::MAX,
            -1,
            i64::MIN,
        ] {
            let mut writer = Writer::default();
            writer.signed(value);
            let bytes = writer.finish().unwrap();
            assert_eq!(Node::parse(&bytes).unwrap().to_string(), value.to_string());
        }
    }

    #[test]
    fn what_is_no_part_of_a_file_is_refused() {
        for hex in [
            "",
            "18",
            "1f",
            "9f01ff",
            "6261",
            "61ff",
            "a10101",
            "f7",
            "f818",
            "c100",
            "0000",
            "9bffffffffffffffff",
            "bbffffffffffffffff",
            "5bffffffffffffffff",
        ] {
            assert!(Node::parse(&bytes(hex)).is_err(), "{hex}");
        }
        let nested = |depth| [vec![0x81; depth], vec![0]].concat();
        assert!(Node::parse(&nested(MAX_DEPTH)).is_ok());
        assert!(Node::parse(&nested(MAX_DEPTH + 1)).is_err());
        let many = |count: u32| {
            let head = [&[0x9a][..], &count.to_be_bytes()].concat();
            [head, vec![0; count as usize]].concat()
        };
        assert!(Node::parse(&many(MAX_ITEMS as u32 - 1)).is_ok());
        assert!(Node::parse(&many(MAX_ITEMS as u32)).is_err());
    }
}
