// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Keeps the bans in a file, so that they last over a restart.
//!
//! Addresses are personal data. They belong nowhere else, above all not into the log.

use game_server::Ban;
use net_api::limit::owner;
use project::SettingsFile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const HEADER: &str = "\
# Who can't play on this server, and until when, in seconds since the start of 1970.
# The server changes this file. Stop it before you do.

";

/// It belongs to whoever runs the server.
pub struct Bans {
    folder: PathBuf,
    /// By owner. Those that have ended stay until the next change.
    all: BTreeMap<IpAddr, Entry>,
    /// Changes that could not be written yet. The next one tries them again.
    unwritten: BTreeMap<IpAddr, Option<Entry>>,
}

#[derive(Clone)]
pub struct Entry {
    /// `None` is forever.
    pub until: Option<SystemTime>,
    /// Why, for whoever runs the server.
    pub reason: String,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
struct File {
    bans: Vec<Line>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Line {
    address: IpAddr,
    /// Seconds since the start of 1970.
    until: Option<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    reason: String,
}

impl SettingsFile for File {
    const FILE: &str = "bans.toml";
    const MAX_BYTES: usize = 256 * 1024;
}

/// What is wrong with the file.
pub fn error(message: impl fmt::Display) -> project::Error {
    project::Error {
        file: File::FILE.into(),
        line: None,
        message: message.to_string(),
        fix: None,
    }
}

impl Bans {
    /// Those in the file in this folder, if there is one.
    pub fn open(folder: &Path) -> Result<Self, project::Error> {
        let folder = folder.to_path_buf();
        let all = read(&folder)?;
        let unwritten = BTreeMap::new();
        Ok(Self {
            folder,
            all,
            unwritten,
        })
    }

    /// For the server.
    pub fn list(&self) -> Vec<Ban> {
        let bans = self.all.iter();
        let bans = bans.map(|(&address, entry)| Ban {
            address,
            until: entry.until,
        });
        bans.collect()
    }

    pub fn get(&self, address: IpAddr) -> Option<&Entry> {
        let address = owner(address);
        let unwritten = self.unwritten.get(&address);
        unwritten.map_or_else(|| self.all.get(&address), Option::as_ref)
    }

    /// Bans an address, or with `None` lets it play again. Another server can have the same
    /// file, so what is in it now stays. After an error, the next change writes this one
    /// too.
    pub fn change(&mut self, address: IpAddr, entry: Option<Entry>) -> Result<(), project::Error> {
        self.unwritten.insert(owner(address), entry);
        let _lock = project::lock_folder(&self.folder);
        let mut all = read(&self.folder)?;
        for (&address, entry) in &self.unwritten {
            match entry {
                Some(entry) => all.insert(address, entry.clone()),
                None => all.remove(&address),
            };
        }
        write(&self.folder, &all)?;
        self.all = all;
        self.unwritten.clear();
        Ok(())
    }
}

/// Without the bans that have ended.
fn read(folder: &Path) -> Result<BTreeMap<IpAddr, Entry>, project::Error> {
    let path = folder.join(File::FILE);
    let bytes = match assets::read_file(&path, File::MAX_BYTES) {
        Err(assets::Error::Missing) => return Ok(BTreeMap::new()),
        found => found.map_err(error)?,
    };
    let file: File = project::parse(&bytes)?;
    let mut all = BTreeMap::new();
    for line in file.bans {
        let until = match line.until.map(Duration::from_secs) {
            Some(seconds) => {
                let until = SystemTime::UNIX_EPOCH.checked_add(seconds);
                Some(until.ok_or_else(|| error("a ban ends too late"))?)
            }
            None => None,
        };
        let entry = Entry {
            until,
            reason: line.reason,
        };
        if until.is_none_or(|until| until > SystemTime::now()) {
            all.insert(owner(line.address), entry);
        }
    }
    Ok(all)
}

fn write(folder: &Path, all: &BTreeMap<IpAddr, Entry>) -> Result<(), project::Error> {
    let bans = all.iter().map(|(&address, entry)| Line {
        address,
        until: entry.until.map(|until| {
            let seconds = until.duration_since(SystemTime::UNIX_EPOCH);
            seconds.unwrap_or_default().as_secs()
        }),
        reason: entry.reason.clone(),
    });
    let file = File {
        bans: bans.collect(),
    };
    let text = toml_edit::ser::to_string_pretty(&file).map_err(error)?;
    let text = format!("{HEADER}{text}");
    // It could not be read again.
    if text.len() > File::MAX_BYTES {
        return Err(error("there is no room for more bans"));
    }
    let written = project::replace_private_file(&folder.join(File::FILE), text.as_bytes());
    written.map_err(|why| error(format!("cannot be written: {why}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("isotope-bans-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn write(&self, text: &str) {
            fs::write(self.0.join("bans.toml"), text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry(seconds: Option<u64>, reason: &str) -> Option<Entry> {
        Some(Entry {
            until: seconds.map(|s| SystemTime::now() + Duration::from_secs(s)),
            reason: reason.into(),
        })
    }

    fn address(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn bans_are_there_after_a_restart_until_they_end() {
        let folder = Folder::new("restart");
        let mut bans = Bans::open(&folder.0).unwrap();
        let reason = "said \"no\" \\ '''twice''' # [x]";
        bans.change(address("192.0.2.1"), entry(None, reason))
            .unwrap();
        bans.change(address("2001:db8::1"), entry(Some(1000), ""))
            .unwrap();
        bans.change(address("192.0.2.2"), entry(Some(0), "over"))
            .unwrap();
        bans.change(address("192.0.2.3"), entry(None, "")).unwrap();
        bans.change(address("192.0.2.3"), None).unwrap();

        let again = Bans::open(&folder.0).unwrap();
        let list = again.list();
        let addresses: Vec<IpAddr> = list.iter().map(|ban| ban.address).collect();
        assert_eq!(addresses, ["192.0.2.1", "2001:db8::"].map(address));
        assert_eq!(list[0].until, None);
        let left = list[1].until.unwrap().duration_since(SystemTime::now());
        assert!((990..=1000).contains(&left.unwrap().as_secs()));
        assert_eq!(again.get(address("192.0.2.1")).unwrap().reason, reason);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let file = fs::metadata(folder.0.join("bans.toml")).unwrap();
            assert_eq!(file.permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn two_servers_can_share_a_file() {
        let folder = Folder::new("shared");
        let [mut a, mut b] = [(); 2].map(|()| Bans::open(&folder.0).unwrap());
        a.change(address("192.0.2.1"), entry(None, "")).unwrap();
        b.change(address("192.0.2.2"), entry(None, "")).unwrap();
        assert_eq!(Bans::open(&folder.0).unwrap().list().len(), 2);
    }

    #[test]
    fn a_damaged_file_is_an_error_and_stays_as_it_is() {
        let folder = Folder::new("damaged");
        let line = "[[bans]]\naddress = '192.0.2.1'\n";
        for (text, wrong) in [
            ("[[bans]]\naddress = 'somewhere'", 2),
            ("[[bans]]\nreason = 'a'", 1),
            (&format!("{line}until = -1"), 3),
            (&format!("{line}colour = 1"), 3),
            (&format!("{line}reason = 'a"), 3),
        ] {
            folder.write(text);
            let error = Bans::open(&folder.0).err().expect(text);
            assert_eq!(error.file, "bans.toml");
            assert_eq!(error.line, Some(wrong), "{text}: {error}");
        }
        folder.write("");
        let mut bans = Bans::open(&folder.0).unwrap();
        folder.write("half of a li");
        assert!(bans.change(address("192.0.2.1"), entry(None, "a")).is_err());
        let kept = fs::read_to_string(folder.0.join("bans.toml")).unwrap();
        assert_eq!(kept, "half of a li");
        assert_eq!(bans.get(address("192.0.2.1")).unwrap().reason, "a");

        folder.write("");
        bans.change(address("192.0.2.2"), entry(None, "")).unwrap();
        assert_eq!(bans.list().len(), 2);
        assert_eq!(Bans::open(&folder.0).unwrap().list().len(), 2);
    }

    #[test]
    fn a_file_never_gets_too_large_to_be_read() {
        let folder = Folder::new("large");
        let mut bans = Bans::open(&folder.0).unwrap();
        let mut ban = |address: &str, size| {
            let reason = "a".repeat(size);
            bans.change(address.parse().unwrap(), entry(None, &reason))
        };
        ban("192.0.2.1", File::MAX_BYTES / 2).unwrap();
        let error = ban("192.0.2.2", File::MAX_BYTES / 2).unwrap_err();
        assert!(error.message.contains("no room"), "{error}");
        assert_eq!(Bans::open(&folder.0).unwrap().list().len(), 1);
    }
}
