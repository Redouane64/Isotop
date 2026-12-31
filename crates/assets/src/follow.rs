// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a program makes of several files, such as a model and the text beside it.

use std::any::{Any, TypeId};
use std::sync::{Arc, Mutex, Weak};

use crate::live::{Reload, lock};
use crate::loader::Loader;
use crate::source::Stamp;
use crate::{Assets, Error, Name, Source};

/// Keeps what [`Assets::follow`] made, and gives its newest version.
pub struct Live<T>(Arc<Made<T>>);

type Make<T> = Box<dyn Fn(&Assets) -> T + Send + Sync>;

struct Made<T> {
    name: String,
    make: Make<T>,
    /// Its version, which counts from 1.
    current: Mutex<(u64, Arc<T>)>,
    files: Mutex<Seen>,
}

struct Seen {
    asked: Asked,
    /// Changed files, as the last check found them.
    changed: Option<Vec<Option<Stamp>>>,
}

/// The files that something was made of.
#[derive(Default)]
pub struct Asked {
    /// Also those that are missing, because they can appear.
    files: Vec<(Name, Option<Stamp>)>,
    /// One that the system refused to read. That can end without a change.
    refused: Option<Name>,
}

impl Asked {
    /// Before reading, so that a change in between is noticed.
    pub fn add(&mut self, name: &Name, source: &dyn Source) {
        if self.files.iter().all(|(other, _)| other != name) {
            self.files.push((name.clone(), source.stamp(name)));
        }
    }

    pub fn refuse(&mut self, name: &Name) {
        self.refused = Some(name.clone());
    }
}

impl Assets {
    /// What `make` returns. After [`Assets::watch`], the thread that follows the files
    /// calls it again when one of those that it asked for has changed, appeared or
    /// disappeared. Several that change together are used together.
    ///
    /// While something holds what this returns, everyone who asks for this type by the
    /// same name shares it.
    pub fn follow<T: Send + Sync + 'static>(
        &self,
        name: &str,
        make: impl Fn(&Assets) -> T + Send + Sync + 'static,
    ) -> Live<T> {
        let mut entries = lock(&self.entries);
        let key = (TypeId::of::<Live<T>>(), name.to_string());
        if let Some(made) = entries.get(&key).and_then(Weak::upgrade) {
            let made: Arc<dyn Any + Send + Sync> = made;
            return Live(made.downcast().expect("the key holds the type"));
        }
        let (first, asked) = run(&self.loader, &make);
        let files = Seen {
            asked,
            changed: None,
        };
        let made = Arc::new(Made {
            name: name.into(),
            make: Box::new(make),
            current: Mutex::new((1, Arc::new(first))),
            files: Mutex::new(files),
        });
        entries.retain(|_, entry| entry.strong_count() > 0);
        let weak = Arc::downgrade(&made);
        entries.insert(key, weak);
        Live(made)
    }
}

fn run<T>(loader: &Arc<Loader>, make: impl Fn(&Assets) -> T) -> (T, Asked) {
    // With nothing loaded yet, or it could get an old version of a file.
    let assets = Assets {
        loader: loader.clone(),
        entries: Arc::default(),
        watcher: None,
        asked: Some(Mutex::default()),
    };
    let made = make(&assets);
    let asked = assets.asked.map(|asked| std::mem::take(&mut *lock(&asked)));
    (made, asked.unwrap_or_default())
}

impl<T> Live<T> {
    pub fn get(&self) -> Arc<T> {
        lock(&self.0.current).1.clone()
    }

    /// The same as [`Handle::changed`](crate::Handle::changed).
    pub fn changed(&self, seen: &mut u64) -> Option<Arc<T>> {
        let current = lock(&self.0.current);
        (current.0 != *seen).then(|| {
            *seen = current.0;
            current.1.clone()
        })
    }
}

impl<T: Send + Sync + 'static> Reload for Made<T> {
    fn reload(&self, loader: &Arc<Loader>) {
        let mut seen = lock(&self.files);
        let files = seen.asked.files.iter();
        let now: Vec<_> = files.map(|(name, _)| loader.sources.stamp(name)).collect();
        let is_same = seen.asked.files.iter().map(|(_, stamp)| stamp).eq(&now);
        if is_same {
            seen.changed = None;
            let is_refused =
                |name: &Name| matches!(loader.sources.read(name, 0), Err(Error::Unreadable(_)));
            // While it stays unreadable, the log has already said so.
            if seen.asked.refused.as_ref().is_none_or(is_refused) {
                return;
            }
        } else if seen.changed.as_ref() != Some(&now) {
            seen.changed = Some(now);
            return;
        }
        let (made, asked) = run(loader, &self.make);
        tracing::info!(name = self.name, "changed files are used");
        *seen = Seen {
            asked,
            changed: None,
        };
        let mut current = lock(&self.current);
        *current = (current.0 + 1, Arc::new(made));
    }
}
