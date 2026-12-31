// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the screen shows of the ammunition.

use game_client::scene::camera;
use game_client::views;
use glam::Vec3;
use isotope_game::{Options, start};
use modules::{Info, Module, RegisterError, Registry, assemble};
use platform_api::{Event, MouseButton, Platform, WindowOptions};
use platform_test::Scripted;
use render_api::{Frame, Image, Target};
use std::time::Duration;
use ui::{Rect, Ui};
use weapons::Gun;
use world::{EntityType, EntityTypes, ScreenPlace, ScreenText};

fn gun(magazine: u16, spare: u16, reloaded: Option<u32>) -> Gun {
    Gun {
        magazine,
        spare,
        ready: 0,
        reloaded,
        released: true,
    }
}

/// Draws an interface on white.
fn draw([width, height]: [u32; 2], scale: f32, content: impl FnOnce(&mut Ui, Rect)) -> Image {
    let mut renderer = (render_soft::BACKEND.create)(Target::Offscreen { width, height }).unwrap();
    let mut ui = Ui::new();
    let screen = ui.begin([width, height], scale);
    content(&mut ui, screen);
    let frame = Frame {
        camera: camera(Vec3::ZERO, 0.0, 0.0),
        area: None,
        clear: [1.0; 3],
        sky: None,
        fog: None,
        draws: &[],
        overlay: ui.finish(renderer.as_mut()).unwrap(),
    };
    renderer.render(&frame).unwrap();
    renderer.capture().unwrap()
}

/// Which pixels something was drawn on.
fn drawn(image: &Image) -> Vec<bool> {
    let pixels = image.rgba.as_chunks::<4>().0.iter();
    pixels.map(|pixel| pixel[..3] != [255; 3]).collect()
}

#[test]
fn it_is_at_the_bottom_right_and_no_text_covers_it() {
    let long = ScreenText::new("Many words that take as much room as a text may have\nand more");
    let texts = ScreenPlace::ALL.map(|place| (place, long.clone().unwrap()));
    for (size, scale) in [
        ([480, 270], 1.0),
        ([300, 900], 1.0),
        ([2400, 400], 1.0),
        ([1920, 1080], 1.5),
        ([200, 100], 1.0),
    ] {
        let mut taken = 0.0;
        let ammunition = draw(size, scale, |ui, screen| {
            taken = views::ammunition(ui, screen, &gun(1000, 9999, None));
        });
        let ammunition = drawn(&ammunition);
        let [width, height] = size.map(|n| n as usize);
        let places = (0..ammunition.len()).filter(|&i| ammunition[i]);
        let places: Vec<_> = places.map(|i| (i % width, i / width)).collect();
        assert!(!places.is_empty(), "{size:?}");
        let is_in_corner = |&(x, y): &(usize, usize)| {
            (width * 2 / 3..width - 1).contains(&x) && (height * 2 / 3..height - 1).contains(&y)
        };
        assert!(places.iter().all(is_in_corner), "{size:?}");

        let covered = |taken| {
            let texts = draw(size, scale, |ui, screen| {
                views::texts(ui, screen, &texts, &Default::default(), taken);
            });
            drawn(&texts).iter().zip(&ammunition).any(|(a, b)| *a && *b)
        };
        assert!(covered(0.0) && !covered(taken), "{size:?}");
    }
}

#[test]
fn it_is_darker_during_a_reload() {
    let brightest = |reloaded| {
        let image = draw([480, 270], 1.0, |ui, screen| {
            ui.fill(screen, [0, 0, 0, 255]);
            views::ammunition(ui, screen, &gun(0, 36, reloaded));
        });
        image.rgba.as_chunks::<4>().0.iter().map(|p| p[0]).max()
    };
    assert_eq!(brightest(None), Some(255));
    assert!((60..160).contains(&brightest(Some(90)).unwrap()));
}

/// Gives every player the weapon `gun`.
struct Armer;

impl Module for Armer {
    fn info(&self) -> Info {
        Info {
            name: "armer",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        let armer = EntityType::new("armer", "Gives players a weapon").logic(|world, _| {
            let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
            for player in players {
                if world.weapon(player).is_none() {
                    world.arm(player, Some("gun"))?;
                }
            }
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(armer)?)
    }
}

#[test]
fn the_game_shows_it_only_for_a_weapon_that_needs_it() {
    let parent = std::env::temp_dir().join(format!("isotope-ammunition-{}", std::process::id()));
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
    let map = "isotope-map 1\nspawn at 0 0 0\nentity armer\n\
               box min -9 -9 -1 max 9 9 0 texture a";
    std::fs::write(folder.join("maps/armed.map"), map).unwrap();

    // The magazine, and the pixels where the ammunition would be.
    let play = |weapon: &str, events: Vec<(u32, Event)>| {
        std::fs::write(folder.join("weapons/gun.toml"), weapon).unwrap();
        let platform = Scripted {
            frame_time: Duration::from_millis(16),
            frames: 60,
            events,
            scale: 1.0,
        };
        let modules: &[&dyn Module] = &[
            &render_soft::SoftModule,
            &platform,
            &net_memory::MemoryModule,
            &physics_classic::ClassicModule,
            &map_text::TextModule,
            &audio_silent::SilentModule,
            &Armer,
        ];
        let mut registry = assemble(modules).unwrap();
        let project = project::open(&folder, &modules::names(modules)).unwrap();
        let options = Options {
            maps: content::Maps {
                project: Some(project),
            },
            map: Some("maps/armed.map".into()),
            ..Options::default()
        };
        let mut client = start(&mut registry, options, |_| {}).unwrap();
        let platform: Box<dyn Platform> = registry.take().unwrap();
        let window = WindowOptions {
            title: String::new(),
            width: 480,
            height: 270,
            icon: None,
        };
        platform.run(window, &mut client).unwrap();
        assert_eq!(client.session().unwrap().weapon(), Some("gun"));
        let magazine = client.session().unwrap().gun().unwrap().gun.magazine;
        let image = client.capture().unwrap().unwrap();
        let rows = image.rgba.chunks(480 * 4).skip(220);
        let corner: Vec<u8> = rows.flat_map(|row| row[380 * 4..].to_vec()).collect();
        (magazine, corner)
    };
    let is_written = |corner: &[u8]| corner.as_chunks::<4>().0.contains(&[255; 4]);

    let pistol = "kind = \"bullets\"\nmodel = \"a\"\nmagazine = 1";
    let (magazine, full) = play(pistol, Vec::new());
    assert!(magazine == 1 && is_written(&full));
    // The first click only catches the pointer.
    let click = |frame: u32| {
        [(0, true), (2, false)].map(|(after, pressed)| {
            let button = MouseButton::Left;
            (frame + after, Event::MouseButton { button, pressed })
        })
    };
    let (magazine, empty) = play(pistol, [click(20), click(30)].concat());
    assert!(magazine == 0 && is_written(&empty) && empty != full);

    let (_, corner) = play("kind = \"melee\"\nmodel = \"a\"", Vec::new());
    assert!(!is_written(&corner));
    std::fs::remove_dir_all(parent).unwrap();
}
