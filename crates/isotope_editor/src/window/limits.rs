// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Compares the model that people look at with its limits. A thread reads it, and only
//! while something asks for it.

use crate::reduce::{self, Heavy, type_name};
use assets::{Name, Source, Stamp};
use commands::Context;
use editor_api::{ModelLimits, Weight};
use packages::LOCK;
use project::{ProjectSettings, SettingsFile, Workspace};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::Duration;
use ui_egui::egui;

/// How often to look whether files have changed.
const CHECK: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Limits {
    work: Option<Work>,
    /// What the thread said last about the model in `wanted`.
    shown: Option<News>,
    /// What the thread was asked for last.
    wanted: String,
    /// Nothing more comes from the thread.
    has_stopped: bool,
    /// What was asked for in this frame.
    asked: RefCell<Option<String>>,
}

struct Work {
    wanted: Sender<String>,
    news: Receiver<News>,
}

#[derive(Clone, Debug, PartialEq)]
struct News {
    model: String,
    /// `None` if the file can't be read. `Library::model_details` says why.
    limits: Option<ModelLimits>,
    /// Whether the lighter copy is still to come.
    is_reducing: bool,
}

impl Limits {
    pub fn of(&self, model: &str) -> Option<&ModelLimits> {
        *self.asked.borrow_mut() = Some(model.into());
        let shown = self.shown.as_ref().filter(|shown| shown.model == model)?;
        shown.limits.as_ref()
    }

    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let mut is_new = false;
        while let Some(work) = self.work.as_ref().filter(|_| !self.has_stopped) {
            match work.news.try_recv() {
                // People no longer look at the others.
                Ok(news) if news.model != self.wanted => continue,
                Ok(news) => self.shown = Some(news),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.has_stopped = true,
            }
            is_new = true;
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, _context: &egui::Context) {}

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        let Some(asked) = self.asked.take() else {
            *self = Self::default();
            return Ok(());
        };
        let work = match &mut self.work {
            Some(work) => work,
            None => self
                .work
                .insert(Work::start(workspace.into(), project.into())?),
        };
        if asked != self.wanted {
            // If the thread has ended, `follow` says so.
            let _ = work.wanted.send(asked.clone());
            (self.wanted, self.shown) = (asked, None);
        }
        Ok(())
    }

    /// Whether something that is in view is not ready yet, or moves.
    pub fn is_loading(&self) -> bool {
        let is_ready = self.shown.as_ref().is_some_and(|shown| !shown.is_reducing);
        self.work.is_some() && !self.has_stopped && !is_ready
    }
}

impl Work {
    fn start(workspace: PathBuf, project: String) -> std::io::Result<Self> {
        let (wanted, asks) = channel();
        let (sender, news) = channel();
        let work = move || {
            let context = crate::context(workspace);
            let mut reader = Reader {
                context,
                project,
                news: sender,
                told: None,
            };
            // Fails once nobody listens any more.
            let _ = reader.run(&asks);
        };
        let thread = std::thread::Builder::new().name("limits".into());
        thread.spawn(work)?;
        Ok(Self { wanted, news })
    }
}

struct Closed;

/// The thread.
struct Reader {
    context: Context,
    project: String,
    news: Sender<News>,
    told: Option<News>,
}

/// Of the model, the settings and the packages, because files in packages have none.
type Stamps = [Option<Stamp>; 3];

impl Reader {
    fn run(&mut self, asks: &Receiver<String>) -> Result<(), Closed> {
        let mut model = asks.recv().map_err(|_| Closed)?;
        let mut seen: Option<Stamps> = None;
        loop {
            // Before reading, so that a change in between is noticed.
            let stamps = self.stamps(&model);
            let mut newer = None;
            if seen != Some(stamps) {
                // A project that doesn't open can have many reasons, so it is tried again.
                let opened = self.context.get::<Workspace>().ok();
                let opened = opened.and_then(|all| all.open(&self.project).ok());
                seen = opened.is_some().then_some(stamps);
                let heavy = opened.and_then(|project| Heavy::read(&project, &file(&model)).ok());
                let limits = heavy.as_ref().map(|heavy| describe(&heavy.limits));
                let heavy = heavy.filter(|heavy| heavy.limits.over);
                self.tell(&model, limits.clone(), heavy.is_some())?;
                if let (Some(heavy), Some(limits)) = (heavy, limits) {
                    newer = match asks.try_recv() {
                        Ok(newer) => Some(newer),
                        Err(TryRecvError::Disconnected) => return Err(Closed),
                        Err(TryRecvError::Empty) => {
                            let lighter = heavy.lighter();
                            let lighter = lighter.map(|model| reduce::Weight::new(&model).into());
                            let limits = ModelLimits {
                                lighter: Some(lighter),
                                ..limits
                            };
                            self.tell(&model, Some(limits), false)?;
                            None
                        }
                    };
                }
            }
            let newer = match newer {
                Some(newer) => Ok(newer),
                None => asks.recv_timeout(CHECK),
            };
            match newer {
                // What people looked at only shortly is not read.
                Ok(newer) => {
                    model = asks.try_iter().last().unwrap_or(newer);
                    (seen, self.told) = (None, None);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            }
        }
    }

    fn stamps(&self, model: &str) -> Stamps {
        let files = self.context.get::<Workspace>().ok();
        let files = files.and_then(|all| all.find_files(&self.project).ok());
        [&file(model), ProjectSettings::FILE, LOCK]
            .map(|name| files.as_ref()?.stamp(&Name::new(name).ok()?))
    }

    /// Unless the window knows it already.
    fn tell(
        &mut self,
        model: &str,
        limits: Option<ModelLimits>,
        is_reducing: bool,
    ) -> Result<(), Closed> {
        let news = News {
            model: model.into(),
            limits,
            is_reducing,
        };
        if self.told.as_ref() != Some(&news) {
            self.told = Some(news.clone());
            self.news.send(news).map_err(|_| Closed)?;
        }
        Ok(())
    }
}

fn file(model: &str) -> String {
    format!("models/{model}.glb")
}

fn describe(limits: &reduce::Limits) -> ModelLimits {
    ModelLimits {
        model_type: type_name(limits.model_type),
        is_named: limits.is_named,
        limit: limits.limit.into(),
        now: limits.now.into(),
        before: limits.before.map(Weight::from),
        lighter: None,
    }
}

impl From<reduce::Weight> for Weight {
    fn from(weight: reduce::Weight) -> Self {
        Self {
            triangles: weight.triangles as usize,
            texture_size: weight.texture_size,
            bones: weight.bones as usize,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::Importer;
    use assets::Folder;
    use blender::Converted;
    use commands::Commands;
    use serde_json::{Value, json};
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::time::Instant;

    /// 1216 triangles and a texture of 512 x 256.
    const DRUM: &[u8] = include_bytes!("../../../../test-files/models/drum.glb");
    /// 1498 triangles and 22 bones.
    const PLAYER: &[u8] = include_bytes!("../../../../test-files/models/player.glb");

    /// A workspace with the project `game`, which is deleted afterwards.
    struct Game {
        workspace: PathBuf,
        settings: String,
        limits: Limits,
    }

    impl Drop for Game {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.workspace);
        }
    }

    impl Game {
        fn new(test: &str) -> Self {
            let name = format!("isotope-limits-{test}-{}", std::process::id());
            let mut game = Self {
                workspace: std::env::temp_dir().join(name),
                settings: String::new(),
                limits: Limits::default(),
            };
            fs::create_dir_all(&game.workspace).unwrap();
            game.run("create-project", json!({ "folder": "game", "author": "A" }));
            fs::create_dir_all(game.file("models")).unwrap();
            game.settings = fs::read_to_string(game.file("isotope.toml")).unwrap();
            game
        }

        fn file(&self, name: &str) -> PathBuf {
            self.workspace.join("game").join(name)
        }

        fn write(&self, name: &str, content: impl AsRef<[u8]>) {
            fs::write(self.file(name), content).unwrap();
        }

        fn add_settings(&self, more: &str) {
            self.write("isotope.toml", format!("{}\n{more}", self.settings));
        }

        fn run(&self, command: &str, input: Value) -> Value {
            let mut registry = modules::assemble(crate::MODULES).unwrap();
            let commands: Commands = crate::commands(&mut registry).unwrap();
            let call = commands::Call {
                command,
                input,
                confirmed: false,
            };
            let mut context = crate::context(self.workspace.clone());
            commands.run(&mut context, call).unwrap()
        }

        /// As the window does in each frame, until `is_done`.
        fn wait(&mut self, model: &str, is_done: impl Fn(&Limits, Option<&ModelLimits>) -> bool) {
            let start = Instant::now();
            loop {
                self.limits.follow();
                let found = self.limits.of(model).cloned();
                self.limits.go_on(&self.workspace, "game").unwrap();
                if is_done(&self.limits, found.as_ref()) {
                    return;
                }
                assert!(start.elapsed().as_secs() < 60, "{found:?}");
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        fn limits(&mut self, model: &str) -> Option<ModelLimits> {
            self.wait(model, |limits, _| !limits.is_loading());
            self.limits.of(model).cloned()
        }
    }

    #[test]
    fn a_heavy_model_is_compared_with_what_reduce_model_writes() {
        let mut game = Game::new("heavy");
        game.write("models/drum.glb", DRUM);
        let limits = game.limits("drum").unwrap();
        assert_eq!(
            (&*limits.model_type, limits.is_named),
            ("small_prop", false)
        );
        let now = Weight {
            triangles: 1216,
            texture_size: 512,
            bones: 0,
        };
        assert_eq!(
            (limits.now, limits.before, limits.lighter),
            (now, None, None)
        );
        assert_eq!(limits.limit.triangles, 1500);

        // The new settings are noticed.
        game.add_settings(
            "[models.held_item]\ntriangles = 600\ntexture_size = 100\n\
             [model_types]\n\"models/drum.glb\" = \"held_item\"\n",
        );
        game.wait("drum", |_, limits| {
            limits.is_some_and(|limits| limits.is_named)
        });
        let limits = game.limits("drum").unwrap();
        assert_eq!((&*limits.model_type, limits.now), ("held_item", now));
        let output = "game/models/lighter.glb";
        let input = json!({ "folder": "game", "model": "models/drum.glb", "output": output });
        let after = &game.run("reduce-model", input)["after"];
        let lighter = limits.lighter.unwrap().unwrap();
        assert!(lighter.triangles <= 600 && lighter.texture_size <= 100);
        assert_eq!(after["triangles"], lighter.triangles);
        assert_eq!(after["textures"][0][0], lighter.texture_size);
        assert_eq!(after["bones"], lighter.bones);

        let context = crate::context(game.workspace.clone());
        let project = context.get::<Workspace>().unwrap().open("game").unwrap();
        let model = reduce::lighter(&project, "drum").unwrap();
        assert_eq!(model.triangles(), lighter.triangles);

        // A lighter file is noticed too, and then the thread has nothing left to do.
        fs::copy(
            game.file("models/lighter.glb"),
            game.file("models/drum.glb"),
        )
        .unwrap();
        game.wait("drum", |_, limits| {
            limits.is_some_and(|limits| limits.now == lighter)
        });
        assert_eq!(game.limits("drum").unwrap().lighter, None);
        game.limits.asked.take();
        game.limits.go_on(&game.workspace, "game").unwrap();
        assert!(game.limits.work.is_none() && !game.limits.is_loading());
    }

    #[test]
    fn a_model_that_can_not_be_lighter_says_why() {
        let mut game = Game::new("bones");
        game.write("models/guard.glb", PLAYER);
        let limits = game.limits("guard").unwrap();
        assert_eq!((limits.now.bones, limits.limit.bones), (22, 16));
        let reason = limits.lighter.unwrap().unwrap_err();
        assert!(reason.starts_with("the model has 22 bones"), "{reason}");
        // Anyone can write anything into a file.
        game.write("models/bad.glb", "no model");
        for name in ["bad", "gone", "../a b"] {
            assert_eq!(game.limits(name), None);
        }
    }

    #[test]
    fn a_model_from_blender_keeps_how_heavy_it_was() {
        let mut game = Game::new("before");
        game.add_settings("[models.small_prop]\ntriangles = 700\n");
        game.write("models/drum.blend", "1");
        let convert = |_: &Path, _: &Path, _: &AtomicBool| {
            Ok(Converted {
                glb: DRUM.into(),
                warnings: Vec::new(),
            })
        };
        let files = Folder::open(&game.file("")).unwrap();
        let importer = Importer::with(files, Arc::new(convert)).unwrap();
        importer.run("models/drum.blend", &AtomicBool::new(false));
        let limits = game.limits("drum").unwrap();
        assert_eq!(limits.before.unwrap().triangles, 1216);
        assert!(limits.now.triangles <= 700);
        assert_eq!(limits.lighter, None);

        let list = game.run("list-assets", json!({ "folder": "game", "kind": "model" }));
        let listed = &list["assets"][0]["limits"];
        assert_eq!(listed["model_type"], "small_prop");
        assert_eq!(listed["limit"]["triangles"], 700);
        assert_eq!(listed["now"]["triangles"], limits.now.triangles);
        assert_eq!(listed["before"]["triangles"], 1216);
        assert_eq!(listed["over"], false);
    }
}
