// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The materials of the project with small pictures, for the panels that ask. A thread
//! reads the files, one at a time, and only while such a panel is in view.

use crate::library;
use crate::maps::load_parts;
use assets::{Asset, Assets, Name, Source, Sources, Stamp, Texture};
use commands::{Context, Error};
use editor_api::{Library, MapMaterial};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use ui_egui::egui::load::SizedTexture;
use ui_egui::egui::{self, ColorImage, TextureHandle, TextureOptions};

/// The largest width and height, in pixels.
const SIZE: u32 = 64;
/// How often to look whether files have changed.
const CHECK: Duration = Duration::from_millis(500);
/// Pictures that the thread keeps, for when people scroll back. Each has up to 16 KiB.
const MAX_KEPT: usize = 1024;

/// Names of materials.
type Names = BTreeSet<String>;

#[derive(Default)]
pub struct Pictures {
    work: Option<Work>,
    materials: Option<Vec<MapMaterial>>,
    problem: Option<String>,
    /// Of those in `wanted`, as far as they are ready.
    shown: HashMap<String, TextureHandle>,
    /// What the thread was asked for last.
    wanted: Names,
    /// What came from the thread since the last frame.
    new: Vec<(String, Arc<ColorImage>)>,
    /// What panels asked for in this frame.
    asked: RefCell<Names>,
    is_in_view: Cell<bool>,
}

struct Work {
    wanted: Sender<Names>,
    news: Receiver<News>,
}

enum News {
    Materials(Result<Vec<MapMaterial>, String>),
    Picture(String, Arc<ColorImage>),
}

impl Library for Pictures {
    fn materials(&self) -> Option<&[MapMaterial]> {
        self.is_in_view.set(true);
        self.materials.as_deref()
    }

    fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn picture(&self, material: &str) -> Option<SizedTexture> {
        self.asked.borrow_mut().insert(material.into());
        self.shown.get(material).map(SizedTexture::from_handle)
    }
}

impl Pictures {
    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let mut is_new = false;
        while let Some(work) = &self.work {
            match work.news.try_recv() {
                Ok(News::Materials(materials)) => {
                    (self.materials, self.problem) = match materials {
                        Ok(materials) => (Some(materials), None),
                        Err(problem) => (None, Some(problem)),
                    };
                }
                Ok(News::Picture(name, image)) => {
                    // The others are no longer in view.
                    if self.wanted.contains(&name) {
                        self.new.push((name, image));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let stopped = "reading the materials failed; close the panel and open it again";
                    is_new |= self.problem.replace(stopped.into()).as_deref() != Some(stopped);
                    break;
                }
            }
            is_new = true;
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, context: &egui::Context) {
        for (name, image) in self.new.drain(..) {
            let handle = context.load_texture(&name, image, TextureOptions::LINEAR);
            self.shown.insert(name, handle);
        }
    }

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        let asked = self.asked.take();
        if !self.is_in_view.take() {
            if self.work.is_some() {
                *self = Self::default();
            }
            return Ok(());
        }
        let work = match &mut self.work {
            Some(work) => work,
            None => self
                .work
                .insert(Work::start(workspace.into(), project.into())?),
        };
        if asked != self.wanted {
            self.shown.retain(|name, _| asked.contains(name));
            self.new.retain(|(name, _)| asked.contains(name));
            // If the thread has ended, `follow` says so.
            let _ = work.wanted.send(asked.clone());
            self.wanted = asked;
        }
        Ok(())
    }

    /// Whether something that is in view is not ready yet.
    pub fn is_loading(&self) -> bool {
        let is_ready = |name: &String| self.shown.contains_key(name);
        self.work.is_some()
            && self.problem.is_none()
            && (self.materials.is_none() || !self.wanted.iter().all(is_ready))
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
        let thread = std::thread::Builder::new().name("pictures".into());
        thread.spawn(work)?;
        Ok(Self { wanted, news })
    }
}

struct Closed;

struct Reader {
    context: Context,
    project: String,
    news: Sender<News>,
    materials: Option<Result<Vec<MapMaterial>, String>>,
    /// `None` while they can't be listed.
    files: Option<(Sources, Assets)>,
    made: HashMap<String, Made>,
    /// Those of `made` that the window has.
    shown: Names,
}

/// A picture, and the files that it was made from.
struct Made {
    files: Vec<(Name, Option<Stamp>)>,
    image: Arc<ColorImage>,
}

impl Reader {
    fn new(context: Context, project: String, news: Sender<News>) -> Self {
        Self {
            context,
            project,
            news,
            materials: None,
            files: None,
            made: HashMap::new(),
            shown: Names::new(),
        }
    }

    fn run(&mut self, asks: &Receiver<Names>) -> Result<(), Closed> {
        let mut wanted = Names::new();
        let mut listed: Option<Instant> = None;
        loop {
            if listed.is_none_or(|at| at.elapsed() >= CHECK) {
                self.list()?;
                listed = Some(Instant::now());
            }
            let mut newer = None;
            for name in &wanted {
                self.show(name)?;
                newer = asks.try_recv().ok();
                if newer.is_some() {
                    break;
                }
            }
            if self.made.len() > MAX_KEPT {
                self.made.retain(|name, _| wanted.contains(name));
            }
            let newer = match newer {
                Some(newer) => Ok(newer),
                None => asks.recv_timeout(CHECK),
            };
            match newer {
                Ok(newer) => {
                    wanted = newer;
                    // The window has forgotten the others.
                    self.shown.retain(|name| wanted.contains(name));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            }
        }
    }
    /// Reads the names again. Sends them, and starts afresh, if they have changed.
    fn list(&mut self) -> Result<(), Closed> {
        let opened = self.open();
        let (materials, files) = match opened {
            Ok((materials, files)) => (Ok(materials), Some(files)),
            Err(error) => (Err(error.to_string()), None),
        };
        if self.materials.as_ref() == Some(&materials) {
            return Ok(());
        }
        self.materials = Some(materials.clone());
        self.files = files;
        self.made.clear();
        self.shown.clear();
        self.send(News::Materials(materials))
    }

    fn open(&self) -> Result<(Vec<MapMaterial>, (Sources, Assets)), Error> {
        let (maps, mut registry) = load_parts(&self.context, Some(&self.project))?;
        let project = maps.project.as_ref();
        let materials = library::materials(project)?.into_iter();
        let materials = materials.map(|(name, origin)| MapMaterial {
            name,
            file: origin.file,
            package: origin.package,
        });
        let sources = project.map(|project| project.files().clone());
        let sources = sources.unwrap_or_else(|| Sources::new(Vec::new()));
        // Nothing follows the files, so each picture is only in memory while it is made.
        let assets = maps.assets(registry.take().unwrap_or_default());
        Ok((materials.collect(), (sources, assets)))
    }

    /// Sends a picture that the window does not have, or whose files have changed.
    fn show(&mut self, name: &str) -> Result<(), Closed> {
        let Some((sources, assets)) = &self.files else {
            return Ok(());
        };
        let is_same = |(file, stamp): &(Name, _)| sources.stamp(file) == *stamp;
        let made = self.made.get(name);
        let made = made.filter(|made| made.files.iter().all(is_same));
        let image = match made {
            Some(_) if self.shown.contains(name) => return Ok(()),
            Some(made) => made.image.clone(),
            None => {
                let made = Made::new(name, sources, assets);
                let image = made.image.clone();
                self.made.insert(name.into(), made);
                image
            }
        };
        self.shown.insert(name.into());
        self.send(News::Picture(name.into(), image))
    }

    fn send(&self, news: News) -> Result<(), Closed> {
        self.news.send(news).map_err(|_| Closed)
    }
}

impl Made {
    fn new(name: &str, sources: &Sources, assets: &Assets) -> Self {
        // Before reading, so that a change in between is noticed.
        let stamp = |file: String| {
            let name = Name::new(&file).ok()?;
            let stamp = sources.stamp(&name);
            Some((name, stamp))
        };
        let mut files = Vec::from_iter(stamp(format!("materials/{name}.toml")));
        let material = content::material(assets, name).get().clone();
        files.extend(stamp(format!("textures/{}.png", material.texture)));
        let texture = content::texture(assets, &material);
        let mut small = Texture::clone(texture.get());
        small.limit(SIZE);
        let size = [small.width, small.height].map(|n| n as usize);
        // Even smaller ones follow it.
        let rgba = &small.rgba[..size[0] * size[1] * 4];
        Self {
            files,
            image: Arc::new(ColorImage::from_rgba_unmultiplied(size, rgba)),
        }
    }
}
