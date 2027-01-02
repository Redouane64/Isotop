// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use crate::map;
use animations::{Adjustments, Ground};
use assets::{
    Assets, Bone, Embedded, Importer, Importers, Mesh, Mistake, Model, Point, Skeleton, Skin,
    Texture, Transform,
};
use audio_api::{Audio, Group, Listener, Place, Play, SoundData};
use audio_mixer::{MAX_VOICES, Mixer};
use game_client::loading::Contents;
use game_client::pieces::{MAX_PIECES, Pieces};
use game_client::scene::{Figure, Scene, camera};
use game_client::session::Session;
use game_client::view::View;
use game_server::{Config, Server};
use game_shared::gait::{IDLE, Stride};
use game_shared::protocol::{
    Angle, Change, Doing, Given, MAX_PLAYERS, Moment, Other, Snapshot, ToClient, ToServer,
};
use game_shared::{MapGround, TICK_SECONDS, TICKS_PER_SECOND, tick_time};
use glam::{Mat4, Vec3};
use map_api::{Map, Spawn};
use map_build::{Quality, Settings};
use net_api::{MAX_PACKET, Transport};
use net_memory::Network;
use net_noise::{Guest, Host, ServerKey};
use physics_api::{Bounds, Command, PlayerState};
use render_api::{Frame, Material, Overlay, Renderer, Target};
use std::cell::Cell;
use std::fmt::Write;
use std::hint::black_box;
use std::rc::Rc;
use std::time::Duration;
use world::{EntityType, EntityTypes, World};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

fn load_map() -> Map {
    map_text::parse(map::text().as_bytes()).unwrap()
}

/// Runs forward, turns, and jumps now and then, each player differently.
fn command(player: usize, tick: u32) -> Command {
    Command {
        forward: 127,
        side: if (tick / 40).is_multiple_of(2) {
            60
        } else {
            -60
        },
        yaw: player as f32 + tick as f32 * 0.02,
        pitch: 0.1,
        jump: tick.is_multiple_of(50),
        duck: tick / 100 % 3 == 2,
        ..Default::default()
    }
}

/// Reads the text of a map and prepares it for collisions, as a server does.
pub fn map_read() -> Box<dyn FnMut()> {
    let text = map::text();
    Box::new(move || {
        for _ in 0..20 {
            let map = map_text::parse(black_box(text.as_bytes())).unwrap();
            black_box((physics_classic::BACKEND.create)(&map));
        }
    })
}

/// Turns a small map into triangles and light, as a client does.
pub fn map_light() -> Box<dyn FnMut()> {
    let map = map_text::parse(map::small().as_bytes()).unwrap();
    Box::new(move || {
        // Only the work of this thread is counted.
        let settings = Settings {
            quality: Quality::Full,
            threads: 1,
        };
        let level = map_build::build(black_box(&map), &[], settings).unwrap();
        assert!(!black_box(level).parts.is_empty());
    })
}

/// Finds what is visible from where in a map of fifty rooms.
pub fn map_visibility() -> Box<dyn FnMut()> {
    let map = map_text::parse(map::rooms().as_bytes()).unwrap();
    Box::new(move || {
        let visibility = map_visibility::Visibility::new(black_box(&map), &[]);
        assert!(black_box(visibility).areas() >= 50);
    })
}

/// Sixteen players run around for ten seconds and bump into each other.
pub fn movement() -> Box<dyn FnMut()> {
    let map = load_map();
    let physics = (physics_classic::BACKEND.create)(&map);
    let spawns = map.spawns.iter().take(16);
    let mut players: Vec<_> = spawns.map(|s| PlayerState::at(s.position)).collect();
    Box::new(move || {
        let start = players[0].position;
        for tick in 0..10 * TICKS_PER_SECOND {
            for i in 0..players.len() {
                let others: Vec<Bounds> = (0..players.len())
                    .filter(|other| *other != i)
                    .map(|other| players[other].bounds())
                    .collect();
                physics.move_player(&mut players[i], &command(i, tick), &others, TICK_SECONDS);
            }
        }
        assert_ne!(players[0].position, start);
    })
}

/// A full server on a map with thousands of shapes, for ten seconds. Players
/// start far apart, so nearly all the work is about the map.
pub fn movement_field() -> Box<dyn FnMut()> {
    let map = map_text::parse(map::field(80).as_bytes()).unwrap();
    let physics = (physics_classic::BACKEND.create)(&map);
    let spawns = map.spawns.iter().take(MAX_PLAYERS);
    let mut players: Vec<_> = spawns.map(|s| PlayerState::at(s.position)).collect();
    assert_eq!(players.len(), MAX_PLAYERS);
    Box::new(move || {
        let start = players[0].position;
        for tick in 0..10 * TICKS_PER_SECOND {
            for (i, player) in players.iter_mut().enumerate() {
                physics.move_player(player, &command(i, tick), &[], TICK_SECONDS);
            }
        }
        assert_ne!(players[0].position, start);
    })
}

/// Two thousand entities that move between two walls.
pub fn entities() -> Box<dyn FnMut()> {
    let mut types = EntityTypes::default();
    types
        .register(
            EntityType::new("ball", "Bounces between two walls")
                .property("origin", Vec3::ZERO, "Position in metres")
                .property("velocity", Vec3::X, "Metres per second")
                .logic(|world, id| {
                    let origin: Vec3 = world.get(id, "origin")?;
                    let velocity: Vec3 = world.get(id, "velocity")?;
                    let next = origin + velocity * world.step_length().as_secs_f32();
                    if next.x.abs() > 1.0 {
                        world.set(id, "velocity", -velocity)
                    } else {
                        world.set(id, "origin", next)
                    }
                }),
        )
        .unwrap();
    let mut world = World::new(types, TICK);
    let mut first = None;
    for i in 0..2_000 {
        let id = world.create("ball").unwrap();
        world
            .set(id, "velocity", Vec3::X * (1.0 + i as f32 / 200.0))
            .unwrap();
        first.get_or_insert(id);
    }
    Box::new(move || {
        for _ in 0..100 {
            world.step();
        }
        let origin: Vec3 = world.get(first.unwrap(), "origin").unwrap();
        assert_ne!(origin, Vec3::ZERO);
    })
}

/// Writes and reads what a full server and its players send each other.
pub fn messages() -> Box<dyn FnMut()> {
    let input = ToServer::Input {
        session: 7,
        seen: 0,
        last: 100,
        commands: (0..8)
            .map(|tick| Given {
                command: command(1, tick),
                view: Moment::new(tick_time(tick)),
                actions: 0,
            })
            .collect(),
    };
    let snapshot = ToClient::Snapshot {
        session: 7,
        snapshot: Snapshot {
            usable: None,
            carried: Vec::new(),
            doing: None,
            shared: Vec::new(),
            base: None,
            jumps: 0,
            turned: 0.0,
            fallen: false,
            is_alone: false,
            item: None,
            control: None,
            tilt: None,
            tick: 1000,
            command: 100,
            you: PlayerState::at(Vec3::ONE),
            others: (1..MAX_PLAYERS as u8)
                .map(|id| Other {
                    id,
                    position: Vec3::splat(f32::from(id)),
                    yaw: Angle::new(1.0),
                    pitch: Angle::new(0.5),
                    ducked: id % 2 == 0,
                    jumps: 0,
                    riding: None,
                    stride: Stride::default(),
                    doing: Doing::default(),
                })
                .map(|other| Change::new(None, &other))
                .collect(),
            motions: Vec::new(),
            presses: Vec::new(),
        },
    };
    Box::new(move || {
        for _ in 0..5_000 {
            let read = ToServer::decode(&black_box(&input).encode()).unwrap();
            assert!(read == input);
            let read = ToClient::decode(&black_box(&snapshot).encode()).unwrap();
            assert!(read == snapshot);
        }
    })
}

/// Encrypts and decrypts, on both sides, what a full server and its players
/// send each other in one second.
pub fn encryption() -> Box<dyn FnMut()> {
    const INPUT: [u8; 288] = [1; 288];
    const SNAPSHOT: [u8; MAX_PACKET] = [2; MAX_PACKET];
    fn arrived(transport: &mut dyn Transport) -> usize {
        let mut buffer = [0; MAX_PACKET];
        let packets = std::iter::from_fn(|| transport.receive(&mut buffer).unwrap());
        packets.filter(|(size, _)| *size > 0).count()
    }
    let network = Network::default();
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let now = Rc::new(Cell::new(Duration::ZERO));
    let clock = now.clone();
    let clock = Box::new(move || clock.get());
    let mut host = Host::new(Box::new(endpoint), ServerKey::random().unwrap(), clock).unwrap();
    let players = (0..MAX_PLAYERS).map(|_| {
        // Faster would go over the limit, and slower lose the first ones.
        now.set(now.get() + Duration::from_millis(600));
        let endpoint = network.endpoint();
        let own = endpoint.address();
        let server = net_api::Server {
            address,
            name: "",
            fingerprint: None,
            folder: None,
            must_be_known: false,
        };
        let mut guest = Guest::new(Box::new(endpoint), server).unwrap();
        guest.send(address, &INPUT).unwrap();
        while arrived(&mut host) == 0 {
            arrived(&mut guest);
        }
        (guest, own)
    });
    let mut players: Vec<_> = players.collect();
    Box::new(move || {
        for tick in 0..TICKS_PER_SECOND {
            for (guest, _) in &mut players {
                guest.send(address, &INPUT).unwrap();
            }
            assert_eq!(arrived(&mut host), players.len());
            if tick.is_multiple_of(2) {
                for (guest, own) in &mut players {
                    host.send(*own, &SNAPSHOT).unwrap();
                    assert_eq!(arrived(guest), 1);
                }
            }
        }
    })
}

/// A server and eight clients that play for five seconds, all in one.
pub fn multiplayer() -> Box<dyn FnMut()> {
    const PLAYERS: usize = 8;
    let network = Network::with_faults(TICK * 3, 5);
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let config = Config {
        map: &load_map(),
        map_name: "hall".into(),
        map_checksum: 1,
        max_players: PLAYERS,
        entity_types: EntityTypes::default(),
    };
    let physics = physics_classic::BACKEND;
    let mut server = Server::new(Box::new(endpoint), physics, config).unwrap();
    let mut clients: Vec<Session> = (0..PLAYERS)
        .map(|_| {
            let load_map = Box::new(|_: &str| Ok((load_map(), 1)));
            Session::new(Box::new(network.endpoint()), address, physics, load_map).unwrap()
        })
        .collect();
    let mut tick = 0;
    let mut play = move |ticks| {
        for _ in 0..ticks {
            tick += 1;
            network.advance(TICK);
            server.update(TICK * tick);
            for (i, client) in clients.iter_mut().enumerate() {
                client.update(TICK * tick, command(i, tick)).unwrap();
            }
        }
        let now = TICK * tick;
        assert!(clients.iter().all(|c| c.figures(now).len() == PLAYERS - 1));
    };
    // Joining loads the map, which is measured elsewhere.
    play(2 * TICKS_PER_SECOND);
    Box::new(move || play(5 * TICKS_PER_SECOND))
}

/// A server with 600 crates in stacks that nobody touches, and four trains that each
/// carry one more and push another along, for five seconds.
pub fn resting() -> Box<dyn FnMut()> {
    let map = map_text::parse(map::crates().as_bytes()).unwrap();
    let modules: [&dyn modules::Module; 2] =
        [&mechanisms::MechanismsModule, &pushables::PushablesModule];
    let config = Config {
        map: &map,
        map_name: "crates".into(),
        map_checksum: 1,
        max_players: 1,
        entity_types: modules::assemble(&modules).unwrap().take().unwrap(),
    };
    let endpoint = Box::new(Network::default().endpoint());
    let mut server = Server::new(endpoint, physics_classic::BACKEND, config).unwrap();
    let mut tick = 0;
    let mut run = move |seconds: u32| {
        for _ in 0..seconds * TICKS_PER_SECOND {
            tick += 1;
            server.update(TICK * tick);
        }
        let world = server.world();
        let place = |name: &str| {
            let id = world.find(name).next().unwrap();
            world.pose(id).unwrap().place()
        };
        (place("still"), place("rider"), place("pushed"))
    };
    let before = run(1);
    Box::new(move || {
        let after = run(5);
        assert_eq!(before.0, after.0);
        assert!(after.1.x > before.1.x + 5.0, "{after:?}");
        assert!(after.2.x > before.2.x + 5.0, "{after:?}");
    })
}

/// A server with four trains of ten wagons, and 16 players who walk up and down in them on
/// a bad connection, for five seconds.
pub fn trains() -> Box<dyn FnMut()> {
    const PLAYERS: usize = 16;
    let load_map = || map_text::parse(map::trains().as_bytes()).unwrap();
    let modules: [&dyn modules::Module; 1] = [&mechanisms::MechanismsModule];
    let network = Network::with_faults(TICK * 3, 5);
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let config = Config {
        map: &load_map(),
        map_name: "trains".into(),
        map_checksum: 1,
        max_players: PLAYERS,
        entity_types: modules::assemble(&modules).unwrap().take().unwrap(),
    };
    let physics = physics_classic::BACKEND;
    let mut server = Server::new(Box::new(endpoint), physics, config).unwrap();
    let mut clients: Vec<Session> = (0..PLAYERS)
        .map(|_| {
            let load_map = Box::new(move |_: &str| Ok((load_map(), 1)));
            Session::new(Box::new(network.endpoint()), address, physics, load_map).unwrap()
        })
        .collect();
    let mut tick = 0;
    let mut play = move |ticks| {
        let walk = |turn: f32| Command {
            forward: 60,
            yaw: turn,
            ..Command::default()
        };
        for _ in 0..ticks {
            tick += 1;
            network.advance(TICK);
            server.update(TICK * tick);
            for (i, client) in clients.iter_mut().enumerate() {
                let turn = client.take_turn(TICK * tick);
                let way = (tick / 20 + i as u32) % 4;
                let command = walk(turn + way as f32 * std::f32::consts::FRAC_PI_2);
                client.update(TICK * tick, command).unwrap();
            }
        }
        let on_trains = server.world().players().iter();
        let on_trains = on_trains.filter(|player| player.state.position.z > 0.0);
        assert_eq!(on_trains.count(), PLAYERS);
    };
    play(2 * TICKS_PER_SECOND);
    Box::new(move || play(5 * TICKS_PER_SECOND))
}

/// As many pieces as there can be fall onto a field with thousands of shapes and
/// come to rest, in three seconds.
pub fn pieces_field() -> Box<dyn FnMut()> {
    let mut text = map::field(80);
    for i in 0..8 {
        let x = i * 6;
        writeln!(text, "entity crate name c{i}").unwrap();
        writeln!(
            text,
            "box min {x} 0 3 max {} 2 5 texture crate entity c{i}",
            x + 2
        )
        .unwrap();
    }
    let load_map = move || map_text::parse(text.as_bytes()).unwrap();
    let mut entity_types = EntityTypes::default();
    let breaks = EntityType::new("crate", "Breaks after a second").needs_shapes();
    let breaks = breaks.logic(
        |world, id| match world.steps() / u64::from(TICKS_PER_SECOND) {
            0 => Ok(()),
            _ => world.shatter(id),
        },
    );
    entity_types.register(breaks).unwrap();
    let network = Network::default();
    let endpoint = network.endpoint();
    let address = endpoint.address();
    let config = Config {
        map: &load_map(),
        map_name: "field".into(),
        map_checksum: 1,
        max_players: 1,
        entity_types,
    };
    let physics = physics_classic::BACKEND;
    let mut server = Server::new(Box::new(endpoint), physics, config).unwrap();
    let load_map = Box::new(move |_: &str| Ok((load_map(), 1)));
    let endpoint = Box::new(network.endpoint());
    let mut client = Session::new(endpoint, address, physics, load_map).unwrap();
    let mut pieces = Pieces::default();
    let mut now = Duration::ZERO;
    while pieces.iter().count() < MAX_PIECES {
        now += TICK;
        network.advance(TICK);
        server.update(now);
        client.update(now, Command::default()).unwrap();
        pieces.follow(&mut client, now, |_| None);
        assert!(now.as_secs() < 5);
    }
    Box::new(move || {
        for _ in 0..180 {
            now += Duration::from_secs(1) / 60;
            pieces.follow(&mut client, now, |_| None);
        }
        let resting = pieces.iter().filter(|piece| piece.is_at_rest()).count();
        assert!(resting > MAX_PIECES / 2, "{resting}");
    })
}

/// Gets a map ready to draw. Without lamps, because calculating their light is
/// measured elsewhere and would take minutes under Valgrind.
fn load_scene(renderer: &mut dyn Renderer, map: &Map) -> Scene {
    let mut map = map.clone();
    map.lights.clear();
    let no_files = Assets::new(vec![], Importers::default(), None);
    Scene::load(renderer, &map, &no_files).unwrap()
}

fn standing(spawn: &Spawn) -> Figure {
    Figure {
        position: spawn.position,
        yaw: spawn.yaw,
        pitch: 0.0,
        ducked: false,
        animations: vec![IDLE],
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}

/// Draws the map and some players on the CPU, from four directions.
pub fn drawing() -> Box<dyn FnMut()> {
    let map = load_map();
    let mut renderer = (render_soft::BACKEND.create)(Target::Offscreen {
        width: 320,
        height: 180,
    })
    .unwrap();
    let scene = load_scene(renderer.as_mut(), &map);
    let figures: Vec<Figure> = map.spawns.iter().take(16).map(standing).collect();
    let figures = scene.pose(&figures, None);
    Box::new(move || {
        for turn in 0..4 {
            let yaw = turn as f32 * std::f32::consts::FRAC_PI_2;
            renderer
                .render(&Frame {
                    camera: camera(Vec3::new(0.2, 0.2, 2.5), yaw, -0.1),
                    area: None,
                    clear: [0.0; 3],
                    sky: None,
                    fog: None,
                    draws: &scene.draws(None, &figures, &[], Duration::ZERO),
                    sprites: &[],
                    overlay: &Overlay::default(),
                    lights: &[],
                })
                .unwrap();
        }
        let image = renderer.capture().unwrap();
        assert!(black_box(image).rgba.iter().any(|&byte| byte > 100));
    })
}

/// Fifty rooms, ready to draw, and the eyes of someone in the middle of them.
pub fn rooms() -> (Box<dyn Renderer>, Scene, Vec3) {
    let map = map_text::parse(map::rooms().as_bytes()).unwrap();
    let target = Target::Offscreen {
        width: 320,
        height: 180,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let scene = load_scene(renderer.as_mut(), &map);
    (renderer, scene, map.spawns[23].position + Vec3::Z * 1.6)
}

/// Draws fifty rooms from one of them, as the game does.
pub fn drawing_rooms() -> Box<dyn FnMut()> {
    let (mut renderer, scene, eye) = rooms();
    Box::new(move || {
        for turn in 0..4 {
            let camera = camera(eye, turn as f32 * std::f32::consts::FRAC_PI_2, -0.1);
            let view = View::new(&camera, 320.0 / 180.0);
            let draws = &scene.draws(Some(&view), &[], &[], Duration::ZERO);
            let clear = [0.0; 3];
            let frame = Frame {
                camera,
                area: None,
                clear,
                sky: None,
                fog: None,
                draws,
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            renderer.render(&frame).unwrap();
        }
        let image = renderer.capture().unwrap();
        assert!(black_box(image).rgba.iter().any(|&byte| byte > 100));
    })
}

/// Everyone in [`poses_field`] aims and stands on the ground.
const POSED: &[u8] = b"[[adjust]]
kind = \"aim\"
front = \"shin\"
bones = { thigh = 0.1 }
[[adjust]]
kind = \"feet\"
legs = [[\"thigh\", \"shin\", \"foot\"], [\"thigh\", \"shin\", \"foot\"]]";

/// A body with a leg.
fn simple_skeleton() -> Skeleton {
    let mut skeleton = Skeleton::still();
    for (i, name) in ["thigh", "shin", "foot"].into_iter().enumerate() {
        let place = Vec3::Z * if i == 0 { 0.9 } else { -0.4 };
        let height = 0.9 - 0.4 * i as f32;
        skeleton.bones.push(Bone {
            name: name.into(),
            parent: Some(i as u8),
            rest: Transform {
                position: place,
                ..Transform::NONE
            },
            to_bone: Mat4::from_translation(Vec3::NEG_Z * height),
        });
    }
    skeleton
}

/// A single triangle. How long real models take is not measured here.
fn simple_model(_: &[u8]) -> Result<Model, Mistake> {
    let point = |position: Vec3| Point {
        position: position.into(),
        normal: [0.0, -1.0, 0.0],
        uv: [0.0; 2],
    };
    Ok(Model {
        meshes: vec![Mesh {
            material: "skin".into(),
            texture: 0,
            transparency: assets::Transparency::None,
            look: assets::Look::PLAIN,
            glow_texture: None,
            both_sides: false,
            colors: Vec::new(),
            moving_look: None,
            points: [Vec3::ZERO, Vec3::X, Vec3::Z].map(point).to_vec(),
            skins: vec![Skin::one(0); 3],
            shapes: Vec::new(),
            triangles: vec![[0, 1, 2]],
        }],
        textures: vec![Texture {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
            reduced_from: None,
        }],
        skeleton: Some(simple_skeleton()),
    })
}

/// Finds the poses of a full server's players and the light on them for 200 frames, in an open field.
/// It is smaller, because its light has to be calculated first.
pub fn poses_field() -> Box<dyn FnMut()> {
    let map = map_text::parse(map::field(16).as_bytes()).unwrap();
    let mut importers = Importers::default();
    let importer = Importer::new("simple", 1, &["glb"], simple_model);
    importers.add(importer).unwrap();
    let known = importers.slot::<Adjustments>();
    for adjustment in body_poses::ADJUSTMENTS {
        known.add(adjustment).unwrap();
    }
    let files = Embedded(&[
        ("models/player.glb", b""),
        ("models/player.animations.toml", POSED),
    ]);
    let assets = Assets::new(vec![Box::new(files)], importers, None);
    let target = Target::Offscreen {
        width: 1,
        height: 1,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let settings = Settings {
        quality: Quality::Preview,
        threads: 1,
    };
    let contents = Contents::load(&map, &assets, settings, |_| true).unwrap();
    let scene = Scene::new(renderer.as_mut(), contents).unwrap();
    let mut figures: Vec<Figure> = map.spawns.iter().take(MAX_PLAYERS).map(standing).collect();
    assert_eq!(figures.len(), MAX_PLAYERS);
    let physics = (physics_classic::BACKEND.create)(&map);
    Box::new(move || {
        let ground = MapGround::new(physics.as_ref());
        let ground: Option<&dyn Ground> = Some(&ground);
        for frame in 0..200 {
            for figure in &mut figures {
                figure.position.y += if frame < 100 { -0.1 } else { 0.1 };
            }
            black_box(scene.pose(&figures, ground));
        }
        // The light of the map is even, but not the one of players without a floor.
        let posed = scene.pose(&figures, ground);
        let draws = scene.draws(None, &posed, &[], Duration::ZERO);
        let lights = draws.iter().filter_map(|draw| match draw.material {
            Material::Model { light, .. } => Some(light.direct),
            _ => None,
        });
        let lights: Vec<Vec3> = lights.collect();
        assert_eq!(lights.len(), MAX_PLAYERS);
        assert!(lights.iter().all(|light| light.z > light.x), "{lights:?}");
    })
}

pub fn sounds() -> Box<dyn FnMut()> {
    mix(0.0)
}

pub fn echo() -> Box<dyn FnMut()> {
    mix(1.0)
}

/// Mixes one second of as many sounds as can play, in blocks of 10 ms.
fn mix(echo: f32) -> Box<dyn FnMut()> {
    let mut mixer = Mixer::new(48_000).unwrap();
    mixer.set_echo(echo);
    let wave = |i: i32| ((i * 601) % 40_000 - 20_000) as i16;
    let samples: Vec<_> = (0..22_050).map(wave).collect();
    let data = SoundData {
        rate: 22_050,
        samples: &samples,
    };
    let sound = mixer.create_sound(&data).unwrap();
    for i in 0..MAX_VOICES {
        let position = Vec3::new(i as f32 - 32.0, 10.0, 0.0);
        let play = Play {
            sound,
            place: Some(Place {
                position,
                range: 50.0,
            }),
            volume: 0.2,
            group: Group::Effects,
            priority: 0,
            repeat: true,
            muffled: 0.0,
        };
        mixer.play(&play).unwrap();
    }
    Box::new(move || {
        let mut out = [[0.0; 2]; 480];
        for block in 0..100 {
            mixer.set_listener(Listener {
                position: Vec3::ZERO,
                yaw: block as f32 * 0.05,
            });
            mixer.mix(black_box(&mut out));
            assert!(out.iter().any(|[left, right]| left != right));
        }
    })
}
