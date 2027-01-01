// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Turns things into bytes and back. What is read can come from a process that somebody
//! else controls.

use glam::Vec3;
use script_api::{Fault, MAX_LIST, Problem, Value};
use std::time::Duration;
use world::{EntityId, PlayerId};

/// Values in one message. A list counts as one more than it holds. Each takes far more
/// memory than its shortest form in a message.
const MAX_VALUES: usize = 1 << 18;

/// What is left of a message.
pub struct Reader<'a> {
    bytes: &'a [u8],
    values: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            values: MAX_VALUES,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }

    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.bytes.split_at_checked(length)?;
        self.bytes = rest;
        Some(taken)
    }

    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N)?.try_into().ok()
    }
}

pub trait Code: Sized {
    fn write(&self, to: &mut Vec<u8>);
    /// `None` if the message is wrong.
    fn read(from: &mut Reader) -> Option<Self>;
}

macro_rules! numbers {
    ($($kind:ty),*) => {$(
        impl Code for $kind {
            fn write(&self, to: &mut Vec<u8>) {
                to.extend_from_slice(&self.to_le_bytes());
            }
            fn read(from: &mut Reader) -> Option<Self> {
                from.array().map(Self::from_le_bytes)
            }
        }
    )*};
}
numbers!(u8, u32, u64, f32, f64);

impl Code for usize {
    fn write(&self, to: &mut Vec<u8>) {
        (*self as u64).write(to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        u64::read(from)?.try_into().ok()
    }
}

impl Code for bool {
    fn write(&self, to: &mut Vec<u8>) {
        u8::from(*self).write(to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        match u8::read(from)? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }
}

impl Code for () {
    fn write(&self, _: &mut Vec<u8>) {}
    fn read(_: &mut Reader) -> Option<Self> {
        Some(())
    }
}

pub fn write_text(text: &str, to: &mut Vec<u8>) {
    text.len().write(to);
    to.extend_from_slice(text.as_bytes());
}

impl Code for String {
    fn write(&self, to: &mut Vec<u8>) {
        write_text(self, to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        let length = usize::read(from)?;
        let bytes = from.take(length)?;
        str::from_utf8(bytes).ok().map(Into::into)
    }
}

impl Code for Duration {
    fn write(&self, to: &mut Vec<u8>) {
        (self.as_nanos().min(u64::MAX.into()) as u64).write(to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        u64::read(from).map(Self::from_nanos)
    }
}

impl<T: Code> Code for Option<T> {
    fn write(&self, to: &mut Vec<u8>) {
        self.is_some().write(to);
        if let Some(value) = self {
            value.write(to);
        }
    }
    fn read(from: &mut Reader) -> Option<Self> {
        Some(match bool::read(from)? {
            true => Some(T::read(from)?),
            false => None,
        })
    }
}

impl<T: Code, E: Code> Code for Result<T, E> {
    fn write(&self, to: &mut Vec<u8>) {
        self.is_ok().write(to);
        match self {
            Ok(value) => value.write(to),
            Err(error) => error.write(to),
        }
    }
    fn read(from: &mut Reader) -> Option<Self> {
        Some(match bool::read(from)? {
            true => Ok(T::read(from)?),
            false => Err(E::read(from)?),
        })
    }
}

pub fn write_values(values: &[Value], to: &mut Vec<u8>) {
    values.len().write(to);
    values.iter().for_each(|value| value.write(to));
}

impl Code for Vec<Value> {
    fn write(&self, to: &mut Vec<u8>) {
        write_values(self, to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        let count = usize::read(from)?;
        (0..count).map(|_| read_value(from, false)).collect()
    }
}

impl Code for Value {
    fn write(&self, to: &mut Vec<u8>) {
        match self {
            Self::Nothing => 0_u8.write(to),
            Self::Bool(value) => (1_u8, *value).write(to),
            Self::Number(number) => (2_u8, *number).write(to),
            Self::Text(text) => {
                3_u8.write(to);
                write_text(text, to);
            }
            Self::Vector(vector) => {
                4_u8.write(to);
                vector.to_array().iter().for_each(|part| part.write(to));
            }
            Self::Entity(id) => (5_u8, id.to_bits()).write(to),
            Self::Player(id) => (6_u8, id.to_bits()).write(to),
            Self::List(values) => {
                7_u8.write(to);
                write_values(values, to);
            }
        }
    }
    fn read(from: &mut Reader) -> Option<Self> {
        read_value(from, false)
    }
}

/// A list never holds another one or nothing. Everything else about values is checked
/// where the functions of the engine are called. An id that the engine never gave is like
/// one of something that is gone.
fn read_value(from: &mut Reader, in_list: bool) -> Option<Value> {
    from.values = from.values.checked_sub(1)?;
    Some(match u8::read(from)? {
        0 if !in_list => Value::Nothing,
        1 => Value::Bool(bool::read(from)?),
        2 => Value::Number(f64::read(from)?),
        3 => Value::Text(String::read(from)?),
        4 => Value::Vector(Vec3::new(
            f32::read(from)?,
            f32::read(from)?,
            f32::read(from)?,
        )),
        5 => Value::Entity(EntityId::from_bits(u64::read(from)?)),
        6 => Value::Player(PlayerId::from_bits(u64::read(from)?)),
        7 if !in_list => {
            let count = usize::read(from)?;
            if count > MAX_LIST {
                return None;
            }
            let values = (0..count).map(|_| read_value(from, true));
            Value::List(values.collect::<Option<_>>()?)
        }
        _ => return None,
    })
}

impl<A: Code, B: Code> Code for (A, B) {
    fn write(&self, to: &mut Vec<u8>) {
        self.0.write(to);
        self.1.write(to);
    }
    fn read(from: &mut Reader) -> Option<Self> {
        Some((A::read(from)?, B::read(from)?))
    }
}

impl Code for Fault {
    fn write(&self, to: &mut Vec<u8>) {
        self.line.write(to);
        match &self.problem {
            Problem::UnknownLanguage => 0_u8.write(to),
            Problem::TooLong => 1_u8.write(to),
            Problem::Failed(why) => {
                2_u8.write(to);
                write_text(why, to);
            }
            Problem::UnknownFunction(name) => {
                3_u8.write(to);
                write_text(name, to);
            }
            Problem::TimeLimit => 4_u8.write(to),
            Problem::MemoryLimit => 5_u8.write(to),
            Problem::Stopped => 6_u8.write(to),
        }
    }
    fn read(from: &mut Reader) -> Option<Self> {
        let line = Code::read(from)?;
        let problem = match u8::read(from)? {
            0 => Problem::UnknownLanguage,
            1 => Problem::TooLong,
            2 => Problem::Failed(String::read(from)?),
            3 => Problem::UnknownFunction(String::read(from)?),
            4 => Problem::TimeLimit,
            5 => Problem::MemoryLimit,
            6 => Problem::Stopped,
            _ => return None,
        };
        Some(Self { line, problem })
    }
}
