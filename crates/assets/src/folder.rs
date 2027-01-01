// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use cap_std::ambient_authority;
use cap_std::fs::{Dir, DirEntry};

use crate::live::lock;
use crate::source::{read_open, reason, too_many};
use crate::{Entry, EntryKind, Error, Name, Source, Stamp};

/// A second change within this time can leave the date of a folder as it is: some systems
/// count in steps of 2 seconds.
const SETTLED: Duration = Duration::from_secs(3);

/// A folder of loose files, such as a project. It can come from a stranger:
/// nothing outside it is read, not even through a link inside it. This also holds
/// while another program swaps files for links. Only the folder itself has to
/// stay where it is.
///
/// Reading takes two steps. [`find`](Self::find) follows links to a place, and
/// [`open_file`](Self::open_file) or [`dir`](Self::dir) then open that place. If
/// it has become a link in between, they refuse to leave the folder.
#[derive(Clone)]
pub struct Folder {
    path: PathBuf,
    /// The names in each folder inside that was looked at, for all copies of this.
    listings: Arc<Mutex<HashMap<PathBuf, Listing>>>,
}

struct Listing {
    /// The date of the folder. It is another one after a file came, went or was renamed.
    changed: SystemTime,
    names: HashSet<OsString>,
}

impl Folder {
    pub fn open(path: &Path) -> io::Result<Self> {
        // Without links, so that other paths can be compared with it.
        Ok(Self {
            path: path.canonicalize()?,
            listings: Arc::default(),
        })
    }

    /// Where it is, without links.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// For everything else that is done inside. No path leads out of it. Windows
    /// can't rename or delete the folder while this exists.
    pub fn dir(&self) -> io::Result<Dir> {
        Dir::open_ambient_dir(&self.path, ambient_authority())
    }

    /// Follows links, and returns where a file or folder is, from this folder.
    /// `Dir` alone would refuse links with a full path, as all junctions on
    /// Windows are.
    pub fn find(&self, path: &str) -> Result<PathBuf, Error> {
        let found = self.path.join(path).canonicalize();
        let found = found.map_err(|error| reason(&error))?;
        let inside = found.strip_prefix(&self.path).map_err(|_| {
            let message = "is a link to somewhere outside its folder";
            Error::Other(message.into())
        })?;
        Ok(match inside.as_os_str().is_empty() {
            true => ".".into(),
            false => inside.into(),
        })
    }

    /// Opens a file for reading. `place` comes from [`find`](Self::find).
    pub fn open_file(&self, place: &Path) -> Result<File, Error> {
        let fail = |error: io::Error| reason(&error);
        let dir = self.dir().map_err(fail)?;
        let no_file = || Err(Error::Other("is not a file".into()));
        // Opening a pipe or a device could wait forever.
        if !dir.metadata(place).map_err(fail)?.is_file() {
            return no_file();
        }
        let file = dir.open(place).map_err(fail)?.into_std();
        match file.metadata().map_err(fail)?.is_file() {
            true => Ok(file),
            false => no_file(),
        }
    }

    /// Finds a file and reads it. Fails if it is larger than `max` bytes.
    pub fn read_path(&self, path: &str, max: usize) -> Result<Vec<u8>, Error> {
        read_open(self.open_file(&self.find(path)?)?, max)
    }

    fn find_name(&self, name: &Name) -> Result<PathBuf, Error> {
        let found = self.find(name.as_str())?;
        match self.is_spelled_so(name).map_err(|error| reason(&error))? {
            true => Ok(found),
            false => Err(Error::Missing),
        }
    }

    /// Windows and macOS also find `Brick.PNG` by the name `brick.png`. A game made
    /// there would then miss it on Linux, so it is missing everywhere.
    fn is_spelled_so(&self, name: &Name) -> io::Result<bool> {
        let mut path = self.path.clone();
        for part in name.as_str().split('/') {
            if !self.has_entry(&path, part.as_ref())? {
                return Ok(false);
            }
            path.push(part);
        }
        Ok(true)
    }

    /// Lists a folder only if it has changed, because it can hold thousands of files, and
    /// each of them asks.
    fn has_entry(&self, folder: &Path, name: &OsStr) -> io::Result<bool> {
        let mut listings = lock(&self.listings);
        let now = SystemTime::now();
        // Before listing, so that a change in between is noticed.
        let changed = fs::metadata(folder)?.modified()?;
        // One without the name may only be too old.
        if let Some(kept) = listings.get(folder)
            && kept.changed == changed
            && kept.names.contains(name)
        {
            return Ok(true);
        }
        // What is inside can have been swapped for another folder with the same date.
        listings.retain(|other, _| !other.starts_with(folder));
        let entries = fs::read_dir(folder)?;
        let names: io::Result<HashSet<_>> = entries.map(|entry| Ok(entry?.file_name())).collect();
        let names = names?;
        let found = names.contains(name);
        if now.duration_since(changed).is_ok_and(|age| age >= SETTLED) {
            listings.insert(folder.into(), Listing { changed, names });
        }
        Ok(found)
    }

    fn kind(&self, dir: &Dir, entry: &DirEntry, path: &str) -> io::Result<EntryKind> {
        let kind = entry.file_type()?;
        let is_link_to_file = || {
            let place = Name::new(path).and_then(|name| self.find_name(&name));
            place.is_ok_and(|place| dir.is_file(place))
        };
        Ok(if kind.is_dir() {
            EntryKind::Folder
        } else if kind.is_file() || kind.is_symlink() && is_link_to_file() {
            EntryKind::File
        } else {
            EntryKind::Other
        })
    }
}

impl Source for Folder {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        read_open(self.open_file(&self.find_name(name)?)?, max)
    }

    fn stamp(&self, name: &Name) -> Option<Stamp> {
        let found = fs::metadata(self.path.join(name.as_str())).ok()?;
        Some((found.modified().ok()?, found.len()))
    }

    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, Error> {
        let fail = |error: io::Error| reason(&error);
        let place = self.find_name(folder)?;
        let dir = self.dir().map_err(fail)?;
        if !dir.metadata(&place).map_err(fail)?.is_dir() {
            return Err(Error::Other("is not a folder".into()));
        }
        let mut entries = Vec::new();
        for entry in dir.read_dir(&place).map_err(fail)? {
            let entry = entry.map_err(fail)?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            if entries.len() == max {
                return Err(too_many(max));
            }
            let kind = self.kind(&dir, &entry, &format!("{folder}/{name}"));
            let kind = kind.map_err(fail)?;
            entries.push(Entry { name, kind });
        }
        Ok(entries)
    }

    fn real_name(&self, name: &Name) -> Option<String> {
        let mut real = Vec::new();
        for part in name.as_str().split('/') {
            // A link may lead out, and what is there is nobody's business.
            let folder = self.path.join(self.find(&real.join("/")).ok()?);
            let entries = fs::read_dir(folder).ok()?.flatten();
            let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
            let lower = part.to_lowercase();
            let similar: Vec<_> = names.filter(|own| own.to_lowercase() == lower).collect();
            let exact = similar.iter().find(|own| *own == part);
            let own = exact.or(similar.iter().min())?;
            real.push(own.clone());
        }
        let real = real.join("/");
        (real != name.as_str()).then_some(real)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::os::unix::fs::symlink;

    /// Asks `has_entry`, because `find` already misses what is gone on some systems.
    #[test]
    fn names_are_kept_only_until_their_folder_changes() {
        let name = format!("isotope-listing-{}", std::process::id());
        let temp = std::env::temp_dir().join(name);
        fs::create_dir_all(&temp).unwrap();
        fs::write(temp.join("a"), "").unwrap();
        let folder = Folder::open(&temp).unwrap();
        let has = |name: &str| folder.has_entry(folder.path(), name.as_ref()).unwrap();
        let is_kept = || lock(&folder.listings).contains_key(folder.path());

        // Another change could follow without another date.
        assert!(has("a"));
        assert!(!is_kept());
        std::thread::sleep(SETTLED + Duration::from_millis(100));
        assert!(has("a"));
        assert!(is_kept());
        assert!(!has("A"));

        fs::rename(temp.join("a"), temp.join("b")).unwrap();
        assert!(!has("a"));
        assert!(has("b"));

        // As if the folder had got no new date.
        let changed = fs::metadata(&temp).unwrap().modified().unwrap();
        let names = HashSet::new();
        lock(&folder.listings).insert(folder.path().into(), Listing { changed, names });
        assert!(has("b"));
        fs::remove_dir_all(&temp).unwrap();
    }

    /// Swaps things between the two steps, as a program that waits for the moment.
    #[cfg(unix)]
    #[test]
    fn what_becomes_a_link_after_the_check_is_not_followed() {
        let name = format!("isotope-swapped-{}", std::process::id());
        let temp = std::env::temp_dir().join(name);
        let (project, outside) = (temp.join("game"), temp.join("outside"));
        fs::create_dir_all(project.join("textures")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(project.join("textures/a"), "own").unwrap();
        fs::write(outside.join("a"), "secret").unwrap();
        let folder = Folder::open(&project).unwrap();

        let place = folder.find("textures/a").unwrap();
        read_open(folder.open_file(&place).unwrap(), 9).unwrap();
        fs::remove_file(project.join("textures/a")).unwrap();
        for target in [&outside.join("a"), Path::new("../../outside/a")] {
            symlink(target, project.join("textures/a")).unwrap();
            assert!(folder.open_file(&place).is_err(), "{target:?}");
            fs::remove_file(project.join("textures/a")).unwrap();
        }
        fs::remove_dir(project.join("textures")).unwrap();
        symlink(&outside, project.join("textures")).unwrap();
        assert!(folder.open_file(&place).is_err());
        assert!(folder.dir().unwrap().read_dir("textures").is_err());
        fs::remove_dir_all(&temp).unwrap();
    }
}
