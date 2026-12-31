// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeSet;

use assets::EntryKind;

use crate::packages::Part;
use crate::values::MapPath;
use crate::{Error, Project};

const MAX_MAPS: usize = 1000;
/// Folders inside `maps`, counting itself.
const MAX_DEPTH: usize = 8;

impl Project {
    /// The names of its maps, sorted. Names that start with a dot, or that no map
    /// can have, are left out.
    pub fn map_names(&self) -> Result<Vec<String>, Error> {
        let mut names = BTreeSet::new();
        for part in &self.parts {
            names.extend(part.map_names()?);
        }
        Ok(names.into_iter().collect())
    }
}

impl Part {
    fn map_names(&self) -> Result<Vec<String>, Error> {
        let mut names = Vec::new();
        let mut folders = vec![("maps".to_string(), 1)];
        while let Some((folder, depth)) = folders.pop() {
            let fail = |message| Error::new(&self.place(&folder), None, message);
            for entry in self.list(&folder, MAX_MAPS).map_err(fail)? {
                let path = format!("{folder}/{}", entry.name);
                if MapPath::new(&path).is_none() {
                    continue;
                }
                match entry.kind {
                    EntryKind::File => names.push(path),
                    EntryKind::Folder if depth < MAX_DEPTH => folders.push((path, depth + 1)),
                    EntryKind::Folder | EntryKind::Other => {}
                }
                if names.len() + folders.len() > MAX_MAPS {
                    return Err(fail(format!("has more than {MAX_MAPS} files")));
                }
            }
        }
        Ok(names)
    }
}
