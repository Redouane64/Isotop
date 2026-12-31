// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A project played from memory, as an exported game does.
#![cfg(feature = "luau")]

use assets::{Embedded, Entry, Error, Folder, Name, Source, Stamp};
use content::Maps;
use isotope_game::{Options, start};
use modules::Module;
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Something of each kind that a game reads.
const FILES: &[(&str, &[u8])] = &[
    (
        "isotope.toml",
        b"format = 1\nname = \"Small\"\nversion = \"1.0.0\"\nauthor = \"Ada\"\nlicense = \"MIT\"\n\
          start_map = \"maps/start.map\"",
    ),
    (
        "maps/start.map",
        b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture pane
entity bell",
    ),
    ("materials/pane.toml", b"texture = \"glass\""),
    (
        "textures/glass.png",
        include_bytes!("../../../test-files/textures/glass.png"),
    ),
    (
        "scripts/bell.luau",
        b"entity_type('bell', 'Rings') function tick(self) play_sound('button', self) end",
    ),
    (
        "sounds/button.wav",
        include_bytes!("../../../test-files/sounds/button.wav"),
    ),
    (
        "models/player.glb",
        include_bytes!("../../../test-files/models/player.glb"),
    ),
    (
        "models/player.hitboxes.toml",
        include_bytes!("../../../test-files/models/player.hitboxes.toml"),
    ),
    (
        "item-scripts/torch.luau",
        b"state('on', 0) function step(now) set('on', 1) end",
    ),
];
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
    let mut registry = modules::assemble(MODULES).unwrap();
    let (items, mistakes) = maps.item_scripts(registry.slot(), &[]);
    assert!(items.start("torch", 0, 0).is_some() && mistakes.is_empty());
    let (types, mistakes) = maps.entity_types(&mut registry);
    assert!(types.get("bell").is_some() && mistakes.is_empty());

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

#[test]
fn a_project_in_memory_plays_as_it_does_from_its_folder() {
    let from_memory = play(Embedded(FILES));
    for (name, _) in FILES {
        assert!(from_memory.contains_key(*name), "{name}");
    }
    let folder = std::env::temp_dir().join(format!("isotope-in-memory-{}", std::process::id()));
    for (name, bytes) in FILES {
        let file = folder.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, bytes).unwrap();
    }
    let from_folder = play(Folder::open(&folder).unwrap());
    std::fs::remove_dir_all(folder).unwrap();
    let names = |found: &BTreeMap<String, _>| found.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names(&from_memory), names(&from_folder));
    assert!(from_memory == from_folder, "the contents differ");
}
