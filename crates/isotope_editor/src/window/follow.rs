// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Prepares a new version of a map beside the window: first in a coarse light,
//! so that a change shows up soon, and then as the game shows it.

use super::look::Bounds;
use crate::maps::{Loaded, Quality, load};
use commands::Error;
use game_client::loading::Contents;
use map_api::{Brush, Map};
use map_build::Settings;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::time::Duration;
use world::EntityTypes;

pub enum News {
    /// It has no mistake that stops it.
    Map {
        map: Arc<Map>,
        /// The first shape on one of the new lines.
        changed: Option<Bounds>,
        /// What its entities can be, also those of scripts.
        types: Arc<EntityTypes>,
        /// Scripts that were left out.
        mistakes: Vec<String>,
    },
    Contents(Box<Contents>, Quality),
    /// The last news.
    Failed(String),
}

/// How long to wait before the map is read once more.
const AGAIN: Duration = Duration::from_millis(250);

/// Stops soon after it is dropped.
pub struct Work {
    news: Receiver<News>,
    _wanted: Arc<()>,
}

impl Work {
    /// `new` are the numbers of the lines that changed.
    pub fn start(
        workspace: PathBuf,
        project: String,
        map: String,
        new: HashSet<usize>,
    ) -> Result<Self, Error> {
        let (sender, news) = channel();
        let wanted = Arc::new(());
        let still = Arc::downgrade(&wanted);
        let is_wanted = move || still.strong_count() > 0;
        let work = move || {
            if let Err(error) = prepare(workspace, project, map, &new, &sender, is_wanted) {
                let _ = sender.send(News::Failed(error));
            }
        };
        let thread = std::thread::Builder::new().name("loading".into());
        thread.spawn(work).map_err(Error::failed)?;
        Ok(Self {
            news,
            _wanted: wanted,
        })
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
    news: &Sender<News>,
    is_wanted: impl Fn() -> bool,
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
        map,
        assets,
        entity_types,
        mistakes,
        ..
    } = loaded;
    let map = Arc::new(map);
    let _ = news.send(News::Map {
        changed: changed(&map, new),
        mistakes: mistakes.iter().map(ToString::to_string).collect(),
        map: map.clone(),
        types: Arc::new(entity_types),
    });
    for quality in [Quality::Preview, Quality::Full] {
        let Settings { quality: light, .. } = quality.into();
        let settings = Settings::in_background(light);
        let contents = Contents::load(&map, &assets, settings, |_| is_wanted())?;
        let _ = news.send(News::Contents(Box::new(contents), quality));
    }
    Ok(())
}

fn changed(map: &Map, new: &HashSet<usize>) -> Option<Bounds> {
    let is_new = |line: Option<usize>| line.is_some_and(|line| new.contains(&line));
    let moving = map.movers.iter().flat_map(|mover| &mover.brushes);
    let mut shapes = map.brushes.iter().chain(moving);
    let shape = shapes.find(|shape| is_new(shape.line)).map(Brush::bounds);
    // An entity can change without its shapes.
    let mut movers = map.movers.iter();
    let mover = movers.find(|mover| is_new(map.entities[mover.entity].line));
    shape.or_else(|| mover.map(|mover| mover.bounds()))
}
