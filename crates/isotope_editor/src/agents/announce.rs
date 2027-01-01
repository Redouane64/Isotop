// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How the window tells helpers that it is there. Each window has a file of its own, which
//! only this person can read, and a lock that the system releases when the program ends,
//! however that happens.
//!
//! A program locks before it announces, and never uses a name again. So where there is an
//! announcement that nothing locks, its program is gone for good.

use mcp::client::Address;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_ANNOUNCEMENTS: usize = 64;
const MAX_BYTES: u64 = 16 << 10;
/// Until then, a lock without an announcement may be of a program that is just starting.
const STARTING: Duration = Duration::from_secs(60);

#[derive(Clone, PartialEq)]
pub struct Announcement {
    /// The folder of the open project, as [`std::fs::canonicalize`] says it.
    pub project: PathBuf,
    /// What commands call this folder. It can differ where systems don't tell apart capital
    /// letters, or through a link.
    pub name: String,
    /// `None` while the person lets no agents in.
    pub address: Option<Address>,
}

/// An [`Announcement`] in its file.
#[derive(Serialize, Deserialize)]
struct Written {
    project: PathBuf,
    name: String,
    address: Option<WrittenAddress>,
}

#[derive(Serialize, Deserialize)]
struct WrittenAddress {
    url: String,
    secret: String,
}

/// Dropping it takes the announcement back.
pub struct Announced {
    file: PathBuf,
    /// Always there until this is dropped.
    lock: Option<File>,
}

/// `folder` is made if it is missing.
pub fn announce(folder: &Path, announcement: &Announcement) -> io::Result<Announced> {
    let address = announcement.address.clone();
    let bytes = serde_json::to_vec(&Written {
        project: announcement.project.clone(),
        name: announcement.name.clone(),
        address: address.map(|Address { url, secret }| WrittenAddress { url, secret }),
    })?;
    // Every state has other random keys.
    let name = RandomState::new().hash_one(std::process::id());
    let file = private_folder(folder, "open")?.join(format!("{name:016x}.json"));
    let mut options = OpenOptions::new();
    let lock = options.write(true).create_new(true).open(lock_of(&file))?;
    lock.try_lock()?;
    let announced = Announced {
        file,
        lock: Some(lock),
    };
    project::replace_private_file(&announced.file, &bytes)?;
    Ok(announced)
}

impl Drop for Announced {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        // Windows may keep a file for as long as it is open.
        self.lock = None;
        let _ = fs::remove_file(lock_of(&self.file));
    }
}

/// What the windows that are open now announce, in an order that stays the same. Leaves out
/// what can't be read, and removes what programs left that crashed.
pub fn find(folder: &Path) -> Vec<Announcement> {
    let Ok(entries) = fs::read_dir(folder.join("open")) else {
        return Vec::new();
    };
    let is_file = |entry: &fs::DirEntry| entry.file_type().is_ok_and(|kind| kind.is_file());
    let files = entries.flatten().filter(is_file).map(|entry| entry.path());
    let mut files: Vec<_> = files.collect();
    files.sort();

    let mut found = Vec::new();
    for file in files {
        match file.extension().and_then(OsStr::to_str) {
            Some("json") if is_left(&lock_of(&file)) => {
                let _ = fs::remove_file(&file);
                let _ = fs::remove_file(lock_of(&file));
            }
            Some("json") if found.len() < MAX_ANNOUNCEMENTS => found.extend(read(&file)),
            Some("lock") if is_old(&file) && is_left(&file) => {
                let _ = fs::remove_file(&file);
            }
            // From a program that stopped during `replace_private_file`.
            Some("new") if is_old(&file) => {
                let _ = fs::remove_file(&file);
            }
            _ => {}
        }
    }
    // Those of one project stay in the order of their names.
    found.sort_by(|a, b| a.project.cmp(&b.project));
    found
}

fn lock_of(file: &Path) -> PathBuf {
    file.with_extension("lock")
}

/// Whether the program with this lock is gone.
fn is_left(lock: &Path) -> bool {
    match fs::symlink_metadata(lock) {
        Ok(found) if found.is_file() => {
            // Shared, so that others who ask at the same time don't look like the program.
            File::open(lock).is_ok_and(|lock| lock.try_lock_shared().is_ok())
        }
        Ok(_) => false,
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

fn is_old(file: &Path) -> bool {
    let changed = fs::symlink_metadata(file).and_then(|found| found.modified());
    changed.is_ok_and(|time| time.elapsed().is_ok_and(|age| age > STARTING))
}

fn read(file: &Path) -> Option<Announcement> {
    parse(&read_small(file)?)
}

fn parse(bytes: &[u8]) -> Option<Announcement> {
    let Written {
        project,
        name,
        address,
    } = serde_json::from_slice(bytes).ok()?;
    let address = address.map(|WrittenAddress { url, secret }| Address { url, secret });
    project.is_absolute().then_some(Announcement {
        project,
        name,
        address,
    })
}

/// Makes both folders if they are missing. On Linux and macOS, only their owner can then
/// look into them, also if that was different before.
pub(super) fn private_folder(folder: &Path, name: &str) -> io::Result<PathBuf> {
    let inner = folder.join(name);
    #[cfg_attr(not(unix), expect(unused_mut))]
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.recursive(true).create(&inner)?;
    #[cfg(unix)]
    for folder in [folder, &inner] {
        let only_owner = std::os::unix::fs::PermissionsExt::from_mode(0o700);
        fs::set_permissions(folder, only_owner)?;
    }
    Ok(inner)
}

/// `None` if it is no file, or longer than ours are.
pub(super) fn read_small(file: &Path) -> Option<Vec<u8>> {
    if !fs::symlink_metadata(file).ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    let file = File::open(file).ok()?;
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= MAX_BYTES).then_some(bytes)
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Command, Stdio};
    use std::time::SystemTime;

    /// A folder that is removed again. Its path is canonical.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(name: &str) -> Self {
            let name = format!("isotope-agents-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir(&folder).unwrap();
            Self(folder.canonicalize().unwrap())
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn window(project: &Path, url: Option<&str>) -> Announcement {
        Announcement {
            project: project.into(),
            name: "game".into(),
            address: url.map(|url| Address {
                url: url.into(),
                secret: "secret".into(),
            }),
        }
    }

    fn count(folder: &Path) -> usize {
        fs::read_dir(folder.join("open")).unwrap().count()
    }

    fn make_old(file: &Path) {
        let old = SystemTime::now() - 2 * STARTING;
        let file = OpenOptions::new().write(true).open(file).unwrap();
        file.set_modified(old).unwrap();
    }

    #[test]
    fn windows_are_found_until_they_close() {
        let temp = Temp::new("found");
        let folder = temp.0.join("agents");
        assert!(find(&folder).is_empty());
        let b = window(&temp.0.join("b"), Some("http://b"));
        let a = window(&temp.0.join("a"), None);
        let announced_b = announce(&folder, &b).unwrap();
        let announced_a = announce(&folder, &a).unwrap();
        assert!(find(&folder) == [a, b.clone()]);
        drop(announced_a);
        assert!(find(&folder) == [b]);
        drop(announced_b);
        assert!(find(&folder).is_empty());
        assert_eq!(count(&folder), 0);
    }

    #[test]
    fn what_a_killed_program_left_is_removed() {
        const FOLDER: &str = "ISOTOPE_TEST_ANNOUNCE_IN";
        if let Some(folder) = std::env::var_os(FOLDER) {
            let folder = PathBuf::from(folder);
            let _announced = announce(&folder, &window(&folder, Some("http://x"))).unwrap();
            println!("\nannounced");
            // Until it is killed.
            let _ = io::stdin().read_line(&mut String::new());
            return;
        }
        let temp = Temp::new("killed");
        let name = std::thread::current().name().unwrap().to_owned();
        let mut program = Command::new(std::env::current_exe().unwrap())
            .args([&*name, "--exact", "--nocapture"])
            .env(FOLDER, &temp.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let lines = BufReader::new(program.stdout.take().unwrap()).lines();
        let announced = lines.map_while(Result::ok).any(|line| line == "announced");
        let while_open = find(&temp.0);
        program.kill().unwrap();
        program.wait().unwrap();
        assert!(announced);
        assert!(while_open == [window(&temp.0, Some("http://x"))]);
        assert!(find(&temp.0).is_empty());
        assert_eq!(count(&temp.0), 0);
    }

    #[test]
    fn a_program_that_is_just_starting_is_left_alone() {
        let temp = Temp::new("starting");
        let open = private_folder(&temp.0, "open").unwrap();
        let [young, old, held] = ["young.lock", "old.lock", "held.lock"].map(|n| open.join(n));
        let half_written = open.join(".x.json-1-0.new");
        for file in [&young, &old, &held, &half_written] {
            File::create(file).unwrap();
        }
        let lock = File::open(&held).unwrap();
        lock.try_lock().unwrap();
        for file in [&old, &held, &half_written] {
            make_old(file);
        }
        assert!(find(&temp.0).is_empty());
        let left = [&young, &old, &held, &half_written].map(|file| file.exists());
        assert_eq!(left, [true, false, true, false]);
    }

    #[test]
    fn what_cannot_be_read_is_left_out() {
        let temp = Temp::new("unreadable");
        let good = window(&temp.0, Some("http://good"));
        let _good = announce(&temp.0, &good).unwrap();
        let mut others = Vec::new();
        let long = format!(
            "{}{}",
            serde_json::json!({ "project": temp.0, "address": null }),
            " ".repeat(MAX_BYTES as usize)
        );
        for bytes in ["", "{", "[]", r#"{"project":"relative"}"#, &long] {
            let other = announce(&temp.0, &good).unwrap();
            fs::write(&other.file, bytes).unwrap();
            others.push(other);
        }
        fs::create_dir(temp.0.join("open/folder.json")).unwrap();
        assert!(find(&temp.0) == [good]);
    }

    #[test]
    fn no_more_than_the_limit_are_read() {
        let temp = Temp::new("many");
        let window = window(&temp.0, None);
        let announce = |_| announce(&temp.0, &window).unwrap();
        let _all: Vec<_> = (0..MAX_ANNOUNCEMENTS + 1).map(announce).collect();
        assert_eq!(find(&temp.0).len(), MAX_ANNOUNCEMENTS);
    }

    #[test]
    fn many_can_look_at_once() {
        let temp = Temp::new("at-once");
        let live = window(&temp.0, Some("http://live"));
        let announced = announce(&temp.0, &live).unwrap();
        let left = fs::read(&announced.file).unwrap();
        for round in 0..20 {
            for n in 0..5 {
                let file = temp.0.join(format!("open/left-{round}-{n}.json"));
                File::create(lock_of(&file)).unwrap();
                fs::write(file, &left).unwrap();
            }
            std::thread::scope(|scope| {
                for _ in 0..4 {
                    scope.spawn(|| assert!(find(&temp.0).contains(&live)));
                }
                scope.spawn(|| {
                    let other = window(&temp.0.join("other"), None);
                    let _other = announce(&temp.0, &other).unwrap();
                    assert!(find(&temp.0) == [live.clone(), other]);
                });
            });
            assert_eq!(count(&temp.0), 2);
        }
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_look() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let temp = Temp::new("private");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let (folder, open) = (temp.0.join("agents"), temp.0.join("agents/open"));
        fs::create_dir_all(&open).unwrap();
        for folder in [&folder, &open] {
            fs::set_permissions(folder, PermissionsExt::from_mode(0o755)).unwrap();
        }
        let window = window(&temp.0, None);
        let announced = announce(&folder, &window).unwrap();
        assert_eq!([mode(&folder), mode(&open)], [0o700; 2]);
        assert_eq!(mode(&announced.file), 0o600);

        symlink(&announced.file, open.join("link.json")).unwrap();
        assert!(find(&folder) == [window]);
        assert!(open.join("link.json").is_symlink());
    }
}
