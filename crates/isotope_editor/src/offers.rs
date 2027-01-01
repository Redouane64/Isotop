// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Gets a package from a file or from a Git repository, and with it what it needs. Nothing
//! here changes the project.
//!
//! What a package needs can only come from where the package itself is: from the files
//! beside it, or from the folder `packages` of its repository. So no package can make
//! anybody contact another address.

use crate::command_line::wrong;
use assets::Name;
use commands::Error;
use git::{Entry, Fetched, Git, Kind, Problem};
use packages::{Address, Description, MAX_BYTES, MAX_FILE_BYTES, Package, in_package};
use project::{FOLDERS, FolderName, Version, Workspace, package_file};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// As many as a project can have.
const MAX_NEEDED: usize = 64;
/// Of a package with all that it needs, because they are in memory together.
const MAX_TOTAL_BYTES: u64 = 1 << 30;
/// For everything that git does, because an agent waits up to 5 minutes for the command.
const TIME: Duration = Duration::from_secs(200);
/// Files beside a package that are looked at.
const MAX_BESIDE: usize = 1000;
/// How a file starts that Git LFS keeps elsewhere.
const LFS: &[u8] = b"version https://git-lfs.github.com/";

/// A package that could be installed.
pub struct Offer {
    pub about: Description,
    pub bytes: Arc<[u8]>,
    pub from: Option<Address>,
    /// What errors call it.
    pub place: String,
}

impl Offer {
    fn new(
        bytes: Vec<u8>,
        from: Option<&Address>,
        place: String,
        endings: &[&str],
    ) -> Result<Self, Error> {
        let bytes: Arc<[u8]> = bytes.into();
        let package = Package::from_bytes(bytes.clone(), endings);
        let package = package.map_err(|error| in_package(error, &place))?;
        Ok(Self {
            about: package.description,
            bytes,
            from: from.cloned(),
            place,
        })
    }

    fn is(&self, name: &FolderName, version: &Version) -> bool {
        self.about.name == *name && self.about.version == *version
    }
}

/// The package from a file or an address, as the last one. Before it are those that it
/// needs, each after what it needs itself, as far as they can be found and `has` says that
/// the project doesn't have them.
pub fn find(
    workspace: &Workspace,
    package: &str,
    version: Option<&str>,
    endings: &[&str],
    has: &dyn Fn(&FolderName, &Version) -> bool,
) -> Result<Vec<Offer>, Error> {
    let (offer, shelf) = match packages::looks_like_one(package) {
        true => from_repository(package, version, endings)?,
        false if version.is_some() => {
            let expected = "nothing, because a file has only one version";
            return Err(wrong("version", expected, "a version"));
        }
        false => {
            let bytes = packages::read(workspace.open_file("package", package)?);
            let bytes = bytes.map_err(|error| in_package(error, package))?;
            let offer = Offer::new(bytes, None, package.into(), endings)?;
            (offer, Shelf::beside(workspace, package))
        }
    };
    let mut search = Search {
        shelf,
        endings,
        has,
        left: MAX_TOTAL_BYTES.saturating_sub(offer.bytes.len() as u64),
        seen: BTreeSet::from([offer.about.name.clone()]),
        found: Vec::new(),
    };
    search.needs_of(&offer.about)?;
    search.found.push(offer);
    Ok(search.found)
}

struct Search<'a> {
    shelf: Shelf<'a>,
    endings: &'a [&'a str],
    has: &'a dyn Fn(&FolderName, &Version) -> bool,
    /// How many more bytes may be read.
    left: u64,
    seen: BTreeSet<FolderName>,
    found: Vec<Offer>,
}

impl Search<'_> {
    fn needs_of(&mut self, package: &Description) -> Result<(), Error> {
        for (name, version) in &package.packages {
            if self.seen.len() > MAX_NEEDED
                || (self.has)(name, version)
                || !self.seen.insert(name.clone())
            {
                continue;
            }
            // Without it, the check before the installation says what is missing.
            if let Some(offer) = self.shelf.find(name, version, self.endings, self.left)? {
                self.left = self.left.saturating_sub(offer.bytes.len() as u64);
                self.needs_of(&offer.about)?;
                self.found.push(offer);
            }
        }
        Ok(())
    }
}

/// Where the packages are that another one needs.
enum Shelf<'a> {
    Files {
        workspace: &'a Workspace,
        /// From the workspace.
        names: Vec<String>,
    },
    Repository {
        source: Repository,
    },
}

impl<'a> Shelf<'a> {
    /// The package files in the folder of this one.
    fn beside(workspace: &'a Workspace, package: &str) -> Self {
        let names = match package.rsplit_once('/') {
            None => workspace.files_beside_projects(".package"),
            Some((folder, _)) => {
                let names = workspace.list_files("package", folder, MAX_BESIDE);
                let names = names.unwrap_or_default().into_iter();
                let names = names.filter(|name| name.ends_with(".package"));
                names.map(|name| format!("{folder}/{name}")).collect()
            }
        };
        Self::Files { workspace, names }
    }

    fn find(
        &self,
        name: &FolderName,
        version: &Version,
        endings: &[&str],
        max: u64,
    ) -> Result<Option<Offer>, Error> {
        match self {
            Self::Files { workspace, names } => {
                for place in names.iter().take(MAX_BESIDE) {
                    // Nobody asked for the others, so their mistakes don't matter.
                    let Ok(file) = workspace.open_file("package", place) else {
                        continue;
                    };
                    let Ok(package) = Package::open(file, endings) else {
                        continue;
                    };
                    let about = package.description;
                    if about.name != *name || about.version != *version {
                        continue;
                    }
                    let file = workspace.open_file("package", place)?;
                    if file.metadata().map_err(Error::failed)?.len() > max {
                        return Err(too_much(place));
                    }
                    let bytes = packages::read(file);
                    let bytes = bytes.map_err(|error| in_package(error, place))?;
                    let offer = Offer::new(bytes, None, place.clone(), endings)?;
                    return Ok(Some(offer).filter(|offer| offer.is(name, version)));
                }
                Ok(None)
            }
            Self::Repository { source } => {
                let file = package_file(name);
                let Some(entry) = source.entry(&file) else {
                    return Ok(None);
                };
                if matches!(entry.kind, Kind::File { bytes, .. } if bytes > max) {
                    return Err(too_much(&source.address));
                }
                let bytes = source.read(&[entry], MAX_BYTES)?.pop().unwrap_or_default();
                let place = format!("{}/{file}", &*source.address);
                // That address has the versions of another package, so it is not that of this one.
                let offer = Offer::new(bytes, None, place, endings)?;
                Ok(Some(offer).filter(|offer| offer.is(name, version)))
            }
        }
    }
}

fn too_much(place: &str) -> Error {
    Error::Failed {
        message: format!(
            "the package and those that it needs have more than {} MiB together",
            MAX_TOTAL_BYTES >> 20
        ),
        file: Some(place.into()),
        line: None,
        fix: Some("install those that it needs first, one at a time".into()),
    }
}

/// The files of a project at a tag.
struct Repository {
    address: Address,
    fetched: Fetched,
    entries: Vec<Entry>,
}

impl Repository {
    fn entry(&self, path: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.path == path)
    }

    /// The contents of files with up to so many bytes together.
    fn read(&self, files: &[&Entry], max: u64) -> Result<Vec<Vec<u8>>, Error> {
        let mut total = 0u64;
        for file in files {
            match file.kind {
                Kind::File { bytes, .. } => total = total.saturating_add(bytes),
                Kind::Link | Kind::Repository => return Err(self.not_a_file(&file.path)),
            }
        }
        if total > max {
            return Err(self.failed(
                None,
                format!("the package would have more than {} MiB", max >> 20),
                "ask its author to make it smaller, or to split it",
            ));
        }
        let contents = self.fetched.read(files);
        let contents = contents.map_err(|problem| in_repository(&self.address, problem))?;
        let mut all = files.iter().zip(&contents);
        if let Some((file, _)) = all.find(|(_, content)| content.starts_with(LFS)) {
            return Err(self.failed(
                Some(&file.path),
                "is not in the repository itself, but in Git LFS, which is not supported".into(),
                "ask the author for a .package file, or to keep it in Git without LFS",
            ));
        }
        Ok(contents)
    }

    fn not_a_file(&self, path: &str) -> Error {
        let message = "is a link or another repository, which are not followed".into();
        self.failed(Some(path), message, "ask the author to put the files there")
    }

    fn failed(&self, path: Option<&str>, message: String, fix: &str) -> Error {
        let address = &*self.address;
        // A stranger chose the path, which can be long.
        let path = path.map(|path| path.chars().take(200).collect::<String>());
        Error::Failed {
            message,
            file: Some(match path {
                Some(path) => format!("{address}/{}", path.escape_debug()),
                None => address.into(),
            }),
            line: None,
            fix: Some(fix.into()),
        }
    }

    /// Packs the project as `build-package` does.
    fn build(&self, tag: &str, endings: &[&str]) -> Result<Vec<u8>, Error> {
        let in_source = |error| Error::from(in_package(error, &self.address));
        let in_folders = |path: &str| {
            let first = path.split('/').next().unwrap_or_default();
            FOLDERS.contains(&first)
        };
        for entry in &self.entries {
            if !matches!(entry.kind, Kind::File { .. }) && in_folders(&entry.path) {
                return Err(self.not_a_file(&entry.path));
            }
        }
        if self.entry("isotope.toml").is_none() {
            return Err(self.failed(
                None,
                format!("has no Isotope project at the tag {tag}"),
                "if the project is in a folder there, add it to the address, such as #my-project",
            ));
        }
        let entries: HashMap<&str, &Entry> = self
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry))
            .collect();
        let (names, _) = packages::choose(entries.keys().copied(), endings).map_err(in_source)?;
        let files: Vec<_> = names.iter().map(|name| entries[name.as_str()]).collect();
        let is_large = |file: &&&Entry| matches!(file.kind, Kind::File { bytes, .. } if bytes > MAX_FILE_BYTES as u64);
        if let Some(file) = files.iter().find(is_large) {
            let message = format!("is larger than {} MiB", MAX_FILE_BYTES >> 20);
            let fix = "ask the author to make it smaller";
            return Err(self.failed(Some(&file.path), message, fix));
        }
        let contents = self.read(&files, MAX_BYTES)?;
        let files: Vec<(Name, Vec<u8>)> = names.into_iter().zip(contents).collect();
        packages::build_from(files, endings).map_err(in_source)
    }
}

fn in_repository(address: &Address, problem: Problem) -> Error {
    Error::Failed {
        message: problem.message,
        file: Some(address.to_string()),
        line: None,
        fix: Some(problem.fix),
    }
}

/// The error doesn't repeat the address, because it may hold a password.
fn read_address(text: &str) -> Result<Address, Error> {
    Address::typed(text).ok_or_else(|| wrong("package", Address::EXPECTED, "something else"))
}

fn from_repository(
    package: &str,
    version: Option<&str>,
    endings: &[&str],
) -> Result<(Offer, Shelf<'static>), Error> {
    let address = read_address(package)?;
    let wanted = match version.map(|text| (text, Version::new(text))) {
        Some((_, Some(version))) => Some(version),
        Some((text, None)) => {
            let found = format!("{:?}", text.chars().take(60).collect::<String>());
            return Err(wrong("version", "three numbers such as 1.0.0", &found));
        }
        None => None,
    };
    let start = Instant::now();
    let mut git = Git {
        time_limit: TIME,
        ..Git::default()
    };
    let tags = tags(&git, &address)?;
    git.time_limit = TIME.saturating_sub(start.elapsed());
    let Some((tag, version)) =
        wanted.and_then(|version| Some((find_tag(&tags, &address, &version)?, version)))
    else {
        let versions = sorted(&tags, &address);
        let shown = versions.iter().take(10).map(|version| &**version);
        let shown = shown.collect::<Vec<_>>().join(", ");
        let found = version.map_or("nothing".into(), |version| {
            format!("{version}, which the repository has no tag for")
        });
        let expected = match shown.is_empty() {
            true => "a version, but the repository has no tags such as v1.0.0".into(),
            false => format!("one of the versions of the package: {shown}"),
        };
        return Err(wrong("version", &expected, &found));
    };
    let fetched = git.fetch(address.repository(), &tag);
    let fetched = fetched.map_err(|problem| in_repository(&address, problem))?;
    let entries = fetched.entries(address.folder());
    let entries = entries.map_err(|problem| in_repository(&address, problem))?;
    let source = Repository {
        address,
        fetched,
        entries,
    };
    let bytes = source.build(&tag, endings)?;
    let address = &source.address;
    let offer = Offer::new(bytes, Some(address), address.to_string(), endings)?;
    if offer.about.version != version {
        let message = format!(
            "calls itself version {} at the tag {tag}",
            &*offer.about.version
        );
        let fix = "choose another version, or ask its author to repair the tag";
        return Err(source.failed(None, message, fix));
    }
    Ok((offer, Shelf::Repository { source }))
}

fn tags(git: &Git, address: &Address) -> Result<Vec<String>, Error> {
    let tags = git.tags(address.repository());
    tags.map_err(|problem| in_repository(address, problem))
}

/// A repository with several packages can give each its own tags, which start with its
/// folder.
fn find_tag(tags: &[String], address: &Address, version: &Version) -> Option<String> {
    let version = &**version;
    let mut names = Vec::new();
    if let Some(folder) = address.folder() {
        names.extend([
            format!("{folder}/v{version}"),
            format!("{folder}/{version}"),
        ]);
    }
    names.extend([format!("v{version}"), version.to_string()]);
    names.into_iter().find(|name| tags.contains(name))
}

/// The newest version first.
fn sorted(tags: &[String], address: &Address) -> Vec<Version> {
    let own = address.folder().map(|folder| format!("{folder}/"));
    let mut versions: Vec<Version> = Vec::new();
    for tag in tags {
        let inside = own.as_ref().and_then(|own| tag.strip_prefix(own.as_str()));
        let name = inside.unwrap_or(tag);
        versions.extend(Version::new(name.strip_prefix('v').unwrap_or(name)));
    }
    versions.sort_by_key(|version| {
        let numbers = version.split('.').map(|number| number.parse::<u32>().ok());
        std::cmp::Reverse(numbers.collect::<Vec<_>>())
    });
    versions.dedup();
    versions
}

/// The versions that a repository has tags for, the newest first.
pub fn versions(package: &str) -> Result<Vec<Version>, Error> {
    let address = read_address(package)?;
    let versions = sorted(&tags(&Git::default(), &address)?, &address);
    if versions.is_empty() {
        let problem = Problem {
            message: "the repository has no versions".into(),
            fix: "ask its author to add a tag such as v1.0.0".into(),
        };
        return Err(in_repository(&address, problem));
    }
    Ok(versions)
}
