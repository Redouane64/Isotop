// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! `examples/test-level` played from memory, as an exported game does.
#![cfg(feature = "luau")]

use assets::{Embedded, Entry, Error, Folder, Name, Source, Stamp};
use content::Maps;
use isotope_game::{Options, start};
use modules::Module;
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/test-level");
const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &Scripted {
        frame_time: Duration::from_millis(16),
        frames: 30,
        events: Vec::new(),
        scale: 1.0,
    },
    &audio_silent::SilentModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &material_toml::MaterialModule,
    &texture_png::PngModule,
    &sound_wav::WavModule,
    &music_ogg::OggModule,
    &model_gltf::GltfModule,
    &mechanisms::MechanismsModule,
    &pushables::PushablesModule,
    &cameras::CamerasModule,
    &script_luau::LuauModule,
];

type Found = Arc<Mutex<BTreeMap<String, Vec<u8>>>>;

/// Remembers what was found in another source.
struct Recorded<S>(S, Found);

impl<S: Source> Source for Recorded<S> {
    fn read(&self, name: &Name, max: usize) -> Result<Vec<u8>, Error> {
        let file = self.0.read(name, max)?;
        let mut found = self.1.lock().unwrap();
        found.insert(name.to_string(), file.clone());
        Ok(file)
    }
    fn stamp(&self, name: &Name) -> Option<Stamp> {
        self.0.stamp(name)
    }
    fn list(&self, folder: &Name, max: usize) -> Result<Vec<Entry>, Error> {
        self.0.list(folder, max)
    }
}

/// Plays the project in `source`, and returns the files that the game found there.
fn play(source: impl Source + 'static) -> BTreeMap<String, Vec<u8>> {
    let found = Found::default();
    let source = Recorded(source, found.clone());
    let project = project::open_from(Box::new(source), vec![], &modules::names(MODULES)).unwrap();
    let maps = Maps {
        project: Some(project),
    };
    let (types, mistakes) = maps.entity_types(&mut modules::assemble(MODULES).unwrap());
    assert!(types.get("target").is_some() && mistakes.is_empty());
    assert!(maps.weapons().0.contains_key("pistol"));

    let mut registry = modules::assemble(MODULES).unwrap();
    let options = Options {
        maps,
        ..Options::default()
    };
    let mut client = start(&mut registry, options, |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    assert!(client.session().unwrap().player().is_some());
    drop(client);
    std::mem::take(&mut found.lock().unwrap())
}

/// All files in a folder, named from the project.
fn files(folder: &Path, prefix: &str, files: &mut Vec<(&'static str, &'static [u8])>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = format!("{prefix}{}", path.file_name().unwrap().to_str().unwrap());
        match path.is_dir() {
            true => self::files(&path, &format!("{name}/"), files),
            false => files.push((name.leak(), std::fs::read(path).unwrap().leak())),
        }
    }
}

#[test]
fn a_project_in_memory_plays_as_it_does_from_its_folder() {
    let mut in_memory = Vec::new();
    files(Path::new(FOLDER), "", &mut in_memory);
    let from_memory = play(Embedded(in_memory.leak()));
    for name in [
        "isotope.toml",
        "maps/start.map",
        "scripts/target.luau",
        "weapons/pistol.toml",
        "materials/wall.toml",
        "textures/wall.png",
        "models/player.glb",
        "models/player.hitboxes.toml",
        "sounds/button.wav",
    ] {
        assert!(from_memory.contains_key(name), "{name}");
    }
    let from_folder = play(Folder::open(Path::new(FOLDER)).unwrap());
    let names = |found: &BTreeMap<String, _>| found.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&from_memory), names(&from_folder));
    assert!(from_memory == from_folder, "the contents differ");
}
