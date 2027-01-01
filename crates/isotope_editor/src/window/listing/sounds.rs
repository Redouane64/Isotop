// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The details of the sounds that people see. This has a thread of its own, so that they don't
//! wait until all maps have been read.

use super::{CHECK, Closed};
use crate::library::Kind;
use crate::maps::load_parts;
use crate::sound_details::{music_details, sound_details};
use assets::{Assets, Folder, Name, Source, Stamp};
use audio_api::MusicFormats;
use commands::Context;
use editor_api::{AssetKind, SoundDetails};
use packages::LOCK;
use project::{MAX_SETTINGS_BYTES, Workspace};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};

type Key = (AssetKind, String);
type Keys = BTreeSet<Key>;
type News = (Key, SoundDetails);

#[derive(Default)]
pub struct Sounds {
    work: Option<Work>,
    /// Of those in `wanted`, as far as they are ready.
    shown: HashMap<Key, SoundDetails>,
    /// What the thread was asked for last.
    wanted: Keys,
    /// What was asked for in this frame.
    asked: RefCell<Keys>,
    /// Whether the thread ended by itself.
    has_failed: bool,
}

struct Work {
    wanted: Sender<Keys>,
    news: Receiver<News>,
}

impl Sounds {
    pub fn details(&self, kind: AssetKind, name: &str) -> Option<&SoundDetails> {
        let key = (kind, name.into());
        let details = self.shown.get(&key);
        self.asked.borrow_mut().insert(key);
        details
    }

    pub fn problem(&self) -> Option<&str> {
        let problem = "reading the sounds failed; close what shows them and open it again";
        self.has_failed.then_some(problem)
    }

    pub fn follow(&mut self) -> bool {
        let mut is_new = false;
        while let Some(work) = &self.work {
            match work.news.try_recv() {
                Ok((key, details)) => {
                    // The others are no longer in view.
                    if self.wanted.contains(&key) {
                        self.shown.insert(key, details);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    is_new |= !self.has_failed;
                    self.has_failed = true;
                    break;
                }
            }
            is_new = true;
        }
        is_new
    }

    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        let asked = self.asked.take();
        if asked.is_empty() {
            *self = Self::default();
            return Ok(());
        }
        let work = match &mut self.work {
            Some(work) => work,
            None => self
                .work
                .insert(Work::start(workspace.into(), project.into())?),
        };
        if asked != self.wanted {
            self.shown.retain(|key, _| asked.contains(key));
            // If the thread has ended, `follow` says so.
            let _ = work.wanted.send(asked.clone());
            self.wanted = asked;
        }
        Ok(())
    }

    pub fn is_loading(&self) -> bool {
        !self.has_failed && self.wanted.iter().any(|key| !self.shown.contains_key(key))
    }
}

impl Work {
    fn start(workspace: PathBuf, project: String) -> std::io::Result<Self> {
        let (wanted, asks) = channel();
        let (sender, news) = channel();
        let work = move || {
            let context = crate::context(workspace);
            // Fails once nobody listens any more.
            let _ = Reader::new(context, project, sender).run(&asks);
        };
        let thread = std::thread::Builder::new().name("sound details".into());
        thread.spawn(work)?;
        Ok(Self { wanted, news })
    }
}

struct Reader {
    context: Context,
    project: String,
    news: Sender<News>,
    /// The lock file, because files in packages have no stamps.
    lock: Option<Vec<u8>>,
    /// `None` while the project can't be opened.
    files: Option<Files>,
    /// What the window has, each with the stamp of its file.
    shown: HashMap<Key, Option<Stamp>>,
}

struct Files {
    folder: Folder,
    assets: Assets,
    music: MusicFormats,
}

impl Reader {
    fn new(context: Context, project: String, news: Sender<News>) -> Self {
        Self {
            context,
            project,
            news,
            lock: None,
            files: None,
            shown: HashMap::new(),
        }
    }

    fn run(&mut self, asks: &Receiver<Keys>) -> Result<(), Closed> {
        let mut wanted = Keys::new();
        let mut newer: Option<Keys> = None;
        loop {
            let next = match newer.take() {
                Some(newer) => Ok(newer),
                None => asks.recv_timeout(CHECK),
            };
            match next {
                Ok(next) => {
                    // Of what people scrolled past meanwhile, nothing is read.
                    for next in std::iter::once(next).chain(asks.try_iter()) {
                        wanted = next;
                        // The window has forgotten the others.
                        self.shown.retain(|key, _| wanted.contains(key));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            }
            self.open();
            for key in &wanted {
                self.show(key)?;
                newer = asks.try_recv().ok();
                if newer.is_some() {
                    break;
                }
            }
        }
    }

    /// Starts afresh if the packages have changed.
    fn open(&mut self) {
        let folder = self.context.get::<Workspace>().ok();
        let folder = folder.and_then(|files| files.find_files(&self.project).ok());
        let Some(folder) = folder else {
            self.files = None;
            return;
        };
        let lock = folder.read_path(LOCK, MAX_SETTINGS_BYTES).ok();
        if self.files.is_some() && self.lock == lock {
            return;
        }
        self.lock = lock;
        self.shown.clear();
        let opened = load_parts(&self.context, Some(&self.project)).ok();
        self.files = opened.map(|(maps, mut registry)| Files {
            folder,
            assets: maps.assets(registry.take().unwrap_or_default()),
            music: registry.take().unwrap_or_default(),
        });
    }

    /// Sends what the window does not have, or whose file has changed.
    fn show(&mut self, key: &Key) -> Result<(), Closed> {
        let Some(files) = &self.files else {
            return Ok(());
        };
        let (kind, name) = key;
        let is_music = *kind == AssetKind::Music;
        let kind = if is_music { Kind::Music } else { Kind::Sound };
        let file = kind.file(name);
        // Before reading, so that a change in between is noticed.
        let stamp = Name::new(&file).ok();
        let stamp = stamp.and_then(|name| files.folder.stamp(&name));
        if self.shown.get(key) == Some(&stamp) {
            return Ok(());
        }
        let details = match is_music {
            true => music_details(&files.assets, &files.music, &file),
            false => sound_details(&files.assets, &file),
        };
        let details = details.unwrap_or_else(|problem| SoundDetails {
            problem: Some(problem.to_string()),
            ..SoundDetails::default()
        });
        self.shown.insert(key.clone(), stamp);
        self.news.send((key.clone(), details)).map_err(|_| Closed)
    }
}
