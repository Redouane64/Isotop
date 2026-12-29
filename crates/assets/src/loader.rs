// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::importer::Importers;
use crate::source::{Source, Stamp};
use crate::{Asset, Cache, Error, Name, cache, engine_file};

/// Everything needed to load an asset, on any thread.
pub struct Loader {
    pub sources: Vec<Box<dyn Source>>,
    pub importers: Importers,
    pub cache: Option<Cache>,
}

impl Loader {
    /// From the first source that has it, even if it is broken there: using
    /// the next one would hide the mistake.
    pub fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        let files = self.sources.iter().map(|source| source.read(name, max));
        let mut found = files.skip_while(|file| *file == Err(Error::Missing));
        found.next().unwrap_or(Err(Error::Missing))
    }

    /// Of every source, because a file can appear in an earlier one.
    pub fn stamps(&self, name: &Name) -> Vec<Option<Stamp>> {
        self.sources.iter().map(|s| s.stamp(name)).collect()
    }

    /// Returns the asset and its engine file.
    pub fn load<T: Asset>(&self, name: &Name) -> Result<(T, Vec<u8>), Error> {
        let file = self.read(name, T::MAX_FILE_BYTES)?;
        if engine_file::is_engine_file(&file) {
            return Ok((engine_file::read(&file)?, file));
        }
        let importer = self
            .importers
            .find(T::KIND, name.ending())
            .ok_or_else(|| format!("this program can't make a {} from such a file", T::KIND))?;
        let cache = self.cache.as_ref();
        let cache = cache.map(|cache| (cache, cache::key::<T>(importer, &file)));
        if let Some((cache, key)) = &cache {
            match cache.read(key, T::MAX_FILE_BYTES) {
                Ok(kept) => match engine_file::read(&kept) {
                    Ok(asset) => return Ok((asset, kept)),
                    Err(_) => {
                        tracing::warn!(%name, "a converted asset is damaged; making it again")
                    }
                },
                Err(Error::Missing) => {}
                Err(error) => {
                    tracing::warn!(%name, %error, "a converted asset can't be read; making it again");
                }
            }
        }
        tracing::debug!(%name, importer = importer.name, "converting an asset");
        let encoded = (importer.import)(&file)?;
        let asset = T::decode(&encoded)?;
        let made = engine_file::write::<T>(&encoded);
        if let Some((cache, key)) = &cache {
            cache.write(key, &made);
        }
        Ok((asset, made))
    }
}
