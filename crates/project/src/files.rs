// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The texts of a project besides its maps and groups: menus, scripts, settings and
//! so on. `history` changes them.

use std::collections::BTreeMap;

use assets::{Entry, EntryKind, Name, Source, Stamp, list_names};

use crate::commands::field;
use crate::{Error, FOLDERS, FilePath, FolderName, Project, Workspace, names};

/// In one folder.
const MAX_FILES: usize = 1000;

impl Project {
    /// The name of each, with the package that it comes from, or `None` if it is the
    /// project's own.
    pub fn text_files(&self) -> Result<BTreeMap<FilePath, Option<&FolderName>>, Error> {
        let mut files = BTreeMap::new();
        for name in ["isotope.toml", "settings.toml"] {
            // It is there if it is too large for this.
            if !matches!(self.read_own(name, 0), Ok(None)) {
                files.extend(FilePath::new(name).map(|name| (name, None)));
            }
        }
        for part in &self.parts {
            for folder in FOLDERS {
                let entries = part.list(folder, MAX_FILES);
                let fail = |message| Error::new(&part.place(folder), None, message);
                for entry in entries.map_err(fail)? {
                    let name = FilePath::new(&format!("{folder}/{}", entry.name));
                    if let Some(name) = name.filter(|_| entry.kind == EntryKind::File) {
                        files.entry(name).or_insert(part.package.as_ref());
                    }
                }
            }
        }
        Ok(files)
    }
}

impl Workspace {
    /// Opens a project as it would be if one of its texts had these contents.
    pub fn open_changed(
        &self,
        folder: &str,
        file: &str,
        bytes: Vec<u8>,
    ) -> Result<Project, commands::Error> {
        let name: FilePath = field("file", file)?;
        let files = self.find_files(folder)?;
        let changed = Changed {
            name: name.to_string(),
            bytes,
        };
        Ok(self
            .open_as(&files, Some(changed))
            .map_err(|error| error.inside(folder))?)
    }

    /// What `check-project` warns about.
    pub fn mistakes(&self, folder: &str, project: Project) -> Result<Vec<Error>, commands::Error> {
        names::check(project, &self.find_files(folder)?, self.find_uses)
    }
}

/// A single file, as if it were in the project.
pub struct Changed {
    name: String,
    bytes: Vec<u8>,
}

impl Source for Changed {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, assets::Error> {
        match name.as_str() == self.name {
            true if self.bytes.len() > max => Err(assets::too_large(max)),
            true => Ok(self.bytes.clone()),
            false => Err(assets::Error::Missing),
        }
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, assets::Error> {
        list_names([&*self.name].into_iter(), folder, max)
    }
}
