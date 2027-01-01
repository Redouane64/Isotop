// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::BTreeMap;
use std::sync::Arc;

use assets::Folder;
use project::{
    Error, FolderName, PACKAGES, ProjectSettings, SettingsFile, UsedPackage, Version, Writer,
    make_folder, package_file, parse, read_settings,
};
use toml_edit::{DocumentMut, Item, Table, value};

use crate::installed::{Found, LOCK, Lock, Locked, open_locked, use_together};
use crate::names::folded;
use crate::{Address, MAX_BYTES, Package, WithFix, error_in, too_large};

/// Changes the packages of a project, which need not open: this can also repair it.
/// Nothing is written before [`install`](Self::install) or [`remove`](Self::remove), and
/// nobody else can change the project from [`new`](Self::new) until then. Errors name files
/// from the project folder.
///
/// A program that is stopped while it writes leaves a project that does not open and
/// says why. The same change once more then completes it.
pub struct Change<'a> {
    project: &'a Folder,
    writer: Writer,
    lock: Lock,
    /// The text of the project's settings.
    settings: String,
    /// The packages to add, which are in `lock` already.
    new: BTreeMap<FolderName, Arc<[u8]>>,
}

impl<'a> Change<'a> {
    pub fn new(project: &'a Folder) -> Result<Self, Error> {
        let writer = Writer::new(project).map_err(|error| error_in(LOCK, error))?;
        read_settings(project)?;
        let settings = project.read_path(ProjectSettings::FILE, project::MAX_SETTINGS_BYTES);
        let fail = |error: String| error_in(ProjectSettings::FILE, error);
        let settings = settings.map_err(|error| fail(error.to_string()))?;
        Ok(Self {
            project,
            writer,
            lock: Lock::of(project)?,
            settings: String::from_utf8(settings).map_err(|error| fail(error.to_string()))?,
            new: BTreeMap::new(),
        })
    }

    /// Checks that a package can go into the project, together with those in it and those
    /// that this accepted before. So what a package needs comes first. `bytes` are those of
    /// the package, and `from` is where they come from, unless that is a file. A package
    /// that is refused changes nothing.
    ///
    /// Returns the version that it replaces, and all packages that the project would
    /// then have. Those that are broken are missing there.
    pub fn check<R: rawzip::ReaderAt + Send + Sync + 'static>(
        &mut self,
        new: Package<R>,
        bytes: &Arc<[u8]>,
        from: Option<Address>,
        script_endings: &[&str],
    ) -> Result<(Option<Version>, Vec<UsedPackage>), Error> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err(too_large(MAX_BYTES));
        }
        let name = new.description.name.clone();
        let locked = Locked::new(&new.description, bytes, from);
        let before = self.lock.clone();
        let checked = self.check_locked(new, locked, script_endings);
        match checked {
            Ok(_) => drop(self.new.insert(name, bytes.clone())),
            Err(_) => self.lock = before,
        }
        checked
    }

    /// Puts the package into the lock, also if it is refused.
    fn check_locked<R: rawzip::ReaderAt + Send + Sync + 'static>(
        &mut self,
        new: Package<R>,
        locked: Locked,
        script_endings: &[&str],
    ) -> Result<(Option<Version>, Vec<UsedPackage>), Error> {
        let about = new.description.clone();
        let file = package_file(&about.name);
        let mut names = self.lock.packages.keys();
        let same = |name: &&FolderName| **name != about.name && folded(name) == folded(&about.name);
        if let Some(other) = names.find(same) {
            let (name, other) = (&*about.name, &**other);
            let message = format!(
                "the project has a package {other:?}, and some systems take {name:?} for the \
                 same name"
            );
            return Err(error_in(&file, message).fix(format!("remove {other:?} first")));
        }
        let old = self.lock.packages.insert(about.name.clone(), locked);
        let new_one = &self.lock.packages[&about.name];
        if let Some(old) = &old
            && old.version == new_one.version
            && old.sha256 != new_one.sha256
        {
            let (name, version) = (&*about.name, &*about.version);
            let message = format!(
                "the project already has {name:?} {version}, and the new package has the same \
                 version but other content"
            );
            let fix = "ask its author for one with another version, or remove the old one first";
            return Err(error_in(&file, message).fix(fix));
        }
        self.lock.check_count()?;
        self.lock.check_needs(&about)?;
        let mut packages = self.others(&about.name, script_endings);
        for other in &packages {
            if other.description.packages.contains_key(&about.name) {
                self.lock.check_needs(&other.description)?;
            }
        }
        packages.push(Found::new(new));
        let replaced = old.map(|old| old.version);
        Ok((replaced, use_together(self.project, packages)?))
    }

    /// Those that are not broken, and those to add, without the one with this name.
    fn others(&self, name: &FolderName, script_endings: &[&str]) -> Vec<Found> {
        let others = self
            .lock
            .packages
            .iter()
            .filter(|(other, _)| *other != name);
        let open = |(name, locked): (&_, &_)| match self.new.get(name) {
            Some(bytes) => Package::from_bytes(bytes.clone(), script_endings).map(Found::new),
            None => open_locked(self.project, name, locked, script_endings),
        };
        others.filter_map(|other| open(other).ok()).collect()
    }

    /// What the project would have without a package, and the names of the packages
    /// there that need it. Fails if it is not installed.
    pub fn without(
        &self,
        name: &FolderName,
        script_endings: &[&str],
    ) -> Result<(Vec<UsedPackage>, Vec<FolderName>), Error> {
        let settings: ProjectSettings = parse(self.settings.as_bytes())?;
        if !self.lock.packages.contains_key(name) && !settings.packages.contains_key(name) {
            let message = format!("the project has no package {:?}", &**name);
            let error = error_in(ProjectSettings::FILE, message);
            return Err(error.fix("list-packages shows those that it has"));
        }
        let others = self.others(name, script_endings);
        let needing = others.iter().map(|other| &other.description);
        let needing = needing.filter(|other| other.packages.contains_key(name));
        let needing = needing.map(|other| other.name.clone()).collect();
        Ok((others.into_iter().map(Found::used).collect(), needing))
    }

    /// Adds all packages that [`check`](Self::check) accepted.
    pub fn install(self) -> Result<(), Error> {
        if self.new.is_empty() {
            return Ok(());
        }
        let mut settings = self.settings.clone();
        for name in self.new.keys() {
            let version = &self.lock.packages[name].version;
            settings = change_settings(&settings, name, Some(version))?;
        }
        let make = make_folder(&self.writer.dir, PACKAGES);
        make.map_err(|error| error_in(PACKAGES, error))?;
        for (name, bytes) in &self.new {
            self.write(&package_file(name), bytes)?;
        }
        self.write(LOCK, self.lock.to_text().as_bytes())?;
        self.write_settings(&settings)
    }

    /// Takes a package out of the project, whatever still needs it. Not for a change that
    /// adds some.
    pub fn remove(mut self, name: &FolderName) -> Result<(), Error> {
        self.lock.packages.remove(name);
        self.write_settings(&change_settings(&self.settings, name, None)?)?;
        let dir = &self.writer.dir;
        let remove = |file: &str| match dir.remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(error_in(file, error.kind()))
            }
            _ => Ok(()),
        };
        if !self.lock.packages.is_empty() {
            self.write(LOCK, self.lock.to_text().as_bytes())?;
            return remove(&package_file(name));
        }
        remove(LOCK)?;
        remove(&package_file(name))?;
        // It may hold something that is not ours.
        let _ = dir.remove_dir(PACKAGES);
        Ok(())
    }

    fn write_settings(&self, text: &str) -> Result<(), Error> {
        match text == self.settings {
            true => Ok(()),
            false => {
                let file = ProjectSettings::FILE;
                let place = self.project.find(file);
                let place = place.map_err(|error| error_in(file, error))?;
                let written = self.writer.write(&place, text.as_bytes());
                written.map_err(|error| error_in(file, error))
            }
        }
    }

    fn write(&self, file: &str, bytes: &[u8]) -> Result<(), Error> {
        let written = self.writer.write(file.as_ref(), bytes);
        written.map_err(|error| error_in(file, error))
    }
}

/// Names a package with this version in the settings, or no longer. Leaves everything
/// else as it is, with its comments.
fn change_settings(
    text: &str,
    name: &FolderName,
    version: Option<&Version>,
) -> Result<String, Error> {
    let old: ProjectSettings = parse(text.as_bytes())?;
    if old.packages.get(name) == version {
        return Ok(text.into());
    }
    let fail = |message: String| error_in(ProjectSettings::FILE, message);
    let mut document: DocumentMut = text
        .parse()
        .map_err(|error: toml_edit::TomlError| fail(error.message().into()))?;
    let packages = document
        .entry(PACKAGES)
        .or_insert(Item::Table(Table::new()));
    let packages = packages.as_table_like_mut();
    let packages = packages.ok_or_else(|| fail("packages is not a table".into()))?;
    match version {
        Some(version) => {
            let mut new = toml_edit::Value::from(&**version);
            // With the comment behind it.
            if let Some(old) = packages.get(name).and_then(Item::as_value) {
                *new.decor_mut() = old.decor().clone();
            }
            packages.insert(name, value(new));
        }
        None => {
            packages.remove(name);
        }
    }
    if packages.is_empty() {
        document.remove(PACKAGES);
    }
    let mut new = document.to_string();
    if text.contains("\r\n") {
        new = new.replace("\r\n", "\n").replace('\n', "\r\n");
    }
    // It could have become too large.
    parse::<ProjectSettings>(new.as_bytes())?;
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "\
format = 1 # first
name = \"Game\"
version = \"1.0.0\"
author = \"Ada\"
license = \"MIT\"
start_map = \"maps/start.map\"

# Budgets
[models.character]
triangles = 8000
";

    #[test]
    fn only_the_package_changes_in_the_settings() {
        let [wood, stone] = ["old wood", "stone"].map(|name| FolderName::new(name).unwrap());
        let version = |text| Version::new(text).unwrap();
        for ends in ["\n", "\r\n"] {
            let text = |text: &str| text.replace('\n', ends);
            let first = text(SETTINGS);
            let change = |text: &str, name, version: Option<Version>| {
                change_settings(text, name, version.as_ref()).unwrap()
            };
            let one = change(&first, &wood, Some(version("1.0.0")));
            let expected = format!("{SETTINGS}\n[packages]\n\"old wood\" = \"1.0.0\"\n");
            assert_eq!(one, text(&expected));
            let two = change(&one, &stone, Some(version("0.1.0")));
            assert_eq!(two, one.clone() + &text("stone = \"0.1.0\"\n"));
            let newer = change(&two, &wood, Some(version("2.0.0")));
            assert_eq!(newer, two.replace("wood\" = \"1.0.0", "wood\" = \"2.0.0"));
            assert_eq!(change(&two, &stone, None), one);
            assert_eq!(change(&one, &wood, None), first);
            let noted = one.replace("wood\" = \"1.0.0\"", "wood\" = \"1.0.0\" # Mine");
            let newer = change(&noted, &wood, Some(version("2.0.0")));
            assert_eq!(newer, noted.replace("wood\" = \"1.0.0", "wood\" = \"2.0.0"));
        }
        let inline = SETTINGS.replace("# Budgets", "packages = { stone = \"1.0.0\" } # Mine");
        let both = change_settings(&inline, &wood, Some(&version("1.0.0"))).unwrap();
        assert!(both.contains("\"old wood\" = \"1.0.0\"") && both.contains("} # Mine"));
    }
}
