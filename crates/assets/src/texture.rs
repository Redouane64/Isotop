// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Asset, Mistake};

/// A picture as RGBA, 8 bits per channel. Rows run top to bottom.
#[derive(Clone, Debug, PartialEq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    /// The picture, and after it ever smaller ones for surfaces far away. Each
    /// is half as wide and high as the one before, and the last is 1 x 1.
    pub rgba: Vec<u8>,
    /// The size that the picture had, if it was too large and lost detail.
    pub reduced_from: Option<(u32, u32)>,
}

impl Texture {
    /// Largest width and height, which no setting can raise.
    pub const MAX_SIZE: u32 = 2048;
    /// Importers reduce a larger picture, up to this width and height. Even
    /// larger ones would need too much memory only to be read.
    pub const MAX_SOURCE_SIZE: u32 = 4096;

    /// Importers call this before they make room for the picture.
    pub fn check_source_size(width: u32, height: u32) -> Result<(), Mistake> {
        let max = Self::MAX_SOURCE_SIZE;
        let allowed = 1..=max;
        match allowed.contains(&width) && allowed.contains(&height) {
            true => Ok(()),
            false => Err(Mistake::with_fix(
                format!("is {width} x {height} pixels, but must be from 1 x 1 to {max} x {max}"),
                format!(
                    "save it with at most {} pixels on each side",
                    Self::MAX_SIZE
                ),
            )),
        }
    }

    /// Makes the smaller pictures. Halves one above `MAX_SIZE` until it fits.
    pub fn new(width: u32, height: u32, mut rgba: Vec<u8>) -> Result<Self, Mistake> {
        Self::check_source_size(width, height)?;
        if rgba.len() != bytes(width, height) {
            return Err("has more or fewer pixels than its size says".into());
        }
        let source = (width, height);
        let (mut width, mut height) = source;
        while width.max(height) > Self::MAX_SIZE {
            rgba = halve(width, height, &rgba);
            (width, height) = smaller(width, height);
        }
        rgba.reserve_exact(all_bytes(width, height) - rgba.len());
        let mut start = 0;
        let mut size = (width, height);
        while size != (1, 1) {
            let next = halve(size.0, size.1, &rgba[start..]);
            start = rgba.len();
            rgba.extend(next);
            size = smaller(size.0, size.1);
        }
        Ok(Self {
            width,
            height,
            rgba,
            reduced_from: (source != (width, height)).then_some(source),
        })
    }
}

/// Of one picture.
fn bytes(width: u32, height: u32) -> usize {
    width as usize * height as usize * 4
}

fn smaller(width: u32, height: u32) -> (u32, u32) {
    ((width / 2).max(1), (height / 2).max(1))
}

/// Of a picture and all the smaller ones.
fn all_bytes(mut width: u32, mut height: u32) -> usize {
    let mut sum = bytes(width, height);
    while (width, height) != (1, 1) {
        (width, height) = smaller(width, height);
        sum += bytes(width, height);
    }
    sum
}

/// The average of the pixels that each new one covers. Whole numbers give the
/// same picture on every computer. `rgba` may go on after the picture.
fn halve(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let (columns, rows) = (covered(width), covered(height));
    let mut half = Vec::with_capacity(columns.len() * rows.len() * 4);
    for row in &rows {
        for column in &columns {
            let (mut area, mut alpha) = (0, 0);
            let (mut plain, mut visible) = ([0; 3], [0; 3]);
            for &(y, high) in row.iter().filter(|(_, share)| *share > 0) {
                for &(x, wide) in column.iter().filter(|(_, share)| *share > 0) {
                    let at = (y * width as usize + x) * 4;
                    let share = high * wide;
                    let weight = share * u64::from(rgba[at + 3]);
                    area += share;
                    alpha += weight;
                    for i in 0..3 {
                        let color = u64::from(rgba[at + i]);
                        plain[i] += color * share;
                        visible[i] += color * weight;
                    }
                }
            }
            let average = |sum: u64, count: u64| ((sum + count / 2) / count) as u8;
            // The color of what can't be seen would leave a rim around the rest.
            half.extend(match alpha {
                0 => plain.map(|sum| average(sum, area)),
                _ => visible.map(|sum| average(sum, alpha)),
            });
            half.push(average(alpha, area));
        }
    }
    half
}

/// For each pixel of a side that is halved: up to three old pixels under it, and
/// how much of each. Of an odd number, the new pixels cover a bit more than two.
fn covered(size: u32) -> Vec<[(usize, u64); 3]> {
    let (size, half) = (size as usize, size as usize / 2);
    let shares = |i| match size % 2 {
        0 => [1, 1, 0],
        _ => [half - i, half, i + 1],
    };
    match half {
        0 => vec![[(0, 1), (0, 0), (0, 0)]],
        _ => (0..half)
            .map(|i| {
                let [a, b, c] = shares(i).map(|share| share as u64);
                [(2 * i, a), (2 * i + 1, b), (2 * i + 2, c)]
            })
            .collect(),
    }
}

impl Asset for Texture {
    const KIND: &'static str = "texture";
    const FORMAT: u32 = 2;
    const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;

    /// Its size, the one it was reduced from or zeros, and the pictures.
    fn encode(&self) -> Vec<u8> {
        let (source_width, source_height) = self.reduced_from.unwrap_or_default();
        let sizes = [self.width, self.height, source_width, source_height];
        [sizes.map(u32::to_le_bytes).as_flattened(), &self.rgba].concat()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        let Some((sizes, rgba)) = bytes.split_first_chunk::<16>() else {
            return Err("has no size".into());
        };
        let size = |i: usize| u32::from_le_bytes(sizes.as_chunks().0[i]);
        let [width, height, source_width, source_height] = [0, 1, 2, 3].map(size);
        let allowed = 1..=Self::MAX_SIZE;
        if !allowed.contains(&width) || !allowed.contains(&height) {
            return Err(format!("has an impossible size: {width} x {height}"));
        }
        if rgba.len() != all_bytes(width, height) {
            return Err("has more or fewer pixels than its size says".into());
        }
        let source = (source_width, source_height);
        Ok(Self {
            width,
            height,
            rgba: rgba.into(),
            reduced_from: (source != (0, 0)).then_some(source),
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
        Self::new(size, size, rgba.collect()).expect("its size is right")
    }

    /// Drops the largest pictures until the next one fits.
    fn limit(&mut self, texture_size: u32) -> bool {
        let source = (self.width, self.height);
        let mut dropped = 0;
        while self.width.max(self.height) > texture_size.max(1) {
            dropped += bytes(self.width, self.height);
            (self.width, self.height) = smaller(self.width, self.height);
        }
        if dropped == 0 {
            return false;
        }
        self.rgba = self.rgba.split_off(dropped);
        self.reduced_from.get_or_insert(source);
        true
    }

    fn warning(&self) -> Option<Mistake> {
        let (width, height) = self.reduced_from?;
        let (new_width, new_height) = (self.width, self.height);
        Some(Mistake::with_fix(
            format!(
                "is {width} x {height} pixels, which is too large, so {new_width} x {new_height} \
                 are used"
            ),
            format!(
                "save it smaller, or raise texture_size in the project's settings, up to {}",
                Self::MAX_SIZE
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32, pixels: &[u8]) -> Texture {
        let rgba = pixels.iter().flat_map(|&g| [g, g, g, 255]).collect();
        Texture::new(width, height, rgba).unwrap()
    }

    fn grays(texture: &Texture) -> Vec<u8> {
        let pixels = texture.rgba.as_chunks::<4>().0;
        assert!(pixels.iter().all(|p| p[0] == p[1] && p[3] == 255));
        pixels.iter().map(|p| p[0]).collect()
    }

    #[test]
    fn smaller_pictures_are_averages() {
        let even = gray(4, 2, &[0, 10, 100, 100, 20, 30, 100, 104]);
        assert_eq!(grays(&even)[8..], [15, 101, 58]);
        // Each of the two covers two and a half of the five.
        let odd = gray(5, 1, &[10, 20, 60, 100, 200]);
        assert_eq!(grays(&odd)[5..], [24, 132, 78]);
        assert_eq!(gray(1, 1, &[7]).rgba.len(), 4);
        assert_eq!(gray(3, 7, &[9; 21]).rgba.len(), (21 + 3 + 1) * 4);
    }

    #[test]
    fn invisible_colors_do_not_bleed_into_smaller_pictures() {
        let rgba = vec![200, 100, 0, 255, 0, 0, 255, 0];
        let texture = Texture::new(2, 1, rgba).unwrap();
        assert_eq!(texture.rgba[8..], [200, 100, 0, 128]);
        let hidden = Texture::new(2, 1, vec![10, 0, 0, 0, 20, 0, 0, 0]).unwrap();
        assert_eq!(hidden.rgba[8..], [15, 0, 0, 0]);
    }

    #[test]
    fn too_large_pictures_are_halved_until_they_fit() {
        let mut texture = gray(4096, 3, &[50; 4096 * 3]);
        assert_eq!((texture.width, texture.height), (2048, 1));
        assert_eq!(texture.reduced_from, Some((4096, 3)));
        assert!(!texture.limit(2048));
        assert!(texture.limit(1000));
        assert_eq!((texture.width, texture.height), (512, 1));
        assert!(grays(&texture).iter().all(|g| *g == 50));
        assert_eq!(texture.rgba.len(), all_bytes(512, 1));
        assert_eq!(Texture::decode(&texture.encode()).as_ref(), Ok(&texture));
        let warning = texture.warning().unwrap().message;
        assert!(warning.contains("4096 x 3") && warning.contains("512 x 1"));

        let mut small = gray(2, 2, &[1, 2, 3, 4]);
        assert_eq!((small.limit(2), small.warning()), (false, None));
        for (width, height) in [(4097, 1), (1, 4097), (0, 1), (u32::MAX, u32::MAX)] {
            assert!(Texture::new(width, height, Vec::new()).is_err());
        }
    }
}
