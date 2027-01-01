// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The pictures of the surfaces of a map, each in the renderer once, and the limit for all
//! textures of a map.

use crate::loading::{MAX_TEXTURE_BYTES, TOO_MANY_TEXTURES};
use crate::scene::create_texture;
use assets::Texture;
use render_api::{RenderError, Renderer, TextureId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How much memory the textures of a map need, and how much they may.
pub(crate) struct Room {
    used: usize,
    max: usize,
}

impl Room {
    pub fn new() -> Self {
        Self::with_limit(MAX_TEXTURE_BYTES)
    }

    fn with_limit(max: usize) -> Self {
        Self { used: 0, max }
    }

    /// For a map that loads, which fails without enough room.
    pub fn take(&mut self, bytes: usize) -> Result<(), &'static str> {
        match self.replace(0, bytes) {
            true => Ok(()),
            false => Err(TOO_MANY_TEXTURES),
        }
    }

    /// The same for the picture of a surface. It needs nothing if one of `others` shows it too.
    pub fn take_picture<'a>(
        &mut self,
        picture: &Arc<Texture>,
        mut others: impl Iterator<Item = &'a Arc<Texture>>,
    ) -> Result<(), &'static str> {
        match others.any(|other| Arc::ptr_eq(other, picture)) {
            true => Ok(()),
            false => self.take(picture.rgba.len()),
        }
    }

    /// Returns false, and changes nothing, if the new textures don't fit in the place of the
    /// old ones.
    pub fn replace(&mut self, old: usize, new: usize) -> bool {
        let used = self.used.saturating_sub(old) + new;
        let fits = used <= self.max;
        if fits {
            self.used = used;
        }
        fits
    }
}

/// Call it once for each change of a file that [`Room`] refuses.
pub(crate) fn log_refused(file: &str) {
    tracing::warn!(
        file,
        fix = "use fewer textures, or make them smaller",
        "still shown as before, because {TOO_MANY_TEXTURES}"
    );
}

/// What a surface should show, and what it does show.
pub(crate) struct Wish<'a> {
    pub picture: &'a Arc<Texture>,
    pub file: &'a str,
    pub shown: &'a mut TextureId,
}

/// Assets that are loaded twice are the same one in memory, so pictures are compared by
/// where they are.
pub(crate) struct Pictures {
    /// Each is there once, for as long as a surface shows it.
    shown: HashMap<TextureId, Arc<Texture>>,
    /// Those without room, and how much was used then.
    refused: (Vec<Arc<Texture>>, usize),
}

impl Pictures {
    /// Returns what each surface shows as well. The room for them is taken already.
    pub fn new<'a>(
        renderer: &mut dyn Renderer,
        pictures: impl Iterator<Item = &'a Arc<Texture>>,
    ) -> Result<(Self, Vec<TextureId>), RenderError> {
        let mut all = Self {
            shown: HashMap::new(),
            refused: (Vec::new(), 0),
        };
        let mut known = HashMap::new();
        let ids = pictures.map(|picture| all.show(renderer, &mut known, picture));
        let ids = ids.collect::<Result<_, _>>()?;
        Ok((all, ids))
    }

    /// `known` has where the pictures are that the renderer has.
    fn show(
        &mut self,
        renderer: &mut dyn Renderer,
        known: &mut HashMap<*const Texture, TextureId>,
        picture: &Arc<Texture>,
    ) -> Result<TextureId, RenderError> {
        if let Some(id) = known.get(&Arc::as_ptr(picture)) {
            return Ok(*id);
        }
        let id = create_texture(renderer, picture)?;
        known.insert(Arc::as_ptr(picture), id);
        self.shown.insert(id, picture.clone());
        Ok(id)
    }

    /// The picture behind what a surface shows.
    pub fn get(&self, shown: TextureId) -> &Arc<Texture> {
        &self.shown[&shown]
    }

    /// Whether a picture was refused, and something else has changed its size since.
    pub fn may_fit_now(&self, room: &Room) -> bool {
        !self.refused.0.is_empty() && self.refused.1 != room.used
    }

    /// Shows the new pictures of surfaces, and frees those that no surface shows any more.
    /// Needs all surfaces. Those whose picture has no room keep the old one.
    pub fn refresh(
        &mut self,
        renderer: &mut dyn Renderer,
        room: &mut Room,
        surfaces: Vec<Wish>,
    ) -> Result<(), RenderError> {
        let old: Vec<_> = surfaces.iter().map(|s| self.get(*s.shown)).collect();
        let wanted: Vec<_> = surfaces.iter().map(|s| s.picture).collect();
        let used = bytes(&old);
        let others = room.used.saturating_sub(used);
        let new = fitting(&old, &wanted, room.max.saturating_sub(others));
        let new: Vec<_> = new.into_iter().cloned().collect();
        room.replace(used, bytes(&new.iter().collect::<Vec<_>>()));

        let mut refused: Vec<Arc<Texture>> = Vec::new();
        let is_in = |list: &[Arc<Texture>], picture| list.iter().any(|p| Arc::ptr_eq(p, picture));
        for (surface, new) in surfaces.iter().zip(&new) {
            if !Arc::ptr_eq(surface.picture, new) && !is_in(&refused, surface.picture) {
                if !is_in(&self.refused.0, surface.picture) {
                    log_refused(surface.file);
                }
                refused.push(surface.picture.clone());
            }
        }
        self.refused = (refused, room.used);

        let known = self.shown.iter();
        let mut known = known.map(|(id, p)| (Arc::as_ptr(p), *id)).collect();
        let mut kept = HashSet::new();
        for (surface, new) in surfaces.into_iter().zip(&new) {
            *surface.shown = self.show(renderer, &mut known, new)?;
            kept.insert(*surface.shown);
        }
        for (id, _) in self.shown.extract_if(|id, _| !kept.contains(id)) {
            renderer.destroy_texture(id);
        }
        Ok(())
    }

    pub fn destroy(self, renderer: &mut dyn Renderer) {
        for id in self.shown.into_keys() {
            renderer.destroy_texture(id);
        }
    }
}

/// Counts each picture once.
fn bytes(pictures: &[&Arc<Texture>]) -> usize {
    let mut seen = HashSet::new();
    let pictures = pictures.iter();
    let pictures = pictures.filter(|picture| seen.insert(Arc::as_ptr(picture)));
    pictures.map(|picture| picture.rgba.len()).sum()
}

/// What surfaces can show instead of `old` within `max` bytes: everything that is `wanted`
/// if possible, or else as much as fits. All that want the same picture get it together,
/// because one that is left behind would keep the old picture too.
fn fitting<'a>(
    old: &[&'a Arc<Texture>],
    wanted: &[&'a Arc<Texture>],
    max: usize,
) -> Vec<&'a Arc<Texture>> {
    if bytes(wanted) <= max {
        return wanted.to_vec();
    }
    let mut seen = HashSet::new();
    let changes = old.iter().zip(wanted);
    let changes = changes.filter(|(old, new)| !Arc::ptr_eq(old, new));
    let changes = changes.map(|(_, new)| *new);
    let mut waiting: Vec<_> = changes
        .filter(|new| seen.insert(Arc::as_ptr(new)))
        .collect();
    let mut shown = old.to_vec();
    loop {
        let before = waiting.len();
        waiting.retain(|new| {
            let with = shown.iter().zip(wanted);
            let with = with.map(|(shown, wanted)| match Arc::ptr_eq(wanted, new) {
                true => *wanted,
                false => *shown,
            });
            let with: Vec<_> = with.collect();
            let fits = bytes(&with) <= max;
            if fits {
                shown = with;
            }
            !fits
        });
        // One that got smaller can have made room for another.
        if waiting.len() == before {
            return shown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::loading::Contents;
    use crate::scene::Scene;
    use assets::{Asset, Assets, Error, Importers, Material, Model, Name, Source, Stamp};
    use map_build::{Quality, Settings};
    use render_api::*;
    use std::sync::Mutex;
    use std::time::{Duration, Instant, SystemTime};

    /// Counts textures, and draws nothing.
    #[derive(Default)]
    struct Counting {
        next: u32,
        /// The bytes of those that were not destroyed.
        textures: HashMap<TextureId, usize>,
        created: usize,
    }

    impl Counting {
        /// Those from `square`. Nothing else in a scene is as large.
        fn count(&self, size: u32) -> usize {
            let bytes = square(size).rgba.len();
            self.textures.values().filter(|t| **t == bytes).count()
        }
    }

    /// With its smaller versions.
    fn square(size: u32) -> Texture {
        Texture::new(size, size, vec![9; (size * size * 4) as usize]).unwrap()
    }

    impl Renderer for Counting {
        fn info(&self) -> Info {
            unimplemented!()
        }
        fn create_mesh(&mut self, _: &MeshData) -> Result<MeshId, RenderError> {
            self.next += 1;
            Ok(MeshId(self.next))
        }
        fn create_model_mesh(&mut self, _: &ModelMeshData) -> Result<MeshId, RenderError> {
            self.next += 1;
            Ok(MeshId(self.next))
        }
        fn create_texture(&mut self, data: &TextureData) -> Result<TextureId, RenderError> {
            self.next += 1;
            self.created += 1;
            let id = TextureId(self.next);
            self.textures.insert(id, data.rgba.len());
            Ok(id)
        }
        fn update_texture_rows(
            &mut self,
            _: TextureId,
            _: u32,
            _: &[u8],
        ) -> Result<(), RenderError> {
            Ok(())
        }
        fn destroy_mesh(&mut self, _: MeshId) {}
        fn destroy_texture(&mut self, id: TextureId) {
            self.textures.remove(&id).expect("freed once");
        }
        fn render(&mut self, _: &Frame) -> Result<(), RenderError> {
            Ok(())
        }
        fn present(&mut self) -> Result<(), RenderError> {
            Ok(())
        }
        fn resize(&mut self, _: u32, _: u32) -> Result<(), RenderError> {
            Ok(())
        }
        fn capture(&mut self) -> Result<Image, RenderError> {
            unimplemented!()
        }
    }

    /// A row of pixels without smaller versions, which needs this many bytes.
    fn picture(bytes: usize) -> Arc<Texture> {
        Arc::new(Texture {
            width: bytes as u32 / 4,
            height: 1,
            rgba: vec![0; bytes],
            reduced_from: None,
        })
    }

    /// A map with room for 100 bytes.
    struct Shown {
        renderer: Counting,
        room: Room,
        pictures: Pictures,
        ids: Vec<TextureId>,
    }

    impl Shown {
        fn new(surfaces: &[&Arc<Texture>]) -> Self {
            let mut renderer = Counting::default();
            let mut room = Room::with_limit(100);
            for (index, picture) in surfaces.iter().enumerate() {
                let others = surfaces[..index].iter().copied();
                room.take_picture(picture, others).unwrap();
            }
            let all = surfaces.iter().copied();
            let (pictures, ids) = Pictures::new(&mut renderer, all).unwrap();
            Self {
                renderer,
                room,
                pictures,
                ids,
            }
        }

        fn refresh(&mut self, surfaces: &[&Arc<Texture>]) {
            let wishes = surfaces.iter().zip(&mut self.ids);
            let wishes = wishes.map(|(picture, shown)| Wish {
                picture,
                file: "textures/a.png",
                shown,
            });
            let (renderer, room) = (&mut self.renderer, &mut self.room);
            let wishes = wishes.collect();
            self.pictures.refresh(renderer, room, wishes).unwrap();
        }

        /// Also checks that the renderer has exactly these.
        fn shows(&self, surfaces: &[&Arc<Texture>]) -> bool {
            assert_eq!(
                self.renderer.textures.values().sum::<usize>(),
                bytes(surfaces)
            );
            let shown = self.ids.iter().map(|id| self.pictures.get(*id));
            shown.zip(surfaces).all(|(a, b)| Arc::ptr_eq(a, b))
        }
    }

    #[test]
    fn a_picture_is_shared_until_the_last_surface_lets_go() {
        let (a, b) = (picture(40), picture(20));
        let mut shown = Shown::new(&[&a, &a, &b]);
        assert_eq!(shown.renderer.created, 2);
        assert_eq!(shown.ids[0], shown.ids[1]);
        assert_eq!(shown.room.used, 60);

        // One material changes, and then the other.
        shown.refresh(&[&b, &a, &b]);
        assert!(shown.shows(&[&b, &a, &b]));
        shown.refresh(&[&b, &b, &b]);
        assert!(shown.shows(&[&b, &b, &b]));
        assert_eq!((shown.renderer.created, shown.room.used), (2, 20));

        shown.pictures.destroy(&mut shown.renderer);
        assert!(shown.renderer.textures.is_empty());
    }

    #[test]
    fn a_changed_picture_is_uploaded_once_for_all_its_surfaces() {
        // Both together would not fit.
        let (old, new) = (picture(60), picture(80));
        let mut shown = Shown::new(&[&old, &old, &old]);
        shown.refresh(&[&new, &new, &new]);
        assert!(shown.shows(&[&new, &new, &new]));
        assert_eq!((shown.renderer.created, shown.room.used), (2, 80));
    }

    #[test]
    fn a_map_that_loads_counts_shared_pictures_once() {
        let (a, b) = (picture(60), picture(60));
        let mut room = Room::with_limit(100);
        assert_eq!(room.take_picture(&a, [].into_iter()), Ok(()));
        assert_eq!(room.take_picture(&a, [&a].into_iter()), Ok(()));
        let error = room.take_picture(&b, [&a, &a].into_iter());
        assert_eq!(error, Err(TOO_MANY_TEXTURES));
        assert_eq!(room.take(40), Ok(()));
        assert_eq!(room.take(1), Err(TOO_MANY_TEXTURES));
    }

    #[test]
    fn a_picture_without_room_waits_for_it() {
        let (a, b, large) = (picture(40), picture(40), picture(80));
        let mut shown = Shown::new(&[&a, &b]);
        assert!(shown.room.replace(0, 20));
        shown.refresh(&[&large, &b]);
        assert!(shown.shows(&[&a, &b]));
        assert_eq!((shown.renderer.created, shown.room.used), (2, 100));
        assert!(!shown.pictures.may_fit_now(&shown.room));

        // A surface makes room, but a model still needs too much.
        let small = picture(4);
        shown.refresh(&[&large, &small]);
        assert!(shown.shows(&[&a, &small]));
        assert!(shown.room.replace(20, 8));
        assert!(shown.pictures.may_fit_now(&shown.room));
        shown.refresh(&[&large, &small]);
        assert!(shown.shows(&[&large, &small]));
        assert_eq!(shown.room.used, 92);
        assert!(shown.pictures.refused.0.is_empty());
    }

    #[test]
    fn what_fits_is_shown_although_something_else_does_not() {
        let (a, b, c) = (picture(40), picture(40), picture(20));
        let (grown, huge, small) = (picture(60), picture(200), picture(4));
        let mut shown = Shown::new(&[&a, &b, &c]);
        // The first fits only after the last has made room.
        shown.refresh(&[&grown, &huge, &small]);
        let last = [&a, &b, &small];
        assert!(shown.shows(&last));
        let tiny = picture(8);
        shown.refresh(&[&grown, &tiny, &huge]);
        assert!(shown.shows(&[&grown, &tiny, &small]));
    }

    /// Its version, and what is in it.
    type File = (u64, Vec<u8>);

    /// Files that a test can change.
    #[derive(Clone, Default)]
    struct Files(Arc<Mutex<HashMap<String, File>>>);

    impl Files {
        fn write(&self, name: &str, file: Vec<u8>) {
            let mut files = self.0.lock().unwrap();
            let version = files.get(name).map_or(1, |(version, _)| version + 1);
            files.insert(name.into(), (version, file));
        }

        fn write_picture(&self, name: &str, size: u32) {
            self.write_asset(name, &square(size));
        }

        fn write_model(&self, name: &str, size: u32) {
            let mut model = Model::placeholder();
            model.textures = vec![square(size)];
            self.write_asset(name, &model);
        }

        fn write_asset<T: Asset>(&self, name: &str, asset: &T) {
            let (_, file) = assets::derived_file(("test", 1), &[], asset);
            self.write(name, file);
        }

        fn follow(&self) -> Assets {
            let sources: Vec<Box<dyn Source>> = vec![Box::new(self.clone())];
            let mut assets = Assets::new(sources, Importers::default(), None);
            assets.watch().unwrap();
            assets
        }

        fn write_material(&self, name: &str, texture: &str) {
            self.write_asset(&format!("materials/{name}.toml"), &Material::plain(texture));
        }
    }

    impl Source for Files {
        fn read(&self, name: &Name, _: usize) -> Result<Vec<u8>, Error> {
            let files = self.0.lock().unwrap();
            let file = files.get(&name.to_string()).ok_or(Error::Missing)?;
            Ok(file.1.clone())
        }

        fn stamp(&self, name: &Name) -> Option<Stamp> {
            let files = self.0.lock().unwrap();
            let (version, _) = files.get(&name.to_string())?;
            Some((SystemTime::UNIX_EPOCH + Duration::from_secs(*version), 0))
        }
    }

    #[test]
    fn materials_of_a_map_share_a_picture_while_it_changes() {
        let files = Files::default();
        files.write_picture("textures/shared.png", 64);
        files.write_picture("textures/other.png", 32);
        files.write_material("a", "shared");
        files.write_material("b", "shared");
        let assets = files.follow();
        let map = b"isotope-map 1
ambient 255 255 255
spawn at 0 0 1
box min -4 -4 -1 max 4 4 0 texture a
box min -4 -4 4 max 4 4 5 texture b";
        let map = map_text::parse(map).unwrap();
        let mut renderer = Counting::default();
        let mut scene = Scene::load(&mut renderer, &map, &assets).unwrap();
        assert_eq!(renderer.count(64), 1);

        let mut wait = |sizes: [(u32, usize); 3]| {
            let start = Instant::now();
            while sizes.iter().any(|(s, n)| renderer.count(*s) != *n) {
                assert!(start.elapsed() < Duration::from_secs(20), "{sizes:?}");
                std::thread::sleep(Duration::from_millis(10));
                scene.refresh(&mut renderer, &assets).unwrap();
            }
        };
        files.write_picture("textures/shared.png", 128);
        wait([(64, 0), (128, 1), (32, 0)]);
        files.write_material("a", "other");
        wait([(64, 0), (128, 1), (32, 1)]);
        files.write_material("b", "other");
        wait([(64, 0), (128, 0), (32, 1)]);
        scene.destroy(&mut renderer);
        assert!(renderer.textures.is_empty());
    }

    #[test]
    fn the_sky_and_models_keep_the_limit_and_say_so_once() {
        let files = Files::default();
        files.write_picture("textures/wall.png", 32);
        files.write_picture("textures/clouds.png", 64);
        files.write_model("models/barrel.glb", 128);
        let assets = files.follow();
        let map = b"isotope-map 1
sky color 155 182 225  texture clouds
spawn at 0 0 1
box min -4 -4 -1 max 4 4 0 texture wall
model barrel at 2 1 0";
        let map = map_text::parse(map).unwrap();
        let settings = Settings::new(Quality::Full);
        let mut contents = Contents::load(&map, &assets, settings, |_| true).unwrap();
        let need = [32, 64, 128].map(|size| square(size).rgba.len());
        assert_eq!(contents.room.used, need.iter().sum::<usize>());
        contents.room.max = contents.room.used + 1000;
        let mut renderer = Counting::default();
        let mut scene = Scene::new(&mut renderer, contents).unwrap();
        assert_eq!([32, 64, 128].map(|size| renderer.count(size)), [1; 3]);

        let path = std::env::temp_dir().join(format!("isotope-room-{}.log", std::process::id()));
        // With only one log, a line that another test writes first stays out of it for good.
        let _other = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
        let log = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(std::fs::File::create(&path).unwrap())
            .finish();
        let _log = tracing::subscriber::set_default(log);
        let text = || std::fs::read_to_string(&path).unwrap();
        let large = [
            "textures/wall.png",
            "textures/clouds.png",
            "models/barrel.glb",
        ];
        files.write_picture(large[0], 256);
        files.write_picture(large[1], 256);
        files.write_model(large[2], 256);
        let start = Instant::now();
        while large.iter().any(|name| !text().contains(name)) {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", text());
            std::thread::sleep(Duration::from_millis(10));
            scene.refresh(&mut renderer, &assets).unwrap();
        }
        for _ in 0..10 {
            scene.refresh(&mut renderer, &assets).unwrap();
        }
        for name in large {
            assert_eq!(text().matches(name).count(), 1, "{}", text());
        }
        assert_eq!([32, 64, 128].map(|size| renderer.count(size)), [1; 3]);
        assert_eq!(renderer.count(256), 0);

        // The model makes room for the picture, which waits no longer.
        files.write_model(large[2], 16);
        files.write_picture(large[0], 128);
        let start = Instant::now();
        while [16, 32, 128].map(|size| renderer.count(size)) != [1, 0, 1] {
            assert!(start.elapsed() < Duration::from_secs(20), "{}", text());
            std::thread::sleep(Duration::from_millis(10));
            scene.refresh(&mut renderer, &assets).unwrap();
        }
        scene.destroy(&mut renderer);
        assert!(renderer.textures.is_empty());
        std::fs::remove_file(path).unwrap();
    }
}
