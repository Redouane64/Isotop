// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Finds names that differ from the file only in upper and lower case.

use std::collections::HashMap;

use assets::{Folder, Name, Source};

use crate::{Error, Project, ProjectSettings, SettingsFile, is_from_package};

/// Where something in a project names a file of it.
#[derive(Debug)]
pub struct Use {
    pub file: String,
    pub line: Option<usize>,
    /// What it names.
    pub name: String,
}

/// What a project names, as far as it could be read.
#[derive(Debug, Default)]
pub struct Uses {
    pub uses: Vec<Use>,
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

/// Reads the names in maps, materials and other files, whose formats the program knows.
/// The folder is that of the project.
pub type FindUses = fn(Project, &Folder) -> Result<Uses, commands::Error>;

pub const SAME_CASE: &str = "use the same upper and lower case in both";

/// What `check-project` warns about. Nobody can repair the files of a package there.
pub fn check(
    project: Project,
    folder: &Folder,
    find: FindUses,
) -> Result<Vec<Error>, commands::Error> {
    let files = project.files().clone();
    let own = project.clone();
    let is_own = |file: &str| !is_from_package(file) && own.package_of(file).is_none();
    let mut found = Uses::default();
    for name in project.settings.model_names() {
        found.add(ProjectSettings::FILE, None, name.into());
    }
    let Uses { uses, mistakes } = find(project, folder)?;
    found.uses.extend(uses);

    let mut real_names = HashMap::new();
    let mut warnings = mistakes;
    warnings.retain(|error| is_own(&error.file));
    if own.settings.engine.is_none() {
        let message = "does not say which version of Isotope the project needs, so \
                       export-game and build-package refuse it";
        let fix = format!(
            "add engine = \"{}\" above the first [table]",
            env!("CARGO_PKG_VERSION")
        );
        warnings.push(Error::new(ProjectSettings::FILE, None, message).with_fix(fix));
    }
    for Use { file, line, name } in found.uses {
        let real = real_names.entry(name.clone()).or_insert_with(|| {
            let name = Name::new(&name).ok()?;
            files.real_name(&name)
        });
        if let Some(real) = real
            && is_own(&file)
        {
            let message = format!("names {name:?}, but the file is called {real:?}");
            warnings.push(Error::new(&file, line, message).with_fix(SAME_CASE));
        }
    }
    Ok(warnings)
}
