// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::Asset;

/// A picture as RGBA, 8 bits per channel. Rows run top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// Largest width and height, which no setting can raise.
    pub const MAX_SIZE: u32 = 2048;

    /// Importers call this before they make room for the picture.
    pub fn check_size(width: u32, height: u32) -> Result<(), String> {
        let allowed = 1..=Self::MAX_SIZE;
        match allowed.contains(&width) && allowed.contains(&height) {
            true => Ok(()),
            false => Err(format!(
                "is {width} x {height} pixels, but must be from 1 x 1 to {max} x {max}",
                max = Self::MAX_SIZE
            )),
        }
    }
}

impl Asset for Texture {
    const KIND: &'static str = "texture";
    const FORMAT: u32 = 1;
    const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

    fn encode(&self) -> Vec<u8> {
        let size = [self.width.to_le_bytes(), self.height.to_le_bytes()].concat();
        [&size, self.rgba.as_slice()].concat()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let Some((&[w0, w1, w2, w3, h0, h1, h2, h3], rgba)) = bytes.split_first_chunk() else {
            return Err("has no size".into());
        };
        let width = u32::from_le_bytes([w0, w1, w2, w3]);
        let height = u32::from_le_bytes([h0, h1, h2, h3]);
        Self::check_size(width, height)?;
        if rgba.len() != width as usize * height as usize * 4 {
            return Err("has more or fewer pixels than its size says".into());
        }
        Ok(Self {
            width,
            height,
            rgba: rgba.into(),
        })
    }

    /// Magenta and black squares.
    fn placeholder() -> Self {
        let size = 64;
        let square = |i: u32| (i % size / 16 + i / size / 16) % 2;
        let rgba = (0..size * size).flat_map(|i| match square(i) {
            0 => [255, 0, 255, 255],
            _ => [0, 0, 0, 255],
        });
        Self {
            width: size,
            height: size,
            rgba: rgba.collect(),
        }
    }
}
