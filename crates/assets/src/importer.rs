// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::{Asset, Mistake};

type Import = dyn Fn(&[u8], &Importers) -> Result<Vec<u8>, Mistake> + Send + Sync;

/// Turns one type of source file into something the engine uses.
pub struct Importer {
    pub(crate) name: &'static str,
    pub(crate) version: u32,
    pub(crate) kind: &'static str,
    endings: &'static [&'static str],
    /// Returns the asset as `Asset::encode` writes it.
    pub(crate) import: Box<Import>,
}

impl Importer {
    /// Raise `version` whenever the same file would give another result.
    /// `endings` are lowercase. The bytes that `import` gets can come from a
    /// stranger.
    pub fn new<T: Asset>(
        name: &'static str,
        version: u32,
        endings: &'static [&'static str],
        import: fn(&[u8]) -> Result<T, Mistake>,
    ) -> Self {
        let import = move |file: &[u8]| import(file).map(|asset| asset.encode());
        Self {
            name,
            version,
            kind: T::KIND,
            endings,
            import: Box::new(move |file, _| import(file)),
        }
    }

    /// For files that hold others, such as a model with its pictures. The
    /// function also gets every importer of the program. Raise `version` too
    /// when one of those that it uses gives another result.
    pub fn with_others<T: Asset>(
        name: &'static str,
        version: u32,
        endings: &'static [&'static str],
        import: fn(&[u8], &Importers) -> Result<T, Mistake>,
    ) -> Self {
        Self {
            name,
            version,
            kind: T::KIND,
            endings,
            import: Box::new(move |file, all| import(file, all).map(|asset| asset.encode())),
        }
    }

    fn takes(&self, kind: &str, ending: &str) -> bool {
        let same = |own: &&str| own.eq_ignore_ascii_case(ending);
        self.kind == kind && self.endings.iter().any(same)
    }
}

/// Every importer of a program. Modules add theirs to the one in the registry.
#[derive(Default)]
pub struct Importers(Vec<Importer>);

impl Importers {
    /// Fails if another importer makes the same kind of asset from the same
    /// type of file, because the result would depend on their order, or if one
    /// has the same name, because the cache could not tell them apart.
    pub fn add(&mut self, new: Importer) -> Result<(), String> {
        let same = |old: &Importer| (old.kind, old.name) == (new.kind, new.name);
        if self.0.iter().any(same) {
            let Importer { name, kind, .. } = new;
            return Err(format!(
                "two importers that make a {kind} are named `{name}`"
            ));
        }
        for ending in new.endings {
            if let Some(old) = self.find(new.kind, ending) {
                return Err(format!(
                    "importers `{}` and `{}` both make a {} from .{ending} files",
                    old.name, new.name, new.kind
                ));
            }
        }
        self.0.push(new);
        Ok(())
    }

    /// Makes an asset from a file that lies inside another one. `None` if the
    /// program can't read files with this ending.
    pub fn import<T: Asset>(&self, ending: &str, file: &[u8]) -> Option<Result<T, Mistake>> {
        let encoded = (self.find(T::KIND, ending)?.import)(file, self);
        Some(encoded.and_then(|encoded| Ok(T::decode(&encoded)?)))
    }

    pub(crate) fn find(&self, kind: &str, ending: &str) -> Option<&Importer> {
        self.0.iter().find(|i| i.takes(kind, ending))
    }
}
