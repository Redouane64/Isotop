// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Prepares a new version of a map beside the window: first in a coarse light,
//! so that a change shows up soon, and then as the game shows it. If only lights
//! moved, their light moves in the last version instead, which is much faster.

use super::links::Known;
use super::look::Bounds;
use crate::maps::{Loaded, Quality, flickers, load, maps_of, nameless};
use crate::rides::{Found, hits};
use crate::still_lights::{StillLight, lights_of};
use crate::used_files::used_files;
use assets::Assets;
use commands::Error;
use editor_api::TextFile;
use game_client::loading::Contents;
use map_api::{Brush, Map, PlacedModel};
use map_build::{Lit, Settings};
use project::split_package;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use world::EntityTypes;

pub enum News {
    /// It has no mistake that stops it.
    Map {
        map: Arc<Map>,
        /// The first shape on one of the new lines.
        changed: Option<Bounds>,
        /// Scripts and models that were left out.
        mistakes: Vec<String>,
        known: Box<Known>,
        /// Those that run on this map.
        view_scripts: Vec<TextFile>,
        /// For `Files::used_by_map`.
        used_files: Option<Vec<String>>,
    },
    /// What entities give in a draft.
    Lights(Vec<StillLight>),
    /// Where trains go through shapes.
    Found(Found),
    /// What is wrong with the shapes, before the final light.
    Warnings(Vec<Warning>),
    Contents(Box<Contents>, Quality),
    /// The last news.
    Failed(String),
}

pub struct Warning {
    pub text: String,
    /// Where it is in the map, if it is there.
    pub place: Option<Bounds>,
}

impl From<String> for Warning {
    fn from(text: String) -> Self {
        Self { text, place: None }
    }
}

/// The last light that was calculated, for the next version of the map.
pub type LastLight = Arc<Mutex<Option<Arc<Lit>>>>;

/// How long to wait before the map is read once more.
const AGAIN: Duration = Duration::from_millis(250);

/// Stops soon after it is dropped.
pub struct Work {
    news: Receiver<News>,
    /// Of the light that is being calculated.
    percent: Arc<AtomicU32>,
    /// It shows a change that is not in the file yet, and only once.
    pub is_draft: bool,
}

impl Work {
    /// `new` are the numbers of the lines that changed.
    pub fn start(
        workspace: PathBuf,
        project: String,
        map: String,
        new: HashSet<usize>,
        last_light: LastLight,
    ) -> Result<Self, Error> {
        Self::spawn(false, move |news, on_progress| {
            prepare(
                workspace,
                project,
                map,
                &new,
                &last_light,
                news,
                on_progress,
            )
        })
    }

    /// Shows the light that a map would have with this `text`, as soon as possible. If only
    /// entities have changed, all but their own light stays, and `News::Lights` is the last.
    pub fn draft(
        workspace: PathBuf,
        project: String,
        map: String,
        text: String,
        has_only_entities: bool,
        last_light: LastLight,
    ) -> Result<Self, Error> {
        Self::spawn(true, move |news, on_progress| {
            let context = crate::context(workspace);
            let loaded = load(&context, Some(project), Some(map.clone()));
            let loaded = loaded.map_err(|error| error.to_string())?;
            let assets = loaded.assets;
            let parsed = map_text::parse(text.as_bytes());
            let mut parsed = parsed.map_err(|error| error.to_string())?;
            let _ = news.send(News::Lights(lights_of(&loaded.entity_types, &parsed)));
            if has_only_entities {
                return Ok(());
            }
            // Without their shapes, models would lose their shadows meanwhile.
            content::place_models(&mut parsed, &assets, &map);
            let map = parsed;
            let contents = match relit(&map, &assets, &last_light, on_progress) {
                Some(contents) => contents,
                None => {
                    let settings = Settings::in_background(map_build::Quality::Draft);
                    Contents::load(&map, &assets, settings, on_progress)?
                }
            };
            let _ = news.send(News::Contents(Box::new(contents), Quality::Preview));
            Ok(())
        })
    }

    fn spawn(
        is_draft: bool,
        prepare: impl FnOnce(&Sender<News>, &dyn Fn(f32) -> bool) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, Error> {
        let (sender, news) = channel();
        let percent = Arc::new(AtomicU32::new(0));
        let shown = Arc::downgrade(&percent);
        let on_progress = move |share: f32| {
            let shown = shown.upgrade();
            let show = |p: Arc<AtomicU32>| p.store((share * 100.0) as u32, Relaxed);
            shown.map(show).is_some()
        };
        let work = move || {
            if let Err(error) = prepare(&sender, &on_progress) {
                let _ = sender.send(News::Failed(error));
            }
        };
        let thread = std::thread::Builder::new().name("loading".into());
        thread.spawn(work).map_err(Error::failed)?;
        Ok(Self {
            news,
            percent,
            is_draft,
        })
    }

    pub fn percent(&self) -> u32 {
        self.percent.load(Relaxed)
    }

    pub fn news(&self) -> Option<News> {
        match self.news.try_recv() {
            Ok(news) => Some(news),
            Err(TryRecvError::Empty) => None,
            // Whoever has the final light asks no more.
            Err(TryRecvError::Disconnected) => {
                Some(News::Failed("preparing the map failed".into()))
            }
        }
    }
}

fn prepare(
    workspace: PathBuf,
    project: String,
    map: String,
    new: &HashSet<usize>,
    last_light: &LastLight,
    news: &Sender<News>,
    on_progress: &dyn Fn(f32) -> bool,
) -> Result<(), String> {
    let context = crate::context(workspace);
    let load = || load(&context, Some(project.clone()), Some(map.clone()));
    let loaded = match load() {
        // Without a line, it is no mistake in the map. Another program can hold a
        // file for a moment, and nothing else would try again.
        Err(Error::Failed { line: None, .. }) => {
            std::thread::sleep(AGAIN);
            load()
        }
        loaded => loaded,
    };
    let loaded = loaded.map_err(|error| error.to_string())?;
    let Loaded {
        file,
        name,
        map,
        assets,
        entity_types,
        view_scripts,
        mistakes,
        scripted,
        ..
    } = loaded;
    let map = Arc::new(map);
    let used_files = maps_of(&context, Some(&project)).ok().and_then(|maps| {
        let project = maps.project.as_ref()?;
        used_files(project, &name, &map, &entity_types, &view_scripts).ok()
    });
    let view_scripts = view_scripts.files().map(|file| {
        let (package, name) = split_package(file);
        TextFile {
            name: name.into(),
            package: package.map(String::from),
        }
    });
    let known = Known::new(entity_types, &map, &scripted);
    let rides = known.rides().to_vec();
    let types = known.types.clone();
    let _ = news.send(News::Map {
        changed: changed(&map, new),
        mistakes: mistakes.iter().map(ToString::to_string).collect(),
        known: Box::new(known),
        view_scripts: view_scripts.collect(),
        used_files,
        map: map.clone(),
    });
    if !rides.is_empty() {
        let _ = news.send(News::Found(hits(&map, &rides)));
    }
    let left = match relit(&map, &assets, last_light, on_progress) {
        Some(contents) => {
            let _ = news.send(News::Contents(Box::new(contents), Quality::Preview));
            &[Quality::Full][..]
        }
        None => &[Quality::Preview, Quality::Full],
    };
    for &quality in left {
        let Settings { quality: light, .. } = quality.into();
        let mut settings = Settings::in_background(light);
        if let Quality::Full = quality {
            // It takes a while, and the window must stay smooth meanwhile, also where
            // the processor draws it.
            settings.threads = settings.threads.div_ceil(2);
        }
        let contents = Contents::load(&map, &assets, settings, on_progress)?;
        let lit = Arc::new(contents.lit(&map, light));
        *last_light.lock().unwrap_or_else(PoisonError::into_inner) = Some(lit);
        if let Quality::Full = quality {
            let _ = news.send(News::Warnings(warnings(&file, &map, &types, &contents)));
        }
        let _ = news.send(News::Contents(Box::new(contents), quality));
    }
    Ok(())
}

/// The last light with other lamps. None if more than those has changed.
fn relit(
    map: &Map,
    assets: &Assets,
    last_light: &LastLight,
    on_progress: &dyn Fn(f32) -> bool,
) -> Option<Contents> {
    let before = last_light.lock().unwrap_or_else(PoisonError::into_inner);
    let before = before.clone()?;
    let Settings { threads, .. } = Settings::in_background(Default::default());
    Contents::relight(map, assets, &before, threads, on_progress).ok()
}

fn warnings(file: &str, map: &Map, types: &EntityTypes, contents: &Contents) -> Vec<Warning> {
    let warnings = flickers(file, map, contents).into_iter();
    let warnings = warnings
        .chain(nameless(file, map, types))
        .map(|warning| Warning {
            place: warning.line.and_then(|line| changed(map, &[line].into())),
            text: warning.message,
        });
    warnings.collect()
}

fn changed(map: &Map, new: &HashSet<usize>) -> Option<Bounds> {
    let is_new = |line: Option<usize>| line.is_some_and(|line| new.contains(&line));
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let mut shapes = map.brushes.iter().chain(moving);
    let shape = shapes.find(|shape| is_new(shape.line)).map(Brush::bounds);
    let model = map.models.iter().find(|model| is_new(model.line));
    let shape = shape.or_else(|| model.map(PlacedModel::bounds));
    // An entity can change without its shapes.
    let mut movers = map.movers.iter();
    let mover = movers.position(|mover| is_new(map.entities[mover.entity].line));
    shape.or_else(|| map.mover_bounds(mover?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::Instant;

    const SETTINGS: &str = "format = 1\nname = \"Game\"\nversion = \"0.1.0\"\nauthor = \"Ada\"\n\
        license = \"MIT\"\nengine = \"0.1.0\"\nstart_map = \"maps/start.map\"\n";
    const MAP: &str = "isotope-map 1\nspawn at 2 2 0\n\
        box min 0 0 -1 max 8 8 0 texture floor\n\
        box min 0 8 0 max 8 9 3 texture wall\n\
        light at 4 4 2 radius 12\n";

    /// Everything that is ready until the final light.
    fn prepare_all(workspace: &std::path::Path, map: &str, last: &LastLight) -> Vec<News> {
        fs::write(workspace.join("game/maps/start.map"), map).unwrap();
        let (workspace, project) = (workspace.to_owned(), "game".into());
        let (map, new) = ("maps/start.map".into(), HashSet::new());
        let work = Work::start(workspace, project, map, new, last.clone()).unwrap();
        let start = Instant::now();
        let mut all = Vec::new();
        while !matches!(all.last(), Some(News::Contents(_, Quality::Full))) {
            assert!(start.elapsed().as_secs() < 300, "it takes too long");
            match work.news() {
                Some(News::Failed(error)) => panic!("{error}"),
                Some(news) => all.push(news),
                None => std::thread::sleep(Duration::from_millis(1)),
            }
        }
        all
    }

    /// The places in the lightmaps of the first light that is shown and the final one.
    fn places(news: &[News]) -> [Vec<[f32; 2]>; 2] {
        let contents = news.iter().filter_map(|news| match news {
            News::Contents(contents, _) => Some(contents),
            _ => None,
        });
        let places = contents.map(|contents| {
            let vertices = contents.level.parts.iter().flat_map(|part| &part.vertices);
            vertices.map(|vertex| vertex.light_uv).collect()
        });
        let places: Vec<_> = places.collect();
        places.try_into().unwrap()
    }

    #[test]
    fn a_moved_light_moves_in_the_last_light() {
        let name = format!("isotope-follow-{}", std::process::id());
        let workspace = std::env::temp_dir().join(name);
        fs::create_dir_all(workspace.join("game/maps")).unwrap();
        fs::write(workspace.join("game/isotope.toml"), SETTINGS).unwrap();
        let last = LastLight::default();
        // Points are further apart in a preview.
        let [first, full] = places(&prepare_all(&workspace, MAP, &last));
        assert_ne!(first, full);
        let moved = MAP.replace("4 4 2", "3 4 2");
        let [first, full] = places(&prepare_all(&workspace, &moved, &last));
        assert_eq!(first, full);
        // Light that can change is calculated again, without an error.
        let lamp = moved.replace("radius 12", "radius 12 entity hall") + "entity lamp name hall\n";
        for map in [&lamp, &lamp.replace("3 4 2", "4 4 2")] {
            let news = prepare_all(&workspace, map, &last);
            let [first, full] = places(&news);
            assert_ne!(first, full);
            let Some(News::Contents(contents, _)) = news.last() else {
                panic!("there is no light");
            };
            assert_eq!(contents.level.layers.len(), 1);
        }
        let more = moved + "box min 5 5 0 max 6 6 1 texture crate\n";
        let [first, full] = places(&prepare_all(&workspace, &more, &last));
        assert_ne!(first, full);
        let news = prepare_all(&workspace, &(more + "model gone at 1 1 0\n"), &last);
        let mistakes = news.iter().find_map(|news| match news {
            News::Map { mistakes, .. } => Some(mistakes),
            _ => None,
        });
        let [mistake] = &mistakes.unwrap()[..] else {
            panic!("{mistakes:?}");
        };
        assert!(mistake.contains("models/gone.glb"), "{mistake}");
        fs::remove_dir_all(workspace).unwrap();
    }
}
