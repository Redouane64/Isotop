// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds names that differ from the file only in upper and lower case.

use std::collections::HashMap;

use assets::{Name, Source};

use crate::{Error, Project, ProjectSettings, SettingsFile};

/// Where something in a project names a file of it.
#[derive(Debug)]
struct Use {
    file: String,
    line: Option<usize>,
    name: String,
}

/// What a project names, as far as it could be read.
#[derive(Debug, Default)]
pub struct Uses {
    uses: Vec<Use>,
    /// What is wrong with the other files.
    pub mistakes: Vec<Error>,
}

impl Uses {
    /// `name` is such as `textures/brick.png`. There need not be such a file.
    pub fn add(&mut self, file: &str, line: Option<usize>, name: String) {
        self.uses.push(Use {
            file: file.into(),
            line,
            name,
        });
    }
}

/// Reads the names in maps, materials and other files. The program knows their formats.
pub type FindUses = fn(Project) -> Result<Uses, commands::Error>;

pub const SAME_CASE: &str = "use the same upper and lower case in both";

/// What `check-project` warns about.
pub fn check(project: Project, find: FindUses) -> Result<Vec<Error>, commands::Error> {
    let files = project.files().clone();
    let mut found = Uses::default();
    for name in project.settings.model_names() {
        found.add(ProjectSettings::FILE, None, name.into());
    }
    let Uses { uses, mistakes } = find(project)?;
    found.uses.extend(uses);

    let mut real_names = HashMap::new();
    let mut warnings = mistakes;
    for Use { file, line, name } in found.uses {
        let real = real_names.entry(name.clone()).or_insert_with(|| {
            let name = Name::new(&name).ok()?;
            files.real_name(&name)
        });
        if let Some(real) = real {
            let message = format!("names {name:?}, but the file is called {real:?}");
            warnings.push(Error::new(&file, line, message).with_fix(SAME_CASE));
        }
    }
    Ok(warnings)
}
