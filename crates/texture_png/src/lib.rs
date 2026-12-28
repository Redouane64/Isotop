// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes textures from PNG files.

use std::io::Cursor;

use assets::{Asset, Importer, Importers, Texture};
use modules::{Module, Provides, RegisterError, Registry};
use png::{BitDepth, ColorType, Decoder, Limits, Transformations};

pub struct PngModule;

impl Module for PngModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "texture_png",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importer = Importer::new("png", 1, &["png"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

/// Reads every kind of PNG. Of an animated one, only the first picture.
pub fn import(file: &[u8]) -> Result<Texture, String> {
    let bad = |error: png::DecodingError| format!("is not a valid PNG: {error}");
    let limits = Limits {
        bytes: Texture::MAX_FILE_BYTES,
    };
    let mut decoder = Decoder::new_with_limits(Cursor::new(file), limits);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let info = decoder.read_header_info().map_err(bad)?;
    let (width, height) = (info.width, info.height);
    Texture::check_size(width, height)?;

    let mut reader = decoder.read_info().map_err(bad)?;
    // The decoder (0.18.1) panics on a palette of any other length.
    let palette = reader.info().palette.as_ref().map_or(0, |p| p.len());
    if !palette.is_multiple_of(3) || palette > 3 * 256 {
        return Err("has a damaged palette".into());
    }
    let size = reader.output_buffer_size().ok_or("is too large")?;
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).map_err(bad)?;
    if (frame.width, frame.height) != (width, height) || frame.bit_depth != BitDepth::Eight {
        return Err("has a picture of another size than it says".into());
    }
    pixels.truncate(frame.buffer_size());
    let rgba = match frame.color_type {
        ColorType::Rgba => pixels,
        ColorType::Rgb => widen(&pixels, |&[r, g, b]| [r, g, b, 255]),
        ColorType::GrayscaleAlpha => widen(&pixels, |&[g, a]| [g, g, g, a]),
        ColorType::Grayscale => widen(&pixels, |&[g]| [g, g, g, 255]),
        ColorType::Indexed => return Err("has colors that were not expanded".into()),
    };
    Ok(Texture {
        width,
        height,
        rgba,
    })
}

fn widen<const N: usize>(pixels: &[u8], to_rgba: fn(&[u8; N]) -> [u8; 4]) -> Vec<u8> {
    let (pixels, _) = pixels.as_chunks();
    pixels.iter().flat_map(to_rgba).collect()
}
