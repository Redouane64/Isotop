// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a list of saved games shows, without the game itself.

use std::borrow::Cow;
use std::collections::BTreeMap;

use crate::part::record;
use crate::{Error, Node, Notes, Part, Value, Writer};

record! {
    /// What can be read without the rest of the file.
    Info {
        /// The name of the project.
        project: String,
        /// The version of the project.
        project_version: String,
        /// The version of Isotope that saved it. Only for people: the format decides who can
        /// read it.
        engine: String,
        /// The path of the map in the project, or the name of a built-in one.
        map: String,
        /// When it was saved, in milliseconds since the beginning of 1970.
        saved: u64,
        /// How long it was played, in milliseconds.
        played: u64 = 0,
        /// What the player saw.
        picture: Option<Picture> = None,
        /// What scripts `keep`. None of them is an entity.
        kept: BTreeMap<String, Value> = BTreeMap::new(),
    }
}

record! {
    /// A small picture.
    Picture {
        /// In pixels.
        width: u32,
        /// In pixels.
        height: u32,
        /// Red, green and blue of each pixel in sRGB, row by row from the top left.
        pixels: Pixels,
    }
}

/// Bytes as they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Pixels(pub Vec<u8>);

impl Part for Pixels {
    fn write(&self, w: &mut Writer) {
        w.bytes(&self.0);
    }
    fn read(node: Node, _: &mut Notes) -> Result<Self, Error> {
        match node {
            Node::Bytes(bytes) => Ok(Self(Cow::into_owned(bytes))),
            _ => Err(Error::new("it is of another kind")),
        }
    }
    fn is_same(&self, other: &Self) -> bool {
        self == other
    }
    fn kind() -> String {
        "bytes".into()
    }
}
