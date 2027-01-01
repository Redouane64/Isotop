// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Which files of a project are its fonts.

use crate::{Error, Project, ShortName};
use assets::{Entry, EntryKind, Name, Source};

/// Fonts in a game, with the two that replace the engine's own. Each can take megabytes.
pub const MAX_FONTS: usize = 16;
/// Endings of files that people could take for fonts of the game. Others, such as the license
/// of a font, can lie beside them.
const LIKE_FONTS: [&str; 5] = [".ttf", ".otf", ".ttc", ".woff", ".woff2"];
/// Entries in the folder that are looked at.
const MAX_FILES: usize = 1000;
const FOLDER: &str = "fonts";
/// They have their places, whatever else there is.
const ALWAYS: [&str; 2] = ["interface", "bold"];

/// A font of a project. Menus and scripts name it.
#[derive(Clone, Debug, PartialEq)]
pub struct FontFile {
    pub name: ShortName,
    /// Such as `fonts/title.ttf`.
    pub file: Name,
}

impl FontFile {
    /// The file `interface.ttf` is that of all texts that ask for nothing else, and
    /// `bold.ttf` has its bold letters. `None` if no font can have this path.
    pub fn new(path: &str) -> Option<Self> {
        let name = path.strip_prefix(FOLDER)?.strip_prefix('/')?;
        Some(Self {
            name: ShortName::new(name.strip_suffix(".ttf")?)?,
            file: Name::new(path).ok()?,
        })
    }

    /// Those that a game uses, sorted. `list` returns what is in a folder, of which there can
    /// be so many, as [`Source::list`] does.
    pub fn all(
        list: impl FnOnce(&Name, usize) -> Result<Vec<Entry>, assets::Error>,
    ) -> Result<Vec<Self>, Error> {
        Ok(sort(list)?.0)
    }
}

/// The fonts that a game uses, and the paths of other files that look like fonts.
fn sort(
    list: impl FnOnce(&Name, usize) -> Result<Vec<Entry>, assets::Error>,
) -> Result<(Vec<FontFile>, Vec<String>), Error> {
    let folder = Name::new(FOLDER).and_then(|folder| list(&folder, MAX_FILES));
    let mut entries = match folder {
        Err(assets::Error::Missing) => Vec::new(),
        entries => entries.map_err(|error| Error::new(FOLDER, None, error.to_string()))?,
    };
    entries.retain(|entry| entry.kind == EntryKind::File);
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let (mut fonts, mut others, mut left_out) = (Vec::new(), 0, Vec::new());
    for Entry { name, .. } in entries {
        let path = format!("{FOLDER}/{name}");
        let font = FontFile::new(&path);
        let is_extra = (font.as_ref()).is_some_and(|font| !ALWAYS.contains(&&*font.name));
        match font {
            Some(font) if !is_extra || others + ALWAYS.len() < MAX_FONTS => {
                others += usize::from(is_extra);
                fonts.push(font);
            }
            _ => {
                let small = path.to_lowercase();
                if LIKE_FONTS.iter().any(|ending| small.ends_with(ending)) {
                    left_out.push(path);
                }
            }
        }
    }
    Ok((fonts, left_out))
}

impl Project {
    /// What is wrong with the names and the number of its fonts.
    pub fn font_mistakes(&self) -> Vec<Error> {
        let left_out = match sort(|folder, max| self.files.list(folder, max)) {
            Ok((_, left_out)) => left_out,
            Err(error) => return vec![error],
        };
        let explain = |path: String| {
            let file = path.escape_debug().to_string();
            match FontFile::new(&path) {
                Some(_) => {
                    let message = format!("is left out, because a game can have {MAX_FONTS} fonts");
                    Error::new(&file, None, message).with_fix("remove some")
                }
                None => Error::new(&file, None, "is left out, because its name is not allowed")
                    .with_fix(
                        "give it a name of up to 32 small letters, digits, - and _, and the \
                         ending .ttf",
                    ),
            }
        };
        left_out.into_iter().map(explain).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_fonts_count_and_the_two_of_the_engine_always() {
        let names = (0..20).rev().map(|i| format!("f{i:02}.ttf"));
        let more = [
            "OFL.txt",
            "interface.ttf",
            "bold.ttf",
            "A.ttf",
            "a.otf",
            "b.TTF",
        ]
        .map(String::from);
        let entry = |name| Entry {
            name,
            kind: EntryKind::File,
        };
        let entries: Vec<_> = names.chain(more).map(entry).collect();
        let (fonts, left_out) = sort(|_, _| Ok(entries)).unwrap();
        let names: Vec<_> = fonts.iter().map(|font| &*font.name).collect();
        assert_eq!(names.len(), MAX_FONTS);
        assert_eq!(names[..2], ["bold", "f00"]);
        assert_eq!(names[14..], ["f13", "interface"]);
        assert_eq!(fonts[1].file.as_str(), "fonts/f00.ttf");
        assert_eq!(left_out.len(), 6 + 3);
        assert_eq!(
            FontFile::all(|_, _| Err(assets::Error::Missing)),
            Ok(vec![])
        );
    }
}
