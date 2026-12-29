// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Alone in its process, because it looks at everything that is logged.

mod common;

use assets::{Asset, Assets, Importer, Texture};
use common::{folder, gray, importers, open};
use std::fs;
use std::io::{self, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn what_is_missing_or_broken_has_a_placeholder_and_one_message() {
    let log = Log::default();
    let writer = log.clone();
    tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .init();
    let project = folder("log");
    fs::write(project.join("textures/broken.gray"), "x").unwrap();
    fs::write(project.join("textures/note.txt"), "").unwrap();
    let importer = Importer::new("gray", 1, &["gray"], gray);
    let mut assets = Assets::new(open(&project), importers(importer), None);
    assets.watch().unwrap();

    let long = "long/".repeat(100_000);
    let names = [
        ("textures/missing.gray", "does not exist"),
        ("textures/broken.gray", "has an x"),
        ("textures/note.txt", "can't make a texture"),
        ("../secret.gray", "is not a name"),
        (&long, "is not a name"),
    ];
    let handles = names.map(|(name, _)| assets.load::<Texture>(name));
    for _ in 0..50 {
        for ((name, _), handle) in names.iter().zip(&handles) {
            assert_eq!(*handle.get(), Texture::placeholder());
            assets.load::<Texture>(name);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    let lines: Vec<_> = log.lines().collect();
    assert_eq!(lines.len(), names.len(), "{lines:#?}");
    for ((name, why), line) in names.iter().zip(lines) {
        let start = &name[..name.len().min(200)];
        assert!(line.contains(start) && line.contains(why), "{line}");
        assert!(line.len() < 700, "{line}");
        assert!(!line.contains(env!("CARGO_TARGET_TMPDIR")), "{line}");
    }
}
