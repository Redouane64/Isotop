// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use crate::follow::Asked;
use crate::loader::Loader;
use crate::source::Stamp;
use crate::{
    Asset, Cache, Entry as Listed, Error, Importers, Mistake, Name, Source, Sources, Texture,
};
use crate::{cache, engine_file};

/// How often files are checked. A change counts when two checks in a row agree
/// on it, so that a file is not read while something still writes to it.
const INTERVAL: Duration = Duration::from_millis(200);

/// Where an exported game keeps what [`Assets::derive`] would make.
pub const DERIVED: &str = "derived";

/// The file that spares [`Assets::derive`] the work if a source has it: its name, and
/// what is in it. `made` is what this recipe makes from `source`.
pub fn derived_file<T: Asset>(recipe: (&str, u32), source: &[u8], made: &T) -> (Name, Vec<u8>) {
    (
        derived_name::<T>(recipe, source),
        engine_file::write::<T>(&made.encode()),
    )
}

fn derived_name<T: Asset>(recipe: (&str, u32), source: &[u8]) -> Name {
    let key = cache::key::<T>(recipe, source);
    let name = format!("{DERIVED}/{}/{}.{}", &key[..32], &key[32..], cache::ENDING);
    Name::new(&name).expect("digits are a name")
}

/// Loads assets by name.
pub struct Assets {
    pub(crate) loader: Arc<Loader>,
    pub(crate) entries: Arc<Entries>,
    /// Dropping it ends the thread.
    pub(crate) watcher: Option<Sender<()>>,
    /// Only for [`Assets::follow`], which has to know them.
    pub(crate) asked: Option<Mutex<Asked>>,
}

pub(crate) type Entries = Mutex<Loaded>;
type Loaded = HashMap<(TypeId, String), Weak<dyn Reload>>;

/// Drops those that nobody holds any more. Only when the list is full and then has much
/// room again, because looking at all of them for each new one takes long.
pub(crate) fn keep(entries: &mut Loaded, key: (TypeId, String), entry: Weak<dyn Reload>) {
    if entries.len() == entries.capacity() {
        entries.retain(|_, entry| entry.strong_count() > 0);
        entries.reserve(entries.len() + 1);
    }
    entries.insert(key, entry);
}

/// The kind of an asset with a stand-in, which is another one for [`Entries`].
struct WithOwn<T>(PhantomData<T>);

impl Assets {
    /// Without a cache, source files are converted again in every run.
    pub fn new(sources: Vec<Box<dyn Source>>, importers: Importers, cache: Option<Cache>) -> Self {
        let loader = Loader {
            sources: Sources::new(sources),
            importers,
            cache,
            texture_size: Texture::MAX_SIZE,
        };
        Self {
            loader: Arc::new(loader),
            entries: Arc::default(),
            watcher: None,
            asked: None,
        }
    }

    /// The same assets for another part of the program, so that it loads nothing twice.
    /// Only the first one follows the files.
    pub fn share(&self) -> Self {
        Self {
            loader: self.loader.clone(),
            entries: self.entries.clone(),
            watcher: None,
            asked: None,
        }
    }

    /// Reduces every picture that is wider or higher than this.
    pub fn with_texture_size(mut self, max: u32) -> Self {
        let loader = Arc::get_mut(&mut self.loader);
        loader.expect("nothing is watched yet").texture_size = max;
        self
    }

    /// A placeholder if there is no such asset or it is broken, with one
    /// message in the log. The name can come from a stranger.
    ///
    /// The asset stays loaded while something holds a handle to it. Loading it
    /// again meanwhile costs nothing and logs nothing.
    pub fn load<T: Asset>(&self, name: &str) -> Handle<T> {
        self.load_with(TypeId::of::<T>(), name, None)
    }

    /// What modules of the program added to [`Importers::slot`]. `None` if none did.
    pub fn slot<T: 'static>(&self) -> Option<&T> {
        self.loader.importers.find_slot()
    }

    /// Whether an importer of the program makes such an asset from a file with this name.
    pub fn can_make<T: Asset>(&self, name: &str) -> bool {
        let importers = &self.loader.importers;
        Name::new(name).is_ok_and(|name| importers.find(T::KIND, name.ending()).is_some())
    }

    /// The same as [`Self::load`], but while no source has the file, this is `own`, which is no problem
    /// and not in the log. After [`Assets::watch`], a file that appears takes its place,
    /// and `own` returns when the file is deleted.
    ///
    /// Everyone has to give the same one for a name: while it is loaded, the first counts.
    pub fn load_or<T: Asset>(&self, name: &str, own: T) -> Handle<T> {
        self.load_with(TypeId::of::<WithOwn<T>>(), name, Some(Arc::new(own)))
    }

    fn load_with<T: Asset>(&self, kind: TypeId, name: &str, own: Option<Arc<T>>) -> Handle<T> {
        let mut entries = lock(&self.entries);
        let key = (kind, name.to_string());
        if let Some(loaded) = entries.get(&key).and_then(Weak::upgrade) {
            let loaded: Arc<dyn Any + Send + Sync> = loaded;
            let entry = loaded.downcast().expect("the key holds the type");
            return Handle(entry);
        }
        if let Ok(name) = Name::new(name) {
            self.ask(&name);
        }
        let entry = Arc::new(Entry::<T>::load(&self.loader, name, own));
        if let (Some(name), true) = (&entry.name, lock(&entry.file).unreadable) {
            self.refuse(name);
        }
        let weak = Arc::downgrade(&entry);
        keep(&mut entries, key, weak);
        Handle(entry)
    }

    /// A file as it is, for what needs no conversion, such as a map.
    pub fn read(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>, Error> {
        let name = Name::new(name)?;
        self.ask(&name);
        let file = self.loader.sources.read(&name, max_bytes);
        if let Err(Error::Unreadable(_)) = file {
            self.refuse(&name);
        }
        file
    }

    /// What is directly in a folder, as [`Source::list`] says. What [`Assets::follow`] makes
    /// of it is made again when something appears there or disappears.
    pub fn list(&self, folder: &Name, max: usize) -> Result<Vec<Listed>, Error> {
        self.ask(folder);
        self.loader.sources.list(folder, max)
    }

    fn ask(&self, name: &Name) {
        if let Some(asked) = &self.asked {
            lock(asked).add(name, &self.loader.sources);
        }
    }

    fn refuse(&self, name: &Name) {
        if let Some(asked) = &self.asked {
            lock(asked).refuse(name);
        }
    }

    /// What an exported game holds under this name. It loads the same asset
    /// without needing the importer.
    pub fn engine_file<T: Asset>(&self, name: &str) -> Result<Vec<u8>, Error> {
        let (_, file) = self.loader.load::<T>(&Name::new(name)?)?;
        Ok(file)
    }

    /// Something that a program makes from data that is not a file, such as the
    /// light from the shapes of a map. `make` runs only if neither a source, as
    /// [`derived_file`], nor the cache has a `usable` one that the same recipe made
    /// from the same `source`. A recipe has a name and a version, to be raised
    /// whenever the same source would give another result.
    pub fn derive<T: Asset>(
        &self,
        recipe: (&str, u32),
        source: &[u8],
        usable: impl Fn(&T) -> bool,
        make: impl FnOnce() -> Result<T, Mistake>,
    ) -> Result<T, Error> {
        let name = derived_name::<T>(recipe, source);
        match self.loader.sources.read(&name, T::MAX_FILE_BYTES) {
            Err(Error::Missing) => {}
            kept => match kept.and_then(|file| Ok(engine_file::read(&file)?)) {
                Ok(asset) if usable(&asset) => return Ok(asset),
                _ => tracing::warn!(%name, "can't be used; making it again"),
            },
        }
        let make = || {
            let made = make()?;
            let encoded = made.encode();
            Ok((made, encoded))
        };
        let made = self.loader.cached(recipe.0, recipe, source, usable, make);
        made.map(|(made, _)| made)
    }

    /// Something small that a program makes from an asset, such as the box around a
    /// model. While the cache has it, this only reads the file of the asset, and decodes
    /// none of its pictures. `make` gets the asset as the file has it, whatever size
    /// the project allows for pictures. Raise the version of the recipe whenever the
    /// same asset would give another result.
    pub fn derive_from<S: Asset, T: Asset>(
        &self,
        name: &str,
        recipe: (&str, u32),
        make: impl FnOnce(S) -> Result<T, Mistake>,
    ) -> Result<T, Error> {
        let file = self.read(name, S::MAX_FILE_BYTES)?;
        let name = Name::new(name)?;
        let origin = self.loader.origin::<S>(&name, &file);
        // Not with `load`: the file may have changed since, and what is kept has to
        // belong to these bytes.
        let make = || match self.loader.convert(&name, file) {
            Ok((asset, _)) => make(asset),
            Err(Error::Other(mistake)) => Err(mistake),
            Err(error) => Err(error.to_string().into()),
        };
        self.derive(recipe, &origin, |_| true, make)
    }

    /// From now on, loaded assets follow their files. A thread of its own does
    /// the work, so frames never wait for it.
    pub fn watch(&mut self) -> std::io::Result<()> {
        let (sender, stop) = channel();
        let (loader, entries) = (self.loader.clone(), self.entries.clone());
        let watch = move || {
            while stop.recv_timeout(INTERVAL) == Err(RecvTimeoutError::Timeout) {
                let loaded: Vec<_> = lock(&entries).values().filter_map(Weak::upgrade).collect();
                loaded.iter().for_each(|entry| entry.reload(&loader));
            }
        };
        std::thread::Builder::new()
            .name("assets".into())
            .spawn(watch)?;
        self.watcher = Some(sender);
        Ok(())
    }
}

/// Keeps an asset loaded, and gives its newest version.
pub struct Handle<T>(Arc<Entry<T>>);

impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Handle<T> {
    pub fn get(&self) -> Arc<T> {
        lock(&self.0.current).asset.clone()
    }

    /// Why this is a placeholder, or what else its author should know.
    pub fn problem(&self) -> Option<Error> {
        lock(&self.0.current).problem.clone()
    }

    /// The asset, if it is not the version in `seen`, which is then updated.
    /// Start with 0. For what makes something of the asset, such as a texture
    /// on the graphics card.
    pub fn changed(&self, seen: &mut u64) -> Option<Arc<T>> {
        let current = lock(&self.0.current);
        (current.version != *seen).then(|| {
            *seen = current.version;
            current.asset.clone()
        })
    }
}

struct Entry<T> {
    /// `None` if the name is not allowed, so no file can have it.
    name: Option<Name>,
    /// Used while there is no such file.
    own: Option<Arc<T>>,
    current: Mutex<Current<T>>,
    file: Mutex<Seen>,
}

struct Current<T> {
    /// Counts from 1.
    version: u64,
    asset: Arc<T>,
    problem: Option<Error>,
}

struct Seen {
    loaded: Option<Stamp>,
    /// A changed file, as the last check found it.
    changed: Option<Option<Stamp>>,
    /// Whether the system refused to read it. That can end without a change.
    unreadable: bool,
}

impl<T: Asset> Entry<T> {
    fn load(loader: &Loader, text: &str, own: Option<Arc<T>>) -> Self {
        let (name, stamp, loaded) = match Name::new(text) {
            Ok(name) => {
                // Before reading, so that a change in between is noticed.
                let stamp = loader.sources.stamp(&name);
                let loaded = loader.load(&name);
                (Some(name), stamp, loaded)
            }
            Err(error) => (None, None, Err(error)),
        };
        let file = Seen {
            loaded: stamp,
            changed: None,
            unreadable: matches!(loaded, Err(Error::Unreadable(_))),
        };
        Self {
            name,
            current: Mutex::new(Current::new(1, text, loaded, own.as_ref())),
            own,
            file: Mutex::new(file),
        }
    }
}

pub trait Reload: Any + Send + Sync {
    /// Loads the asset again if its file has changed or can be read at last.
    fn reload(&self, loader: &Arc<Loader>);
}

impl<T: Asset> Reload for Entry<T> {
    fn reload(&self, loader: &Arc<Loader>) {
        let Some(name) = &self.name else { return };
        let now = loader.sources.stamp(name);
        let mut seen = lock(&self.file);
        if now == seen.loaded {
            seen.changed = None;
            let file = || loader.sources.read(name, T::MAX_FILE_BYTES);
            // While it stays unreadable, the log has already said so.
            if !seen.unreadable || matches!(file(), Err(Error::Unreadable(_))) {
                return;
            }
        } else if seen.changed.as_ref() != Some(&now) {
            seen.changed = Some(now);
            return;
        }
        let loaded = loader.load(name);
        if loaded.is_ok() {
            tracing::info!(%name, "asset reloaded");
        }
        seen.loaded = now;
        seen.unreadable = matches!(loaded, Err(Error::Unreadable(_)));
        let mut current = lock(&self.current);
        *current = Current::new(
            current.version + 1,
            name.as_str(),
            loaded,
            self.own.as_ref(),
        );
    }
}

impl<T: Asset> Current<T> {
    /// Writes to the log if there is a problem.
    fn new(
        version: u64,
        name: &str,
        loaded: Result<(T, Vec<u8>), Error>,
        own: Option<&Arc<T>>,
    ) -> Self {
        if let (Err(Error::Missing), Some(own)) = (&loaded, own) {
            return Self {
                version,
                asset: own.clone(),
                problem: None,
            };
        }
        // A map can hold any name, of any length.
        let name: String = name.chars().take(200).collect();
        let (asset, problem) = match loaded {
            Ok((asset, _)) => {
                let warning = asset.warning();
                if let Some(warning) = &warning {
                    let fix = warning.fix.as_deref();
                    tracing::warn!(name, kind = T::KIND, %warning, fix, "asset is not used as it is");
                }
                (asset, warning.map(Error::Other))
            }
            Err(error) => {
                let fix = match &error {
                    Error::Other(mistake) => mistake.fix.as_deref(),
                    _ => None,
                };
                tracing::warn!(name, kind = T::KIND, %error, fix, "asset replaced by a placeholder");
                (T::placeholder(), Some(error))
            }
        };
        Self {
            version,
            asset: Arc::new(asset),
            problem,
        }
    }
}

/// A panic in an importer leaves nothing half done here.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Importer;
    use std::time::SystemTime;

    /// One file, or nothing while it can't be read, and when it was changed.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<(Option<Vec<u8>>, u64)>>);

    impl Source for Fake {
        fn read(&self, _: &Name, _: usize) -> Result<Vec<u8>, Error> {
            let file = lock(&self.0).0.clone();
            file.ok_or(Error::Unreadable("in use".into()))
        }

        fn stamp(&self, _: &Name) -> Option<Stamp> {
            let time = Duration::from_secs(lock(&self.0).1);
            Some((SystemTime::UNIX_EPOCH + time, 0))
        }
    }

    fn loader(source: Box<dyn Source>) -> Arc<Loader> {
        let mut importers = Importers::default();
        let import = |file: &[u8]| {
            Ok(Texture {
                width: 1,
                height: 1,
                rgba: file.into(),
                reduced_from: None,
            })
        };
        importers
            .add(Importer::new("test", 1, &["raw"], import))
            .unwrap();
        Arc::new(Loader {
            sources: Sources::new(vec![source]),
            importers,
            cache: None,
            texture_size: Texture::MAX_SIZE,
        })
    }

    #[test]
    fn a_file_is_read_again_only_when_it_has_stopped_changing() {
        let file = Fake::default();
        let write = |bytes: &[u8], time| *lock(&file.0) = (Some(bytes.into()), time);
        write(&[1; 4], 1);
        let loader = loader(Box::new(file.clone()));
        let entry = Arc::new(Entry::<Texture>::load(&loader, "a.raw", None));
        let handle = Handle(entry.clone());
        let mut seen = 0;
        assert_eq!(handle.changed(&mut seen).unwrap().rgba, [1; 4]);

        write(&[2; 2], 2);
        entry.reload(&loader);
        write(&[2; 3], 3);
        entry.reload(&loader);
        write(&[2; 4], 4);
        entry.reload(&loader);
        assert!(handle.changed(&mut seen).is_none());
        entry.reload(&loader);
        assert_eq!(handle.changed(&mut seen).unwrap().rgba, [2; 4]);

        entry.reload(&loader);
        entry.reload(&loader);
        assert!(handle.changed(&mut seen).is_none());
    }

    #[test]
    fn a_file_that_was_in_use_is_read_as_soon_as_it_can_be() {
        let file = Fake::default();
        let loader = loader(Box::new(file.clone()));
        let entry = Arc::new(Entry::<Texture>::load(&loader, "a.raw", None));
        let handle = Handle(entry.clone());
        let mut seen = 0;
        assert_eq!(*handle.changed(&mut seen).unwrap(), Texture::placeholder());
        entry.reload(&loader);
        assert!(handle.changed(&mut seen).is_none());

        // Its date stays the same.
        lock(&file.0).0 = Some(vec![1; 4]);
        entry.reload(&loader);
        assert_eq!(handle.changed(&mut seen).unwrap().rgba, [1; 4]);
        entry.reload(&loader);
        assert!(handle.changed(&mut seen).is_none());
    }

    #[test]
    fn what_was_made_of_a_file_in_use_is_made_again_as_soon_as_it_can_be_read() {
        let file = Fake::default();
        let mut assets = Assets::new(vec![Box::new(file.clone())], Importers::default(), None);
        let live = assets.follow("a", |assets| assets.read("a.raw", 9).ok());
        assert_eq!(*live.get(), None);
        assets.watch().unwrap();
        // Its date stays the same.
        lock(&file.0).0 = Some(vec![1; 4]);
        let start = std::time::Instant::now();
        while *live.get() != Some(vec![1; 4]) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::yield_now();
        }
    }

    #[test]
    fn the_thread_ends_with_the_assets() {
        let file = Fake::default();
        let source = Arc::downgrade(&file.0);
        let mut assets = Assets::new(vec![Box::new(file)], Importers::default(), None);
        assets.watch().unwrap();
        drop(assets);
        let start = std::time::Instant::now();
        while source.strong_count() > 0 {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::yield_now();
        }
    }
}
