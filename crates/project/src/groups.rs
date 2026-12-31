// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The files of groups: parts of maps that are saved to be used again. Their format is
//! that of `shape_tools::Group`.

use assets::{Name, Source};

use crate::commands::field;
use crate::{Error, GroupPath, Project, Workspace, in_file};

const MAX_GROUPS: usize = 1000;

impl Project {
    /// The names of its groups, sorted, such as `groups/table.group`.
    pub fn group_names(&self) -> Result<Vec<String>, Error> {
        let names = self.names_in("groups", MAX_GROUPS);
        let mut names = names.map_err(|message| Error::new("groups", None, message))?;
        names.retain(|name| GroupPath::new(name).is_some());
        Ok(names)
    }

    /// The contents of one of them.
    pub fn read_group(&self, name: &GroupPath, max_bytes: usize) -> Result<Vec<u8>, Error> {
        let found = Name::new(name).and_then(|name| self.files().read(&name, max_bytes));
        found.map_err(|error| in_file(name, error))
    }
}

impl Workspace {
    /// Adds a group to a project. Never changes a file that exists.
    pub fn create_group(
        &self,
        folder: &str,
        group: &str,
        text: &[u8],
    ) -> Result<(), commands::Error> {
        let name: GroupPath = field("group", group)?;
        self.create_file(folder, "groups", &name, text)
    }
}
