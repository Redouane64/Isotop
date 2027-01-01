// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Makes textures from JPEG files, which models from other programs often contain.

use assets::{Importer, Importers, Mistake, Texture};
use modules::{Module, Provides, RegisterError, Registry};
use zune_jpeg::JpegDecoder;
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

/// Progressive files store a picture in steps. Programs use about 10, and each
/// costs time for the whole picture, even if it is only a few bytes in the file.
const MAX_SCANS: usize = 32;

const AGAIN: &str = "save the picture again, as PNG or as an ordinary JPEG";

pub struct JpegModule;

impl Module for JpegModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "texture_jpeg",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importer = Importer::new("jpeg", 1, &["jpg", "jpeg"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

/// Reads baseline and progressive files, in color, in gray or for print (CMYK).
/// Ignores color profiles, and that a camera was turned. A large picture becomes
/// smaller.
pub fn import(file: &[u8]) -> Result<Texture, Mistake> {
    // Strict, or a file that is cut short would become a picture that is partly
    // gray. The sizes are those that the format allows, for a better message below.
    let options = DecoderOptions::default()
        .set_strict_mode(true)
        .set_max_width(u16::MAX.into())
        .set_max_height(u16::MAX.into())
        .jpeg_set_max_scans(MAX_SCANS)
        .jpeg_set_max_metadata_size(0)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(file), options);
    decoder.decode_headers().map_err(bad)?;
    let info = decoder.info().ok_or("has no size")?;
    let (width, height) = (info.width.into(), info.height.into());
    // Also refuses a height that only comes after the pixels, which is 0 here.
    Texture::check_source_size(width, height)?;

    let pixels = decoder.decode().map_err(bad)?;
    if decoder.output_colorspace() != Some(ColorSpace::RGBA) {
        return Err("has colors of an unknown kind".into());
    }
    // Checks that there are as many pixels as the size says.
    Texture::new(width, height, pixels)
}

fn bad(error: DecodeErrors) -> Mistake {
    let reason = match error {
        DecodeErrors::Unsupported(_) => {
            let message = "is a rare kind of JPEG, which this program can't read";
            return Mistake::with_fix(message, AGAIN);
        }
        DecodeErrors::Format(reason) => reason,
        DecodeErrors::FormatStatic(reason) => reason.into(),
        DecodeErrors::ExhaustedData | DecodeErrors::IoErrors(_) => "it is cut short".into(),
        other => other.to_string(),
    };
    Mistake::with_fix(format!("is not a valid JPEG: {reason}"), AGAIN)
}
