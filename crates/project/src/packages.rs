// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a project knows of its packages. The crate `packages` reads them.

use assets::{Entry, Folder, Name, Source, Sources};

use crate::{Error, FolderName, Line, ProjectSettings, SettingsFile};

/// Where a project keeps the files of its packages.
pub const PACKAGES: &str = "packages";

/// A package that a project has installed.
pub struct UsedPackage {
    pub name: FolderName,
    /// The engine modules that it can't do without.
    pub modules: Vec<Line>,
    pub files: Box<dyn Source>,
}

/// Finds the packages of the project in a folder, sorted by name.
pub type FindPackages<'a> =
    dyn Fn(&Folder, &ProjectSettings) -> Result<Vec<UsedPackage>, Error> + 'a;

/// For a program that can't read packages.
pub fn none(_: &Folder, settings: &ProjectSettings) -> Result<Vec<UsedPackage>, Error> {
    match settings.packages.keys().next() {
        None => Ok(Vec::new()),
        Some(name) => {
            let message = format!(
                "needs the package {:?}, and this program can't use packages",
                &**name
            );
            Err(Error::new(ProjectSettings::FILE, None, message))
        }
    }
}

/// The file of an installed package, from the project folder.
pub fn package_file(name: &FolderName) -> String {
    format!("{PACKAGES}/{}.package", &**name)
}

/// Whether [`Project::read_scripts`](crate::Project::read_scripts) or an error means
/// a file in a package by this name.
pub fn is_from_package(file: &str) -> bool {
    file.strip_prefix(PACKAGES)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The package of a file with such a name, if it is in one, and what the file is called in
/// there. Commands name files by the latter, because only one with that name counts.
pub fn split_package(file: &str) -> (Option<&str>, &str) {
    let inside = file
        .strip_prefix(PACKAGES)
        .and_then(|f| f.strip_prefix('/'));
    let split = inside.and_then(|inside| {
        let (package, file) = inside.split_once('/')?;
        Some((package.strip_suffix(".package")?, file))
    });
    split.map_or((None, file), |(package, file)| (Some(package), file))
}

/// The project itself, or one of its packages.
#[derive(Clone, Debug)]
pub struct Part {
    pub package: Option<FolderName>,
    pub files: Sources,
}

pub fn parts(own: Box<dyn Source>, packages: Vec<UsedPackage>) -> Vec<Part> {
    let part = |package, files| Part {
        package,
        files: Sources::new(vec![files]),
    };
    let mut parts = vec![part(None, own)];
    parts.extend(packages.into_iter().map(|p| part(Some(p.name), p.files)));
    parts
}

impl Part {
    /// What people call this file, so that they can find it.
    pub fn place(&self, name: &str) -> String {
        match &self.package {
            None => name.into(),
            Some(package) => format!("{}/{name}", package_file(package)),
        }
    }

    /// A missing folder is an empty one.
    pub fn list(&self, folder: &str, max: usize) -> Result<Vec<Entry>, String> {
        match Name::new(folder).and_then(|folder| self.files.list(&folder, max)) {
            Err(assets::Error::Missing) => Ok(Vec::new()),
            entries => entries.map_err(|error| error.to_string()),
        }
    }

    /// Sorted, with the folder.
    pub fn names_in(&self, folder: &str, max: usize) -> Result<Vec<String>, String> {
        let entries = self.list(folder, max)?.into_iter();
        let mut names: Vec<_> = entries.map(|e| format!("{folder}/{}", e.name)).collect();
        names.sort();
        Ok(names)
    }
}
