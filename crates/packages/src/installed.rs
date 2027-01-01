// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The packages in a project. Its settings name them with their versions, and the
//! lock file holds the checksum of each, so that everybody gets the same.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use assets::{Folder, Name, Source, Stamp};
use project::{
    Checked, Error, FolderName, Number, Project, ProjectSettings, Rule, SettingsFile, UsedPackage,
    Version, package_file,
};
use rawzip::ReaderAt;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    Address, Description, MAX_BYTES, PACKAGE, Package, WithFix, error_in, in_package, too_large,
};

/// The lock file, from the project folder.
pub const LOCK: &str = "packages/lock.toml";
pub(crate) const MAX_PACKAGES: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct Sha256Rule;

impl Rule for Sha256Rule {
    const EXPECTED: &str = "a SHA-256 checksum of 64 digits and letters from a to f";

    fn allows(text: &str) -> bool {
        text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}

/// The checksum of a whole package.
pub type Checksum = Checked<Sha256Rule>;

/// Reads everything that is left.
pub(crate) fn add_up(mut content: impl Read) -> std::io::Result<Sha256> {
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match content.read(&mut buffer)? {
            0 => return Ok(hash),
            length => hash.update(&buffer[..length]),
        }
    }
}

pub(crate) fn to_hex(sha256: &[u8]) -> String {
    let mut text = String::new();
    for byte in sha256 {
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn checksum(content: impl Read) -> std::io::Result<Checksum> {
    let text = to_hex(&add_up(content)?.finalize());
    Ok(Checksum::new(&text).expect("a checksum follows its rule"))
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locked {
    pub version: Version,
    pub sha256: Checksum,
    /// `None` if it was installed from a file.
    pub from: Option<Address>,
}

impl Locked {
    pub fn new(description: &Description, package: &[u8], from: Option<Address>) -> Self {
        Self {
            version: description.version.clone(),
            sha256: checksum(package).expect("memory can be read"),
            from,
        }
    }
}

/// What the lock file holds. It can come from a stranger, as all of the project.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    #[serde(rename = "format")]
    _format: Number<1, 1>,
    #[serde(default)]
    pub packages: BTreeMap<FolderName, Locked>,
}

impl SettingsFile for Lock {
    const FILE: &str = LOCK;
    const REQUIRED: &[(&str, &str)] = &[("format", "1")];
}

impl Lock {
    /// A project without one has no packages.
    pub(crate) fn of(project: &Folder) -> Result<Self, Error> {
        match project.read_path(LOCK, project::MAX_SETTINGS_BYTES) {
            Ok(bytes) => project::parse(&bytes),
            Err(assets::Error::Missing) => Ok(Self {
                _format: Number(1),
                packages: BTreeMap::new(),
            }),
            Err(error) => Err(error_in(LOCK, error)),
        }
    }

    /// One line for each package, sorted, so that Git can show and merge changes.
    pub(crate) fn to_text(&self) -> String {
        let mut text = String::from(
            "# install-package and remove-package write this file. It belongs into Git, so that\n\
             # everybody has the same packages.\n\
             format = 1\n\n[packages]\n",
        );
        for (name, locked) in &self.packages {
            // No name and no address can have quotes or backslashes in it.
            let (name, version, sha256) = (&**name, &*locked.version, &*locked.sha256);
            let _ = write!(
                text,
                "\"{name}\" = {{ version = \"{version}\", sha256 = \"{sha256}\""
            );
            if let Some(from) = &locked.from {
                let _ = write!(text, ", from = \"{}\"", &**from);
            }
            text += " }\n";
        }
        text
    }

    pub(crate) fn check_count(&self) -> Result<(), Error> {
        match self.packages.len() > MAX_PACKAGES {
            true => Err(error_in(
                LOCK,
                format!("a project can use {MAX_PACKAGES} packages"),
            )),
            false => Ok(()),
        }
    }

    /// Whether this package is there in the version that the settings name.
    fn check(&self, name: &FolderName, settings: &ProjectSettings) -> Result<(), Error> {
        let shown = &**name;
        let locked = self.packages.get(name).map(|locked| &locked.version);
        Err(match (settings.packages.get(name), locked) {
            (Some(named), Some(locked)) if named == locked => return Ok(()),
            (Some(named), Some(locked)) => {
                let (named, locked) = (&**named, &**locked);
                let message = format!(
                    "names version {named} of the package {shown:?}, and {locked} is installed"
                );
                error_in(ProjectSettings::FILE, message)
                    .fix(format!("install version {named}, or write {locked} there"))
            }
            (Some(named), None) => {
                let message = format!(
                    "needs the package {shown:?} {}, which is not installed",
                    &**named
                );
                error_in(ProjectSettings::FILE, message).fix("add it with install-package")
            }
            (None, _) => {
                let message = format!(
                    "has the package {shown:?}, and {} does not name it",
                    ProjectSettings::FILE
                );
                error_in(LOCK, message)
                    .fix("take it out with remove-package, or install it once more")
            }
        })
    }

    pub(crate) fn check_needs(&self, package: &Description) -> Result<(), Error> {
        check_needs(package, |name| Some(&self.packages.get(name)?.version))
    }
}

/// Whether everything that this package needs is there. Errors name its file.
pub(crate) fn check_needs<'a>(
    package: &Description,
    version_of: impl Fn(&FolderName) -> Option<&'a Version>,
) -> Result<(), Error> {
    for (needed, version) in &package.packages {
        let locked = version_of(needed);
        if locked == Some(version) {
            continue;
        }
        let (needed, version, own) = (&**needed, &**version, &*package.name);
        let message = format!("needs the package {needed:?} {version}");
        let file = package_file(&package.name);
        return Err(match locked {
            None => error_in(&file, message + ", which is not installed")
                .fix(format!("install {needed:?} {version} first")),
            Some(locked) => {
                let locked = &**locked;
                error_in(&file, format!("{message}, and not {locked}")).fix(format!(
                    "use {needed:?} {version}. If there is a version of {own:?} for \
                         {needed:?} {locked}, remove {own:?}, and install it after {needed:?}"
                ))
            }
        });
    }
    Ok(())
}

/// An installed package that is open.
pub(crate) struct Found {
    pub description: Description,
    pub names: Vec<Name>,
    pub files: Box<dyn Source>,
}

impl Found {
    pub fn new<R: ReaderAt + Send + Sync + 'static>(package: Package<R>) -> Self {
        Self {
            description: package.description.clone(),
            names: package.files().map(|(name, _)| name.clone()).collect(),
            files: Box::new(package),
        }
    }

    pub fn used(self) -> UsedPackage {
        UsedPackage {
            name: self.description.name,
            modules: self.description.modules,
            files: self.files,
        }
    }
}

/// Opens an installed package, if it still is what was installed. Errors name files
/// from the project folder.
pub(crate) fn open_locked(
    project: &Folder,
    name: &FolderName,
    locked: &Locked,
    script_endings: &[&str],
) -> Result<Found, Error> {
    let path = package_file(name);
    let place = project.find(&path);
    let file = place.and_then(|place| project.open_file(&place));
    let file = file.map_err(|error| match error {
        assets::Error::Missing => {
            let message = "this package belongs to the project, but the file is missing";
            error_in(&path, message).fix("get it from Git, or install it once more")
        }
        error => error_in(&path, error),
    })?;
    let found = checksum_of(&project.path().join(&path), &file);
    if found.map_err(|error| in_package(error, &path))? != locked.sha256 {
        let message = format!(
            "is not the file that was installed: its checksum is not the one in {LOCK}, so \
             someone changed it, or it is damaged"
        );
        return Err(error_in(&path, message)
            .fix("get the right one from Git, or install the package once more"));
    }
    let package = Package::open(file, script_endings).map_err(|error| in_package(error, &path))?;
    let description = &package.description;
    if description.name != *name || description.version != locked.version {
        let (name, version) = (&*description.name, &*description.version);
        let message = format!("is the package {name:?} {version}, and {LOCK} says otherwise");
        return Err(error_in(&path, message).fix("get both files from Git"));
    }
    match description.too_new() {
        Some(error) => Err(error.inside(&path)),
        None => Ok(Found::new(package)),
    }
}

/// The editor opens its project several times a second. So this remembers the
/// checksums of files that have not changed since.
fn checksum_of(path: &Path, file: &File) -> Result<Checksum, Error> {
    static KNOWN: LazyLock<Mutex<HashMap<PathBuf, (Stamp, Checksum)>>> =
        LazyLock::new(Default::default);
    let known = || KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let unreadable = |error: std::io::Error| error_in(PACKAGE, error.kind());
    let found = file.metadata().map_err(unreadable)?;
    if found.len() > MAX_BYTES {
        return Err(too_large(MAX_BYTES));
    }
    let changed = found.modified().map_err(unreadable)?;
    let stamp = (changed, found.len());
    if let Some((old, checksum)) = known().get(path)
        && *old == stamp
    {
        return Ok(checksum.clone());
    }
    let checksum = checksum(file.take(MAX_BYTES)).map_err(unreadable)?;
    // Another change at almost the same time could leave the same stamp. The time can
    // also be far ahead, after a computer whose clock was wrong.
    let age = SystemTime::now().duration_since(changed);
    if age.unwrap_or_else(|ahead| ahead.duration()) > Duration::from_secs(5) {
        known().insert(path.into(), (stamp, checksum.clone()));
    }
    Ok(checksum)
}

/// Fails if two packages have a file with the same name, unless the project has one
/// too, which then takes the place of both.
pub(crate) fn use_together(
    project: &dyn Source,
    mut packages: Vec<Found>,
) -> Result<Vec<UsedPackage>, Error> {
    packages.sort_by(|a, b| a.description.name.cmp(&b.description.name));
    let mut owners: HashMap<&Name, &FolderName> = HashMap::new();
    for package in &packages {
        let own = &package.description.name;
        for name in &package.names {
            let Some(other) = owners.insert(name, own) else {
                continue;
            };
            // However little of it may be read, a file that is there is never missing.
            let is_free = project.read(name, 0) == Err(assets::Error::Missing);
            if is_free && name.as_str() != ProjectSettings::FILE {
                let (other, own) = (&**other, &**own);
                let message = format!("the packages {other:?} and {own:?} both have this file");
                return Err(error_in(name.as_str(), message).fix(
                    "use only one of them, or give the project its own file with this name, \
                     which takes the place of both",
                ));
            }
        }
    }
    Ok(packages.into_iter().map(Found::used).collect())
}

/// The packages of the project in this folder, sorted by name. Fails if one is not
/// exactly what was installed.
pub fn find(
    project: &Folder,
    settings: &ProjectSettings,
    script_endings: &[&str],
) -> Result<Vec<UsedPackage>, Error> {
    let lock = Lock::of(project)?;
    lock.check_count()?;
    for name in settings.packages.keys().chain(lock.packages.keys()) {
        lock.check(name, settings)?;
    }
    let packages = lock.packages.iter();
    let packages = packages.map(|(name, locked)| {
        let found = open_locked(project, name, locked, script_endings)?;
        lock.check_needs(&found.description)?;
        Ok(found)
    });
    use_together(project, packages.collect::<Result<_, Error>>()?)
}

/// Opens the project in `folder` with its packages. `modules` are the names of those
/// built into the program, and `script_endings` those of its scripting languages.
pub fn open(folder: &Path, modules: &[&str], script_endings: &[&str]) -> Result<Project, Error> {
    let find = |files: &Folder, settings: &_| find(files, settings, script_endings);
    project::open_with(folder, modules, &find)
}

/// A package that the settings or the lock file name.
pub struct Installed {
    pub name: FolderName,
    pub version: Version,
    /// Where it came from. `None` if that was a file, or if the lock file does not have it.
    pub from: Option<Address>,
    /// Why it stops the project from opening, unless it is as it should be.
    pub found: Result<Description, Error>,
}

/// Every package of a project, sorted by name, also if the project does not open.
pub fn installed(project: &Folder, script_endings: &[&str]) -> Result<Vec<Installed>, Error> {
    let settings = project::read_settings(project)?;
    let lock = Lock::of(project)?;
    lock.check_count()?;
    let locked = lock.packages.iter().map(|(name, l)| (name, &l.version));
    let mut versions: BTreeMap<_, _> = locked.collect();
    versions.extend(&settings.packages);
    let versions = versions.into_iter().map(|(name, version)| {
        let found = lock.check(name, &settings).and_then(|()| {
            let locked = &lock.packages[name];
            let found = open_locked(project, name, locked, script_endings)?;
            lock.check_needs(&found.description)?;
            Ok(found.description)
        });
        Installed {
            name: name.clone(),
            version: version.clone(),
            from: lock
                .packages
                .get(name)
                .and_then(|locked| locked.from.clone()),
            found,
        }
    });
    Ok(versions.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_are_remembered_whether_the_clock_was_right_or_not() {
        let name = format!("isotope-checksums-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let hour = Duration::from_secs(3600);
        let now = SystemTime::now();
        // Only right after a change, the same time can mean another one.
        for (changed, is_remembered) in [(now - hour, true), (now + hour, true), (now, false)] {
            let [first, second] = ["first", "other"].map(|content| {
                std::fs::write(&path, content).unwrap();
                let file = File::options().write(true).open(&path).unwrap();
                file.set_modified(changed).unwrap();
                checksum_of(&path, &File::open(&path).unwrap()).unwrap()
            });
            assert_eq!(first == second, is_remembered, "{changed:?}");
        }
        std::fs::remove_file(&path).unwrap();
    }
}
