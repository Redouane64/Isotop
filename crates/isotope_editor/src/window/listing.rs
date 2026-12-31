// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the project can use and what is missing, for the panel Assets, with the details of its
//! sounds. Threads read the files, and only while something asks for them.

mod sounds;

use crate::library::{self, Files};
use crate::names::MAX_FILES;
use assets::{Entry, EntryKind, Folder, Name, Source, Stamp};
use commands::{Context, Error};
use editor_api::{Asset, AssetKind, MissingAsset, SoundDetails};
use packages::LOCK;
use project::{FOLDERS, Project, ProjectSettings, SettingsFile, Workspace};
use sounds::Sounds;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use ui_egui::egui;

/// How often to look whether files have changed.
const CHECK: Duration = Duration::from_millis(500);
/// After some work, the thread rests this many times as long, so that a large project does
/// not keep the computer busy.
const REST: u32 = 10;

#[derive(Default)]
pub struct Listing {
    work: Option<Work>,
    listed: Option<Listed>,
    /// Why nothing more comes from the thread.
    stopped: Option<&'static str>,
    is_in_view: Cell<bool>,
    sounds: Sounds,
}

struct Work {
    news: Receiver<Listed>,
    /// Dropping it ends the thread.
    _end: Sender<()>,
}

#[derive(Clone, Default, PartialEq)]
struct Listed {
    /// `None` if they can't be listed.
    assets: Option<Vec<Asset>>,
    missing: Vec<MissingAsset>,
    problem: Option<String>,
}

impl Listing {
    pub fn assets(&self) -> Option<&[Asset]> {
        self.is_in_view.set(true);
        self.listed.as_ref()?.assets.as_deref()
    }

    pub fn problem(&self) -> Option<&str> {
        let problem = || self.listed.as_ref()?.problem.as_deref();
        self.stopped.or_else(problem).or(self.sounds.problem())
    }

    pub fn missing(&self) -> &[MissingAsset] {
        self.is_in_view.set(true);
        let listed = self.listed.as_ref();
        listed.map_or(&[], |listed| &listed.missing)
    }

    pub fn sound_details(&self, kind: AssetKind, name: &str) -> Option<&SoundDetails> {
        self.sounds.details(kind, name)
    }

    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let mut is_new = self.sounds.follow();
        while let Some(work) = &self.work {
            match work.news.try_recv() {
                Ok(listed) => self.listed = Some(listed),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let stopped =
                        "reading the files failed; close what shows them and open it again";
                    is_new |= self.stopped.replace(stopped).is_none();
                    break;
                }
            }
            is_new = true;
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, _context: &egui::Context) {}

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        self.sounds.go_on(workspace, project)?;
        if !self.is_in_view.take() {
            (self.work, self.listed, self.stopped) = (None, None, None);
        } else if self.work.is_none() {
            self.work = Some(Work::start(workspace.into(), project.into())?);
        }
        Ok(())
    }

    /// Whether something that is in view is not ready yet.
    pub fn is_loading(&self) -> bool {
        let is_open = |listed: &Listed| {
            let mut assets = listed.assets.iter().flatten();
            listed.problem.is_none() && assets.any(|asset| asset.is_used.is_none())
        };
        let is_listing = self.work.is_some()
            && self.stopped.is_none()
            && self.listed.as_ref().is_none_or(is_open);
        is_listing || self.sounds.is_loading()
    }
}

impl Work {
    fn start(workspace: PathBuf, project: String) -> std::io::Result<Self> {
        let (sender, news) = channel();
        let (end, ended) = channel();
        let work = move || {
            let context = crate::context(workspace);
            // Fails once nobody listens any more.
            let _ = Reader::new(context, project, sender).run(&ended);
        };
        let thread = std::thread::Builder::new().name("asset list".into());
        thread.spawn(work)?;
        Ok(Self { news, _end: end })
    }
}

/// The window needs nothing more.
struct Closed;

/// Every file that the list can depend on. Those in packages only change with the lock file.
type Stamps = BTreeMap<String, Option<Stamp>>;

struct Reader {
    context: Context,
    project: String,
    news: Sender<Listed>,
    /// Of the files when they were listed last. `None` if that failed.
    stamps: Option<Stamps>,
    /// What the window has.
    listed: Option<Listed>,
    /// What was listed since somebody looked for its uses.
    new: Option<(Project, Files)>,
}

impl Reader {
    fn new(context: Context, project: String, news: Sender<Listed>) -> Self {
        Self {
            context,
            project,
            news,
            stamps: None,
            listed: None,
            new: None,
        }
    }

    fn run(&mut self, ended: &Receiver<()>) -> Result<(), Closed> {
        let mut may_find = Instant::now();
        loop {
            let start = Instant::now();
            self.list()?;
            let rest = CHECK.max(start.elapsed() * REST);
            let start = Instant::now();
            if start >= may_find {
                self.find_used()?;
                may_find = Instant::now() + start.elapsed() * REST;
            }
            if ended.recv_timeout(rest) == Err(RecvTimeoutError::Disconnected) {
                return Err(Closed);
            }
        }
    }

    /// Lists the files again if one of them has changed.
    fn list(&mut self) -> Result<(), Closed> {
        // Before reading, so that a change in between is noticed.
        let stamps = self.stamps();
        if stamps.is_some() && stamps == self.stamps {
            return Ok(());
        }
        let before = self.listed.clone().unwrap_or_default();
        let listed = match self.open() {
            Ok((project, files)) => {
                // Until the uses are found again, those from before are the best guess.
                let known = before.assets.iter().flatten();
                let known: HashMap<_, _> = known
                    .map(|asset| ((asset.kind, &*asset.name), asset.is_used))
                    .collect();
                let assets = assets(&files, |kind, name, _| *known.get(&(kind, name))?);
                self.new = Some((project, files));
                self.stamps = stamps;
                Listed {
                    assets: Some(assets),
                    ..before
                }
            }
            Err(error) => {
                (self.new, self.stamps) = (None, None);
                Listed {
                    problem: Some(error.to_string()),
                    ..Listed::default()
                }
            }
        };
        self.send(listed)
    }

    /// Reads all maps and scripts, if a file has changed since the last time.
    fn find_used(&mut self) -> Result<(), Closed> {
        let Some((project, files)) = self.new.take() else {
            return Ok(());
        };
        let listed = match library::find_used(&project, &files) {
            Ok(known) => {
                let missing = known.missing.into_iter().map(|missing| MissingAsset {
                    kind: missing.kind.in_panel(),
                    file: missing.file,
                    used_by: missing.used_by,
                    line: missing.line,
                });
                let is_used = |_, _: &str, file: &str| Some(known.used.contains(file));
                Listed {
                    assets: Some(assets(&files, is_used)),
                    missing: missing.collect(),
                    problem: None,
                }
            }
            Err(error) => Listed {
                assets: Some(assets(&files, |_, _, _| None)),
                missing: Vec::new(),
                problem: Some(error.to_string()),
            },
        };
        self.send(listed)
    }

    fn open(&self) -> Result<(Project, Files), Error> {
        let project = self.context.get::<Workspace>()?.open(&self.project)?;
        let files = library::files(&project).map_err(|error| error.inside(&self.project))?;
        Ok((project, files))
    }

    /// `None` if there is no such project.
    fn stamps(&self) -> Option<Stamps> {
        let files = self.context.get::<Workspace>().ok()?;
        let files = files.find_files(&self.project).ok()?;
        let mut stamps = Stamps::new();
        let mut folders = FOLDERS.map(String::from).to_vec();
        while let Some(folder) = folders.pop() {
            let name = Name::new(&folder);
            let entries = name.and_then(|name| files.list(&name, MAX_FILES));
            for Entry { name, kind } in entries.unwrap_or_default() {
                let path = format!("{folder}/{name}");
                match kind {
                    EntryKind::Folder => folders.push(path),
                    _ => stamps.extend(stamp(&files, path)),
                }
            }
        }
        for file in [ProjectSettings::FILE, LOCK] {
            stamps.extend(stamp(&files, file.into()));
        }
        Some(stamps)
    }

    fn send(&mut self, listed: Listed) -> Result<(), Closed> {
        if self.listed.as_ref() == Some(&listed) {
            return Ok(());
        }
        self.listed = Some(listed.clone());
        self.news.send(listed).map_err(|_| Closed)
    }
}

/// Nothing for a name that the engine reads no files with.
fn stamp(files: &Folder, file: String) -> Option<(String, Option<Stamp>)> {
    let stamp = files.stamp(&Name::new(&file).ok()?);
    Some((file, stamp))
}

/// Everything in `files`, sorted by kind and name. `is_used` gets the kind, the name and the
/// file.
fn assets(files: &Files, is_used: impl Fn(AssetKind, &str, &str) -> Option<bool>) -> Vec<Asset> {
    let mut found = BTreeMap::new();
    for (kind, files) in files {
        for (name, origin) in files {
            let asset = Asset {
                kind: kind.in_panel(),
                name: name.clone(),
                file: origin.file.clone(),
                package: origin.package.clone(),
                is_used: is_used(kind.in_panel(), name, &kind.file(name)),
            };
            // Materials come first, and hide the textures with their names.
            found.entry((kind.in_panel(), name)).or_insert(asset);
        }
    }
    found.into_values().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SETTINGS: &str = "format = 1\nname = \"Game\"\nversion = \"1.0.0\"\nauthor = \"A\"\n\
        license = \"MIT\"\nstart_map = \"maps/start.map\"\n";
    const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -4 -4 -1  max 4 4 0  texture bark\n";
    const THEME: &[u8] = include_bytes!("../../../../test-files/music/theme.ogg");

    /// A workspace with the project `game`.
    struct Game(PathBuf);

    impl Game {
        fn new(test: &str) -> Self {
            let name = format!("isotope-listing-{test}-{}", std::process::id());
            let game = Self(std::env::temp_dir().join(name));
            let _ = fs::remove_dir_all(&game.0);
            game.write("isotope.toml", SETTINGS);
            game.write("maps/start.map", MAP);
            game
        }

        fn write(&self, file: &str, bytes: impl AsRef<[u8]>) {
            let path = self.0.join("game").join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }

        /// Draws frames that ask for `sounds` until `is_done`.
        fn until(
            &self,
            listing: &mut Listing,
            sounds: &[(AssetKind, &str)],
            is_done: impl Fn(&Listing) -> bool,
        ) {
            let start = Instant::now();
            loop {
                listing.follow();
                let is_done = is_done(listing);
                listing.assets();
                for (kind, name) in sounds {
                    listing.sound_details(*kind, name);
                }
                listing.go_on(&self.0, "game").unwrap();
                if is_done {
                    return;
                }
                let problem = listing.problem();
                assert!(start.elapsed().as_secs() < 60, "it never came: {problem:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn is_used(listing: &Listing, kind: AssetKind, name: &str) -> Option<bool> {
        let mut assets = listing.assets()?.iter();
        assets.find(|a| (a.kind, &*a.name) == (kind, name))?.is_used
    }

    /// A wave that is loud only in its second half.
    fn wav(samples: u32) -> Vec<u8> {
        let bytes = samples * 2;
        let mut file = b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
        file.extend(8000u32.to_le_bytes());
        file.extend(16000u32.to_le_bytes());
        file.extend(*b"\x02\0\x10\0data");
        file.extend(bytes.to_le_bytes());
        for i in 0..samples {
            let sample = if i < samples / 2 { 0i16 } else { 16384 };
            file.extend(sample.to_le_bytes());
        }
        file
    }

    #[test]
    fn the_names_come_first_and_then_what_is_used() {
        let game = Game::new("order");
        game.write("materials/bark.toml", "texture = \"tree\"\n");
        game.write("textures/bark.png", "never read");
        game.write("textures/old.png", "never read");
        game.write("models/yard/drum.glb", "never read");
        game.write("sounds/bell.wav", "never read");
        let (sender, news) = channel();
        let context = crate::context(game.0.clone());
        let mut reader = Reader::new(context, "game".into(), sender);
        assert!(reader.list().is_ok());
        let first = news.try_recv().unwrap();
        let assets = first.assets.unwrap();
        assert!(assets.iter().all(|asset| asset.is_used.is_none()));
        assert!(assets.is_sorted_by_key(|asset| (asset.kind, asset.name.clone())));
        let files = |assets: &[Asset], is_used| {
            let own = assets.iter().filter(|asset| asset.is_used == is_used);
            own.filter_map(|asset| asset.file.clone())
                .collect::<Vec<_>>()
        };
        // The material hides the texture with its name.
        let own = [
            "materials/bark.toml",
            "textures/old.png",
            "models/yard/drum.glb",
            "sounds/bell.wav",
        ];
        assert_eq!(files(&assets, None), own);

        assert!(reader.find_used().is_ok());
        let second = news.try_recv().unwrap();
        let assets = second.assets.unwrap();
        assert_eq!(files(&assets, Some(true)), own[..1]);
        assert_eq!(files(&assets, Some(false)), own[1..]);
        let missing = MissingAsset {
            kind: AssetKind::Material,
            file: "textures/tree.png".into(),
            used_by: "materials/bark.toml".into(),
            line: None,
        };
        assert_eq!(second.missing, [missing]);

        // Nothing has changed.
        assert!(reader.list().is_ok() && reader.new.is_none());
        assert!(news.try_recv().is_err());
        // What is known stays until the maps have been read again.
        game.write("textures/new.png", "never read");
        assert!(reader.list().is_ok());
        let third = news.try_recv().unwrap();
        assert_eq!(files(&third.assets.unwrap(), None), ["textures/new.png"]);
        assert_eq!(third.missing, second.missing);
    }

    #[test]
    fn a_changed_map_and_a_broken_project_are_noticed() {
        let game = Game::new("changes");
        game.write("textures/bark.png", "never read");
        game.write("textures/moss.png", "never read");
        let mut listing = Listing::default();
        let used = |name: &'static str, expected| {
            move |listing: &Listing| is_used(listing, AssetKind::Material, name) == Some(expected)
        };
        game.until(&mut listing, &[], used("moss", false));
        assert!(!listing.is_loading());
        game.write("maps/start.map", MAP.replace("bark", "moss"));
        game.until(&mut listing, &[], used("moss", true));
        assert_eq!(is_used(&listing, AssetKind::Material, "bark"), Some(false));

        game.write("isotope.toml", "wrong");
        game.until(&mut listing, &[], |listing| listing.problem().is_some());
        assert!(listing.assets().is_none() && !listing.is_loading());
        game.write("isotope.toml", SETTINGS);
        game.until(&mut listing, &[], used("moss", true));
        assert_eq!(listing.problem(), None);

        // Nothing asks any more, once in a frame before and once in this one.
        listing.go_on(&game.0, "game").unwrap();
        listing.go_on(&game.0, "game").unwrap();
        assert!(listing.work.is_none() && listing.assets().is_none());
    }

    #[test]
    fn details_of_sounds_follow_their_files() {
        let game = Game::new("sounds");
        game.write("sounds/bell.wav", wav(4000));
        game.write("sounds/broken.wav", "not a sound");
        game.write("music/theme.ogg", THEME);
        game.write("music/broken.ogg", "not music");
        let bell = (AssetKind::Sound, "bell");
        let theme = (AssetKind::Music, "theme");
        let all = [
            bell,
            theme,
            (AssetKind::Sound, "broken"),
            (AssetKind::Music, "broken"),
            (AssetKind::Sound, "gone"),
        ];
        let mut listing = Listing::default();
        let is_ready = |listing: &Listing| {
            let mut details = all
                .iter()
                .map(|(kind, name)| listing.sound_details(*kind, name));
            details.all(|details| details.is_some())
        };
        game.until(&mut listing, &all, is_ready);
        let details = listing.sound_details(bell.0, bell.1).unwrap();
        assert_eq!((details.seconds, details.rate), (0.5, 8000));
        assert_eq!(details.loudness, [[0.0; 32], [0.5; 32]].concat());
        assert_eq!(details.problem, None);
        let details = listing.sound_details(theme.0, theme.1).unwrap();
        assert_eq!((details.seconds, details.rate), (24.0, 32000));
        assert!(details.loudness.is_empty() && details.problem.is_none());
        for ((kind, name), file) in all[2..].iter().zip(["sounds/br", "music/br", "sounds/go"]) {
            let problem = listing.sound_details(*kind, name).unwrap().problem.clone();
            assert!(problem.as_ref().unwrap().starts_with(file), "{problem:?}");
        }

        game.write("sounds/bell.wav", wav(8000));
        game.until(&mut listing, &[bell], |listing| {
            listing.sound_details(bell.0, bell.1).unwrap().seconds == 1.0
        });
        // Nobody asked for it any more.
        assert!(listing.sound_details(theme.0, theme.1).is_none());
    }

    #[test]
    fn no_frame_waits_for_a_project_with_thousands_of_files() {
        let game = Game::new("many");
        for i in 0..1000 {
            game.write(&format!("materials/m{i}.toml"), "texture = \"crate\"\n");
            game.write(&format!("models/m{i}.glb"), "");
            game.write(&format!("sounds/m{i}.wav"), "");
        }
        // A thread that never gets ready. A frame that waited for it would hang here, and one
        // that read the files itself would have them.
        let ((sender, news), (_end, _ended)) = (channel(), channel());
        let mut stuck = Listing {
            work: Some(Work { news, _end }),
            ..Listing::default()
        };
        for _ in 0..3 {
            assert!(!stuck.follow() && stuck.assets().is_none());
            stuck.go_on(&game.0, "game").unwrap();
            assert!(stuck.is_loading());
        }
        drop(sender);
        assert!(stuck.follow() && stuck.problem().is_some());

        let mut listing = Listing::default();
        let has_all = |listing: &Listing| listing.assets().is_some_and(|all| all.len() >= 3000);
        game.until(&mut listing, &[], has_all);
        game.until(&mut listing, &[], |listing| !listing.is_loading());
        assert_eq!(is_used(&listing, AssetKind::Sound, "m7"), Some(false));
    }
}
