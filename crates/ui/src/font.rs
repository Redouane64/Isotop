// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Asset, Importer, Importers, Mistake};
use harfrust::font::glyph::outline::OutlineSource;
use harfrust::font::{Blob, Format};
use modules::{Module, Provides, RegisterError, Registry};
use std::sync::{Arc, LazyLock};

/// The engine's own fonts, in the order in which they are searched for a
/// character. `fonts/README.md` says where they are from.
static BUILT_IN: LazyLock<[Arc<Font>; 2]> = LazyLock::new(|| {
    let files: [&'static [u8]; 2] = [
        include_bytes!("../fonts/NotoSans.ttf"),
        include_bytes!("../fonts/NotoSansArabic.ttf"),
    ];
    files.map(|file| Arc::new(Font::new(file.into()).expect("a built-in font is valid")))
});

/// Letters to write with, from a TrueType file.
#[derive(Clone)]
pub struct Font {
    file: Blob,
    pub(crate) font: harfrust::Font,
    /// Above and below the baseline, as shares of the size. Both positive.
    pub(crate) ascent: f32,
    pub(crate) descent: f32,
}

impl Font {
    /// A project's file with this name replaces the engine's font.
    pub const NAME: &str = "fonts/interface.ttf";

    /// The bytes can come from a stranger. The reader of fonts checks every
    /// offset and bounds the work for each letter, but only for the outlines of
    /// TrueType. So other kinds are refused.
    fn new(file: Blob) -> Result<Self, String> {
        if file.len() > Self::MAX_FILE_BYTES {
            return Err("is larger than 8 MiB".into());
        }
        if Format::new(&file) != Some(Format::Sfnt(1)) {
            return Err("is not a TrueType font".into());
        }
        let font = harfrust::Font::new(file.clone(), 0).ok_or("is not a TrueType font")?;
        if font.outline_glyphs().source() != Some(OutlineSource::Glyf) {
            return Err("has no TrueType outlines".into());
        }
        if !font.charmap().has_unicode() {
            return Err("does not say which letters it has".into());
        }
        if !(16..=16384).contains(&font.units_per_em()) {
            return Err("has a size that is not allowed".into());
        }
        let line = font.metrics().h_line().ok_or("has no height of a line")?;
        let em = f32::from(font.units_per_em());
        // Lines of a damaged font must not end up far apart or on one another.
        let share = |units: f32, least| (units / em).clamp(least, 2.0);
        Ok(Self {
            file,
            ascent: share(line.ascender.to_f32(), 0.5),
            descent: share(-line.descender.to_f32(), 0.0),
            font,
        })
    }

    /// The engine's own font for Latin, Greek and Cyrillic letters.
    pub fn built_in() -> Arc<Self> {
        BUILT_IN[0].clone()
    }

    /// Every font of the engine, which together have all letters it can write.
    pub(crate) fn all_built_in() -> &'static [Arc<Self>] {
        &*BUILT_IN
    }
}

impl Asset for Font {
    const KIND: &'static str = "font";
    const FORMAT: u32 = 1;
    const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;

    fn encode(&self) -> Vec<u8> {
        self.file.to_vec()
    }

    fn decode(bytes: &[u8]) -> Result<Self, String> {
        Self::new(bytes.to_vec().into())
    }

    /// The engine's own font, because text has to stay readable.
    fn placeholder() -> Self {
        (*Self::built_in()).clone()
    }
}

/// Lets a project bring a font of its own.
pub struct FontModule;

impl Module for FontModule {
    fn info(&self) -> modules::Info {
        modules::Info {
            name: "ui",
            version: env!("CARGO_PKG_VERSION"),
            provides: &[Provides::Choice("importer")],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let importer = Importer::new("ttf", 1, &["ttf"], import);
        Ok(registry.slot::<Importers>().add(importer)?)
    }
}

/// Reads a TrueType font.
pub fn import(file: &[u8]) -> Result<Font, Mistake> {
    Ok(Font::decode(file)?)
}
