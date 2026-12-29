// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use assets::{Folder, Importer, Importers, Source, Texture};
use std::fs;
use std::path::PathBuf;

/// An empty folder that no other test uses.
pub fn folder(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(path.join("textures")).unwrap();
    path
}

pub fn open(path: &std::path::Path) -> Vec<Box<dyn Source>> {
    vec![Box::new(Folder::open(path).unwrap())]
}

/// A row of gray pixels. The letter x is not one.
pub fn gray(file: &[u8]) -> Result<Texture, String> {
    if file.contains(&b'x') {
        return Err("has an x".into());
    }
    Ok(Texture {
        width: file.len() as u32,
        height: 1,
        rgba: file.iter().flat_map(|&g| [g, g, g, 255]).collect(),
    })
}

pub fn importers(importer: Importer) -> Importers {
    let mut importers = Importers::default();
    importers.add(importer).unwrap();
    importers
}
