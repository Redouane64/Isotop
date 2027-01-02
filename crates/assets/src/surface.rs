// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;

use crate::Asset;

/// What is special about everything made of one thing, such as `metal`. A material says
/// with [`Material::surface`](crate::Material::surface) which one it has.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Surface {
    /// For the name of a sound, that of another one which plays there instead. Both are as
    /// [`Surface::is_sound`] allows them, and there are at most [`Surface::MAX_SOUNDS`].
    pub sounds: BTreeMap<String, String>,
}

impl Surface {
    pub const MAX_SOUNDS: usize = 64;
    /// Bytes in the name of a sound.
    const MAX_NAME: usize = 32;

    /// Whether a sound can have this name, the file in `sounds` without its ending.
    pub fn is_sound(name: &str) -> bool {
        let allowed = |b: u8| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_');
        (1..=Self::MAX_NAME).contains(&name.len())
            && name.bytes().all(allowed)
            && !name.starts_with(['-', '_'])
    }
}

impl Asset for Surface {
    const KIND: &'static str = "surface";
    const FORMAT: u32 = 1;
    const MAX_FILE_BYTES: usize = 64 * 1024;

    /// The names of the sounds in turn, in alphabetical order of the first ones, each after
    /// its length.
    fn encode(&self) -> Vec<u8> {
        let names = self.sounds.iter().flat_map(|(usual, here)| [usual, here]);
        let bytes = |name: &String| [&[name.len() as u8], name.as_bytes()].concat();
        names.flat_map(bytes).collect()
    }

    fn decode(mut bytes: &[u8]) -> Result<Self, String> {
        let mut sounds = BTreeMap::new();
        while !bytes.is_empty() {
            let (Some(usual), Some(here)) = (name(&mut bytes), name(&mut bytes)) else {
                return Err("has a name that is not allowed".into());
            };
            let last = sounds.last_key_value();
            let is_next = last.is_none_or(|(last, _)| *last < usual);
            if !is_next || sounds.len() == Self::MAX_SOUNDS {
                return Err("has too many names, or not in their order".into());
            }
            sounds.insert(usual, here);
        }
        Ok(Self { sounds })
    }

    /// Nothing is special.
    fn placeholder() -> Self {
        Self::default()
    }
}

/// The next one, which is taken off the bytes.
fn name(bytes: &mut &[u8]) -> Option<String> {
    let (length, rest) = bytes.split_first()?;
    let (name, rest) = rest.split_at_checked((*length).into())?;
    *bytes = rest;
    let name = std::str::from_utf8(name).ok()?;
    Surface::is_sound(name).then(|| name.into())
}
