// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! An icon in several sizes, in the forms that Windows and macOS want.

use assets::{Mistake, Texture};
use png::{BitDepth, ColorType, Encoder};

const SMALLEST: u32 = 16;

/// Square, as RGBA from top to bottom.
pub struct Icon<'a> {
    pub size: u32,
    pub rgba: &'a [u8],
}

/// From the largest to the smallest, each half as wide as the one before.
pub fn sizes(picture: &Texture) -> Result<Vec<Icon<'_>>, Mistake> {
    let (width, height) = (picture.width, picture.height);
    if width != height || !width.is_power_of_two() || !(32..=1024).contains(&width) {
        return Err(Mistake::with_fix(
            format!("has an icon of {width} x {height} pixels"),
            "make it square, with 32, 64, 128, 256, 512 or 1024 pixels on each side",
        ));
    }
    // A texture has its own smaller pictures already.
    let mut rest = &picture.rgba[..];
    let mut size = width;
    let mut icons = Vec::new();
    while size >= SMALLEST {
        let bytes = size as usize * size as usize * 4;
        let (rgba, smaller) = rest
            .split_at_checked(bytes)
            .ok_or("has an icon with too few pixels")?;
        icons.push(Icon { size, rgba });
        rest = smaller;
        size /= 2;
    }
    Ok(icons)
}

impl Icon<'_> {
    pub fn png(&self) -> Result<Vec<u8>, Mistake> {
        let mut bytes = Vec::new();
        let mut encoder = Encoder::new(&mut bytes, self.size, self.size);
        encoder.set_color(ColorType::Rgba);
        encoder.set_depth(BitDepth::Eight);
        let write = |encoder: Encoder<_>| {
            let mut writer = encoder.write_header()?;
            writer.write_image_data(self.rgba)?;
            writer.finish()
        };
        write(encoder).map_err(|error| format!("has an icon that can't be written: {error}"))?;
        Ok(bytes)
    }

    /// For Windows, where some programs read only large icons as PNG.
    pub fn bitmap(&self) -> Vec<u8> {
        let size = self.size as usize;
        let mask_row = size.div_ceil(32) * 4;
        // The size of the header, the width, and the height with the mask.
        let sizes = [40, self.size, self.size * 2, 1 | 32 << 16];
        let mut bytes = sizes.map(u32::to_le_bytes).concat();
        bytes.resize(40, 0);
        let rows = || self.rgba.chunks_exact(size * 4).rev();
        for [r, g, b, a] in rows().flat_map(|row| row.as_chunks().0) {
            bytes.extend([b, g, r, a]);
        }
        for row in rows() {
            let mut mask = vec![0; mask_row];
            for (x, pixel) in row.as_chunks::<4>().0.iter().enumerate() {
                mask[x / 8] |= u8::from(pixel[3] == 0) << (7 - x % 8);
            }
            bytes.extend(mask);
        }
        bytes
    }
}
