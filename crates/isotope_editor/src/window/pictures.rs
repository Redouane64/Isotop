// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The materials of the project with small pictures, for whatever shows them. A thread
//! reads the files, one at a time, and only while something asks for them.

use crate::library;
use crate::maps::load_parts;
use assets::{Asset, Assets, Material, Name, Source, Sources, Stamp, Texture, Transparency};
use commands::{Context, Error};
use editor_api::{Details, Library, MapMaterial};
use packages::LOCK;
use project::{MAX_SETTINGS_BYTES, Workspace};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};
use ui_egui::egui::load::SizedTexture;
use ui_egui::egui::{self, ColorImage, TextureHandle, TextureOptions};

/// The largest width and height of small pictures and of previews, in pixels.
const SMALL: u32 = 64;
const LARGE: u32 = 256;
/// How often to look whether files have changed.
const CHECK: Duration = Duration::from_millis(500);
/// Small pictures that the thread keeps, for when people scroll back. Each has up to 16 KiB.
const MAX_KEPT: usize = 1024;

/// The name of a material, and `SMALL` or `LARGE`.
type Key = (String, u32);
type Keys = BTreeSet<Key>;

#[derive(Clone)]
struct Picture {
    image: Arc<ColorImage>,
    details: Details,
}

#[derive(Default)]
pub struct Pictures {
    work: Option<Work>,
    materials: Option<Vec<MapMaterial>>,
    problem: Option<String>,
    /// Of those in `wanted`, as far as they are ready.
    shown: HashMap<Key, (TextureHandle, Details)>,
    /// What the thread was asked for last.
    wanted: Keys,
    /// What came from the thread since the last frame.
    new: Vec<(Key, Picture)>,
    /// What was asked for in this frame.
    asked: RefCell<Keys>,
    is_in_view: Cell<bool>,
}

struct Work {
    wanted: Sender<Keys>,
    news: Receiver<News>,
}

enum News {
    Materials(Result<Vec<MapMaterial>, String>),
    Picture(Key, Picture),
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
        self.ask(material, SMALL)
    }

    fn preview(&self, material: &str) -> Option<SizedTexture> {
        let small = self.ask(material, SMALL);
        self.ask(material, LARGE).or(small)
    }

    fn details(&self, material: &str) -> Option<&Details> {
        let (_, details) = self.shown.get(&(material.into(), SMALL))?;
        Some(details)
    }
}

impl Pictures {
    fn ask(&self, material: &str, size: u32) -> Option<SizedTexture> {
        self.is_in_view.set(true);
        let key = (material.into(), size);
        let shown = self.shown.get(&key);
        let picture = shown.map(|(handle, _)| SizedTexture::from_handle(handle));
        self.asked.borrow_mut().insert(key);
        picture
    }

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
                Ok(News::Picture(key, picture)) => {
                    // The others are no longer in view.
                    if self.wanted.contains(&key) {
                        self.new.push((key, picture));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let stopped =
                        "reading the materials failed; close what shows them and open it again";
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
        for (key, picture) in self.new.drain(..) {
            let handle = context.load_texture(&key.0, picture.image, TextureOptions::LINEAR);
            self.shown.insert(key, (handle, picture.details));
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
            self.shown.retain(|key, _| asked.contains(key));
            self.new.retain(|(key, _)| asked.contains(key));
            // If the thread has ended, `follow` says so.
            let _ = work.wanted.send(asked.clone());
            self.wanted = asked;
        }
        Ok(())
    }

    /// Whether something that is in view is not ready yet.
    pub fn is_loading(&self) -> bool {
        let is_ready = |key: &Key| self.shown.contains_key(key);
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
    /// The lock file, because files in packages have no stamps.
    lock: Option<Vec<u8>>,
    /// `None` while they can't be listed.
    files: Option<(Sources, Assets)>,
    made: HashMap<Key, Made>,
    /// Those of `made` that the window has.
    shown: Keys,
}

/// A picture, and the files that it was made from.
struct Made {
    files: Vec<(Name, Option<Stamp>)>,
    picture: Picture,
}

impl Reader {
    fn new(context: Context, project: String, news: Sender<News>) -> Self {
        Self {
            context,
            project,
            news,
            materials: None,
            lock: None,
            files: None,
            made: HashMap::new(),
            shown: Keys::new(),
        }
    }

    fn run(&mut self, asks: &Receiver<Keys>) -> Result<(), Closed> {
        let mut wanted = Keys::new();
        let mut listed: Option<Instant> = None;
        loop {
            if listed.is_none_or(|at| at.elapsed() >= CHECK) {
                self.list()?;
                listed = Some(Instant::now());
            }
            let mut newer = None;
            for key in &wanted {
                self.show(key)?;
                newer = asks.try_recv().ok();
                if newer.is_some() {
                    break;
                }
            }
            let is_full = self.made.len() > MAX_KEPT;
            self.made
                .retain(|key, _| wanted.contains(key) || (key.1 == SMALL && !is_full));
            let newer = match newer {
                Some(newer) => Ok(newer),
                None => asks.recv_timeout(CHECK),
            };
            match newer {
                Ok(newer) => {
                    // Of what people scrolled past meanwhile, nothing is made.
                    for newer in std::iter::once(newer).chain(asks.try_iter()) {
                        wanted = newer;
                        // The window has forgotten the others.
                        self.shown.retain(|key| wanted.contains(key));
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            }
        }
    }
    /// Reads the names again. Sends them, and starts afresh, if they have changed.
    fn list(&mut self) -> Result<(), Closed> {
        // Before opening, so that a change in between is noticed.
        let lock = self.read_lock();
        let opened = self.open();
        let (materials, files) = match opened {
            Ok((materials, files)) => (Ok(materials), Some(files)),
            Err(error) => (Err(error.to_string()), None),
        };
        if self.materials.as_ref() == Some(&materials) && self.lock == lock {
            return Ok(());
        }
        self.lock = lock;
        self.materials = Some(materials.clone());
        self.files = files;
        self.made.clear();
        self.shown.clear();
        self.send(News::Materials(materials))
    }

    fn read_lock(&self) -> Option<Vec<u8>> {
        let files = self.context.get::<Workspace>().ok()?;
        let files = files.find_files(&self.project).ok()?;
        files.read_path(LOCK, MAX_SETTINGS_BYTES).ok()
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
    fn show(&mut self, key: &Key) -> Result<(), Closed> {
        let Some((sources, assets)) = &self.files else {
            return Ok(());
        };
        let is_same = |(file, stamp): &(Name, _)| sources.stamp(file) == *stamp;
        let made = self.made.get(key);
        let made = made.filter(|made| made.files.iter().all(is_same));
        let picture = match made {
            Some(_) if self.shown.contains(key) => return Ok(()),
            Some(made) => made.picture.clone(),
            None => {
                let made = Made::new(key, sources, assets);
                let picture = made.picture.clone();
                self.made.insert(key.clone(), made);
                picture
            }
        };
        self.shown.insert(key.clone());
        self.send(News::Picture(key.clone(), picture))
    }

    fn send(&self, news: News) -> Result<(), Closed> {
        self.news.send(news).map_err(|_| Closed)
    }
}

impl Made {
    fn new((name, limit): &Key, sources: &Sources, assets: &Assets) -> Self {
        // Before reading, so that a change in between is noticed.
        let stamp = |file: String| {
            let name = Name::new(&file).ok()?;
            let stamp = sources.stamp(&name);
            Some((name, stamp))
        };
        let mut files = Vec::from_iter(stamp(format!("materials/{name}.toml")));
        let found = content::material(assets, name);
        let material = found.get();
        files.extend(stamp(format!("textures/{}.png", material.texture)));
        let texture = content::texture(assets, material);
        let problem = found.problem().or_else(|| texture.problem());
        let mut small = Texture::clone(texture.get());
        let (width, height) = small.reduced_from.unwrap_or((small.width, small.height));
        small.limit(*limit);
        let size = [small.width, small.height].map(|n| n as usize);
        // Even smaller ones follow it.
        let rgba = &small.rgba[..size[0] * size[1] * 4];
        let picture = Picture {
            image: Arc::new(ColorImage::from_rgba_unmultiplied(size, rgba)),
            details: Details {
                size: [width, height],
                special: special(material),
                problem: problem.map(|(file, error)| format!("{file}: {error}")),
            },
        };
        Self { files, picture }
    }
}

/// What people can't see in a small picture that doesn't move.
fn special(material: &Material) -> Vec<&'static str> {
    let transparency = match material.transparency {
        Transparency::None => None,
        Transparency::CutOut => Some("with holes"),
        Transparency::Blended => Some("see-through"),
    };
    let is_moving = material.scroll != [0.0; 2];
    let others = [
        (is_moving, "moving"),
        (material.glow > 0.0, "glowing"),
        (material.light > 0.0, "gives light"),
    ];
    let others = others.into_iter().filter(|(is_so, _)| *is_so);
    let others = others.map(|(_, word)| word);
    transparency.into_iter().chain(others).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use packages::{Change, Package};
    use std::fs;

    const MAP: &str = "isotope-map 1\nspawn at 0 0 0\nbox min -4 -4 -1  max 4 4 0  texture bark\n";

    /// Creates the project `game` in a workspace of its own.
    fn workspace(test: &str) -> PathBuf {
        let name = format!("isotope-pictures-{test}-{}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        create(&workspace.join("game"), "1.0.0");
        workspace
    }

    fn create(folder: &Path, version: &str) {
        fs::create_dir_all(folder.join("maps")).unwrap();
        fs::write(folder.join("maps/start.map"), MAP).unwrap();
        let settings = format!(
            "format = 1\nname = \"props\"\nversion = \"{version}\"\nauthor = \"A\"\n\
             license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n"
        );
        fs::write(folder.join("isotope.toml"), settings).unwrap();
    }

    fn reader(workspace: &Path) -> (Reader, Receiver<News>) {
        let (sender, news) = channel();
        let context = crate::context(workspace.into());
        (Reader::new(context, "game".into(), sender), news)
    }

    fn small(name: &str) -> Key {
        (name.into(), SMALL)
    }

    fn pictures(news: &Receiver<News>) -> Vec<(Key, Picture)> {
        let pictures = news.try_iter().filter_map(|news| match news {
            News::Picture(key, picture) => Some((key, picture)),
            News::Materials(materials) => materials.map(|_| None).unwrap(),
        });
        pictures.collect()
    }

    #[test]
    fn another_version_of_a_package_gives_new_pictures() {
        let workspace = workspace("package");
        let install = |version: &str, texture: &str| {
            let folder = workspace.join(version);
            create(&folder, version);
            fs::create_dir_all(folder.join("materials")).unwrap();
            let material = format!("texture = \"{texture}\"\n");
            fs::write(folder.join("materials/bark.toml"), material).unwrap();
            let bytes: Arc<[u8]> = packages::build(&folder, &[]).unwrap().bytes.into();
            let package = Package::from_bytes(bytes.clone(), &[]).unwrap();
            let name = package.description.name.clone();
            let game = assets::Folder::open(&workspace.join("game")).unwrap();
            let mut change = Change::new(&game).unwrap();
            change.check(package, &bytes, &[]).unwrap();
            change.install(&name, bytes).unwrap();
        };
        let (mut reader, news) = reader(&workspace);
        let mut show = || {
            assert!(reader.list().is_ok() && reader.show(&small("bark")).is_ok());
            pictures(&news)
        };
        install("1.0.0", "crate");
        let first = show();
        assert_eq!(first.len(), 1);
        assert!(show().is_empty());
        install("2.0.0", "metal");
        let second = show();
        assert_eq!(second.len(), 1);
        assert!(
            first[0].1.image != second[0].1.image,
            "it still shows the old package"
        );
        fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn what_was_scrolled_past_is_not_read() {
        let workspace = workspace("scrolled");
        let (mut reader, news) = reader(&workspace);
        let (sender, asks) = channel();
        for name in ["bricks", "crate", "metal"] {
            sender.send(Keys::from([small(name)])).unwrap();
        }
        drop(sender);
        assert!(reader.run(&asks).is_err());
        let names: Vec<_> = pictures(&news)
            .into_iter()
            .map(|((name, _), _)| name)
            .collect();
        assert_eq!(names, ["metal"]);
        fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn details_say_what_a_picture_does_not_show() {
        let workspace = workspace("details");
        let (textures, materials) = ("game/textures", "game/materials");
        for folder in [textures, materials] {
            fs::create_dir_all(workspace.join(folder)).unwrap();
        }
        for (name, text) in [
            (
                "slime",
                "transparency = \"blended\"\nscroll = [0.5, 0]\nglow = 0.5",
            ),
            ("fence", "transparency = \"cut-out\""),
            ("wrong", "scale = \"big\""),
        ] {
            let text = format!("texture = \"crate\"\n{text}\n");
            fs::write(workspace.join(materials).join(format!("{name}.toml")), text).unwrap();
        }
        fs::write(workspace.join(textures).join("bad.png"), "not a picture").unwrap();
        let (mut reader, news) = reader(&workspace);
        assert!(reader.list().is_ok());
        let mut details = |name: &str| {
            assert!(reader.show(&small(name)).is_ok());
            pictures(&news).remove(0).1.details
        };
        let slime = details("slime");
        assert_eq!(
            slime.special,
            ["see-through", "moving", "glowing", "gives light"]
        );
        assert_eq!((slime.size, slime.problem), ([64, 64], None));
        assert_eq!(details("fence").special, ["with holes"]);
        assert_eq!(details("crate").special, [""; 0]);
        for (name, file) in [
            ("bad", "textures/bad.png"),
            ("wrong", "materials/wrong.toml"),
            ("nowhere", "textures/nowhere.png"),
            // People can write anything.
            ("../a b", "../a b.toml"),
        ] {
            let problem = details(name).problem.unwrap();
            assert!(problem.contains(file), "{name}: {problem}");
        }
        fs::remove_dir_all(workspace).unwrap();
    }
}
