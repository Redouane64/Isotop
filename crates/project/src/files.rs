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
        self.open_changed_files(folder, vec![(file.into(), bytes)])
    }

    /// The same for several texts, each with its name.
    pub fn open_changed_files(
        &self,
        folder: &str,
        texts: Vec<(String, Vec<u8>)>,
    ) -> Result<Project, commands::Error> {
        for (file, _) in &texts {
            let _: FilePath = field("file", file)?;
        }
        let files = self.find_files(folder)?;
        Ok(self
            .open_as(&files, Some(Changed(texts)))
            .map_err(|error| error.inside(folder))?)
    }

    /// What `check-project` warns about.
    pub fn mistakes(&self, folder: &str, project: Project) -> Result<Vec<Error>, commands::Error> {
        names::check(project, &self.find_files(folder)?, self.find_uses)
    }
}

/// Files with their contents, as if they were in the project.
pub struct Changed(Vec<(String, Vec<u8>)>);

impl Source for Changed {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, assets::Error> {
        let found = self.0.iter().find(|(file, _)| file == name.as_str());
        match found {
            Some((_, bytes)) if bytes.len() > max => Err(assets::too_large(max)),
            Some((_, bytes)) => Ok(bytes.clone()),
            None => Err(assets::Error::Missing),
        }
    }

    fn stamp(&self, _: &Name) -> Option<Stamp> {
        None
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, assets::Error> {
        list_names(self.0.iter().map(|(file, _)| &**file), folder, max)
    }
}
