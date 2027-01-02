// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

use project::{Line, ShortName, Version};
use save_format::{FORMAT, Node, OLDEST, State, Value as Kept, Who};
use saves::{Error, Folder, Info, MAX_FILES, MAX_TEXT, MAX_VALUES, Picture, Value};
use sha2::{Digest, Sha256};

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

/// A game with one door. Another number makes another game.
fn state(number: u64) -> State {
    State {
        map: save_format::Map {
            checksum: u64::MAX - number,
            saves: 3,
            entities: vec![save_format::MapEntity {
                kind: 0,
                name: "gate".into(),
                checksum: 0,
                entity: save_format::Ref(0),
            }],
        },
        types: vec![save_format::Type {
            name: "door".into(),
            properties: vec!["speed".into()],
        }],
        entities: vec![entity()],
        world: save_format::World {
            ticks: number,
            random: 7,
            music: vec![],
            shines: vec![],
            strengths: vec![],
            lights: Default::default(),
            sounds: Default::default(),
            areas: Default::default(),
            texts: Default::default(),
            messages: vec![],
            flights: vec![],
            next_flight: 0,
        },
        players: vec![],
        bodies: Default::default(),
    }
}

fn entity() -> save_format::Entity {
    save_format::Entity {
        kind: 0,
        name: "gate".into(),
        values: vec![Kept::Number(0.1)],
        shapes: None,
        starts: false,
        activated: true,
        pressed: false,
        released: false,
        user: Some(Who::Left),
        blocked: false,
        changed: false,
        arrived: None,
        touching: vec![],
        riding: vec![],
        strikes: vec![],
        blow_strength: 0.0,
        blow_push: [0.0; 3],
        unheard: 0,
        hits: vec![],
        ends: vec![],
    }
}

/// One that takes a while to write.
fn large_state(number: u64) -> State {
    let mut state = state(number);
    state.entities[0].name = number.to_string().repeat(50_000);
    state
}

/// A file with any contents, and right lengths and checksums.
fn file(format: u32, info: &[u8], state: &[u8]) -> Vec<u8> {
    let mut file = b"ISO-SAVE".to_vec();
    file.extend(format.to_le_bytes());
    file.extend((info.len() as u32).to_le_bytes());
    file.extend((state.len() as u64).to_le_bytes());
    for part in [info, state] {
        file.extend(part);
        let checksum = Sha256::digest(&file);
        file.extend(&checksum[..]);
    }
    file
}

/// What the file of [`info`] has, for tests that change it.
fn format_info() -> save_format::Info {
    save_format::Info {
        project: "Crossing".into(),
        project_version: "1.2.0".into(),
        engine: saves::engine().to_string(),
        map: "maps/start.map".into(),
        saved: 1_800_000_001_000,
        played: 5_400_001,
        picture: Some(save_format::Picture {
            width: 4,
            height: 3,
            pixels: save_format::Pixels((0..36).collect()),
        }),
        kept: [
            ("coins", Kept::Number(-2.5)),
            ("lamp", Kept::Bool(true)),
            ("place", Kept::Vector([1.0, 2.0, -3.0])),
            ("title", Kept::Text("Глава 2".into())),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .into(),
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
    folder.write(&name("one"), &info(5), &state(1)).unwrap();
    folder
        .write(&name("two"), &info(9), &large_state(2))
        .unwrap();
    folder.write(&name("three"), &bare, &state(3)).unwrap();
    let one = folder.read(&name("one")).unwrap();
    assert_eq!((one.info, one.state), (info(5), state(1)));
    let three = folder.read(&name("three")).unwrap();
    assert_eq!((three.info, three.state), (bare.clone(), state(3)));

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

    folder.write(&name("one"), &info(10), &state(4)).unwrap();
    assert_eq!(folder.read(&name("one")).unwrap().state, state(4));
    assert_eq!(folder.newest(), Ok(Some((name("one"), info(10)))));
    folder.delete(&name("one")).unwrap();
    assert_eq!(folder.newest(), Ok(Some((name("two"), info(9)))));
}

#[test]
fn every_damaged_byte_is_noticed() {
    let file = saves::encode(&project(), &info(1), &state(1)).unwrap();
    assert!(saves::decode(&file, &project()).is_ok());
    let header = file.len() - save_format::encode(&state(1)).unwrap().len() - 32;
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

/// Nothing after the format is as this version knows it.
#[test]
fn the_format_decides_first() {
    let errors = |format: u32| {
        let start = [&b"ISO-SAVE"[..], &format.to_le_bytes()].concat();
        [vec![], vec![0xff; 100]].map(|rest| {
            let file = [&start[..], &rest].concat();
            let error = saves::decode(&file, &project()).unwrap_err();
            let info = saves::decode_info(&file, file.len() as u64, &project());
            assert_eq!(info.unwrap_err(), error);
            assert_eq!(saves::inspect(&file).unwrap_err(), error);
            error
        })
    };
    for format in 1..OLDEST {
        assert_eq!(errors(format), [Error::Older, Error::Older]);
    }
    for format in [FORMAT + 1, u32::MAX] {
        assert_eq!(errors(format), [Error::Newer, Error::Newer]);
    }
    for format in [0, FORMAT] {
        for error in errors(format) {
            assert!(matches!(error, Error::Damaged(_)), "{error}");
        }
    }
}

#[test]
fn a_file_is_as_described() {
    let info_bytes = save_format::encode(&format_info()).unwrap();
    let state_bytes = save_format::encode(&state(1)).unwrap();
    assert!(
        saves::encode(&project(), &info(1), &state(1)).unwrap()
            == file(FORMAT, &info_bytes, &state_bytes)
    );
}

#[test]
fn what_is_wrong_with_a_part_is_said() {
    let state_bytes = save_format::encode(&state(1)).unwrap();
    let damage = |file: &[u8]| match saves::decode(file, &project()) {
        Err(Error::Damaged(why)) => why,
        result => panic!("{result:?}"),
    };
    let wrong = |change: fn(&mut save_format::Info)| {
        let mut info = format_info();
        change(&mut info);
        let info = save_format::encode(&info).unwrap();
        damage(&file(FORMAT, &info, &state_bytes))
    };
    let name = "a name or version is wrong";
    assert_eq!(wrong(|info| info.project = "".into()), name);
    assert_eq!(wrong(|info| info.project_version = "1".into()), name);
    assert_eq!(wrong(|info| info.engine = "new".into()), name);
    assert_eq!(wrong(|info| info.map = "a\nb".into()), name);
    let wrongly_kept = |name: &str, value| {
        let mut info = format_info();
        info.kept.insert(name.into(), value);
        let info = save_format::encode(&info).unwrap();
        damage(&file(FORMAT, &info, &state_bytes))
    };
    assert_eq!(wrongly_kept("No Name", Kept::Bool(true)), name);
    assert_eq!(wrongly_kept("x", Kept::Entity(None)), "it keeps an entity");
    for (value, why) in [
        (Kept::Number(f64::NAN), "is not a finite number"),
        (
            Kept::Vector([0.0, 0.0, f32::INFINITY]),
            "has a number that is not finite",
        ),
        (Kept::Text("x".repeat(MAX_TEXT + 1)), "is too long a text"),
    ] {
        assert_eq!(wrongly_kept("x", value), format!("the value \"x\" {why}"));
    }
    let too_many = wrong(|info| {
        let values = (0..=MAX_VALUES).map(|n| (format!("n{n}"), Kept::Bool(true)));
        info.kept = values.collect();
    });
    assert_eq!(too_many, "it can keep at most 256 values");
    for why in [
        wrong(|info| info.picture.as_mut().unwrap().width = u32::MAX),
        wrong(|info| info.picture.as_mut().unwrap().height = 0),
        wrong(|info| _ = info.picture.as_mut().unwrap().pixels.0.pop()),
    ] {
        assert!(why.starts_with("its picture"), "{why}");
    }

    let info = save_format::encode(&format_info()).unwrap();
    // {"world": {"ticks": true}, "map": {}}
    let state = b"\xa2\x65world\xa1\x65ticks\xf5\x63map\xa0";
    assert_eq!(
        damage(&file(FORMAT, &info, state)),
        "state.world.ticks: it is of another kind"
    );
    // {"kept": {"\n\n...": null}}
    let hostile = [
        &b"\xa1\x64kept\xa1\x79\xff\xff"[..],
        &[b'\n'; 0xffff],
        b"\xf6",
    ]
    .concat();
    let why = damage(&file(FORMAT, &hostile, &state_bytes));
    assert_eq!(why, ": a value is of no known kind");
}

#[test]
fn a_file_can_be_inspected_without_loading_it() {
    let good = saves::encode(&line("Other"), &info(1), &state(1)).unwrap();
    let seen = saves::inspect(&good).unwrap();
    assert_eq!(seen.format, FORMAT);
    assert_eq!(seen.info.get("project"), Some(&Node::Text("Other".into())));
    let ticks = seen.state.get("world").and_then(|world| world.get("ticks"));
    assert_eq!(ticks, Some(&Node::Whole(1)));

    // {"x": 1}, which no version knows.
    let strange = file(OLDEST, b"\xa1\x61x\x01", b"\xa1\x61x\x01");
    let seen = saves::inspect(&strange).unwrap();
    assert_eq!(
        (seen.format, seen.info.to_string()),
        (OLDEST, r#"{"x": 1}"#.into())
    );
    assert_eq!(seen.state, seen.info);

    for place in 0..good.len() {
        let mut damaged = good.clone();
        damaged[place] ^= 1;
        assert!(saves::inspect(&damaged).is_err(), "byte {place}");
        assert!(saves::inspect(&good[..place]).is_err(), "{place} bytes");
    }
}

#[test]
fn the_newest_is_one_that_can_be_loaded() {
    let temp = Temp::new("newest");
    let folder = temp.folder();
    for (text, seconds) in [("good", 2), ("before", 1), ("damaged", 7)] {
        folder
            .write(&name(text), &info(seconds), &state(1))
            .unwrap();
    }
    let path = temp.files().join("damaged.save");
    let mut damaged = fs::read(&path).unwrap();
    damaged[30] ^= 1;
    let future = format_info();
    let future = save_format::encode(&save_format::Info {
        saved: future.saved * 2,
        ..future
    });
    let future = future.unwrap();
    fs::write(path, damaged).unwrap();
    for (name, format) in [("older.save", OLDEST - 1), ("newer.save", FORMAT + 1)] {
        fs::write(temp.files().join(name), file(format, &future, b"")).unwrap();
    }
    assert_eq!(folder.newest(), Ok(Some((name("good"), info(2)))));
    folder.delete(&name("good")).unwrap();
    assert_eq!(folder.newest(), Ok(Some((name("before"), info(1)))));
    folder.delete(&name("before")).unwrap();
    assert_eq!(folder.newest(), Ok(None));
    assert_eq!(folder.list().unwrap().len(), 3);
}

#[test]
fn what_cannot_be_loaded_is_listed_with_the_reason() {
    let temp = Temp::new("listed");
    let folder = temp.folder();
    folder.write(&name("good"), &info(1), &state(1)).unwrap();
    let good = fs::read(temp.files().join("good.save")).unwrap();
    let mut newer = good.clone();
    newer[8] += 1;
    let older = file(OLDEST - 1, b"what it was", b"");
    let other = saves::encode(&line("Other"), &info(9), &state(1)).unwrap();
    for (file, bytes) in [
        ("cut.save", &good[..good.len() - 1]),
        ("empty.save", b""),
        ("newer.save", &newer),
        ("older.save", &older),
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
    assert_eq!(
        names,
        ["good", "cut", "empty", "folder", "newer", "older", "other"]
    );
    let list = list.into_iter();
    let errors: Vec<_> = list.filter_map(|save| save.info.err()).collect();
    let [cut, empty, not_file, newer, older, other] = &errors[..] else {
        panic!("{errors:?}");
    };
    for error in [cut, empty, not_file] {
        assert!(matches!(error, Error::Damaged(_)), "{error}");
    }
    assert_eq!(*newer, Error::Newer);
    assert_eq!(*older, Error::Older);
    assert_eq!(*other, Error::OtherProject(line("Other")));
    for (name, error) in ["cut", "empty", "folder", "newer", "older", "other"]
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
    folder.write(&name("quick"), &info(1), &state(1)).unwrap();
    let new = saves::encode(&project(), &info(2), &state(2)).unwrap();
    for length in [0, new.len() / 2, new.len()] {
        fs::write(temp.files().join(".quick-1-0.new"), &new[..length]).unwrap();
        assert_eq!(folder.list().unwrap().len(), 1);
        assert_eq!(folder.newest(), Ok(Some((name("quick"), info(1)))));
        assert_eq!(folder.read(&name("quick")).unwrap().state, state(1));
        folder.write(&name("auto"), &info(0), &state(0)).unwrap();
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
    folder.write(&quick, &info(0), &large_state(0)).unwrap();
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        let writers: Vec<_> = (1..4)
            .map(|writer| {
                let (folder, quick) = (temp.folder(), &quick);
                scope.spawn(move || {
                    for _ in 0..10 {
                        let state = large_state(writer);
                        folder.write(quick, &info(writer), &state).unwrap();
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
                let writer = save.state.world.ticks;
                assert!(save.state == large_state(writer));
                assert_eq!(save.info, info(writer));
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
    let error = blocked.write(&name("a"), &info(1), &state(1)).unwrap_err();
    assert!(matches!(error, Error::System("saved", _)));
    assert!(!error.to_string().contains(['/', '\\']), "{error}");
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_changed_keeps_its_games() {
    use std::os::unix::fs::PermissionsExt;
    let temp = Temp::new("read-only");
    let folder = temp.folder();
    folder.write(&name("old"), &info(1), &state(1)).unwrap();
    let allow = |mode| {
        fs::set_permissions(temp.files(), fs::Permissions::from_mode(mode)).unwrap();
    };
    allow(0o555);
    // An administrator can write everywhere.
    let is_refused = fs::write(temp.files().join("probe"), "").is_err();
    let results = [
        folder.write(&name("old"), &info(2), &state(2)),
        folder.write(&name("new"), &info(2), &state(2)),
        folder.delete(&name("old")),
    ];
    let old = folder.read(&name("old"));
    allow(0o755);
    if is_refused {
        let texts = results.map(|result| result.unwrap_err().to_string());
        let saved = "could not be saved (permission denied)";
        let deleted = "could not be deleted (permission denied)";
        assert_eq!(texts, [saved, saved, deleted]);
        assert_eq!(old.unwrap().state, state(1));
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
    let file = saves::encode(&project, &largest, &state(1)).unwrap();
    assert_eq!(saves::decode(&file, &project).unwrap().info, largest);

    let refused = |change: fn(&mut Info)| {
        let mut info = largest.clone();
        change(&mut info);
        let result = saves::encode(&project, &info, &state(1));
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
    let refused = |change: fn(&mut State)| {
        let mut state = state(1);
        change(&mut state);
        let error = saves::encode(&project, &info(1), &state).unwrap_err();
        assert!(matches!(error, Error::Refused(_)), "{error}");
    };
    refused(|state| state.entities[0].name = "x".repeat(saves::MAX_BYTES));
    refused(|state| state.entities[0].riding = vec![Who::Player(0); save_format::MAX_ITEMS]);
}

#[test]
fn a_folder_has_a_limited_number_of_games() {
    let temp = Temp::new("many");
    let folder = temp.folder();
    folder.write(&name("a"), &info(1), &state(1)).unwrap();
    let file = temp.files().join("a.save");
    for n in 1..MAX_FILES {
        fs::copy(&file, temp.files().join(format!("{n}.save"))).unwrap();
    }
    let error = folder.write(&name("b"), &info(2), &state(1)).unwrap_err();
    assert!(matches!(error, Error::Refused(_)));
    folder.write(&name("a"), &info(2), &state(1)).unwrap();
    folder.delete(&name("1")).unwrap();
    folder.write(&name("b"), &info(3), &state(1)).unwrap();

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
