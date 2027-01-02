// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How the types of a file are written, read and described.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::{Error, Node, Structure, Writer};

/// Something that a file can hold.
pub trait Part: Sized {
    fn write(&self, w: &mut Writer);
    /// The node can come from a stranger, and hold anything.
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error>;
    /// Exactly, so that 0 is not -0.
    fn is_same(&self, other: &Self) -> bool;
    /// How the description of the structure calls it.
    fn kind() -> String;
    /// Adds the description of every part in it.
    fn describe(_: &mut Structure) {}
}

/// What was wrong with a file that could be read all the same.
#[derive(Default)]
pub struct Notes {
    /// The name of a part, and one in it that nobody knows, with how often it was there.
    unknown: BTreeMap<(&'static str, String), usize>,
    /// Why parts were left out.
    damaged: Vec<Error>,
}

/// Names that nobody knows, of which the log tells.
const MAX_UNKNOWN: usize = 20;

impl Notes {
    pub fn unknown(&mut self, part: &'static str, name: &str) {
        let key = (part, name.chars().take(64).collect());
        if self.unknown.len() < MAX_UNKNOWN || self.unknown.contains_key(&key) {
            *self.unknown.entry(key).or_default() += 1;
        }
    }

    pub(crate) fn report(&self) {
        for ((part, name), times) in &self.unknown {
            tracing::warn!(
                part,
                name,
                times,
                "a saved game has a value that nobody knows"
            );
        }
        for error in &self.damaged {
            tracing::warn!(%error, "a part of a saved game is damaged, so it is left out");
        }
    }
}

/// A part without which a game can go on. If it can't be read, it is as if it were empty.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Apart<T>(pub T);

impl<T: Part + Default> Part for Apart<T> {
    fn write(&self, w: &mut Writer) {
        self.0.write(w);
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        Ok(Self(T::read(node, notes).unwrap_or_else(|error| {
            notes.damaged.push(error);
            T::default()
        })))
    }
    fn is_same(&self, other: &Self) -> bool {
        self.0.is_same(&other.0)
    }
    fn kind() -> String {
        format!("{}, left out if damaged", T::kind())
    }
    fn describe(structure: &mut Structure) {
        T::describe(structure);
    }
}

fn wrong_kind() -> Error {
    Error::new("it is of another kind")
}

pub(crate) fn whole(node: &Node) -> Result<u64, Error> {
    match node {
        Node::Whole(value) => Ok(*value),
        _ => Err(wrong_kind()),
    }
}

/// The values of a map with their names.
pub(crate) fn values<'a>(node: Node<'a>) -> Result<Vec<(Cow<'a, str>, Node<'a>)>, Error> {
    match node {
        Node::Map(values) => Ok(values),
        _ => Err(wrong_kind()),
    }
}

impl Part for bool {
    fn write(&self, w: &mut Writer) {
        w.bool(*self);
    }
    fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Bool(value) => Ok(value),
            _ => Err(wrong_kind()),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "yes or no".into()
    }
}

macro_rules! whole {
    ($($kind:ident)*) => {$(
        impl Part for $kind {
            fn write(&self, w: &mut Writer) {
                w.whole((*self).into());
            }
            fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
                $kind::try_from(whole(&node)?).map_err(|_| Error::new("it is too large"))
            }
            fn is_same(&self, other: &Self) -> bool {
                self == other
            }
            fn kind() -> String {
                format!("whole number up to {}", $kind::MAX)
            }
        }
    )*};
}
whole!(u8 u16 u32 u64);

impl Part for i8 {
    fn write(&self, w: &mut Writer) {
        w.signed((*self).into());
    }
    fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
        let value = match node {
            Node::Whole(value) => i8::try_from(value).ok(),
            Node::Negative(value) => i8::try_from(value).ok().map(|value| !value),
            _ => return Err(wrong_kind()),
        };
        value.ok_or(Error::new("it is too large"))
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "whole number from -128 to 127".into()
    }
}

impl Part for f64 {
    fn write(&self, w: &mut Writer) {
        w.float(*self);
    }
    fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Float(value) => Ok(value),
            _ => Err(wrong_kind()),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
    fn kind() -> String {
        "precise number".into()
    }
}

impl Part for f32 {
    fn write(&self, w: &mut Writer) {
        w.float((*self).into());
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        Ok(f64::read(node, notes)? as f32)
    }
    fn is_same(&self, other: &Self) -> bool {
        self.to_bits() == other.to_bits()
    }
    fn kind() -> String {
        "number".into()
    }
}

impl Part for String {
    fn write(&self, w: &mut Writer) {
        w.text(self);
    }
    fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Text(text) => Ok(text.into()),
            _ => Err(wrong_kind()),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "text".into()
    }
}

/// Nothing stands for `None`.
impl<T: Part> Part for Option<T> {
    fn write(&self, w: &mut Writer) {
        match self {
            Some(value) => value.write(w),
            None => w.nothing(),
        }
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Nothing => Ok(None),
            node => T::read(node, notes).map(Some),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Some(a), Some(b)) => a.is_same(b),
            (a, b) => a.is_none() && b.is_none(),
        }
    }
    fn kind() -> String {
        format!("{}, or null", T::kind())
    }
    fn describe(structure: &mut Structure) {
        T::describe(structure);
    }
}

fn read_list<T: Part>(node: Node, notes: &mut Notes) -> Result<Vec<T>, Error> {
    let Node::List(items) = node else {
        return Err(wrong_kind());
    };
    let items = items.into_iter().enumerate();
    let read = |(i, item)| T::read(item, notes).map_err(|error| error.inside(i));
    items.map(read).collect()
}

fn write_list<T: Part>(items: &[T], w: &mut Writer) {
    w.list(items.len());
    items.iter().for_each(|item| item.write(w));
}

fn is_same_list<T: Part>(a: &[T], b: &[T]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.is_same(b))
}

impl<T: Part> Part for Vec<T> {
    fn write(&self, w: &mut Writer) {
        write_list(self, w);
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        read_list(node, notes)
    }
    fn is_same(&self, other: &Self) -> bool {
        is_same_list(self, other)
    }
    fn kind() -> String {
        format!("list of {}", T::kind())
    }
    fn describe(structure: &mut Structure) {
        T::describe(structure);
    }
}

impl<T: Part, const N: usize> Part for [T; N] {
    fn write(&self, w: &mut Writer) {
        write_list(self, w);
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        let wrong = |_| Error::new("it has another number of values");
        read_list(node, notes)?.try_into().map_err(wrong)
    }
    fn is_same(&self, other: &Self) -> bool {
        is_same_list(self, other)
    }
    fn kind() -> String {
        format!("{N} x {}", T::kind())
    }
    fn describe(structure: &mut Structure) {
        T::describe(structure);
    }
}

/// Values of which each has a name of its own.
impl<T: Part> Part for BTreeMap<String, T> {
    fn write(&self, w: &mut Writer) {
        w.map(self.len());
        for (name, value) in self {
            w.name(name);
            value.write(w);
        }
    }
    fn read(node: Node, notes: &mut Notes) -> Result<Self, Error> {
        let mut read = Self::new();
        for (name, node) in values(node)? {
            let value = T::read(node, notes).map_err(|error| error.inside(&name))?;
            if read.insert(name.to_string(), value).is_some() {
                return Err(Error::new("it is there twice").inside(name));
            }
        }
        Ok(read)
    }
    fn is_same(&self, other: &Self) -> bool {
        let pairs = || self.iter().zip(other);
        self.len() == other.len() && pairs().all(|(a, b)| a.0 == b.0 && a.1.is_same(b.1))
    }
    fn kind() -> String {
        format!("{} by name", T::kind())
    }
    fn describe(structure: &mut Structure) {
        T::describe(structure);
    }
}

/// A part with named values. One with a default is left out of the file if it is equal to it.
///
/// A default belongs to the format, so it never changes: old files would mean something else.
/// New values need one. `retired` names what older versions wrote and nobody needs any more.
/// It must never be used again.
macro_rules! record {
    (
        $(#[doc = $about:literal])*
        $name:ident {$(
            $(#[doc = $field_about:literal])*
            $field:ident: $kind:ty $(= $default:expr)?,
        )*}
        $(retired $($old:literal)+)?
    ) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name {$(
            $(#[doc = $field_about])*
            pub $field: $kind,
        )*}

        impl $crate::Part for $name {
            fn write(&self, w: &mut $crate::Writer) {
                $(let $field = !record!(@is_default self.$field, $kind $(, $default)?);)*
                w.map(0 $(+ usize::from($field))*);
                $(if $field {
                    w.name(stringify!($field));
                    <$kind as $crate::Part>::write(&self.$field, w);
                })*
            }
            fn read(node: $crate::Node, notes: &mut $crate::Notes) -> Result<Self, $crate::Error> {
                $(let mut $field: Option<$kind> = None;)*
                for (name, node) in $crate::part::values(node)? {
                    match &*name {
                        $(stringify!($field) => {
                            let read = <$kind as $crate::Part>::read(node, notes);
                            let read = read.map_err(|error| error.inside(stringify!($field)))?;
                            if $field.replace(read).is_some() {
                                let twice = $crate::Error::new("it is there twice");
                                return Err(twice.inside(stringify!($field)));
                            }
                        })*
                        $($($old => {})+)?
                        _ => notes.unknown(stringify!($name), &name),
                    }
                }
                Ok(Self {$(
                    $field: match $field {
                        Some(read) => read,
                        None => record!(@default $field $(, $default)?),
                    },
                )*})
            }
            fn is_same(&self, other: &Self) -> bool {
                true $(&& <$kind as $crate::Part>::is_same(&self.$field, &other.$field))*
            }
            fn kind() -> String {
                stringify!($name).into()
            }
            fn describe(structure: &mut $crate::Structure) {
                let fields = vec![$($crate::Field {
                    name: stringify!($field),
                    kind: <$kind as $crate::Part>::kind(),
                    default: record!(@describe $kind $(, $default)?),
                    about: &[$($field_about),*],
                }),*];
                let retired: &[&str] = &[$($($old),+)?];
                let form = $crate::Form::Record;
                if structure.add(stringify!($name), &[$($about),*], form, fields, retired) {
                    $(<$kind as $crate::Part>::describe(structure);)*
                }
            }
        }
    };
    (@is_default $value:expr, $kind:ty) => { false };
    (@is_default $value:expr, $kind:ty, $default:expr) => {
        <$kind as $crate::Part>::is_same(&$value, &$default)
    };
    (@default $field:ident) => {
        return Err($crate::Error::new("it is missing").inside(stringify!($field)))
    };
    (@default $field:ident, $default:expr) => { $default };
    (@describe $kind:ty) => { None };
    (@describe $kind:ty, $default:expr) => {{
        let default: $kind = $default;
        Some($crate::structure::text(&default))
    }};
}
pub(crate) use record;

/// One of several parts, written as a map with its name and nothing else. A name never gets
/// another meaning.
macro_rules! choice {
    (
        $(#[doc = $about:literal])*
        $name:ident {$(
            $(#[doc = $variant_about:literal])*
            $text:literal = $variant:ident($kind:ty),
        )*}
    ) => {
        $(#[doc = $about])*
        #[derive(Clone, Debug, PartialEq)]
        pub enum $name {$(
            $(#[doc = $variant_about])*
            $variant($kind),
        )*}

        impl $crate::Part for $name {
            fn write(&self, w: &mut $crate::Writer) {
                w.map(1);
                match self {$(
                    Self::$variant(part) => {
                        w.name($text);
                        <$kind as $crate::Part>::write(part, w);
                    }
                )*}
            }
            fn read(node: $crate::Node, notes: &mut $crate::Notes) -> Result<Self, $crate::Error> {
                let Ok([(name, node)]) = <[_; 1]>::try_from($crate::part::values(node)?) else {
                    return Err($crate::Error::new("it has to be one thing"));
                };
                let read = match &*name {
                    $($text => <$kind as $crate::Part>::read(node, notes).map(Self::$variant),)*
                    _ => Err($crate::Error::new("nobody knows it")),
                };
                read.map_err(|error| error.inside(name))
            }
            fn is_same(&self, other: &Self) -> bool {
                match (self, other) {
                    $((Self::$variant(a), Self::$variant(b)) => {
                        <$kind as $crate::Part>::is_same(a, b)
                    })*
                    #[allow(unreachable_patterns)]
                    _ => false,
                }
            }
            fn kind() -> String {
                stringify!($name).into()
            }
            fn describe(structure: &mut $crate::Structure) {
                let fields = vec![$($crate::Field {
                    name: $text,
                    kind: <$kind as $crate::Part>::kind(),
                    default: None,
                    about: &[$($variant_about),*],
                }),*];
                let form = $crate::Form::Choice;
                if structure.add(stringify!($name), &[$($about),*], form, fields, &[]) {
                    $(<$kind as $crate::Part>::describe(structure);)*
                }
            }
        }
    };
}
pub(crate) use choice;

/// One of several words. A word never gets another meaning.
macro_rules! word {
    (
        $(#[doc = $about:literal])*
        $name:ident {$(
            $(#[doc = $variant_about:literal])*
            $text:literal = $variant:ident,
        )*}
    ) => {
        $(#[doc = $about])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum $name {$(
            $(#[doc = $variant_about])*
            $variant,
        )*}

        impl $crate::Part for $name {
            fn write(&self, w: &mut $crate::Writer) {
                w.text(match self {$(Self::$variant => $text,)*});
            }
            fn read(node: $crate::Node, _: &mut $crate::Notes) -> Result<Self, $crate::Error> {
                match node {
                    $($crate::Node::Text(text) if text == $text => Ok(Self::$variant),)*
                    _ => Err($crate::Error::new("nobody knows it")),
                }
            }
            fn is_same(&self, other: &Self) -> bool {
                self == other
            }
            fn kind() -> String {
                stringify!($name).into()
            }
            fn describe(structure: &mut $crate::Structure) {
                let fields = vec![$($crate::Field {
                    name: $text,
                    kind: String::new(),
                    default: None,
                    about: &[$($variant_about),*],
                }),*];
                let form = $crate::Form::Word;
                structure.add(stringify!($name), &[$($about),*], form, fields, &[]);
            }
        }
    };
}
pub(crate) use word;

#[cfg(test)]
mod tests;
