// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the commands answer, as far as the panel shows it.

use serde::Deserialize;

/// Of `list-packages`.
#[derive(Deserialize)]
pub struct List {
    pub packages: Vec<Package>,
    /// Package files that can be installed.
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Deserialize)]
pub struct Package {
    pub name: String,
    pub version: String,
    pub author: Option<String>,
    pub license: Option<String>,
    /// Its address. `None` if it was a file.
    pub from: Option<String>,
    #[serde(default)]
    pub needs: Vec<Version>,
    pub problem: Option<Problem>,
}

#[derive(Deserialize)]
pub struct Version {
    pub name: String,
    pub version: String,
    /// The version that was there before.
    pub replaced: Option<String>,
}

impl Version {
    fn in_words(&self) -> String {
        let Self { name, version, .. } = self;
        match &self.replaced {
            Some(replaced) => format!("{name} {version} in place of {replaced}"),
            None => format!("{name} {version}"),
        }
    }
}

#[derive(Deserialize)]
pub struct Problem {
    pub file: Option<String>,
    pub line: Option<usize>,
    pub message: String,
    pub fix: Option<String>,
}

impl Problem {
    pub fn in_words(&self) -> String {
        match (&self.file, self.line) {
            (Some(file), Some(line)) => format!("{file}, line {line}: {}", self.message),
            (Some(file), None) => format!("{file}: {}", self.message),
            (None, _) => self.message.clone(),
        }
    }
}

/// Of `install-package`.
#[derive(Deserialize)]
pub struct Installed {
    #[serde(flatten)]
    package: Version,
    #[serde(default)]
    also_installed: Vec<Version>,
}

impl Installed {
    pub fn in_words(&self) -> String {
        let mut text = format!("Installed {}", self.package.in_words());
        if !self.also_installed.is_empty() {
            text += &format!(", and {}, which it needs", needed(&self.also_installed));
        }
        text + "."
    }
}

/// Of `find-package-versions`.
#[derive(Deserialize)]
pub struct Found {
    /// Newest first.
    pub versions: Vec<String>,
}

/// Such as `bark 1.0.0, stone 2.1.0 and moss 0.3.0`.
pub fn needed(all: &[Version]) -> String {
    let mut names = all.iter().map(Version::in_words);
    let Some(last) = names.next_back() else {
        return String::new();
    };
    let rest = Vec::from_iter(names);
    match rest.is_empty() {
        true => last,
        false => format!("{} and {last}", rest.join(", ")),
    }
}
