// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Asset, Importer, Importers, Mistake};
use harfrust::font::glyph::outline::OutlineSource;
use harfrust::font::{Blob, Format};
use modules::{Module, Provides, RegisterError, Registry};
use std::sync::{Arc, LazyLock};

/// The files of the engine's own fonts, in the order in which they are searched
/// for a character. `fonts/README.md` says where they are from.
pub const OWN_FONTS: [&[u8]; 2] = [
    include_bytes!("../fonts/NotoSans.ttf"),
    include_bytes!("../fonts/NotoSansArabic.ttf"),
];

/// The same letters, but bold.
const OWN_BOLD_FONTS: [&[u8]; 2] = [
    include_bytes!("../fonts/NotoSansBold.ttf"),
    include_bytes!("../fonts/NotoSansArabicBold.ttf"),
];

type Own = LazyLock<[Arc<Font>; 2]>;

static BUILT_IN: Own = LazyLock::new(|| OWN_FONTS.map(built_in));
static BUILT_IN_BOLD: Own = LazyLock::new(|| OWN_BOLD_FONTS.map(built_in));

fn built_in(file: &'static [u8]) -> Arc<Font> {
    Arc::new(Font::new(file.into()).expect("a built-in font is valid"))
}

/// One of the fonts of a [`Ui`](crate::Ui), which [`Ui::face`](crate::Ui::face) finds by its
/// name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Face(pub(crate) u8);

impl Face {
    /// What everything is written with that asks for nothing else.
    pub const NORMAL: Self = Self(0);
    pub const BOLD: Self = Self(1);
    /// More fonts than that are left out. Each can take megabytes.
    pub const MAX: usize = 16;
    /// The names of the two that are always there.
    pub const NORMAL_NAME: &str = "interface";
    pub const BOLD_NAME: &str = "bold";
}

/// Letters to write with, from a TrueType file.
#[derive(Clone)]
pub struct Font {
    file: Blob,
    pub(crate) font: harfrust::Font,
    /// Above and below the baseline, as shares of the size. Both positive.
    pub(crate) ascent: f32,
    pub(crate) descent: f32,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let bytes = self.file.len();
        f.debug_struct("Font").field("bytes", &bytes).finish()
    }
}

impl Font {
    /// A project's file with this name replaces the engine's font.
    pub const NAME: &str = "fonts/interface.ttf";

    /// The bytes can come from a stranger. Our tests with hostile files cover
    /// only TrueType outlines, so other kinds are refused.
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

    /// Whether it has a picture of this character.
    pub fn has(&self, letter: char) -> bool {
        self.font.charmap().map_unicode(letter).is_some()
    }

    /// The engine's own font for Latin, Greek and Cyrillic letters.
    pub fn built_in() -> Arc<Self> {
        BUILT_IN[0].clone()
    }

    /// Every font of the engine, which together have all letters it can write.
    pub(crate) fn all_built_in() -> &'static [Arc<Self>] {
        &*BUILT_IN
    }

    /// The same for bold letters.
    pub(crate) fn all_built_in_bold() -> &'static [Arc<Self>] {
        &*BUILT_IN_BOLD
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
