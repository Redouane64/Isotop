// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Switches debugging views on in a running game with a server of its own, and looks at the
//! picture.

use debug_shapes::{Shape, View, Views};
use game_client::Client;
use glam::{Vec3, vec3};
use isotope_game::{Options, prepare};
use modules::{Info, Module, RegisterError, Registry};
use platform_api::{App, Window};
use render_api::{Image, Target};
use std::time::Duration;
use world::{EntityType, EntityTypes};

/// Draws from the server, without knowing anything of clients.
struct Marker;

impl Module for Marker {
    fn info(&self) -> Info {
        Info {
            name: "marker",
            version: "1",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.slot::<Views>().0.push(View {
            name: "marks",
            description: "A red box for each marker",
        });
        let marker = EntityType::new("marker", "").logic(|_, _| {
            let corner = vec3(3.0, 0.0, 1.0);
            let shape = Shape::cuboid(corner - Vec3::splat(0.5), corner + Vec3::splat(0.5));
            debug_shapes::draw("marks", shape.color([255, 0, 0]));
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(marker)?)
    }
}

const MODULES: &[&dyn Module] = &[
    &audio_silent::SilentModule,
    &render_soft::SoftModule,
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &Marker,
];
const MAP: &str = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
    box min -9 -9 -1 max 9 9 0 texture tiles\nentity marker name it";

struct Screen;

impl Window for Screen {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 320,
            height: 180,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

struct Person {
    client: Client,
    games: game_start::Games,
    now: Duration,
}

impl Person {
    fn new(folder: &std::path::Path, is_exported: bool) -> Self {
        let options = Options {
            maps: content::Maps {
                project: Some(project::open(folder, &["net_memory"]).unwrap()),
            },
            is_exported,
            ..Default::default()
        };
        let mut registry = modules::assemble(MODULES).unwrap();
        let (mut client, games) = prepare(&mut registry, options, |_| {}).unwrap();
        client.start(&mut Screen).unwrap();
        let now = Duration::ZERO;
        let mut person = Self { client, games, now };
        person.play();
        person
    }

    fn play(&mut self) {
        self.games.play(&mut self.client, None, None).unwrap();
        self.frames(2);
        while self.client.placement().is_none() {
            std::thread::sleep(Duration::from_millis(1));
            self.frames(1);
        }
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.now += Duration::from_millis(16);
            self.client.frame(&mut Screen, self.now).unwrap();
        }
    }

    fn picture(&mut self) -> Image {
        self.frames(20);
        self.client.capture().unwrap().unwrap()
    }

    /// Red pixels, which nothing in the map has.
    fn red(&mut self) -> usize {
        let picture = self.picture();
        let pixels = picture.rgba.as_chunks::<4>().0.iter();
        pixels
            .filter(|p| p[0] > 200 && p[1] < 60 && p[2] < 60)
            .count()
    }
}

#[test]
fn shapes_of_the_client_and_the_server_are_in_the_picture() {
    let parent = std::env::temp_dir().join(format!("isotope-shapes-{}", std::process::id()));
    std::fs::create_dir(&parent).unwrap();
    let line = |text| project::Line::new(text).unwrap();
    let new = project::NewProject {
        folder: project::FolderName::new("game").unwrap(),
        name: line("Game"),
        author: line("Ada"),
        license: line("MIT"),
    };
    project::create(&parent, &new).unwrap();
    let folder = parent.join("game");
    std::fs::write(folder.join("maps/start.map"), MAP).unwrap();

    let mut person = Person::new(&folder, false);
    let without = person.picture();
    assert_eq!(person.client.show_shapes("marks"), Ok(true));
    assert!(person.red() > 50);
    // It stays on in the next game.
    person.play();
    assert!(person.red() > 50);
    assert_eq!(person.client.show_shapes("marks"), Ok(false));
    assert_eq!(person.red(), 0);
    assert!(person.client.show_shapes("nothing").is_err());

    // The client knows this by itself.
    assert!(person.picture().rgba == without.rgba);
    assert_eq!(person.client.show_shapes("collision"), Ok(true));
    assert!(person.picture().rgba != without.rgba);
    person.client.show_shapes("collision").unwrap();
    assert!(person.picture().rgba == without.rgba);

    // An exported game allows no cheats unless it says so.
    let mut person = Person::new(&folder, true);
    assert!(person.client.show_shapes("marks").is_err());
    assert_eq!(person.red(), 0);
    std::fs::remove_dir_all(&parent).unwrap();
}
