// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

use project::{Line, ShortName, Version};
use saves::{Error, Folder, Info, MAX_FILES, MAX_TEXT, MAX_VALUES, Picture, Value};

/// The folder of a person. It disappears after the test.
struct Temp(PathBuf);

impl Temp {
    fn new(test: &str) -> Self {
        let name = format!("isotope-saves-{test}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn folder(&self) -> Folder {
        Folder::for_project(&self.0, &project())
    }

    /// Where the files of the folder are.
    fn files(&self) -> PathBuf {
        project::game_folder(&self.0, &project()).join("saves")
    }

    fn names(&self) -> Vec<String> {
        let entries = fs::read_dir(self.files()).unwrap();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn project() -> Line {
    line("Crossing")
}

fn line(text: &str) -> Line {
    Line::new(text).unwrap()
}

fn name(text: &str) -> ShortName {
    ShortName::new(text).unwrap()
}

/// Saved this many seconds after a certain moment.
fn info(seconds: u64) -> Info {
    let values = [
        ("coins", Value::Number(-2.5)),
        ("lamp", Value::Bool(true)),
        ("place", Value::Vector([1.0, 2.0, -3.0])),
        ("title", Value::Text("Глава 2".into())),
    ];
    Info {
        project_version: Version::new("1.2.0").unwrap(),
        engine: saves::engine(),
        map: line("maps/start.map"),
        map_checksum: u64::MAX - 1,
        saved: SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000 + seconds),
        played: Duration::from_millis(5_400_001),
        picture: Some(Picture {
            width: 4,
            height: 3,
            pixels: (0..36).collect(),
        }),
        values: values.map(|(text, value)| (name(text), value)).into(),
    }
}

#[test]
fn a_saved_game_comes_back() {
    let temp = Temp::new("back");
    let folder = temp.folder();
    assert_eq!(folder.list(), Ok(vec![]));
    assert_eq!(folder.newest(), Ok(None));
    assert_eq!(folder.read(&name("one")), Err(Error::Missing));
    assert_eq!(folder.delete(&name("one")), Err(Error::Missing));

    let bare = Info {
        picture: None,
        values: Default::default(),
        ..info(1)
    };
    folder.write(&name("one"), &info(5), b"first").unwrap();
    folder.write(&name("two"), &info(9), &[7; 100_000]).unwrap();
    folder.write(&name("three"), &bare, b"").unwrap();
    let one = folder.read(&name("one")).unwrap();
    assert_eq!((one.info, &one.state[..]), (info(5), &b"first"[..]));
    let three = folder.read(&name("three")).unwrap();
    assert_eq!((three.info, three.state), (bare.clone(), vec![]));

    let listed = |folder: &Folder| -> Vec<(String, Info)> {
        let list = folder.list().unwrap().into_iter();
        list.map(|save| (save.name.to_string(), save.info.unwrap()))
            .collect()
    };
    let expected = [("two", info(9)), ("one", info(5)), ("three", bare)];
    assert_eq!(
        listed(&folder),
        expected.map(|(name, info)| (name.to_string(), info))
    );

    folder.write(&name("one"), &info(10), b"again").unwrap();
    assert_eq!(folder.read(&name("one")).unwrap().state, b"again");
    assert_eq!(folder.newest(), Ok(Some((name("one"), info(10)))));
    folder.delete(&name("one")).unwrap();
    assert_eq!(folder.newest(), Ok(Some((name("two"), info(9)))));
}

#[test]
fn every_damaged_byte_is_noticed() {
    let file = saves::encode(&project(), &info(1), b"state").unwrap();
    assert!(saves::decode(&file, &project()).is_ok());
    let header = file.len() - b"state".len() - 32;
    for place in 0..file.len() {
        for bit in 0..8 {
            let mut damaged = file.clone();
            damaged[place] ^= 1 << bit;
            assert!(saves::decode(&damaged, &project()).is_err(), "byte {place}");
            let info = saves::decode_info(&damaged, file.len() as u64, &project());
            assert_eq!(info.is_err(), place < header, "byte {place}");
        }
    }
    for length in 0..file.len() {
        let cut = &file[..length];
        assert!(saves::decode(cut, &project()).is_err(), "{length} bytes");
        let info = saves::decode_info(cut, length as u64, &project());
        assert!(info.is_err(), "{length} bytes");
    }
    let longer = [&file[..], b"x"].concat();
    assert!(saves::decode(&longer, &project()).is_err());
    assert!(saves::decode_info(&longer, longer.len() as u64, &project()).is_err());
}

#[test]
fn what_cannot_be_loaded_is_listed_with_the_reason() {
    let temp = Temp::new("listed");
    let folder = temp.folder();
    folder.write(&name("good"), &info(1), b"state").unwrap();
    let good = fs::read(temp.files().join("good.save")).unwrap();
    let mut newer = good.clone();
    newer[8] += 1;
    let other = saves::encode(&line("Other"), &info(9), b"state").unwrap();
    for (file, bytes) in [
        ("cut.save", &good[..good.len() - 1]),
        ("empty.save", b""),
        ("newer.save", &newer),
        ("other.save", &other),
        // None of ours.
        ("notes.txt", b"mine"),
        ("My Save.save", &good),
    ] {
        fs::write(temp.files().join(file), bytes).unwrap();
    }
    fs::create_dir(temp.files().join("folder.save")).unwrap();

    let list = folder.list().unwrap();
    let names: Vec<&str> = list.iter().map(|save| &*save.name).collect();
    assert_eq!(names, ["good", "cut", "empty", "folder", "newer", "other"]);
    let list = list.into_iter();
    let errors: Vec<_> = list.filter_map(|save| save.info.err()).collect();
    let [cut, empty, not_file, newer, other] = &errors[..] else {
        panic!("{errors:?}");
    };
    for error in [cut, empty, not_file] {
        assert!(matches!(error, Error::Damaged(_)), "{error}");
    }
    assert_eq!(*newer, Error::Newer);
    assert_eq!(*other, Error::OtherProject(line("Other")));
    for (name, error) in ["cut", "empty", "folder", "newer", "other"]
        .map(name)
        .iter()
        .zip(&errors)
    {
        assert_eq!(folder.read(name).unwrap_err(), *error);
    }
    assert_eq!(folder.newest(), Ok(Some((name("good"), info(1)))));
    // Another game never even sees it.
    let theirs = Folder::for_project(&temp.0, &line("crossing"));
    assert_eq!(theirs.list(), Ok(vec![]));
}

/// The new file is under another name until it is whole, so a program that stops leaves
/// what this test puts there.
#[test]
fn a_crash_while_saving_loses_nothing() {
    let temp = Temp::new("crash");
    let folder = temp.folder();
    folder.write(&name("quick"), &info(1), b"old").unwrap();
    let new = saves::encode(&project(), &info(2), b"new").unwrap();
    for length in [0, new.len() / 2, new.len()] {
        fs::write(temp.files().join(".quick-1-0.new"), &new[..length]).unwrap();
        assert_eq!(folder.list().unwrap().len(), 1);
        assert_eq!(folder.newest(), Ok(Some((name("quick"), info(1)))));
        assert_eq!(folder.read(&name("quick")).unwrap().state, b"old");
        folder.write(&name("auto"), &info(0), b"").unwrap();
        assert_eq!(temp.names(), [".lock", "auto.save", "quick.save"]);
        folder.delete(&name("auto")).unwrap();
    }
}

/// Each has its own lock on the file, as another program would.
#[test]
fn saving_at_once_does_not_mix() {
    let temp = Temp::new("at-once");
    let folder = temp.folder();
    let quick = name("quick");
    folder.write(&quick, &info(0), &[0; 50_000]).unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writers: Vec<_> = (1..4u8)
            .map(|writer| {
                let (folder, quick) = (temp.folder(), &quick);
                scope.spawn(move || {
                    for _ in 0..10 {
                        let state = [writer; 50_000];
                        folder.write(quick, &info(writer.into()), &state).unwrap();
                    }
                })
            })
            .collect();
        let reader = scope.spawn(|| {
            while !done.load(Relaxed) {
                let save = match folder.read(&quick) {
                    // Windows can refuse to open a file that is being replaced.
                    Err(Error::System(..)) if cfg!(windows) => continue,
                    save => save.unwrap(),
                };
                let writer = save.state[0];
                assert!(save.state.iter().all(|byte| *byte == writer));
                assert_eq!(save.info, info(writer.into()));
            }
        });
        let writers: Vec<_> = writers.into_iter().map(|writer| writer.join()).collect();
        done.store(true, Relaxed);
        reader.join().unwrap();
        assert!(writers.iter().all(Result::is_ok));
    });
    assert_eq!(temp.names(), [".lock", "quick.save"]);
}

#[test]
fn what_cannot_be_written_says_why_without_a_path() {
    let temp = Temp::new("refused");
    let blocked = Folder::new(temp.0.join("file/saves"), &project());
    fs::write(temp.0.join("file"), "").unwrap();
    let error = blocked.write(&name("a"), &info(1), b"").unwrap_err();
    assert!(matches!(error, Error::System("saved", _)));
    assert!(!error.to_string().contains(['/', '\\']), "{error}");
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_changed_keeps_its_games() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new("read-only");
    let folder = temp.folder();
    folder.write(&name("old"), &info(1), b"old").unwrap();
    let allow = |mode| {
        fs::set_permissions(temp.files(), fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o555);
    // An administrator can write everywhere.
    let is_refused = fs::write(temp.files().join("probe"), "").is_err();
    let results = [
        folder.write(&name("old"), &info(2), b"new"),
        folder.write(&name("new"), &info(2), b"new"),
        folder.delete(&name("old")),
    ];
    let old = folder.read(&name("old"));
    allow(0o755);
    if is_refused {
        let texts = results.map(|result| result.unwrap_err().to_string());
        let saved = "could not be saved (permission denied)";
        let deleted = "could not be deleted (permission denied)";
        assert_eq!(texts, [saved, saved, deleted]);
        assert_eq!(old.unwrap().state, b"old");
    }
}

#[test]
fn limits_hold() {
    let largest = Info {
        project_version: Version::new("4294967295.4294967295.4294967295").unwrap(),
        engine: Version::new("4294967295.4294967295.4294967295").unwrap(),
        map: line(&"\u{1f30d}".repeat(100)),
        picture: Some(Picture {
            width: Picture::MAX_WIDTH,
            height: Picture::MAX_HEIGHT,
            pixels: vec![1; 320 * 180 * 3],
        }),
        values: (0..MAX_VALUES)
            .map(|n| (name(&format!("{n:032}")), Value::Text("x".repeat(MAX_TEXT))))
            .collect(),
        ..info(1)
    };
    let project = line(&"\u{1f30d}".repeat(100));
    let file = saves::encode(&project, &largest, b"state").unwrap();
    assert_eq!(saves::decode(&file, &project).unwrap().info, largest);

    let refused = |change: fn(&mut Info)| {
        let mut info = largest.clone();
        change(&mut info);
        let result = saves::encode(&project, &info, b"");
        assert!(matches!(result, Err(Error::Refused(_))), "{result:?}");
    };
    assert!(largest.values.contains_key(&name(&"0".repeat(32))));
    refused(|info| _ = info.values.insert(name("more"), Value::Bool(true)));
    refused(|info| {
        let long = Value::Text("x".repeat(MAX_TEXT + 1));
        info.values.insert(name(&"0".repeat(32)), long);
    });
    refused(|info| {
        info.values
            .insert(name(&"0".repeat(32)), Value::Number(f64::NAN));
    });
    refused(|info| {
        let far = Value::Vector([0.0, f32::INFINITY, 0.0]);
        info.values.insert(name(&"0".repeat(32)), far);
    });
    refused(|info| info.picture.as_mut().unwrap().width = 321);
    refused(|info| info.picture.as_mut().unwrap().height = 0);
    refused(|info| _ = info.picture.as_mut().unwrap().pixels.pop());
    let result = saves::encode(&project, &info(1), &vec![0; saves::MAX_BYTES]);
    assert!(matches!(result, Err(Error::Refused(_))));
}

#[test]
fn a_folder_has_a_limited_number_of_games() {
    let temp = Temp::new("many");
    let folder = temp.folder();
    folder.write(&name("a"), &info(1), b"").unwrap();
    let file = temp.files().join("a.save");
    for n in 1..MAX_FILES {
        fs::copy(&file, temp.files().join(format!("{n}.save"))).unwrap();
    }
    let error = folder.write(&name("b"), &info(2), b"").unwrap_err();
    assert!(matches!(error, Error::Refused(_)));
    folder.write(&name("a"), &info(2), b"").unwrap();
    folder.delete(&name("1")).unwrap();
    folder.write(&name("b"), &info(3), b"").unwrap();

    // Somebody puts more there, but older ones.
    for n in 0..5 {
        let path = temp.files().join(format!("0{n}.save"));
        fs::copy(&file, &path).unwrap();
        let options = fs::OpenOptions::new().write(true).open(&path).unwrap();
        options.set_modified(SystemTime::UNIX_EPOCH).unwrap();
    }
    let list = folder.list().unwrap();
    assert_eq!(list.len(), MAX_FILES);
    assert_eq!(list[0].name, name("b"));
    assert!(list.iter().all(|save| !save.name.starts_with('0')));
}
