// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use egui::load::SizedTexture;

/// One of the texts of the project besides its maps and groups.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFile {
    /// As the commands for files take it, such as `controls/usual.toml`.
    pub name: String,
    /// The package that it is in. Such a file can't be changed.
    pub package: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileText {
    /// Its lines, each with `\n` at its end, whatever the file has there.
    pub text: String,
    /// Names this version, for the commands that change it.
    pub revision: String,
    /// How many changes `undo-file` can take back, and `redo-file` make again.
    pub steps: (usize, usize),
}

/// What to draw of a file.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureOf {
    pub file: String,
    /// Width and height in pixels, each from 100 to 2048.
    pub size: [u32; 2],
    /// The file name of a translation without its ending, or texts as they are written.
    pub language: Option<String>,
}

pub enum FilePicture<'a> {
    /// Files of this kind have none.
    None,
    Loading,
    Ready(SizedTexture),
    /// Why it can't be drawn.
    Failed(&'a str),
}

/// The texts of the open project. They are read only while something in view asks for them in
/// every frame, and follow whoever changes them.
pub trait Files {
    /// Sorted by name. `None` until they have been listed.
    fn list(&self) -> Option<&[TextFile]>;

    /// Why they can't be listed now. `list` then still has those from before.
    fn problem(&self) -> Option<&str>;

    /// What a file of the project or of its packages says now, or why it can't be read. `None` until it has
    /// been read. After a command of a panel, the next frame already has the new text.
    fn read(&self, file: &str) -> Option<Result<&FileText, &str>>;

    /// The view scripts that run on the open map in the game of each player, once it has
    /// been read. For the scripts of its entities, see [`map_scripts`](crate::map_scripts).
    fn view_scripts(&self) -> &[TextFile] {
        &[]
    }

    /// The files of `list` that the open map needs, sorted: the scripts of its entities, what
    /// those use, its menus, controls and materials, and what every map needs, such as
    /// `isotope.toml`. `None` until the map has been read.
    fn used_by_map(&self) -> Option<&[String]> {
        None
    }

    /// What a new script in this folder, such as `scripts`, would be if it gets this name: for
    /// each language that offers one, the file and its first text.
    fn new_scripts(&self, _folder: &str, _name: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    /// What players see of a file, as it was saved last. It is drawn beside the window, once
    /// for each change of a file. Ask for one in each frame, because the others are forgotten.
    fn picture(&self, wanted: &PictureOf) -> FilePicture<'_>;
}

/// Nothing, for tests of what doesn't need it.
impl Files for () {
    fn list(&self) -> Option<&[TextFile]> {
        None
    }

    fn problem(&self) -> Option<&str> {
        None
    }

    fn read(&self, _: &str) -> Option<Result<&FileText, &str>> {
        None
    }

    fn picture(&self, _: &PictureOf) -> FilePicture<'_> {
        FilePicture::None
    }
}
