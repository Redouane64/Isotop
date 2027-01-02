// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Draws one model from any side, as its animations move it. Each model in view has a
//! thread of its own, which draws only the newest view that panels asked for.

use super::pictures::model_file;
use crate::maps::load_parts;
use crate::models::attachments;
use crate::reduce;
use assets::{Animation, Asset, Assets, Live, Model};
use commands::Context;
use editor_api::{ModelParts, ModelView};
use game_client::model::{BACKGROUND, camera_around, draws, shaped, show_look, still};
use game_client::outlines::Outlines;
use glam::Vec3;
use hitboxes::Body;
use packages::LOCK;
use project::{MAX_SETTINGS_BYTES, Project, ProjectSettings, SettingsFile, Workspace};
use render_api::{Draw, Frame, Image, Overlay, RenderError, Renderer, Renderers, Target};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{
    Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError, channel, sync_channel,
};
use std::time::{Duration, Instant};
use ui_egui::egui::load::SizedTexture;
use ui_egui::egui::{self, ColorImage, TextureHandle, TextureOptions};

/// Models in view at the same time. Others get no picture.
const MAX_VIEWS: usize = 4;
/// The largest width and height of a picture, in pixels.
const MAX_SIZE: u32 = 1024;
const MIN_ZOOM: f32 = 0.1;
const MAX_ZOOM: f32 = 100.0;
/// Between two pictures of a model that moves.
const PAUSE: Duration = Duration::from_millis(50);
/// How often to look whether the model has changed, and whether the project has.
const CHECK_MODEL: Duration = Duration::from_millis(100);
const CHECK_PROJECT: Duration = Duration::from_millis(500);
/// How many moments of an animation the camera makes room for.
const MOMENTS: u16 = 16;

/// The name of a model, and whether it is the lighter copy.
type Key = (String, bool);

#[derive(Default)]
pub struct ModelViews {
    works: BTreeMap<Key, Work>,
    /// What was asked for in this frame.
    asked: RefCell<BTreeMap<Key, ModelView>>,
}

struct Work {
    asks: Sender<ModelView>,
    news: Receiver<News>,
    /// What the thread was asked for last.
    wanted: ModelView,
    /// The newest that came from the thread.
    newest: Option<News>,
    /// The picture of an older one, or of this one.
    shown: Option<TextureHandle>,
    is_stopped: bool,
}

struct News {
    view: ModelView,
    /// Whether an animation moves the model, so that more will come.
    is_moving: bool,
    parts: Arc<ModelParts>,
    /// `None` once it is on the way to the screen.
    image: Option<ColorImage>,
}

impl ModelViews {
    pub fn picture(&self, view: &ModelView) -> Option<SizedTexture> {
        let key = (view.model.clone(), view.is_lighter);
        let work = self.works.get(&key);
        let mut asked = self.asked.borrow_mut();
        if asked.len() < MAX_VIEWS || asked.contains_key(&key) {
            asked.insert(key, possible(view));
        }
        work?.shown.as_ref().map(SizedTexture::from_handle)
    }

    pub fn parts(&self, model: &str) -> Option<&ModelParts> {
        let of = |is_lighter| self.works.get(&(model.into(), is_lighter));
        let newest = |work: &'_ Work| work.newest.is_some();
        let work = of(false).filter(|work| newest(work)).or_else(|| of(true))?;
        work.newest.as_ref().map(|news| &*news.parts)
    }

    /// Takes over what is ready. Returns whether there was anything. If `is_still`,
    /// animations stand still, and their threads wait.
    pub fn follow(&mut self, is_still: bool) -> bool {
        let mut is_new = false;
        for work in self.works.values_mut() {
            if is_still && work.is_moving() && work.is_ready() {
                continue;
            }
            is_new |= work.follow();
        }
        is_new
    }

    /// Before a frame.
    pub fn upload(&mut self, context: &egui::Context) {
        for work in self.works.values_mut() {
            let image = work.newest.as_mut().and_then(|news| news.image.take());
            let Some(image) = image else { continue };
            match &mut work.shown {
                Some(shown) => shown.set(image, TextureOptions::LINEAR),
                None => {
                    let shown = context.load_texture("model", image, TextureOptions::LINEAR);
                    work.shown = Some(shown);
                }
            }
        }
    }

    /// After a frame. Goes on with what panels asked for in it, and ends if none did.
    pub fn go_on(&mut self, workspace: &Path, project: &str) -> std::io::Result<()> {
        let asked = self.asked.take();
        // This ends their threads.
        self.works.retain(|key, _| asked.contains_key(key));
        for (key, view) in asked {
            match self.works.get_mut(&key) {
                Some(work) if work.wanted == view => {}
                Some(work) => {
                    // If the thread has ended, `follow` notices.
                    let _ = work.asks.send(view.clone());
                    work.wanted = view;
                }
                None => {
                    let work = Work::start(workspace.into(), project.into(), view)?;
                    self.works.insert(key, work);
                }
            }
        }
        Ok(())
    }

    /// Whether something that is in view is not ready yet.
    pub fn is_loading(&self) -> bool {
        !self.works.values().all(Work::is_ready)
    }

    /// Whether an animation plays. Not part of `is_loading`, because it never ends.
    pub fn is_moving(&self) -> bool {
        self.works.values().any(Work::is_moving)
    }
}

/// The same with numbers that a camera and a renderer can use.
fn possible(view: &ModelView) -> ModelView {
    let or = |number: f32, other| if number.is_finite() { number } else { other };
    ModelView {
        facing: or(view.facing, 0.0) % 360.0,
        pitch: or(view.pitch, 0.0).clamp(-89.0, 89.0),
        zoom: or(view.zoom, 1.0).clamp(MIN_ZOOM, MAX_ZOOM),
        size: view.size.map(|size| size.clamp(1, MAX_SIZE)),
        ..view.clone()
    }
}

impl Work {
    fn start(workspace: PathBuf, project: String, view: ModelView) -> std::io::Result<Self> {
        let (asks, asked) = channel();
        // The thread waits for a window that takes no pictures, such as a hidden one.
        let (sender, news) = sync_channel(1);
        let wanted = view.clone();
        let work = move || {
            let drawer = Drawer {
                context: crate::context(workspace),
                project,
                view,
                started: Instant::now(),
                asked,
                news: sender,
            };
            // Ends once nobody listens any more.
            let Closed = drawer.run();
        };
        let thread = std::thread::Builder::new().name("model view".into());
        thread.spawn(work)?;
        Ok(Self {
            asks,
            news,
            wanted,
            newest: None,
            shown: None,
            is_stopped: false,
        })
    }

    /// Whether the newest picture is the one that was asked for.
    fn is_ready(&self) -> bool {
        let newest = self.newest.as_ref();
        self.is_stopped || newest.is_some_and(|news| news.view == self.wanted)
    }

    fn is_moving(&self) -> bool {
        !self.is_stopped && self.newest.as_ref().is_some_and(|news| news.is_moving)
    }

    fn follow(&mut self) -> bool {
        let mut is_new = false;
        loop {
            match self.news.try_recv() {
                Ok(news) => self.newest = Some(news),
                Err(TryRecvError::Empty) => return is_new,
                Err(TryRecvError::Disconnected) => {
                    return is_new | !std::mem::replace(&mut self.is_stopped, true);
                }
            }
            is_new = true;
        }
    }
}

struct Closed;

/// What the thread keeps, whatever happens to the files.
struct Drawer {
    context: Context,
    project: String,
    /// The newest one that was asked for.
    view: ModelView,
    /// Since when its animation plays.
    started: Instant,
    asked: Receiver<ModelView>,
    news: SyncSender<News>,
}

impl Drawer {
    fn run(mut self) -> Closed {
        loop {
            // Before opening, so that a change in between is noticed.
            let settings = self.settings();
            if let Err(closed) = self.draw_while(|drawer| drawer.settings() == settings) {
                return closed;
            }
        }
    }

    /// What says which files there are and how light a model has to be. Packages can't be
    /// followed in another way.
    fn settings(&self) -> [Option<Vec<u8>>; 2] {
        let files = self.context.get::<Workspace>().ok();
        let files = files.and_then(|files| files.find_files(&self.project).ok());
        [LOCK, ProjectSettings::FILE].map(|file| {
            let files = files.as_ref()?;
            files.read_path(file, MAX_SETTINGS_BYTES).ok()
        })
    }

    /// Opens the project, and draws until it is another one.
    fn draw_while(&mut self, is_same: impl Fn(&Self) -> bool) -> Result<(), Closed> {
        let (project, assets, renderers) = self.open()?;
        let looks = self.follow(project, &assets);
        let (mut seen, mut stage) = (0, None);
        let mut is_drawn = false;
        let mut checked = Instant::now();
        loop {
            if checked.elapsed() >= CHECK_PROJECT {
                if !is_same(self) {
                    return Ok(());
                }
                checked = Instant::now();
            }
            if let Some(looks) = looks.changed(&mut seen) {
                stage = Some(Stage::new(&renderers, looks));
                is_drawn = false;
            }
            let Some(stage) = &mut stage else {
                return Ok(());
            };
            let is_moving = stage.animation(&self.view).is_some();
            let begun = Instant::now();
            if !is_drawn {
                let news = News {
                    view: self.view.clone(),
                    is_moving,
                    parts: stage.parts.clone(),
                    image: Some(stage.picture(&self.view, self.started.elapsed())),
                };
                self.news.send(news).map_err(|_| Closed)?;
            }
            let rest = match is_moving {
                true => PAUSE.saturating_sub(begun.elapsed()),
                false => CHECK_MODEL,
            };
            is_drawn = match self.asked.recv_timeout(rest) {
                Ok(newer) => {
                    let newer = self.asked.try_iter().last().unwrap_or(newer);
                    if newer.animation != self.view.animation {
                        self.started = Instant::now();
                    }
                    self.view = newer;
                    false
                }
                Err(RecvTimeoutError::Timeout) => !is_moving,
                Err(RecvTimeoutError::Disconnected) => return Err(Closed),
            };
        }
    }

    /// Dropping the assets ends the thread that follows the files. A project that can't
    /// be opened has no models, which gives the placeholder.
    fn open(&self) -> Result<(Option<Project>, Assets, Renderers), Closed> {
        let opened = load_parts(&self.context, Some(&self.project));
        let opened = opened.or_else(|_| load_parts(&self.context, None));
        let (maps, mut registry) = opened.map_err(|_| Closed)?;
        let mut assets = maps.assets(registry.take().unwrap_or_default());
        if let Err(error) = assets.watch() {
            tracing::warn!(%error, "the picture of a model can't follow its file");
        }
        let renderers = registry.take().unwrap_or_default();
        Ok((maps.project, assets, renderers))
    }

    fn follow(&self, project: Option<Project>, assets: &Assets) -> Live<Looks> {
        let (name, is_lighter) = (self.view.model.clone(), self.view.is_lighter);
        let file = model_file(&name);
        assets.follow(&file.clone(), move |assets| {
            let model = match &project {
                Some(project) if is_lighter => {
                    // Only so that this is called again when the file changes.
                    let _ = assets.read(&file, 0);
                    let lighter = reduce::lighter(project, &name);
                    Arc::new(lighter.unwrap_or_else(|_| Model::placeholder()))
                }
                _ => assets.load::<Model>(&file).get(),
            };
            let body = Body::with_file(&model, &file, assets);
            Looks { model, body }
        })
    }
}

/// What the files of a model say.
struct Looks {
    model: Arc<Model>,
    body: Body,
}

/// A model and the renderer that has it.
struct Stage {
    looks: Arc<Looks>,
    parts: Arc<ModelParts>,
    /// `None` if the renderer can't show it.
    drawn: Option<Drawn>,
    /// The box around the model while this animation moves it.
    around: Option<(Option<String>, [[f32; 3]; 2])>,
}

struct Drawn {
    renderer: Box<dyn Renderer>,
    draws: Vec<Draw<'static>>,
    outlines: Outlines,
}

impl Stage {
    fn new(renderers: &Renderers, looks: Arc<Looks>) -> Self {
        let model = &looks.model;
        let animations = model.skeleton.iter().flat_map(|s| &s.animations);
        let parts = ModelParts {
            animations: animations.map(|a| (a.name.clone(), a.seconds())).collect(),
            materials: model.meshes.iter().map(|m| m.material.clone()).collect(),
            attachments: attachments(model),
        };
        let drawn = Drawn::new(renderers, &looks);
        Self {
            drawn: drawn.inspect_err(warn).ok(),
            looks,
            parts: Arc::new(parts),
            around: None,
        }
    }

    fn animation(&self, view: &ModelView) -> Option<&Animation> {
        let name = view.animation.as_ref()?;
        let mut animations = self.looks.model.skeleton.iter().flat_map(|s| &s.animations);
        animations.find(|animation| animation.name == *name)
    }

    /// One pixel that nobody sees if the renderer can't show the model.
    fn picture(&mut self, view: &ModelView, passed: Duration) -> ColorImage {
        let Some(image) = self.draw(view, passed) else {
            return ColorImage::filled([1, 1], egui::Color32::TRANSPARENT);
        };
        let size = [image.width, image.height].map(|n| n as usize);
        ColorImage::from_rgba_unmultiplied(size, &image.rgba)
    }

    fn draw(&mut self, view: &ModelView, passed: Duration) -> Option<Image> {
        let around = match self.around.take() {
            Some((animation, around)) if animation == view.animation => around,
            _ => self.room_for(self.animation(view)),
        };
        self.around = Some((view.animation.clone(), around));
        let looks = self.looks.clone();
        let (model, skeleton) = (&*looks.model, looks.model.skeleton.as_ref());
        let animation = self.animation(view);
        let length = animation.map_or(0.0, Animation::seconds);
        let seconds = match length > 0.0 {
            true => (passed.as_secs_f64() % f64::from(length)) as f32,
            false => 0.0,
        };
        let pose = skeleton.map(|skeleton| skeleton.pose(animation, seconds));
        let (bones, shapes) = match skeleton.zip(pose.as_ref()) {
            Some((skeleton, pose)) => (pose.matrices(skeleton), shaped(model, pose.shapes())),
            None => (still(model), shaped(model, &[])),
        };

        let drawn = self.drawn.as_mut()?;
        let parts = drawn.draws.iter().zip(&model.meshes).zip(&shapes);
        let mut draws = Vec::from_iter(parts.map(|((part, mesh), vertices)| {
            let mut material = part.material;
            if let Some(pose) = &pose {
                show_look(&mut material, mesh, pose.looks());
            }
            Draw {
                material,
                bones: &bones,
                vertices,
                ..*part
            }
        }));
        if view.has_hitboxes {
            draws.extend(drawn.outlines.draws(&looks.body.places_in(pose.as_ref())));
        }
        let [width, height] = view.size;
        let mut camera = camera_around(around, view.facing.to_radians(), view.pitch.to_radians());
        // From where it is, so that it never gets into the model. In a narrow picture, it
        // sees more above and below instead of less at the sides.
        let narrow = (width as f32 / height as f32).min(1.0);
        camera.fov_y = 2.0 * ((camera.fov_y / 2.0).tan() / (view.zoom * narrow)).atan();
        let image = drawn.picture(
            [width, height],
            &Frame {
                camera,
                area: None,
                clear: BACKGROUND,
                sky: None,
                fog: None,
                draws: &draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            },
        );
        // Only one message, however many pictures would follow.
        image.inspect_err(warn).map_err(|_| self.drawn = None).ok()
    }

    /// The box around the model during the whole animation, so that the camera stands
    /// still and shows all of it.
    fn room_for(&self, animation: Option<&Animation>) -> [[f32; 3]; 2] {
        let model = &self.looks.model;
        let Some(skeleton) = &model.skeleton else {
            return model.bounds();
        };
        let length = animation.map_or(0.0, Animation::seconds);
        let count = if animation.is_some() { MOMENTS } else { 1 };
        let moments = (0..count).map(|i| length * f32::from(i) / f32::from(count));
        let points = moments.flat_map(|seconds| {
            let pose = skeleton.pose(animation, seconds);
            let bones = pose.matrices(skeleton);
            let points = model.meshes.iter();
            let points = points.flat_map(move |mesh| mesh.bent(&bones, pose.shapes()));
            points.map(|point| Vec3::from(point.position))
        });
        let corners = points.map(|point| (point, point));
        let around = corners.reduce(|(min, max), (a, b)| (min.min(a), max.max(b)));
        around.map_or([[0.0; 3]; 2], |(min, max)| [min.into(), max.into()])
    }
}

impl Drawn {
    fn new(renderers: &Renderers, looks: &Looks) -> Result<Self, RenderError> {
        // Each picture changes the size.
        let target = Target::Offscreen {
            width: 1,
            height: 1,
        };
        // The others need a window or a graphics card, which the thread of the window uses.
        let mut renderer = renderers.open(Some("soft"), target)?;
        Ok(Self {
            draws: draws(renderer.as_mut(), &looks.model, &[])?,
            outlines: Outlines::new(renderer.as_mut(), &looks.body)?,
            renderer,
        })
    }

    fn picture(&mut self, size: [u32; 2], frame: &Frame) -> Result<Image, RenderError> {
        let [width, height] = size;
        self.renderer.resize(width, height)?;
        self.renderer.render(frame)?;
        self.renderer.capture()
    }
}

fn warn(error: &RenderError) {
    tracing::warn!(%error, "a model can't be drawn");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const PLAYER: &[u8] = include_bytes!("../../../../test-files/models/player.glb");
    const DRUM: &[u8] = include_bytes!("../../../../test-files/models/drum.glb");

    /// A project with one model, as the window has it.
    struct Window {
        workspace: PathBuf,
        views: ModelViews,
        context: egui::Context,
    }

    impl Window {
        fn new(test: &str, model: &[u8]) -> Self {
            let name = format!("isotope-model-view-{test}-{}", std::process::id());
            let workspace = std::env::temp_dir().join(name);
            let folder = workspace.join("game");
            for part in ["maps", "models"] {
                fs::create_dir_all(folder.join(part)).unwrap();
            }
            let map = "isotope-map 1\nspawn at 0 0 0\nbox min -4 -4 -1  max 4 4 0  texture wall\n";
            fs::write(folder.join("maps/start.map"), map).unwrap();
            let settings = "format = 1\nname = \"game\"\nversion = \"1.0.0\"\nauthor = \"A\"\n\
                 license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n";
            fs::write(folder.join("isotope.toml"), settings).unwrap();
            let window = Self {
                workspace,
                views: ModelViews::default(),
                context: egui::Context::default(),
            };
            window.write("a.glb", model);
            window
        }

        fn write(&self, name: &str, bytes: &[u8]) {
            fs::write(self.workspace.join("game/models").join(name), bytes).unwrap();
        }

        /// A frame in which a panel asks for these.
        fn frame(&mut self, views: &[ModelView]) {
            self.views.follow(false);
            self.views.upload(&self.context);
            for view in views {
                let _ = self.views.picture(view);
            }
            self.views.go_on(&self.workspace, "game").unwrap();
        }

        /// Goes on until the newest picture of a view fits.
        fn until(&mut self, view: &ModelView, fits: impl Fn(&ColorImage) -> bool) -> ColorImage {
            self.frame(std::slice::from_ref(view));
            let start = Instant::now();
            loop {
                assert!(start.elapsed() < Duration::from_secs(60), "no such picture");
                std::thread::sleep(Duration::from_millis(1));
                self.views.follow(false);
                let work = self.views.works.values_mut().next().unwrap();
                assert!(!work.is_stopped);
                let news = work.newest.as_mut().filter(|news| news.view == work.wanted);
                let image = news.and_then(|news| news.image.take());
                self.frame(std::slice::from_ref(view));
                if let Some(image) = image.filter(&fits) {
                    return image;
                }
            }
        }

        fn picture(&mut self, view: &ModelView) -> ColorImage {
            self.until(view, |_| true)
        }
    }

    impl Drop for Window {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.workspace);
        }
    }

    fn view() -> ModelView {
        ModelView {
            model: "a".into(),
            facing: 90.0,
            pitch: 0.0,
            zoom: 1.0,
            animation: None,
            has_hitboxes: false,
            is_lighter: false,
            size: [160, 120],
        }
    }

    /// Pixels that show the model.
    fn covered(image: &ColorImage) -> usize {
        let behind = image.pixels()[0];
        image.pixels().iter().filter(|p| **p != behind).count()
    }

    #[test]
    fn a_model_is_seen_from_the_side_and_from_near() {
        let mut window = Window::new("turned", PLAYER);
        let front = window.picture(&view());
        assert_eq!(front.resolution(), [160, 120]);
        let facing = 0.0;
        assert!(window.picture(&ModelView { facing, ..view() }) != front);
        assert!(window.picture(&view()) == front);
        let near = window.picture(&ModelView {
            zoom: 2.0,
            ..view()
        });
        let (far, near) = (covered(&front), covered(&near));
        assert!(far > 100 && near > 2 * far, "{far} {near}");
        let parts = window.views.parts("a").unwrap();
        assert!(!parts.materials.is_empty());
        assert!(
            parts
                .animations
                .iter()
                .any(|(name, s)| name == "walk" && *s > 0.0)
        );
        assert!(window.views.parts("b").is_none());
    }

    #[test]
    fn all_of_it_is_in_a_narrow_picture() {
        let mut window = Window::new("narrow", PLAYER);
        for size in [[60, 160], [160, 60]] {
            let image = window.picture(&ModelView { size, ..view() });
            let (width, behind) = (image.resolution()[0], image.pixels()[0]);
            assert!(covered(&image) > 100);
            for (i, pixel) in image.pixels().iter().enumerate() {
                let is_side = i % width == 0 || i % width == width - 1;
                let is_end = i < width || i >= image.pixels().len() - width;
                assert!(*pixel == behind || !is_side && !is_end, "{size:?}: {i}");
            }
        }
    }

    #[test]
    fn an_animation_moves_it_again_and_again() {
        let mut window = Window::new("moves", PLAYER);
        window.picture(&view());
        assert!(!window.views.is_moving());
        let animation = Some("walk".into());
        let walk = ModelView {
            animation,
            ..view()
        };
        let first = window.picture(&walk);
        assert!(window.views.is_moving() && !window.views.is_loading());
        window.until(&walk, |image| *image != first);
        let parts = window.views.parts("a").unwrap();
        let walk_length = parts.animations.iter().find(|(name, _)| name == "walk");
        let length = Duration::from_secs_f32(walk_length.unwrap().1);
        // Long after its end.
        let start = Instant::now();
        while start.elapsed() < length + Duration::from_millis(200) {
            window.picture(&walk);
        }
        let later = window.picture(&walk);
        window.until(&walk, |image| *image != later);
        let animation = Some("no such one".into());
        window.picture(&ModelView {
            animation,
            ..view()
        });
        assert!(!window.views.is_moving());
    }

    #[test]
    fn an_animation_can_stand_still() {
        let mut window = Window::new("still", PLAYER);
        let walk = ModelView {
            animation: Some("walk".into()),
            ..view()
        };
        window.picture(&walk);
        // Long enough for some more pictures.
        std::thread::sleep(PAUSE * 4);
        assert!(!window.views.follow(true));
        // Someone turns it.
        let turned = ModelView {
            facing: 0.0,
            ..walk
        };
        window.frame(std::slice::from_ref(&turned));
        assert!(window.views.is_loading());
        let start = Instant::now();
        while window.views.is_loading() {
            assert!(start.elapsed() < Duration::from_secs(60), "no such picture");
            std::thread::sleep(Duration::from_millis(1));
            window.views.follow(true);
        }
        std::thread::sleep(PAUSE * 4);
        assert!(!window.views.follow(true));
        assert!(window.views.follow(false), "it goes on");
    }

    #[test]
    fn an_animation_changes_how_it_looks() {
        let renderers = modules::assemble(crate::MODULES).unwrap().take().unwrap();
        let lamp = crate::models::tests::lamp();
        let body = Body::new(&lamp);
        let model = Arc::new(lamp);
        let mut stage = Stage::new(&renderers, Arc::new(Looks { model, body }));
        let animation = Some("light".into());
        let light = ModelView {
            animation,
            ..view()
        };
        let mut middle = |view: &ModelView, seconds| {
            let image = stage.picture(view, Duration::from_secs_f32(seconds));
            image.pixels()[60 * 160 + 80].to_array()
        };
        assert_eq!(middle(&view(), 0.0), [0, 0, 0, 255]);
        assert_eq!(middle(&light, 0.0), [0, 0, 0, 255]);
        let [half, all] = [0.5, 0.999].map(|seconds| middle(&light, seconds)[0]);
        assert!((180..=190).contains(&half) && all > 250, "{half} {all}");
    }

    #[test]
    fn hitboxes_have_colors() {
        let mut window = Window::new("hitboxes", PLAYER);
        let head = egui::Color32::from_rgb(255, 40, 40);
        let without = window.picture(&view());
        assert!(!without.pixels().contains(&head));
        let has_hitboxes = true;
        let view = ModelView {
            has_hitboxes,
            ..view()
        };
        let with = window.picture(&view);
        assert!(with.pixels().contains(&head));
        // The file beside the model counts as well.
        let file = "[\"head\"]\nmin = [-0.3, -0.3, -0.3]\nmax = [0.3, 0.3, 0.3]\n";
        window.write("a.hitboxes.toml", file.as_bytes());
        window.until(&view, |image| *image != with);
    }

    #[test]
    fn it_follows_its_file() {
        let mut window = Window::new("replaced", PLAYER);
        let player = window.picture(&view());
        window.write("a.glb", DRUM);
        let drum = window.until(&view(), |image| *image != player);
        assert!(window.views.parts("a").unwrap().animations.is_empty());
        window.write("a.glb", b"no model");
        let broken = window.until(&view(), |image| *image != drum);
        assert!(covered(&broken) > 100, "no placeholder");
        fs::remove_file(window.workspace.join("game/models/a.glb")).unwrap();
        window.write("a.glb", PLAYER);
        window.until(&view(), |image| *image == player);
        let model = "../none".into();
        let lost = window.picture(&ModelView { model, ..view() });
        assert!(lost == broken);
    }

    #[test]
    fn impossible_views_are_corrected() {
        let mut window = Window::new("numbers", DRUM);
        let (nan, infinite) = (f32::NAN, f32::INFINITY);
        for [facing, pitch, zoom] in [[nan; 3], [1e30, infinite, infinite], [1e30, -1e30, -1.0]] {
            let size = [u32::MAX, 0];
            let odd = ModelView {
                facing,
                pitch,
                zoom,
                size,
                ..view()
            };
            assert_eq!(window.picture(&odd).resolution(), [MAX_SIZE as usize, 1]);
            assert!(!window.views.is_loading());
        }
    }

    #[test]
    fn two_are_drawn_at_once_and_their_threads_end() {
        let mut window = Window::new("two", DRUM);
        let is_lighter = true;
        let lighter = ModelView {
            is_lighter,
            ..view()
        };
        let both = [view(), lighter];
        window.frame(&both);
        assert!(window.views.is_loading());
        while window.views.is_loading() {
            window.frame(&both);
        }
        window.frame(&both);
        assert!(both.iter().all(|view| window.views.picture(view).is_some()));
        window.views.asked.take();
        window.frame(&[]);
        assert!(window.views.works.is_empty());

        // What the thread does when nobody listens.
        let (_asks, asked) = channel::<ModelView>();
        let (sender, news) = sync_channel(1);
        drop(news);
        let drawer = Drawer {
            context: crate::context(window.workspace.clone()),
            project: "game".into(),
            view: view(),
            started: Instant::now(),
            asked,
            news: sender,
        };
        let Closed = drawer.run();
    }
}
