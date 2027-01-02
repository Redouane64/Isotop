// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A program of its own: the real game, on another list of modules, so that it
//! needs no screen, no graphics card and no network.

use assets::{Assets, Embedded, Folder, Importer, Importers, Texture};
use audio_api::*;
use game_client::scene::{Scene, camera};
use game_client::view::View;
use isotope_game::{Options, start};
use map_api::{Entity, Format};
use modules::{Info, Module, RegisterError, Registry, assemble};
use platform_api::{Event, Key, Platform, WindowOptions};
use platform_test::Scripted;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use world::{EntityType, EntityTypes};

const MODULES: &[&dyn Module] = &[
    &render_soft::SoftModule,
    &Scripted {
        frame_time: Duration::from_millis(16),
        frames: 20,
        events: Vec::new(),
        scale: 1.0,
    },
    &net_memory::MemoryModule,
    &physics_classic::ClassicModule,
    &map_text::TextModule,
    &audio_silent::SilentModule,
];

fn window() -> WindowOptions {
    WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    }
}

#[test]
fn the_game_runs_on_other_modules() {
    let mut registry = assemble(MODULES).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    platform.run(window(), &mut client).unwrap();
    assert!(client.session().unwrap().player().is_some());
    let picture = client.capture().unwrap().unwrap();
    let colors: HashSet<_> = picture.rgba.as_chunks::<4>().0.iter().collect();
    assert!(
        colors.len() > 100,
        "the picture has {} colors",
        colors.len()
    );
}

#[test]
fn a_crosshair_shows_where_the_player_looks() {
    let mut registry = assemble(MODULES).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let size = WindowOptions {
        width: 480,
        height: 270,
        ..window()
    };
    platform.run(size, &mut client).unwrap();
    let picture = client.capture().unwrap().unwrap();
    let is_white = |x: usize, y: usize| picture.rgba[(y * 480 + x) * 4..][..3] == [255; 3];
    // The arms reach from 4 to 10 pixels away from the middle at (240, 135).
    for d in 4..10 {
        assert!(is_white(240 + d, 135) && is_white(239 - d, 135));
        assert!(is_white(240, 135 + d) && is_white(240, 134 - d));
    }
    assert!(!is_white(240, 135));
}

static STEPS: AtomicU32 = AtomicU32::new(0);

/// Adds an entity type, and a map format that puts one such entity in every map.
struct Counter;

impl Module for Counter {
    fn info(&self) -> Info {
        Info {
            name: "counter",
            version: "1.0.0",
            provides: &[],
            needs: &[],
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Format {
            name: "counted",
            parse: |bytes| {
                let mut map = map_text::parse(bytes)?;
                map.entities.push(Entity {
                    line: None,
                    type_name: "counter".into(),
                    properties: Vec::new(),
                });
                Ok(map)
            },
        })?;
        let counter = EntityType::new("counter", "Counts steps").logic(|_, _| {
            STEPS.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(counter)?)
    }
}

#[test]
fn entity_types_of_a_module_run_in_the_game() {
    let mut modules = MODULES.to_vec();
    modules[4] = &Counter;
    let mut registry = assemble(&modules).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    platform.run(window(), &mut client).unwrap();
    // The last of the 20 frames is at 304 ms, and the first step at 0.
    assert_eq!(STEPS.load(Ordering::Relaxed), 19);
}

static FELL: AtomicU32 = AtomicU32::new(0);

/// Lets every player fall, and counts for how many steps someone lies there.
struct Faller;

impl Module for Faller {
    fn info(&self) -> Info {
        Info {
            name: "faller",
            ..Counter.info()
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide(Format {
            name: "falling",
            parse: |bytes| {
                let mut map = map_text::parse(bytes)?;
                map.entities.push(Entity {
                    line: None,
                    type_name: "faller".into(),
                    properties: Vec::new(),
                });
                Ok(map)
            },
        })?;
        let faller = EntityType::new("faller", "Lets players fall").logic(|world, _| {
            let Some(id) = world.players().first().map(|player| player.id) else {
                return Ok(());
            };
            match world.fallen(id) {
                Some(_) => _ = FELL.fetch_add(1, Ordering::Relaxed),
                None => _ = world.fall(id, glam::Vec3::X, None),
            }
            Ok(())
        });
        Ok(registry.slot::<EntityTypes>().register(faller)?)
    }
}

#[test]
fn players_fall_only_in_programs_that_can_calculate_it() {
    let run = |modules: &[&dyn Module]| {
        let mut registry = assemble(modules).unwrap();
        let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
        let platform: Box<dyn Platform> = registry.take().unwrap();
        platform.run(window(), &mut client).unwrap();
        FELL.load(Ordering::Relaxed)
    };
    let mut modules = MODULES.to_vec();
    modules[4] = &Faller;
    assert_eq!(run(&modules), 0);
    modules.push(&rigid_small::SmallModule);
    assert!(run(&modules) > 5);
}

static PLAYED: AtomicU32 = AtomicU32::new(0);

/// Counts what is played.
struct Ears;

impl Module for Ears {
    fn info(&self) -> Info {
        Info {
            name: "ears",
            ..audio_silent::SilentModule.info()
        }
    }

    fn register(&self, registry: &mut Registry) -> Result<(), RegisterError> {
        registry.provide::<Box<dyn Audio>>(Box::new(Ears))
    }
}

impl Audio for Ears {
    fn create_sound(&mut self, data: &SoundData) -> Result<SoundId, AudioError> {
        data.validate()?;
        // A sound that the project has no file for.
        if data.samples == [0] {
            return Ok(SoundId(2));
        }
        // It must not click.
        assert_eq!((data.samples[0], data.samples.last()), (0, Some(&0)));
        assert!(data.samples.iter().any(|s| s.abs() > 3000));
        Ok(SoundId(1))
    }
    fn play(&mut self, _: &Play) -> Result<PlayingId, AudioError> {
        PLAYED.fetch_add(1, Ordering::Relaxed);
        Ok(PlayingId(1))
    }
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn move_to(&mut self, _: PlayingId, _: glam::Vec3) {}
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(0))
    }
    fn set_listener(&mut self, _: Listener) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[test]
fn the_use_key_is_heard_once_each_time_it_is_pressed() {
    let press = |key, pressed| Event::Key { key, pressed };
    let e = Key::Letter('E');
    let platform = Scripted {
        frame_time: Duration::from_millis(16),
        frames: 40,
        events: vec![
            // There is no map yet.
            (0, press(e, true)),
            (1, press(e, false)),
            (30, press(e, true)),
            (31, press(e, true)),
            (32, press(e, false)),
            (33, press(Key::Space, true)),
            (34, press(e, true)),
        ],
        scale: 1.0,
    };
    let mut modules = MODULES.to_vec();
    modules[1] = &platform;
    modules[5] = &Ears;
    let mut registry = assemble(&modules).unwrap();
    let mut client = start(&mut registry, Options::default(), |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    platform.run(window(), &mut client).unwrap();
    assert_eq!(PLAYED.load(Ordering::Relaxed), 2);
}

#[test]
fn a_module_that_is_left_out_is_named_at_startup() {
    let error = |modules: &[&dyn Module], options| {
        let mut registry = assemble(modules).unwrap();
        start(&mut registry, options, |_| {})
            .err()
            .unwrap()
            .to_string()
    };
    for (left_out, needed) in [
        (0, "render_api::Renderers"),
        (2, "net_api::LocalNetwork"),
        (3, "physics_api::Backend"),
        (4, "map_api::Format"),
        (5, "alloc::boxed::Box<dyn audio_api::Audio>"),
    ] {
        let mut modules = MODULES.to_vec();
        modules.remove(left_out);
        assert_eq!(
            error(&modules, Options::default()),
            format!("no module in the list registered a `{needed}`")
        );
    }
    let online = Options {
        connect: Some("127.0.0.1".into()),
        ..Options::default()
    };
    assert_eq!(
        error(MODULES, online),
        "no module in the list registered a `net_api::OnlineNetwork`"
    );
}

#[test]
fn the_modules_of_the_real_game_fit_together() {
    let mut registry = assemble(isotope_game::MODULES).unwrap();
    assert!(registry.take::<Box<dyn Platform>>().is_ok());
    start(&mut registry, Options::default(), |_| {}).unwrap();
}

/// The game in a project that was just created, and with its map changed.
#[test]
fn a_new_project_can_be_played() {
    let parent = std::env::temp_dir().join(format!("isotope-game-{}", std::process::id()));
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
    let play = |map: Option<&str>| {
        let mut registry = assemble(MODULES).unwrap();
        let project = project::open(&folder, &modules::names(MODULES)).unwrap();
        let options = Options {
            maps: content::Maps {
                project: Some(project),
            },
            map: map.map(String::from),
            ..Options::default()
        };
        let mut client = start(&mut registry, options, |_| {}).map_err(|e| e.to_string())?;
        let platform: Box<dyn Platform> = registry.take().unwrap();
        platform.run(window(), &mut client).unwrap();
        Ok::<_, String>(client.session().unwrap().player().unwrap().position)
    };
    assert_eq!(play(None).unwrap().x, -3.5);
    let map = "isotope-map 1\nspawn at 7 0 0\nbox min 0 -5 -1 max 9 5 0 texture tiles";
    std::fs::write(folder.join("maps/other.map"), map).unwrap();
    assert_eq!(play(Some("maps/other.map")).unwrap().x, 7.0);
    // The engine's own maps are not part of a project.
    assert!(play(Some("room")).unwrap_err().contains("is not a map"));
    std::fs::write(folder.join("maps/other.map"), format!("{map}\nbax")).unwrap();
    assert_eq!(
        play(Some("maps/other.map")).unwrap_err(),
        "maps/other.map, line 4: unknown statement \"bax\""
    );
    let hole = map.replace("spawn at 7", "spawn at 17");
    std::fs::write(folder.join("maps/other.map"), hole).unwrap();
    assert_eq!(
        play(Some("maps/other.map")).unwrap_err(),
        "maps/other.map, line 2: there is no floor below this spawn"
    );
    remove(&parent);
}

/// On Windows, a folder can't be removed while something looks into it, and the thread that
/// follows changed files still does for a moment.
fn remove(folder: &std::path::Path) {
    let start = Instant::now();
    while let Err(error) = std::fs::remove_dir_all(folder) {
        assert!(start.elapsed() < Duration::from_secs(20), "{error}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The last picture of a new game with this view script.
fn picture_with(name: &str, script: &str, [width, height]: [u32; 2]) -> render_api::Image {
    let parent = std::env::temp_dir().join(format!("isotope-{name}-{}", std::process::id()));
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
    std::fs::write(folder.join("view-scripts/box.luau"), script).unwrap();
    let mut modules = MODULES.to_vec();
    modules.push(&script_luau::LuauModule);
    let mut registry = assemble(&modules).unwrap();
    let project = project::open(&folder, &modules::names(&modules)).unwrap();
    let options = Options {
        maps: content::Maps {
            project: Some(project),
        },
        ..Options::default()
    };
    let mut client = start(&mut registry, options, |_| {}).unwrap();
    let platform: Box<dyn Platform> = registry.take().unwrap();
    let window = WindowOptions {
        title: String::new(),
        width,
        height,
        icon: None,
    };
    platform.run(window, &mut client).unwrap();
    let picture = client.capture().unwrap().unwrap();
    remove(&parent);
    picture
}

/// Lets the game call the scripts, and look at what they show.
#[test]
fn view_scripts_of_a_project_draw_on_the_picture() {
    // Red only if the client knows that the player stands at the spawn.
    let script = "function draw()
        if own_place().x == -3.5 then
            draw_box('bottom right', 60, 40, 10, -30, vector.create(255, 0, 0))
        end
    end";
    for size in [[960, 540], [1280, 600]] {
        let picture = picture_with("view", script, size);
        let [width, height] = size;
        let red = |right: u32, up: u32| {
            let at = ((height - up) * width + width - right) as usize * 4;
            picture.rgba[at..at + 3] == [255, 0, 0]
        };
        // 20 units from the edges, and then moved.
        assert!(red(11, 51) && red(70, 90), "{size:?}");
        assert!(!red(9, 51) && !red(72, 90) && !red(70, 92) && !red(11, 49));
    }
}

/// Without this limit, 256 boxes take some seconds to draw without a graphics card.
#[test]
fn boxes_of_view_scripts_fill_the_screen_twice_at_most() {
    let script = "function draw()
        for red = 100, 250, 50 do
            draw_box('middle', 10000, 10000, 0, 0, vector.create(red, 0, 0))
        end
    end";
    let picture = picture_with("boxes", script, [480, 270]);
    assert_eq!(picture.rgba[..4], [150, 0, 0, 255]);
}

/// A project from before there were other cameras stays as it was.
#[test]
fn a_project_chooses_its_cameras() {
    let parent = std::env::temp_dir().join(format!("isotope-cameras-{}", std::process::id()));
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
    let file = folder.join("isotope.toml");
    let settings = std::fs::read_to_string(&file).unwrap();
    let press_v = |frame| {
        let key = Key::Letter('V');
        [true, false].map(|pressed| (frame, Event::Key { key, pressed }))
    };
    // The camera after this many presses of the key.
    let play = |setting: &str, presses: u32| {
        let text = settings.replace("modules = []", &format!("modules = []\n{setting}"));
        std::fs::write(&file, text).unwrap();
        let platform = Scripted {
            frame_time: Duration::from_millis(16),
            frames: 40,
            events: (0..presses).flat_map(|i| press_v(30 + i)).collect(),
            scale: 1.0,
        };
        let mut modules = MODULES.to_vec();
        modules[1] = &platform;
        modules.push(&cameras::CamerasModule);
        let mut registry = assemble(&modules).unwrap();
        let project = project::open(&folder, &modules::names(&modules)).unwrap();
        let options = Options {
            maps: content::Maps {
                project: Some(project),
            },
            ..Options::default()
        };
        let mut client = start(&mut registry, options, |_| {}).map_err(|e| e.to_string())?;
        let platform: Box<dyn Platform> = registry.take().unwrap();
        platform.run(window(), &mut client).unwrap();
        Ok::<_, String>(client.camera())
    };
    for (setting, seen) in [
        ("", ["first_person"; 3]),
        ("cameras = [\"first_person\"]", ["first_person"; 3]),
        (
            "cameras = [\"follow\", \"shoulder\"]",
            ["follow", "shoulder", "follow"],
        ),
        (
            "cameras = [\"first_person\", \"follow\", \"shoulder\"]",
            ["first_person", "follow", "shoulder"],
        ),
    ] {
        for (presses, camera) in seen.into_iter().enumerate() {
            assert_eq!(play(setting, presses as u32), Ok(camera), "{setting}");
        }
    }
    let error = play("cameras = [\"from_above\"]", 0).unwrap_err();
    assert!(error.contains("no camera \"from_above\""), "{error}");
    remove(&parent);
}

#[test]
fn a_changed_texture_appears_while_the_map_is_open() {
    let folder = std::env::temp_dir().join(format!("isotope-reload-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("textures")).unwrap();
    // The importer makes one pixel of the first byte.
    let mut importers = Importers::default();
    let import = |file: &[u8]| {
        let gray = *file.first().ok_or("is empty")?;
        Texture::new(1, 1, vec![gray, gray, gray, 255])
    };
    importers
        .add(Importer::new("one", 1, &["png"], import))
        .unwrap();
    let file = folder.join("textures/wall.png");
    std::fs::write(&file, [100]).unwrap();
    let own = folder.join("textures/bricks.png");
    let source = Folder::open(&folder).unwrap();
    let mut assets = Assets::new(vec![Box::new(source)], importers, None);
    assets.watch().unwrap();

    let map = "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min 2 -50 -50 max 3 50 50 texture wall
        box min -3 -50 -50 max -2 50 50 texture bricks";
    let map = map_text::parse(map.as_bytes()).unwrap();
    let target = render_api::Target::Offscreen {
        width: 8,
        height: 8,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let mut scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let mut look = |yaw: f32| {
        scene.refresh(renderer.as_mut(), &assets).unwrap();
        let frame = render_api::Frame {
            camera: camera(glam::Vec3::ZERO, yaw, 0.0),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &scene.draws(None, &[], &[], Duration::ZERO),
            sprites: &[],
            overlay: &render_api::Overlay::default(),
            lights: &[],
        };
        renderer.render(&frame).unwrap();
        renderer.capture().unwrap().rgba
    };

    // A new file takes the place of the engine's own texture until it is deleted.
    let mut wait_for = |is_expected: &dyn Fn(&[u8]) -> bool| {
        let start = Instant::now();
        while !is_expected(&look(std::f32::consts::PI)) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let is_new = |picture: &[u8]| picture[..3] == [50; 3];
    wait_for(&|picture| !is_new(picture));
    std::fs::write(&own, [50]).unwrap();
    wait_for(&is_new);
    std::fs::remove_file(&own).unwrap();
    wait_for(&|picture| !is_new(picture));

    let mut frame = || look(0.0)[0];
    assert_eq!(frame(), 100);
    // It should take less than a second. A busy computer can be late, but not each time.
    let mut change = |gray: u8, size: usize| {
        std::fs::write(&file, vec![gray; size]).unwrap();
        let start = Instant::now();
        while frame() != gray {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
        start.elapsed()
    };
    let fastest = (2..7).map(|size| change(100 + size as u8, size)).min();
    assert!(fastest < Some(Duration::from_secs(1)), "{fastest:?}");
    remove(&folder);
}

#[test]
fn a_changed_material_appears_while_the_map_is_open() {
    let folder = std::env::temp_dir().join(format!("isotope-material-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("materials")).unwrap();
    let mut registry = modules::assemble(&[&material_toml::MaterialModule]).unwrap();
    let mut importers = registry.take::<Importers>().unwrap();
    // The importer makes one pixel of the color and the alpha in the file.
    let import = |file: &[u8]| Texture::new(1, 1, vec![file[0], file[0], file[0], file[1]]);
    importers
        .add(Importer::new("one", 1, &["png"], import))
        .unwrap();
    let pictures = Embedded(&[
        ("textures/light.png", &[200, 128]),
        ("textures/dark.png", &[100, 0]),
    ]);
    let file = folder.join("materials/wall.toml");
    std::fs::write(&file, "texture = 'light'\nsurface = 'metal'").unwrap();
    let source = Folder::open(&folder).unwrap();
    let mut assets = Assets::new(vec![Box::new(source), Box::new(pictures)], importers, None);
    assets.watch().unwrap();

    let map = "isotope-map 1\nambient 128 128 128\nspawn at 0 0 0\n\
        box min 2 -50 -50 max 3 50 50 texture wall";
    let map = map_text::parse(map.as_bytes()).unwrap();
    let target = render_api::Target::Offscreen {
        width: 8,
        height: 8,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let mut scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let mut frame = || {
        scene.refresh(renderer.as_mut(), &assets).unwrap();
        let frame = render_api::Frame {
            camera: camera(glam::Vec3::ZERO, 0.0, 0.0),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &scene.draws(None, &[], &[], Duration::ZERO),
            sprites: &[],
            overlay: &render_api::Overlay::default(),
            lights: &[],
        };
        renderer.render(&frame).unwrap();
        let color = renderer.capture().unwrap().rgba[..3].try_into().unwrap();
        (color, scene.made_of(0).map(String::from))
    };
    let of = |gray, surface: Option<&str>| ([gray; 3], surface.map(String::from));
    assert_eq!(frame(), of(100, Some("metal")));
    for (text, expected) in [
        ("texture = 'light'\nglow = 0.5\nlight = 0", of(200, None)),
        (
            "texture = 'light'\nglow = 0.5\nlight = 0\ntransparency = 'blended'",
            of(100, None),
        ),
        ("texture = 'dark'\nsurface = 'wood'", of(50, Some("wood"))),
        ("texture = 'dark'\ntransparency = 'cut-out'", of(0, None)),
    ] {
        std::fs::write(&file, text).unwrap();
        let start = Instant::now();
        while frame() != expected {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{text}: {:?}",
                frame()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // A mistake or a missing file shows magenta and black squares.
    let mut wait_for = |is_expected: fn([u8; 3]) -> bool| {
        let start = Instant::now();
        while !is_expected(frame().0) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let is_placeholder = |color: [u8; 3]| matches!(color, [50..=255, 0, 50..=255]);
    std::fs::write(&file, "texture = 'dark'\nglow = 'no'").unwrap();
    wait_for(is_placeholder);
    // Seen through completely, it shows the background.
    std::fs::write(&file, "texture = 'dark'\ntransparency = 'blended'").unwrap();
    wait_for(|color| color == [0; 3]);
    std::fs::remove_file(&file).unwrap();
    wait_for(is_placeholder);
    remove(&folder);
}

/// What a wall hides is only left out for as long as the wall hides it.
#[test]
fn a_wall_that_turns_to_glass_shows_the_room_behind_it() {
    let folder = std::env::temp_dir().join(format!("isotope-glass-{}", std::process::id()));
    std::fs::create_dir_all(folder.join("materials")).unwrap();
    let mut registry = modules::assemble(&[&material_toml::MaterialModule]).unwrap();
    let file = folder.join("materials/wall.toml");
    std::fs::write(&file, "texture = 'bricks'").unwrap();
    let source = Folder::open(&folder).unwrap();
    let mut assets = Assets::new(vec![Box::new(source)], registry.take().unwrap(), None);
    assets.watch().unwrap();

    let map = "isotope-map 1\nspawn at 2 2 0\nspawn at 7 2 0
        box min -0.5 -0.5 -0.5 max 9 4.5 0 texture tiles
        box min -0.5 -0.5 3 max 9 4.5 3.5 texture tiles
        box min -0.5 -0.5 0 max 0 4.5 3 texture tiles
        box min 8.5 -0.5 0 max 9 4.5 3 texture tiles
        box min 0 -0.5 0 max 8.5 0 3 texture tiles
        box min 0 4 0 max 8.5 4.5 3 texture tiles
        box min 4 0 0 max 4.5 4 3 texture wall
        box min 6 1 0 max 7 3 1 texture crate";
    let map = map_text::parse(map.as_bytes()).unwrap();
    let target = render_api::Target::Offscreen {
        width: 8,
        height: 8,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let mut scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let view = View::new(&camera(glam::Vec3::new(1.0, 2.0, 1.6), 0.0, 0.0), 1.0);
    let visible = |scene: &Scene| scene.statistics(&view, &[]).visible_areas;
    assert_eq!(
        (visible(&scene), scene.statistics(&view, &[]).areas),
        (1, 2)
    );
    let hidden = scene.draws(Some(&view), &[], &[], Duration::ZERO).len();
    std::fs::write(&file, "texture = 'bricks'\ntransparency = 'blended'").unwrap();
    let start = Instant::now();
    while scene.draws(Some(&view), &[], &[], Duration::ZERO).len() <= hidden {
        assert!(start.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(5));
        scene.refresh(renderer.as_mut(), &assets).unwrap();
    }
    remove(&folder);
}

/// Otherwise a project could open but not be played.
#[test]
fn the_name_of_every_map_fits_in_a_packet() {
    const { assert!(project::MAX_MAP_PATH <= game_shared::protocol::MAX_NAME) }
}

#[cfg(target_os = "linux")]
#[test]
fn a_computer_without_a_screen_gets_a_sentence() {
    let folder = std::env::temp_dir().join(format!("isotope-no-screen-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_isotope-game"))
        .current_dir(&folder)
        .env("HOME", &folder)
        .env("ISOTOPE_LOG_FOLDER", "logs")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("WAYLAND_SOCKET")
        .output()
        .unwrap();
    let logs = std::fs::read_dir(folder.join("logs")).unwrap();
    let log: String = logs
        .map(|file| std::fs::read_to_string(file.unwrap().path()).unwrap())
        .collect();
    std::fs::remove_dir_all(folder).unwrap();
    assert!(!output.status.success());
    let errors = String::from_utf8(output.stderr).unwrap();
    let said = "cannot open a window: there is no screen, because neither WAYLAND_DISPLAY nor \
                DISPLAY is set. Start the program on a desktop";
    assert_eq!(errors.lines().last(), Some(said));
    assert!(log.contains(said), "{log}");
}

#[test]
fn the_licenses_of_what_the_program_contains_are_shown() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_isotope-game"))
        .arg("--licenses")
        .output()
        .unwrap();
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    for part in [
        "SIL OPEN FONT LICENSE",
        "curve25519-dalek",
        "Lua.org, PUC-Rio",
    ] {
        assert!(text.contains(part), "{part}");
    }
}

#[test]
fn the_log_is_not_where_the_program_was_started() {
    let folder = std::env::temp_dir().join(format!("isotope-game-log-{}", std::process::id()));
    std::fs::create_dir(&folder).unwrap();
    let user = folder.join("settings");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_isotope-game"))
        .args(["--project", "missing"])
        .current_dir(&folder)
        .envs(["XDG_CONFIG_HOME", "HOME", "APPDATA"].map(|name| (name, &user)))
        .env_remove("ISOTOPE_LOG_FOLDER")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let made = std::fs::read_dir(&folder).unwrap();
    let made: Vec<_> = made.map(|entry| entry.unwrap().file_name()).collect();
    std::fs::remove_dir_all(folder).unwrap();
    assert_eq!(made, ["settings"]);
}
