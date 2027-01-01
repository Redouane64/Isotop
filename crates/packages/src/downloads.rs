// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The games that this person downloaded from servers, in a folder that several programs
//! share. Every name in it is a checksum, so no server chooses where something goes.

use std::error::Error;
use std::fmt;
use std::fs::{self, File, TryLockError};
use std::io::{self, ErrorKind, Seek, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use project::Rule;
use sha2::{Digest, Sha256};

use crate::MAX_BYTES;
use crate::installed::{Sha256Rule, add_up, to_hex};

/// For the whole folder. Then what was not used for the longest time has to go.
const MAX_FOLDER_BYTES: u64 = 4 << 30;
const PART: &str = "part";

#[derive(Clone, Debug)]
pub struct Downloads {
    folder: PathBuf,
    max: u64,
}

impl Downloads {
    /// The folder need not exist yet.
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            max: MAX_FOLDER_BYTES,
        }
    }

    /// Those of this person. `None` if the system does not say where they belong.
    pub fn usual() -> Option<Self> {
        Some(Self::new(project::cache_folder()?.join("downloads")))
    }

    fn place(&self, sha256: &[u8; 32]) -> PathBuf {
        self.folder.join(to_hex(sha256))
    }

    /// The complete file, open at its start. Reads all of it to check that it still is
    /// what was downloaded, and deletes it if not.
    pub fn find(&self, sha256: &[u8; 32]) -> Option<File> {
        let path = self.place(sha256);
        if !fs::symlink_metadata(&path).ok()?.is_file() {
            return None;
        }
        let mut file = File::open(&path).ok()?;
        if add_up(&file).ok()?.finalize()[..] != sha256[..] {
            drop(file);
            let _ = fs::remove_file(&path);
            return None;
        }
        // Without it, the file only has to go earlier. Windows wants the right to write.
        let writable = File::options().write(true).open(&path);
        let _ = writable.and_then(|file| file.set_modified(SystemTime::now()));
        file.rewind().ok()?;
        Some(file)
    }

    /// Starts a download of `size` bytes, or goes on with what an earlier one left, which
    /// it reads to add it up. Deletes other downloads if the folder gets too large.
    ///
    /// Call [`find`](Self::find) first. Fails with [`ErrorKind::ResourceBusy`] while
    /// another program downloads the same, and with [`ErrorKind::AlreadyExists`] if one
    /// has just finished, so that `find` has it now.
    pub fn start(&self, sha256: &[u8; 32], size: u64) -> io::Result<Partial> {
        let most = self.max.min(MAX_BYTES);
        if size > most {
            let message = format!("the download is larger than {most} bytes");
            return Err(io::Error::new(ErrorKind::FileTooLarge, message));
        }
        fs::create_dir_all(&self.folder)?;
        let whole = self.place(sha256);
        let path = whole.with_extension(PART);
        let check_missing = || match fs::symlink_metadata(&whole).is_ok() {
            true => {
                let message = format!("{} is there already", whole.display());
                Err(io::Error::new(ErrorKind::AlreadyExists, message))
            }
            false => Ok(()),
        };
        check_missing()?;
        let mut options = File::options();
        options.read(true).write(true);
        let file = match fs::symlink_metadata(&path) {
            Ok(found) if found.is_file() => options.open(&path)?,
            Ok(_) => {
                let message = format!("{} is not a file", path.display());
                return Err(io::Error::new(ErrorKind::InvalidInput, message));
            }
            // This never follows a link that is there by now.
            Err(error) if error.kind() == ErrorKind::NotFound => {
                options.create_new(true).open(&path)?
            }
            Err(error) => return Err(error),
        };
        file.try_lock().map_err(|error| match error {
            TryLockError::WouldBlock => {
                let message = "another program is downloading this game";
                io::Error::new(ErrorKind::ResourceBusy, message)
            }
            TryLockError::Error(error) => error,
        })?;
        // The other program can have finished after the file was opened here. Then this is
        // the finished file, which nobody may change.
        check_missing()?;
        self.make_room(&path, size)?;

        if file.metadata()?.len() > size {
            file.set_len(0)?;
        }
        let hash = add_up(&file)?;
        Ok(Partial {
            len: file.metadata()?.len(),
            downloads: self.clone(),
            sha256: *sha256,
            size,
            hash,
            file,
            path,
        })
    }

    /// Deletes files until there is room for `size` bytes, but not `own`, which is to
    /// become that large.
    fn make_room(&self, own: &Path, size: u64) -> io::Result<()> {
        let mut files = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            let entry = entry?;
            let name = entry.file_name();
            let name = name.to_str().unwrap_or_default();
            let name = name.strip_suffix(".part").unwrap_or(name);
            // Of a link, this is the link itself.
            let found = match Sha256Rule::allows(name) && entry.path() != own {
                true => entry.metadata(),
                false => continue,
            };
            // Another program can delete files too.
            if let Ok(found) = found
                && found.is_file()
            {
                files.push((found.modified()?, found.len(), entry.path()));
            }
        }
        files.sort();
        let mut total = files.iter().map(|(_, length, _)| length).sum::<u64>() + size;
        for (_, length, path) in files {
            if total <= self.max {
                return Ok(());
            }
            if delete_unused(&path).is_ok() {
                total -= length;
            }
        }
        match total <= self.max {
            true => Ok(()),
            false => {
                let message = "other programs use the space for downloads";
                Err(io::Error::new(ErrorKind::StorageFull, message))
            }
        }
    }
}

/// Fails if a program is downloading it.
fn delete_unused(path: &Path) -> io::Result<()> {
    if path.extension().is_some_and(|ending| ending == PART) {
        let file = File::open(path)?;
        file.try_lock()?;
        return fs::remove_file(path);
    }
    fs::remove_file(path)
}

/// A download that is not complete. Its file always holds the start of the whole, and
/// stays when this is dropped. No other program can write to it until then.
#[derive(Debug)]
pub struct Partial {
    downloads: Downloads,
    sha256: [u8; 32],
    size: u64,
    len: u64,
    /// Of what is there.
    hash: Sha256,
    file: File,
    path: PathBuf,
}

impl Partial {
    /// How many bytes are there, so where to go on.
    #[expect(clippy::len_without_is_empty, reason = "nobody needs it")]
    pub fn len(&self) -> u64 {
        self.len
    }

    /// Adds the next bytes. After an error, it is as before.
    pub fn add(&mut self, bytes: &[u8]) -> io::Result<()> {
        let len = self.len + bytes.len() as u64;
        if len > self.size {
            let message = format!("the download has more than its {} bytes", self.size);
            return Err(io::Error::new(ErrorKind::InvalidData, message));
        }
        if let Err(error) = self.file.write_all(bytes) {
            // A full disk can have taken some of them.
            self.file.set_len(self.len)?;
            self.file.seek(io::SeekFrom::Start(self.len))?;
            return Err(error);
        }
        self.hash.update(bytes);
        self.len = len;
        Ok(())
    }

    /// Checks the whole file, and returns it as [`Downloads::find`] does.
    pub fn finish(self) -> Result<File, FinishError> {
        if self.len != self.size {
            return Err(FinishError::Incomplete);
        }
        if self.hash.finalize()[..] != self.sha256[..] {
            // Empty, it does no harm if it can't be deleted.
            let emptied = self.file.set_len(0);
            fs::remove_file(&self.path).or(emptied)?;
            return Err(FinishError::WrongChecksum);
        }
        self.file.sync_all()?;
        // Still locked, so that nobody goes on with it under its old name.
        fs::rename(&self.path, self.downloads.place(&self.sha256))?;
        // On Windows, nobody can read a file that is locked.
        drop(self.file);
        // Reads what is really there, whatever other programs did to the folder.
        let found = self.downloads.find(&self.sha256);
        found.ok_or_else(|| io::Error::other("the finished download was changed").into())
    }
}

/// Why a download could not be finished.
#[derive(Debug)]
pub enum FinishError {
    /// Bytes are missing. What is there stays.
    Incomplete,
    /// These are not the bytes that were asked for, so all of them are deleted. The wrong
    /// ones can be from an earlier server, so it is worth to try once more.
    WrongChecksum,
    Io(io::Error),
}

impl fmt::Display for FinishError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Incomplete => write!(f, "the download is not complete"),
            Self::WrongChecksum => write!(f, "the download has the wrong checksum"),
            Self::Io(error) => error.fmt(f),
        }
    }
}

impl Error for FinishError {}

impl From<io::Error> for FinishError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::time::Duration;

    /// A folder that is deleted afterwards.
    struct Temp(Downloads);

    impl Temp {
        fn new(test: &str) -> Self {
            let name = format!("isotope-downloads-{}-{test}", std::process::id());
            Self(Downloads::new(std::env::temp_dir().join(name)))
        }

        fn download(&self, bytes: &[u8]) -> Result<File, FinishError> {
            let mut partial = self.0.start(&sum(bytes), bytes.len() as u64)?;
            partial.add(&bytes[partial.len() as usize..])?;
            partial.finish()
        }

        /// How many bytes this download has, complete or not.
        fn size(&self, bytes: &[u8], ending: &str) -> Option<u64> {
            let path = self.0.place(&sum(bytes)).with_extension(ending);
            Some(fs::metadata(path).ok()?.len())
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0.folder);
        }
    }

    fn sum(bytes: &[u8]) -> [u8; 32] {
        Sha256::digest(bytes).into()
    }

    fn read(mut file: File) -> Vec<u8> {
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn an_interrupted_download_goes_on() {
        let temp = Temp::new("goes-on");
        let (game, id) = (b"a whole game", sum(b"a whole game"));
        assert!(temp.0.find(&id).is_none());
        let mut partial = temp.0.start(&id, 12).unwrap();
        partial.add(b"a wh").unwrap();
        // Another program that wants the same has to wait.
        let error = temp.0.start(&id, 12).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ResourceBusy);
        assert!(matches!(partial.finish(), Err(FinishError::Incomplete)));
        assert!(temp.0.find(&id).is_none());

        let mut partial = temp.0.start(&id, 12).unwrap();
        assert_eq!(partial.len(), 4);
        partial.add(b"ole ").unwrap();
        assert!(partial.add(b"game and more").is_err());
        partial.add(b"game").unwrap();
        assert_eq!(read(partial.finish().unwrap()), game);
        assert_eq!(read(temp.0.find(&id).unwrap()), game);
        assert_eq!(temp.size(game, PART), None);
        let error = temp.0.start(&id, 12).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::AlreadyExists);
    }

    #[test]
    fn wrong_bytes_are_never_kept() {
        let temp = Temp::new("wrong");
        let (game, id) = (b"honest", sum(b"honest"));
        // A server that names the checksum of another one's game.
        temp.0.start(&id, 6).unwrap().add(b"evil").unwrap();
        assert!(matches!(
            temp.download(game),
            Err(FinishError::WrongChecksum)
        ));
        assert_eq!(temp.size(game, PART), None);
        assert_eq!(read(temp.download(game).unwrap()), game);

        // Later, the disk damages the file.
        fs::write(temp.0.place(&id), b"hones!").unwrap();
        assert!(temp.0.find(&id).is_none());
        assert_eq!(temp.size(game, ""), None);
        temp.download(game).unwrap();

        // More than there can be, from a server that lied about the size.
        let mut partial = temp.0.start(&sum(b"small"), 100).unwrap();
        partial.add(&[1; 100]).unwrap();
        drop(partial);
        assert_eq!(temp.0.start(&sum(b"small"), 5).unwrap().len(), 0);
        let error = temp.0.start(&id, MAX_BYTES + 1).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::FileTooLarge);
    }

    #[test]
    fn what_was_not_used_for_long_makes_room() {
        let mut temp = Temp::new("room");
        temp.0.max = 100;
        let games = [[1; 30], [2; 30], [3; 30]];
        let age = |path: &Path, hours: u64| {
            let file = File::options().write(true).open(path).unwrap();
            let time = SystemTime::now() - Duration::from_secs(hours * 3600);
            file.set_modified(time).unwrap();
        };
        // Files that this never made, as long ago as can be.
        let name = to_hex(&sum(b"foreign"));
        let foreign = [
            "notes.txt".into(),
            format!("{name}.txt"),
            format!("{name}0"),
            format!("{name}.part.part"),
            name[1..].into(),
        ];
        fs::create_dir_all(temp.0.folder.join(to_hex(&sum(b"folder")))).unwrap();
        for name in &foreign {
            fs::write(temp.0.folder.join(name), [0; 200]).unwrap();
            age(&temp.0.folder.join(name), 9);
        }
        temp.download(&games[0]).unwrap();
        temp.download(&games[1]).unwrap();
        let mut part = temp.0.start(&sum(&games[2]), 30).unwrap();
        part.add(&games[2][..20]).unwrap();
        for (path, hours) in [
            (temp.0.place(&sum(&games[0])), 3),
            (temp.0.place(&sum(&games[1])), 2),
            (part.path.clone(), 4),
        ] {
            age(&path, hours);
        }
        // Using it makes it the newest. The oldest is in use, so the second goes.
        temp.0.find(&sum(&games[0])).unwrap();
        temp.download(&[4; 40]).unwrap();
        let sizes = || games.map(|game| temp.size(&game, "").or(temp.size(&game, PART)));
        assert_eq!(sizes(), [Some(30), None, Some(20)]);
        // There is no room for this while the other goes on.
        let error = temp.0.start(&sum(&[5; 90]), 90).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::StorageFull);
        assert_eq!(sizes(), [None, None, Some(20)]);
        drop(part);
        temp.download(&[5; 90]).unwrap();
        assert_eq!(sizes(), [None; 3]);
        for name in &foreign {
            assert!(temp.0.folder.join(name).exists(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        use std::os::unix::fs::symlink;
        let mut temp = Temp::new("links");
        temp.0.max = 100;
        let (game, id) = (b"game", sum(b"game"));
        fs::create_dir_all(&temp.0.folder).unwrap();
        let outside = temp.0.folder.join("outside");
        fs::write(&outside, game).unwrap();
        let whole = temp.0.place(&id);
        let part = whole.with_extension(PART);
        symlink(&outside, &whole).unwrap();
        assert!(temp.0.find(&id).is_none());
        assert!(temp.download(game).is_err());
        fs::remove_file(&whole).unwrap();
        for target in [&outside, &temp.0.folder.join("missing")] {
            symlink(target, &part).unwrap();
            assert!(temp.download(game).is_err());
            // Making room leaves it alone too.
            temp.download(&[1; 100]).unwrap();
            fs::remove_file(temp.0.place(&sum(&[1; 100]))).unwrap();
            assert!(part.is_symlink());
            fs::remove_file(&part).unwrap();
        }
        assert_eq!(fs::read(&outside).unwrap(), game);
        assert!(!temp.0.folder.join("missing").exists());
    }
}
