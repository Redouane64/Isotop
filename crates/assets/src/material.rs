// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::ops::RangeInclusive;

use crate::Asset;

/// How a surface looks, and what it is made of.
#[derive(Clone, Debug, PartialEq)]
pub struct Material {
    /// The name of its picture, as [`Material::is_name`] allows it. Only the
    /// placeholder has none.
    pub texture: String,
    /// How many times larger the picture is than the map says.
    pub scale: f32,
    pub transparency: Transparency,
    /// How far the picture moves to its own right and down each second, counted
    /// in pictures.
    pub scroll: [f32; 2],
    /// Light of its own, from 0 to 1, which shows the picture as it is.
    pub glow: f32,
    /// How strongly it lights up what is around it. 1 is as bright as a picture
    /// that is shown as it is.
    pub light: f32,
    /// What it is made of, such as `metal`, for sounds and effects.
    pub surface: Option<String>,
}

/// What the alpha channel of the picture does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Transparency {
    /// Nothing.
    #[default]
    None,
    /// Each point is either there or not, as in a fence.
    CutOut,
    /// What is behind shines through, as in glass.
    Blended,
}

impl Material {
    pub const SCALE: RangeInclusive<f32> = 0.125..=16.0;
    pub const SCROLL: RangeInclusive<f32> = -16.0..=16.0;
    pub const GLOW: RangeInclusive<f32> = 0.0..=1.0;
    pub const LIGHT: RangeInclusive<f32> = 0.0..=1000.0;

    /// Shows a picture without anything special.
    pub fn plain(texture: &str) -> Self {
        Self {
            texture: texture.into(),
            scale: 1.0,
            transparency: Transparency::None,
            scroll: [0.0; 2],
            glow: 0.0,
            light: 0.0,
            surface: None,
        }
    }

    /// Whether a map can call a material or a texture so, or a material what it
    /// is made of.
    pub fn is_name(text: &str) -> bool {
        let allowed = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        (1..=64).contains(&text.len()) && text.chars().all(allowed)
    }

    /// Whether anything behind it can be seen.
    pub fn is_see_through(&self) -> bool {
        self.transparency != Transparency::None
    }
}

impl Asset for Material {
    const KIND: &'static str = "material";
    const FORMAT: u32 = 2;
    const MAX_FILE_BYTES: usize = 64 * 1024;

    /// The numbers, the transparency, the length of the texture's name, that
    /// name, and what it is made of.
    fn encode(&self) -> Vec<u8> {
        let [right, down] = self.scroll;
        let numbers = [self.scale, right, down, self.glow, self.light];
        let mut bytes: Vec<u8> = numbers.iter().flat_map(|n| n.to_le_bytes()).collect();
        bytes.extend([self.transparency as u8, self.texture.len() as u8]);
        bytes.extend(self.texture.bytes());
        bytes.extend(self.surface.iter().flat_map(|surface| surface.bytes()));
        bytes
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let (numbers, rest) = bytes.split_first_chunk::<20>().ok_or("ends too early")?;
        let number = |i: usize| f32::from_le_bytes(numbers.as_chunks().0[i]);
        let [scale, right, down, glow, light] = [0, 1, 2, 3, 4].map(number);
        let in_range = Self::SCALE.contains(&scale)
            && Self::SCROLL.contains(&right)
            && Self::SCROLL.contains(&down)
            && Self::GLOW.contains(&glow)
            && Self::LIGHT.contains(&light);
        if !in_range {
            return Err("has a number that is not allowed".into());
        }
        let (&[transparency, length], rest) = rest.split_first_chunk().ok_or("ends too early")?;
        let transparency = match transparency {
            0 => Transparency::None,
            1 => Transparency::CutOut,
            2 => Transparency::Blended,
            _ => return Err("has an unknown transparency".into()),
        };
        let names = rest.split_at_checked(length.into());
        let (texture, surface) = names.ok_or("ends too early")?;
        let name = |bytes: &[u8]| match std::str::from_utf8(bytes) {
            Ok(text) if Self::is_name(text) => Ok(text.to_string()),
            _ => Err("has a name that is not allowed"),
        };
        Ok(Self {
            texture: name(texture)?,
            scale,
            transparency,
            scroll: [right, down],
            glow,
            light,
            surface: (!surface.is_empty()).then(|| name(surface)).transpose()?,
        })
    }

    /// Shows the placeholder of textures.
    fn placeholder() -> Self {
        Self::plain("")
    }
}
