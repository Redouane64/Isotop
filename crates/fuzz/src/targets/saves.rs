// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saved games: the files, and the worlds in them with everything that the engine puts
//! into a map.

use super::scripts::item_scripts;
use crate::{Shape, Target};
use game_server::{Config, ItemLuggage, Server, Traveler, Traveling};
use game_shared::protocol::{ToClient, ToServer};
use item_scripts::Turn;
use mechanisms::MechanismsModule;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Motion, PlayerState, Pose};
use project::{Line, ShortName, Version};
use saves::{Info, Picture};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::time::{Duration, SystemTime};
use world::{
    Carrier, Detail, EntityType, EntityTypes, Free, Item, Light, LookLimits, Message, OngoingSound,
    Owner, Player, PlayerId, Projectile, ScreenPlace, ScreenText, Shine, SoundArea, Strength,
    Track, Value, Vec3, View, World,
};

const PLAYER: PlayerId = PlayerId::from_bits(1);

const MAP: &[u8] = b"isotope-map 1
spawn at -5 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min 0 0 0 max 1 1 1 texture a entity door
entity door name door move \"0 0 2\"
box min 2 0 0 max 3 1 1 texture a entity button
entity button name button use true target \"door relay\" delay 1
box min 4 0 0 max 5 1 1 texture a entity crate
entity breakable name crate
box min 6 0 0 max 7 1 1 texture a entity train
entity train name train first one
entity stop name one next two
entity stop name two move \"2 0 0\" next one
entity relay name relay target crate
entity own name own friend door
entity teleporter name portal min \"-7 -1 0\" max \"-6 1 2\" exit \"-5 5 0\" facing 90 target crate
box min 0 4 0 max 1 5 1 texture a entity fan
entity button name fan
box min 4 4 0 max 5 5 1 texture a entity wagon
entity train name wagon path rails speed 5 axles 0.5 faces sides
box min 4 6 0 max 5 7 1 texture a entity last
entity follower name last leader wagon distance -1.25 faces everywhere
entity stop path rails at \"6 4 0\" wait 0.1
path rails at 4 4 0 at 8 4 0 at 8 8 0
light at 0 0 3 radius 5 entity own
light at 0 0 4 radius 5 entity door";

pub const WORLD: Target = Target {
    name: "saved_world",
    readers: &[
        "world::world::saving::World::restore",
        "world::world::saving::World::restore_with",
    ],
    shape: Shape::Packet,
    seeds: || {
        let used = used_world();
        let button = used.find("button").next();
        vec![
            new_world().save(),
            used.save(),
            used.save_with(&[(PLAYER, button)]),
        ]
    },
    max_len: 256 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run,
};

pub const SERVER: Target = Target {
    name: "saved_server",
    readers: &[
        "game_server::falling::Falling::read",
        "game_server::saving::Server::restore",
    ],
    shape: Shape::Packet,
    seeds: || {
        let (mut server, _) = new_server();
        let start = server.save().unwrap();
        // The player who has arrived counts as one who plays.
        let player = Traveling {
            held: Item::new("torch").ok(),
            item: Some(ItemLuggage {
                item: "torch".into(),
                values: vec![("on".into(), 1.0), ("gone".into(), -2.5)],
                tilt: Turn {
                    up: 9.0,
                    left: -9.0,
                },
                age: 100,
                late: 2,
                held: 1,
                blocked: 2,
            }),
            yaw: 1.0,
            pitch: 0.5,
            velocity: Vec3::X,
        };
        let traveler = Traveler {
            kept: Default::default(),
            player: Some(player),
        };
        server.receive_traveler(traveler, None).unwrap();
        vec![start, server.save().unwrap(), with_bodies()]
    },
    max_len: 256 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run: |input| {
        let (mut server, mut client) = new_server();
        let before = server.save().unwrap();
        if server.restore(input).is_err() {
            assert!(
                server.save().unwrap() == before,
                "a bad save changed something"
            );
            return false;
        }
        let (mut copy, mut copy_client) = new_server();
        copy.restore(&server.save().unwrap()).unwrap();
        for (server, client) in [(&mut server, &mut client), (&mut copy, &mut copy_client)] {
            play(server, client);
        }
        let [a, b] = [&server, &copy].map(|server| server.save().unwrap());
        assert!(a == b, "the copy differs");
        true
    },
};

/// Of someone who has just fallen and left a body behind.
fn with_bodies() -> Vec<u8> {
    let (mut server, mut client) = new_server();
    let faller = EntityType::new("own", "").logic(|world, _| {
        let player = world.players().first().map(|player| player.id);
        if let Some(player) = player.filter(|player| world.fallen(*player).is_none()) {
            world.leave_body(player, 9.0, Vec3::Y, None);
            world.fall(player, Vec3::X, None);
        }
        Ok(())
    });
    server.change_entity_types(vec![faller]);
    play(&mut server, &mut client);
    assert_eq!(
        server.world().fallen(PLAYER).map(|at| at.z > 0.0),
        Some(true)
    );
    server.save().unwrap()
}

/// Someone joins, and the world runs for a moment.
pub(super) fn play(server: &mut Server, client: &mut Connected) {
    join(server, client, 0);
    assert_eq!(server.player_count(), 1);
}

/// The same from this tick on.
pub(super) fn join(server: &mut Server, client: &mut Connected, start: u32) {
    let (client, address) = client;
    let hello = ToServer::Hello { nonce: 1 };
    client.send(*address, &hello.encode()).unwrap();
    let mut buffer = [0; MAX_PACKET];
    for tick in start..start + 8 {
        server.update(Duration::from_secs(tick.into()) / 60);
        while let Some((size, _)) = client.receive(&mut buffer).unwrap() {
            // Nobody has to be able to read the snapshots of a world of nonsense.
            if let Ok(ToClient::Challenge { nonce, token }) = ToClient::decode(&buffer[..size]) {
                let join = ToServer::Join {
                    nonce,
                    token,
                    password: String::new(),
                    name: None,
                    previous: None,
                };
                client.send(*address, &join.encode()).unwrap();
            }
        }
    }
}

/// Someone who can join a server, and its address.
pub(super) type Connected = (Endpoint, SocketAddr);

pub(super) fn new_server() -> (Server, Connected) {
    let map = map_text::parse(MAP).unwrap();
    let config = Config {
        map: &map,
        map_name: "saved".into(),
        map_checksum: 0,
        max_players: 1,
        entity_types: types(),
    };
    let network = Network::default();
    let endpoint = network.endpoint();
    let connected = (network.endpoint(), endpoint.address());
    let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config);
    let mut server = server.unwrap();
    server.let_fall(rigid_small::BACKEND, &map);
    let script = "state('on', 0) state('new', 3) function step() end";
    server.set_item_scripts(item_scripts(&["torch", "lamp"], script, &[]));
    (server, connected)
}

fn types() -> EntityTypes {
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let mut types: EntityTypes = registry.take().unwrap();
    let own = EntityType::new("own", "")
        .property("friend", Value::Entity(None), "")
        .property("text", "", "")
        .property("place", Vec3::ZERO, "")
        .state("heard", "", "")
        .logic(|world, id| {
            // One in a step, so that others wait.
            if let Some(message) = world.take_message(id)? {
                world.set(id, "heard", &*format!("{message:?}"))?;
            }
            world.take_arrival(id).map(|_| ())
        });
    types.register(own).unwrap();
    types
}

fn new_world() -> World {
    let mut world = World::new(types(), Duration::from_millis(10));
    let map = map_text::parse(MAP).unwrap();
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    world
}

fn used_world() -> World {
    let mut world = new_world();
    let find = |world: &World, name| world.find(name).next().unwrap();
    let button = find(&world, "button");
    world.press(button, PLAYER).unwrap();
    world.hold(PLAYER, Item::new("lamp").ok());
    world.strike(button, 1.0, Vec3::X, Some(PLAYER));
    let player = Player::new(PLAYER, PlayerState::at(Vec3::Z), Vec3::X);
    world.set_players(vec![player]);
    let view = View {
        camera: Some(Vec3::Z),
        limits: LookLimits::new(Vec3::Y, 1.0, 0.5),
    };
    let door = find(&world, "door");
    assert!(world.control(PLAYER, door, view).unwrap());
    for name in ["door", "relay", "train", "wagon"] {
        world.activate(find(&world, name)).unwrap();
    }
    let track = Track::new("calm").unwrap();
    world.set_music(button, Some(track)).unwrap();
    let strength = Strength::new(0.25, -1.0, 7, 90).unwrap();
    world.set_strength(button, strength).unwrap();
    world.set_shine(button, Shine::new("mz").unwrap()).unwrap();
    let light = Light::new([255, 200, 100], 2.0, 8.0).unwrap();
    let light = light.spot(40.0, Vec3::ONE).unwrap();
    for carrier in [Carrier::Entity(button), Carrier::Place(Vec3::Y)] {
        let owner = match carrier {
            Carrier::Place(_) => find(&world, "fan"),
            _ => button,
        };
        let owner = Owner::Entity(owner);
        world.set_light(owner, carrier, light).unwrap();
        let hum = OngoingSound::new("hum", 20.0, 0.5, 1.5).unwrap();
        world.set_ongoing(owner, carrier, hum).unwrap();
    }
    for (entity, sound) in [(button, None), (door, Some("rain"))] {
        let area = SoundArea::new([Vec3::ZERO, Vec3::ONE], sound, 0.5, 0.25, 2.0);
        world.set_sound_area(entity, Some(area.unwrap())).unwrap();
    }
    let text = ScreenText::new("2 : 1").unwrap();
    world.write(ScreenPlace::Top, Some(text.clone()), None);
    world.write(ScreenPlace::Top, Some(text), Some(PLAYER));
    let body = world.body_mut(button).unwrap();
    body.motion = Motion::new(Vec3::ZERO, Vec3::Z, 0, 1).unwrap();
    let turn = physics_api::Turn {
        base: Pose::HOME.around(Vec3::new(0.5, 4.5, 0.0)),
        axis: Vec3::Z,
        from: 0.0,
        to: f32::INFINITY,
        start: 5,
        speed: 0.02,
    };
    let fan = find(&world, "fan");
    world.body_mut(fan).unwrap().motion = Motion::turning(turn).unwrap();
    world.body_mut(fan).unwrap().free = Some(Free {
        spin: Vec3::Y,
        ..Free::default()
    });
    let own = world.create("own").unwrap();
    world.set(own, "text", "é").unwrap();
    world.set(own, "friend", find(&world, "crate")).unwrap();
    for _ in 0..30 {
        world.step();
    }
    let ball = Projectile {
        model: Item::new("ball").unwrap(),
        position: Vec3::new(3.5, 0.5, 2.0),
        velocity: Vec3::X,
        by: Some(PLAYER),
        owner: None,
        falls: true,
        bounces: true,
        after_ticks: Some(3),
    };
    // One that ends, of which its owner has not heard, and one that flies on.
    for after in [1, 9] {
        let owned = Projectile {
            owner: Some(own),
            after_ticks: Some(after),
            ..ball.clone()
        };
        world.launch(owned).unwrap();
    }
    world.launch(ball).unwrap();
    for values in [
        vec![Detail::Player(PLAYER), Detail::Value(Value::Number(1.5))],
        vec![Detail::Value(Value::Entity(Some(own)))],
        vec![Detail::Value("é".into()), Detail::Value(Vec3::X.into())],
    ] {
        world.tell(Message::new("rung", values).unwrap());
    }
    world.step();
    world
}

fn run(input: &[u8]) -> bool {
    let mut world = new_world();
    let before = world.save();
    let Ok(using) = world.restore_with(input, &[PLAYER]) else {
        assert!(world.save() == before, "something is left of a bad save");
        assert!(world.restore(input).is_err());
        return false;
    };
    new_world().restore(input).unwrap();
    let players: Vec<_> = using.into_iter().map(|using| (PLAYER, using)).collect();
    let mut copy = new_world();
    copy.restore_with(&world.save_with(&players), &[PLAYER])
        .unwrap();
    for _ in 0..5 {
        let [a, b] = [&world, &copy].map(|world| world.save_with(&players));
        assert!(a == b, "the copy differs");
        for world in [&mut world, &mut copy] {
            let ids = players.iter().map(|(id, _)| *id);
            let player = |id| Player::new(id, PlayerState::at(Vec3::Z), Vec3::X);
            world.set_players(ids.map(player).collect());
            world.step();
        }
    }
    true
}

pub const FILE: Target = Target {
    name: "saved_game",
    readers: &["saves::file::decode", "saves::file::decode_info"],
    shape: Shape::Packet,
    seeds: || {
        let values = [
            ("bool", saves::Value::Bool(true)),
            ("number", saves::Value::Number(1.5)),
            ("text", saves::Value::Text("é".into())),
            ("vector", saves::Value::Vector([1.0, 2.0, 3.0])),
        ];
        let small = Info {
            project_version: Version::new("1.0.0").unwrap(),
            engine: saves::engine(),
            map: Line::new("maps/a.map").unwrap(),
            map_checksum: 1,
            saved: SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000),
            played: Duration::from_secs(90),
            picture: None,
            values: Default::default(),
        };
        let full = Info {
            picture: Some(Picture {
                width: 3,
                height: 2,
                pixels: vec![128; 18],
            }),
            values: values
                .map(|(name, value)| (ShortName::new(name).unwrap(), value))
                .into(),
            ..small.clone()
        };
        [(small, &b""[..]), (full, b"state")]
            .map(|(info, state)| saves::encode(&project(), &info, state).unwrap())
            .into()
    },
    max_len: 4096,
    max_memory: 1 << 20,
    max_time: Duration::from_secs(3),
    run: |input| {
        // Damage would hardly ever get past the checksums.
        let input = &with_checksums(input);
        let info = saves::decode_info(input, input.len() as u64, &project());
        let save = saves::decode(input, &project());
        assert_eq!(info.as_ref(), save.as_ref().map(|save| &save.info));
        if let Ok(save) = &save {
            let again = saves::encode(&project(), &save.info, &save.state).unwrap();
            assert!(again == *input, "it is written in another way");
        }
        save.is_ok()
    },
};

fn project() -> Line {
    Line::new("Fuzz").unwrap()
}

/// Repairs those of a saved game.
fn with_checksums(input: &[u8]) -> Vec<u8> {
    let mut file = input.to_vec();
    let header = input.get(12..16);
    let header = header.map_or(0, |length| u32::from_le_bytes(length.try_into().unwrap()));
    for end in [Some(16 + header as usize), input.len().checked_sub(32)] {
        if let Some(end) = end.filter(|end| end + 32 <= file.len()) {
            let checksum = Sha256::digest(&file[..end]);
            file[end..end + 32].copy_from_slice(&checksum);
        }
    }
    file
}
