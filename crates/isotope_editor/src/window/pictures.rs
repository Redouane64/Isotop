// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The materials and models of the project with small pictures, for whatever shows them. A
//! thread reads the files, one at a time, and only while something asks for them.

use super::hearing::Hearing;
use super::limits::Limits;
use super::listing::Listing;
use super::model_view::ModelViews;
use crate::library;
use crate::maps::load_parts;
use crate::small_pictures::{Small, small_model};
use assets::{Assets, Material, Name, Source, Sources, Stamp, Transparency};
use commands::{Context, Error};
use editor_api::{
    Asset, AssetKind, Details, Library, MapMaterial, MapModel, MissingAsset, ModelDetails,
    ModelLimits, ModelParts, ModelView, PlayingSound, SoundDetails,
};
use packages::LOCK;
use project::{MAX_SETTINGS_BYTES, Workspace};
use render_api::Renderers;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum What {
    Material,
    Model,
}

/// The name of one, and `SMALL` or `LARGE`.
type Key = (What, String, u32);
type Keys = BTreeSet<Key>;

#[derive(Clone)]
struct Picture {
    image: Arc<ColorImage>,
    about: About,
}

#[derive(Clone)]
enum About {
    Material(Details),
    Model(ModelDetails),
}

/// What there is, or why it can't be listed.
#[derive(Clone, PartialEq)]
struct Names {
    materials: Result<Vec<MapMaterial>, String>,
    /// On their own, so that too many models hide no materials.
    models: Result<Vec<MapModel>, String>,
}

#[derive(Default)]
pub struct Pictures {
    work: Option<Work>,
    names: Option<Names>,
    /// Why nothing more comes from the thread.
    stopped: Option<&'static str>,
    /// Of those in `wanted`, as far as they are ready.
    shown: HashMap<Key, (TextureHandle, About)>,
    /// What the thread was asked for last.
    wanted: Keys,
    /// What came from the thread since the last frame.
    new: Vec<(Key, Picture)>,
    /// What was asked for in this frame.
    asked: RefCell<Keys>,
    is_in_view: Cell<bool>,
    listing: Listing,
    limits: Limits,
    views: ModelViews,
    hearing: Hearing,
}

struct Work {
    wanted: Sender<Keys>,
    news: Receiver<News>,
}

enum News {
    Names(Names),
    Picture(Key, Picture),
}

impl Library for Pictures {
    fn materials(&self) -> Option<&[MapMaterial]> {
        self.is_in_view.set(true);
        self.names.as_ref()?.materials.as_deref().ok()
    }

    fn problem(&self) -> Option<&str> {
        self.problem_with(|names| names.materials.as_ref().err())
    }

    fn picture(&self, material: &str) -> Option<SizedTexture> {
        self.ask(What::Material, material, SMALL)
    }

    fn preview(&self, material: &str) -> Option<SizedTexture> {
        let small = self.ask(What::Material, material, SMALL);
        self.ask(What::Material, material, LARGE).or(small)
    }

    fn details(&self, material: &str) -> Option<&Details> {
        match self.about(What::Material, material)? {
            About::Material(details) => Some(details),
            About::Model(_) => None,
        }
    }

    fn models(&self) -> Option<&[MapModel]> {
        self.is_in_view.set(true);
        self.names.as_ref()?.models.as_deref().ok()
    }

    fn models_problem(&self) -> Option<&str> {
        self.problem_with(|names| names.models.as_ref().err())
    }

    fn model_picture(&self, model: &str) -> Option<SizedTexture> {
        self.ask(What::Model, model, SMALL)
    }

    fn model_preview(&self, model: &str) -> Option<SizedTexture> {
        let small = self.ask(What::Model, model, SMALL);
        self.ask(What::Model, model, LARGE).or(small)
    }

    fn model_details(&self, model: &str) -> Option<&ModelDetails> {
        match self.about(What::Model, model)? {
            About::Model(details) => Some(details),
            About::Material(_) => None,
        }
    }

    fn model_limits(&self, model: &str) -> Option<&ModelLimits> {
        self.limits.of(model)
    }

    fn model_view(&self, view: &ModelView) -> Option<SizedTexture> {
        self.views.picture(view)
    }

    fn model_parts(&self, model: &str) -> Option<&ModelParts> {
        self.views.parts(model)
    }

    fn assets(&self) -> Option<&[Asset]> {
        self.listing.assets()
    }

    fn assets_problem(&self) -> Option<&str> {
        self.listing.problem()
    }

    fn missing_assets(&self) -> &[MissingAsset] {
        self.listing.missing()
    }

    fn sound_details(&self, kind: AssetKind, name: &str) -> Option<&SoundDetails> {
        self.listing.sound_details(kind, name)
    }

    fn play_sound(&self, kind: AssetKind, name: &str) {
        self.hearing.play(kind, name);
    }

    fn stop_sound(&self) {
        self.hearing.stop();
    }

    fn playing_sound(&self) -> Option<PlayingSound<'_>> {
        self.hearing.playing()
    }

    fn sound_problem(&self) -> Option<&str> {
        self.hearing.problem()
    }
}

impl Pictures {
    fn problem_with(&self, of: impl Fn(&Names) -> Option<&String>) -> Option<&str> {
        let problem = self.names.as_ref().and_then(of);
        self.stopped.or(problem.map(String::as_str))
    }

    fn about(&self, what: What, name: &str) -> Option<&About> {
        let (_, about) = self.shown.get(&(what, name.into(), SMALL))?;
        Some(about)
    }

    fn ask(&self, what: What, name: &str, size: u32) -> Option<SizedTexture> {
        self.is_in_view.set(true);
        let key = (what, name.into(), size);
        let shown = self.shown.get(&key);
        let picture = shown.map(|(handle, _)| SizedTexture::from_handle(handle));
        self.asked.borrow_mut().insert(key);
        picture
    }

    /// Takes over what is ready. Returns whether there was anything.
    pub fn follow(&mut self) -> bool {
        let mut is_new = self.listing.follow();
        is_new |= self.limits.follow();
        is_new |= self.views.follow();
        is_new |= self.hearing.follow();
        while let Some(work) = &self.work {
            match work.news.try_recv() {
                Ok(News::Names(names)) => self.names = Some(names),
                Ok(News::Picture(key, picture)) => {
                    // The others are no longer in view.
                    if self.wanted.contains(&key) {
                        self.new.push((key, picture));
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let stopped =
                        "reading the pictures failed; close what shows them and open it again";
                    is_new |= self.stopped.replace(stopped).is_none();
                    break;
                }
            }
            is_new = true;
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, context: &egui::Context) {
        self.listing.upload(context);
        self.limits.upload(context);
        self.views.upload(context);
        self.hearing.upload(context);
        for (key, picture) in self.new.drain(..) {
            let handle = context.load_texture(&key.1, picture.image, TextureOptions::LINEAR);
            self.shown.insert(key, (handle, picture.about));
        }
    }

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        self.listing.go_on(workspace, project)?;
        self.limits.go_on(workspace, project)?;
        self.views.go_on(workspace, project)?;
        self.hearing.go_on(workspace, project)?;
        let asked = self.asked.take();
        if !self.is_in_view.take() {
            if self.work.take().is_some() {
                (self.names, self.stopped) = (None, None);
                (self.shown, self.wanted, self.new) = Default::default();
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

    /// Whether something in view moves, so that new pictures keep coming.
    pub fn is_moving(&self) -> bool {
        self.views.is_moving()
    }

    /// Whether something that is in view is not ready yet.
    pub fn is_loading(&self) -> bool {
        let is_ready = |key: &Key| self.shown.contains_key(key);
        let has_files = |names: &Names| names.materials.is_ok();
        let is_busy = self.listing.is_loading()
            || self.limits.is_loading()
            || self.views.is_loading()
            || self.hearing.is_loading();
        is_busy
            || self.work.is_some()
                && self.stopped.is_none()
                && self.names.as_ref().is_none_or(has_files)
                && (self.names.is_none() || !self.wanted.iter().all(is_ready))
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
    names: Option<Names>,
    /// The lock file, because files in packages have no stamps.
    lock: Option<Vec<u8>>,
    /// `None` while they can't be listed.
    files: Option<Files>,
    made: HashMap<Key, Made>,
    /// Those of `made` that the window has.
    shown: Keys,
}

struct Files {
    sources: Sources,
    assets: Assets,
    renderers: Renderers,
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
            names: None,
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
            for key in self.in_order(&wanted) {
                self.show(key)?;
                newer = asks.try_recv().ok();
                if newer.is_some() {
                    break;
                }
            }
            let is_full = self.made.len() > MAX_KEPT;
            self.made
                .retain(|key, _| wanted.contains(key) || (key.2 == SMALL && !is_full));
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
    /// Reads the names again. Sends them if they have changed, and starts afresh if the
    /// packages have. `show` notices changes of the other files.
    fn list(&mut self) -> Result<(), Closed> {
        // Before opening, so that a change in between is noticed.
        let lock = self.read_lock();
        let opened = self.open();
        let (names, files) = match opened {
            Ok((names, files)) => (names, Some(files)),
            Err(error) => {
                let (materials, models) = (Err(error.to_string()), Err(error.to_string()));
                (Names { materials, models }, None)
            }
        };
        if self.names.as_ref() == Some(&names) && self.lock == lock {
            return Ok(());
        }
        if self.lock != lock {
            self.lock = lock;
            self.made.clear();
            self.shown.clear();
        }
        self.names = Some(names.clone());
        self.files = files;
        self.send(News::Names(names))
    }

    /// Large models last, so that the others don't wait for them.
    fn in_order<'a>(&self, wanted: &'a Keys) -> Vec<&'a Key> {
        let bytes = |(what, name, _): &Key| {
            let sources = &self.files.as_ref()?.sources;
            let file = Name::new(&model_file(name)).ok()?;
            let (_, bytes) = sources.stamp(&file).filter(|_| *what == What::Model)?;
            Some(bytes)
        };
        let mut keys = Vec::from_iter(wanted);
        keys.sort_by_cached_key(|key| bytes(key).unwrap_or_default());
        keys
    }

    fn read_lock(&self) -> Option<Vec<u8>> {
        let files = self.context.get::<Workspace>().ok()?;
        let files = files.find_files(&self.project).ok()?;
        files.read_path(LOCK, MAX_SETTINGS_BYTES).ok()
    }

    fn open(&self) -> Result<(Names, Files), Error> {
        let (maps, mut registry) = load_parts(&self.context, Some(&self.project))?;
        let project = maps.project.as_ref();
        let materials = library::materials(project)?.into_iter();
        let materials = materials.map(|(name, origin)| MapMaterial {
            name,
            file: origin.file,
            package: origin.package,
        });
        let models = library::models(project).map(|models| {
            let models = models.into_iter().map(|(name, origin)| MapModel {
                file: origin.file.unwrap_or_else(|| model_file(&name)),
                name,
                package: origin.package,
            });
            models.collect()
        });
        let names = Names {
            materials: Ok(materials.collect()),
            models: models.map_err(|error| error.to_string()),
        };
        let sources = project.map(|project| project.files().clone());
        let sources = sources.unwrap_or_else(|| Sources::new(Vec::new()));
        // Nothing follows the files, so each picture is only in memory while it is made.
        let assets = maps.assets(registry.take().unwrap_or_default());
        let files = Files {
            sources,
            assets,
            renderers: registry.take().unwrap_or_default(),
        };
        Ok((names, files))
    }

    /// Sends a picture that the window does not have, or whose files have changed.
    fn show(&mut self, key: &Key) -> Result<(), Closed> {
        let Some(files) = &self.files else {
            return Ok(());
        };
        let is_same = |(file, stamp): &(Name, _)| files.sources.stamp(file) == *stamp;
        let made = self.made.get(key);
        let made = made.filter(|made| made.files.iter().all(is_same));
        let picture = match made {
            Some(_) if self.shown.contains(key) => return Ok(()),
            Some(made) => made.picture.clone(),
            None => {
                let made = Made::new(key, files);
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
    fn new((what, name, limit): &Key, files: &Files) -> Self {
        match what {
            What::Material => Self::of_material(name, *limit, &files.sources, &files.assets),
            What::Model => Self::of_model(name, *limit, files),
        }
    }

    fn of_model(name: &str, limit: u32, files: &Files) -> Self {
        let file = model_file(name);
        // Before reading, so that a change in between is noticed.
        let stamp = Name::new(&file).ok().map(|name| {
            let stamp = files.sources.stamp(&name);
            (name, stamp)
        });
        let (image, details) = small_model(&files.renderers, &files.assets, &file, limit);
        let size = [image.width, image.height].map(|n| n as usize);
        let image = ColorImage::from_rgba_unmultiplied(size, &image.rgba);
        Self {
            files: stamp.into_iter().collect(),
            picture: Picture {
                image: Arc::new(image),
                about: About::Model(details),
            },
        }
    }

    fn of_material(name: &str, limit: u32, sources: &Sources, assets: &Assets) -> Self {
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
        let small = Small::new(assets, &found, limit);
        let size = [small.width, small.height].map(|n| n as usize);
        let picture = Picture {
            image: Arc::new(ColorImage::from_rgba_unmultiplied(size, &small.rgba)),
            about: About::Material(Details {
                size: small.full_size,
                special: special(material),
                problem: small.problem,
            }),
        };
        Self { files, picture }
    }
}

pub fn model_file(name: &str) -> String {
    format!("models/{name}.glb")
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
        (What::Material, name.into(), SMALL)
    }

    fn pictures(news: &Receiver<News>) -> Vec<(Key, Picture)> {
        let pictures = news.try_iter().filter_map(|news| match news {
            News::Picture(key, picture) => Some((key, picture)),
            News::Names(names) => names.materials.map(|_| None).unwrap(),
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
            .map(|((_, name, _), _)| name)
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
            match pictures(&news).remove(0).1.about {
                About::Material(details) => details,
                About::Model(_) => panic!("{name} is a model"),
            }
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

    const DRUM: &[u8] = include_bytes!("../../../../test-files/models/drum.glb");
    const PLAYER: &[u8] = include_bytes!("../../../../test-files/models/player.glb");

    fn model(name: &str) -> Key {
        (What::Model, name.into(), SMALL)
    }

    fn write_model(folder: &Path, name: &str, bytes: &[u8]) {
        let file = folder.join(model_file(name));
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, bytes).unwrap();
    }

    /// The picture of a model, if there is a new one.
    fn seen(reader: &mut Reader, news: &Receiver<News>, name: &str) -> Option<Picture> {
        assert!(reader.list().is_ok() && reader.show(&model(name)).is_ok());
        pictures(news).pop().map(|(_, picture)| picture)
    }

    fn details(picture: &Picture) -> &ModelDetails {
        match &picture.about {
            About::Model(details) => details,
            About::Material(_) => panic!("it is a material"),
        }
    }

    #[test]
    fn models_are_listed_with_those_of_folders_and_packages() {
        let workspace = workspace("models");
        let (game, package) = (workspace.join("game"), workspace.join("props"));
        write_model(&game, "yard/drum", DRUM);
        // A map can't name it.
        write_model(&game, "two words", DRUM);
        create(&package, "1.0.0");
        write_model(&package, "crates/metal", DRUM);
        let bytes: Arc<[u8]> = packages::build(&package, &[]).unwrap().bytes.into();
        let package = Package::from_bytes(bytes.clone(), &[]).unwrap();
        let name = package.description.name.clone();
        let game = assets::Folder::open(&game).unwrap();
        let mut change = Change::new(&game).unwrap();
        change.check(package, &bytes, &[]).unwrap();
        change.install(&name, bytes).unwrap();

        let (mut reader, news) = reader(&workspace);
        assert!(seen(&mut reader, &news, "crates/metal").is_some());
        let models = reader.names.unwrap().models.unwrap();
        let [metal, drum] = &models[..] else {
            panic!("{models:?}");
        };
        assert_eq!((&*metal.name, &*drum.name), ("crates/metal", "yard/drum"));
        assert!(metal.package.is_some() && drum.package.is_none());
        assert_eq!(drum.file, "models/yard/drum.glb");
        fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn pictures_of_models_follow_their_files() {
        let workspace = workspace("changed-model");
        let game = workspace.join("game");
        write_model(&game, "thing", DRUM);
        let (mut reader, news) = reader(&workspace);
        let drum = seen(&mut reader, &news, "thing").unwrap();
        assert_eq!(drum.image.resolution(), [SMALL as usize; 2]);
        let first = drum.image.pixels()[0];
        let count = drum.image.pixels().iter().filter(|p| **p != first).count();
        assert!(count > 400, "only {count} pixels show the drum");
        assert!(details(&drum).problem.is_none() && details(&drum).triangles > 0);

        // Another model changes nothing.
        write_model(&game, "other", DRUM);
        assert!(seen(&mut reader, &news, "thing").is_none());

        // One with a skeleton is shown at rest.
        write_model(&game, "thing", PLAYER);
        let player = seen(&mut reader, &news, "thing").unwrap();
        assert!(player.image != drum.image && details(&player).problem.is_none());
        assert!((1.5..2.2).contains(&details(&player).max[2]));

        for (bytes, reason) in [(Some("no model"), "models/thing.glb"), (None, "not exist")] {
            let file = game.join("models/thing.glb");
            match bytes {
                Some(bytes) => fs::write(file, bytes).unwrap(),
                None => fs::remove_file(file).unwrap(),
            }
            let broken = seen(&mut reader, &news, "thing").unwrap();
            let problem = details(&broken).problem.as_ref().unwrap();
            assert!(problem.contains(reason), "{problem}");
        }
        fs::remove_dir_all(workspace).unwrap();
    }

    #[test]
    fn a_large_model_comes_after_the_others() {
        let workspace = workspace("large-model");
        let game = workspace.join("game");
        write_model(&game, "a", &[0; 1_000_000]);
        write_model(&game, "b", DRUM);
        let (mut reader, _news) = reader(&workspace);
        assert!(reader.list().is_ok());
        let wanted = Keys::from([model("a"), model("b"), small("crate")]);
        assert_eq!(
            reader.in_order(&wanted),
            [&small("crate"), &model("b"), &model("a")]
        );
        fs::remove_dir_all(workspace).unwrap();
    }
}
