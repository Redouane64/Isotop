// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whole games in one process: a real server and real clients on a network
//! that can be made as bad as a test needs.

use assets::{Asset, Assets, Embedded, Importer, Importers, Mistake, Model, Texture};
use game_client::session::{Session, SessionError};
use game_client::{Client, Config, Connection, LoadMap};
use game_server::Server;
use game_shared::protocol::*;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND};
use isotope_game::local_server;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PLAYER_WIDTH, PlayerState};
use platform_api::{
    App, ControllerStick, Event, Flow, Key, MouseButton, Platform, Window, WindowOptions,
};
use platform_test::Scripted;
use settings::{Settings, Value};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::thread::{self, ThreadId};
use std::time::Duration;

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

fn load_map() -> LoadMap {
    let assets = Assets::new(Vec::new(), Importers::default(), None);
    isotope_game::load_map(
        map_text::FORMAT,
        physics_classic::BACKEND,
        Rc::default(),
        assets,
    )
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    now: Duration,
}

impl Game {
    fn new(network: Network, max_players: usize) -> Self {
        let (server, address) = local_server(
            &network,
            physics_classic::BACKEND,
            Default::default(),
            "room",
            load_map()("room").unwrap(),
            max_players,
        )
        .unwrap();
        Self {
            network,
            server,
            address,
            now: Duration::ZERO,
        }
    }

    fn session(&self) -> Session {
        let transport = Box::new(self.network.endpoint());
        Session::new(
            transport,
            self.address,
            physics_classic::BACKEND,
            load_map(),
        )
        .unwrap()
    }

    /// One tick for the network, the server and every client.
    fn step(&mut self, clients: &mut [(&mut Session, Command)]) -> Result<(), SessionError> {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        for (session, command) in clients {
            session.update(self.now, *command)?;
        }
        Ok(())
    }
}

#[test]
fn two_players_walk_and_see_each_other_on_a_bad_connection() {
    // A long way away, and nearer with a terrible connection.
    for (delay, loss_percent) in [(100, 2), (40, 15)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss_percent);
        play_together(network);
    }
}

fn play_together(network: Network) {
    let mut game = Game::new(network, 4);
    let (mut a, mut b) = (game.session(), game.session());
    for _ in 0..120 {
        game.step(&mut [(&mut a, STILL), (&mut b, STILL)]).unwrap();
    }
    assert_eq!(game.server.player_count(), 2);
    let start = a.player().unwrap().position;

    // The first player answers at once, long before the server can.
    let walk = Command {
        forward: 127,
        yaw: 0.3,
        ..STILL
    };
    for _ in 0..6 {
        game.step(&mut [(&mut a, walk), (&mut b, STILL)]).unwrap();
    }
    assert!(a.player().unwrap().position.distance(start) > 0.15);

    let (mut largest_jump, mut largest_other) = (0.0f32, 0.0f32);
    let seen = |b: &Session, now| b.figures(now)[0].position;
    for tick in 0..240 {
        let before = a.eye(game.now).unwrap();
        let other_before = seen(&b, game.now);
        let command = Command {
            yaw: tick as f32 * 0.03,
            jump: tick % 50 == 0,
            ..walk
        };
        let other = Command {
            forward: -127,
            ..command
        };
        game.step(&mut [(&mut a, command), (&mut b, other)])
            .unwrap();
        largest_jump = largest_jump.max(a.eye(game.now).unwrap().distance(before));
        largest_other = largest_other.max(seen(&b, game.now).distance(other_before));
    }
    println!("largest movement in one tick: {largest_jump} own, {largest_other} other");
    // Running covers 0.14 m a tick, and jumping up another 0.11 m.
    assert!(largest_jump < 0.3, "the view jumped by {largest_jump} m");
    assert!(
        largest_other < 0.5,
        "the other player jumped by {largest_other} m"
    );

    for _ in 0..120 {
        game.step(&mut [(&mut a, STILL), (&mut b, STILL)]).unwrap();
    }
    for (own, viewer) in [(&a, &b), (&b, &a)] {
        let own = own.player().unwrap().position;
        let [ref seen] = viewer.figures(game.now)[..] else {
            panic!("exactly one other player should be visible");
        };
        assert!(seen.position.distance(own) < 0.01, "{seen:?} is at {own}");
    }
    assert!(a.player().unwrap().position.distance(start) > 0.5);

    b.leave();
    for _ in 0..30 {
        game.step(&mut [(&mut a, STILL)]).unwrap();
    }
    assert_eq!(game.server.player_count(), 1);
    assert!(a.figures(game.now).is_empty());
}

/// A project with one map, which places a cube of one metre three times in the way
/// along +X: open, low enough to step onto, and as a wall. Deleted again at the end.
struct Cubes(PathBuf);

impl Drop for Cubes {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Cubes {
    const MAP: &str = "maps/cubes.map";

    fn new() -> Self {
        let name = format!("isotope-cubes-{}", std::process::id());
        let parent = Self(std::env::temp_dir().join(name));
        std::fs::create_dir(&parent.0).unwrap();
        let line = |text| project::Line::new(text).unwrap();
        let new = project::NewProject {
            folder: project::FolderName::new("game").unwrap(),
            name: line("Game"),
            author: line("Ada"),
            license: line("MIT"),
        };
        project::create(&parent.0, &new).unwrap();
        let map = "isotope-map 1
            spawn at 0 0 0
            box min -9 -9 -1 max 9 9 0 texture a
            model cube at 1.5 0 0 solid none
            model cube at 3 0 0 scale 0.4
            model cube at 5 0 0 solid box";
        std::fs::write(parent.0.join("game").join(Self::MAP), map).unwrap();
        parent
    }

    /// Loads the map as a computer does where the cube is this wide.
    fn load(&self, width: f32) -> LoadMap {
        let mut cube = Model::placeholder();
        for point in &mut cube.meshes[0].points {
            point.position = point.position.map(|n| n * width);
        }
        let (_, file) = assets::derived_file(("cube", 1), &[], &cube);
        let files = vec![("models/cube.glb", &*Vec::leak(file))];
        let files = Embedded(Vec::leak(files));
        let assets = Assets::new(vec![Box::new(files)], Importers::default(), None);
        let project = Some(project::open(&self.0.join("game"), &[]).unwrap());
        let maps = Rc::new(content::Maps { project });
        isotope_game::load_map(map_text::FORMAT, physics_classic::BACKEND, maps, assets)
    }
}

#[test]
fn players_bump_into_the_same_models_on_every_computer() {
    let cubes = Cubes::new();
    let physics = physics_classic::BACKEND;
    let network = Network::with_faults(Duration::from_millis(100), 5);
    let map = cubes.load(1.0)(Cubes::MAP).unwrap();
    let alone = (physics.create)(&map.0);
    let (server, address) =
        local_server(&network, physics, Default::default(), Cubes::MAP, map, 2).unwrap();
    let join = |width| {
        let endpoint = Box::new(network.endpoint());
        Session::new(endpoint, address, physics, cubes.load(width)).unwrap()
    };
    let (mut same, mut other) = (join(1.0), join(1.01));
    let mut game = Game {
        network,
        server,
        address,
        now: Duration::ZERO,
    };
    let refused = (0..120).find_map(|_| game.step(&mut [(&mut other, STILL)]).err());
    assert!(
        matches!(&refused, Some(SessionError::OtherMap(map)) if map == Cubes::MAP),
        "{refused:?}"
    );

    for _ in 0..120 {
        game.step(&mut [(&mut same, STILL)]).unwrap();
    }
    let walk = Command {
        forward: 127,
        ..STILL
    };
    let mut expected = *same.player().unwrap();
    let mut highest = 0.0f32;
    for _ in 0..120 {
        game.step(&mut [(&mut same, walk)]).unwrap();
        alone.move_player(&mut expected, &walk, &[], TICK_SECONDS);
        let shown = same.player().unwrap();
        let apart = shown.position.distance(expected.position);
        assert!(apart < 0.001, "{shown:?} is not {expected:?}");
        if shown.position.x < 2.0 {
            assert!(shown.position.z < 0.01, "walks through the first");
        }
        highest = highest.max(shown.position.z);
    }
    assert!((0.39..0.5).contains(&highest), "steps onto the second");
    let wall = 4.5 - PLAYER_WIDTH / 2.0;
    assert!((expected.position.x - wall).abs() < 0.01, "{expected:?}");
}

/// The client shows its climb long before the server knows of it, and is right.
#[test]
fn a_climb_is_predicted_on_a_bad_connection() {
    const LEDGE: &[u8] = b"isotope-map 1
        spawn at 0 0 0
        box min -9 -9 -1 max 9 9 0 texture a
        box min 2 -2 0 max 6 2 3 texture a
        ladder min 1.7 -0.5 0 max 2 0.5 3 facing 0";
    let load = |_: &str| Ok((map_text::parse(LEDGE).unwrap(), 1));
    let physics = physics_classic::BACKEND;
    let network = Network::with_faults(Duration::from_millis(100), 10);
    let map = load("").unwrap();
    let (server, address) =
        local_server(&network, physics, Default::default(), "ledge", map, 1).unwrap();
    let endpoint = Box::new(network.endpoint());
    let mut session = Session::new(endpoint, address, physics, Box::new(load)).unwrap();
    let mut game = Game {
        network,
        server,
        address,
        now: Duration::ZERO,
    };
    for _ in 0..120 {
        game.step(&mut [(&mut session, STILL)]).unwrap();
    }
    let look = |forward, yaw, pitch| Command {
        forward,
        yaw,
        pitch,
        ..STILL
    };
    let jump = Command {
        jump: true,
        ..STILL
    };
    let parts = [
        (32, look(127, 0.0, 0.5)), // Up, and stops halfway.
        (10, STILL),
        (4, look(127, 0.0, -1.2)), // Down a little, then onto the ledge.
        (26, look(127, 0.0, 0.5)),
        (31, look(-127, 0.0, 0.5)), // Back, and down until it jumps off.
        (1, jump),
        (60, STILL),
    ];
    // The same without a network in between.
    let alone = (physics.create)(&load("").unwrap().0);
    let mut expected = *session.player().unwrap();
    let (mut highest, mut jumped_off) = (0.0f32, false);
    for (ticks, command) in parts {
        for _ in 0..ticks {
            game.step(&mut [(&mut session, command)]).unwrap();
            alone.move_player(&mut expected, &command, &[], TICK_SECONDS);
            let shown = session.player().unwrap();
            let apart = shown.position.distance(expected.position);
            assert!(apart < 0.001, "{shown:?} is not {expected:?}");
            highest = highest.max(shown.position.z);
            jumped_off |= shown.off_ladder;
        }
        println!("{command:?} {expected:?}");
    }
    assert!((highest - 3.0).abs() < 0.01 && jumped_off, "{highest}");
    assert!(expected.on_ground && expected.position.z < 0.01);
}

/// Swims, dives, drifts and climbs out, as the server decides later.
#[test]
fn swimming_is_predicted_on_a_bad_connection() {
    const POOL: &[u8] = b"isotope-map 1
        spawn at -8 0 0.3
        box min -9 -9 -4 max 9 9 -3 texture a
        box min -9 -9 -3 max -6 9 0.3 texture a
        box min 2 -9 -3 max 9 9 0.3 texture a
        water min -6 -9 -3 max 2 9 0 texture a current 0 0.6 0";
    let load = |_: &str| Ok((map_text::parse(POOL).unwrap(), 1));
    let physics = physics_classic::BACKEND;
    let network = Network::with_faults(Duration::from_millis(100), 10);
    let map = load("").unwrap();
    let (server, address) =
        local_server(&network, physics, Default::default(), "pool", map, 1).unwrap();
    let endpoint = Box::new(network.endpoint());
    let mut session = Session::new(endpoint, address, physics, Box::new(load)).unwrap();
    let mut game = Game {
        network,
        server,
        address,
        now: Duration::ZERO,
    };
    for _ in 0..120 {
        game.step(&mut [(&mut session, STILL)]).unwrap();
    }
    let look = |forward, pitch| Command {
        forward,
        pitch,
        ..STILL
    };
    let rise = Command {
        jump: true,
        ..STILL
    };
    let parts = [
        (30, look(127, 0.0)), // Off the edge.
        (20, look(100, -0.9)),
        (40, STILL),
        (90, rise),
        (90, look(127, 0.0)),
        (30, STILL),
    ];
    // The same without a network in between.
    let alone = (physics.create)(&load("").unwrap().0);
    let mut expected = *session.player().unwrap();
    let mut deepest = 0.0f32;
    for (ticks, command) in parts {
        for _ in 0..ticks {
            game.step(&mut [(&mut session, command)]).unwrap();
            alone.move_player(&mut expected, &command, &[], TICK_SECONDS);
            let shown = session.player().unwrap();
            let apart = shown.position.distance(expected.position);
            assert!(apart < 0.001, "{shown:?} is not {expected:?}");
            deepest = deepest.max(alone.wet(shown).map_or(0.0, |wet| wet.eyes));
        }
    }
    assert!(deepest > 0.5 && expected.position.y > 0.5, "{deepest}");
    assert!(expected.on_ground && (expected.position.z - 0.3).abs() < 0.01);
    assert!(expected.position.x > 2.0, "{expected:?}");
}

#[test]
fn a_full_or_silent_server_gives_a_clear_error() {
    let mut game = Game::new(Network::default(), 1);
    let (mut a, mut b) = (game.session(), game.session());
    for _ in 0..10 {
        game.step(&mut [(&mut a, STILL)]).unwrap();
    }
    let refused = (0..10).find_map(|_| game.step(&mut [(&mut b, STILL)]).err());
    assert!(matches!(
        refused,
        Some(SessionError::Refused(Refusal::Full))
    ));

    game.server.close();
    assert!(matches!(
        a.update(game.now, STILL),
        Err(SessionError::Stopped)
    ));

    let network = Network::default();
    let nobody = network.endpoint().address();
    let mut lonely = Session::new(
        Box::new(network.endpoint()),
        nobody,
        physics_classic::BACKEND,
        load_map(),
    )
    .unwrap();
    lonely.update(Duration::ZERO, STILL).unwrap();
    assert!(matches!(
        lonely.update(Duration::from_secs(11), STILL),
        Err(SessionError::NoAnswer)
    ));
}

#[test]
fn a_client_that_vanishes_makes_room() {
    let mut game = Game::new(Network::default(), 1);
    let mut a = game.session();
    for _ in 0..10 {
        game.step(&mut [(&mut a, STILL)]).unwrap();
    }
    assert_eq!(game.server.player_count(), 1);
    for _ in 0..11 * TICKS_PER_SECOND {
        game.step(&mut []).unwrap();
    }
    assert_eq!(game.server.player_count(), 0);
}

#[test]
fn every_spawn_leaves_room_to_walk() {
    for name in content::map_names() {
        let (map, _) = load_map()(name).unwrap();
        let physics = (physics_classic::BACKEND.create)(&map);
        for spawn in &map.spawns {
            let mut player = PlayerState::at(spawn.position);
            let walk = Command {
                forward: 127,
                yaw: spawn.yaw,
                ..STILL
            };
            for _ in 0..30 {
                physics.move_player(&mut player, &walk, &[], TICK_SECONDS);
            }
            let moved = player.position.distance(spawn.position);
            assert!(moved > 0.5, "stuck in {name} at {}", spawn.position);
        }
    }
}

/// Speaks the protocol by hand, to do what the real client never would.
struct Attacker {
    endpoint: Endpoint,
    server: SocketAddr,
}

impl Attacker {
    fn new(game: &Game) -> Self {
        Self {
            endpoint: game.network.endpoint(),
            server: game.address,
        }
    }

    fn send(&mut self, message: ToServer) {
        self.endpoint.send(self.server, &message.encode()).unwrap();
    }

    fn answers(&mut self) -> Vec<ToClient> {
        let mut buffer = [0; MAX_PACKET];
        let mut answers = Vec::new();
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            answers.push(ToClient::decode(&buffer[..size]).unwrap());
        }
        answers
    }

    fn token(&mut self, game: &mut Game) -> u64 {
        self.send(ToServer::Hello { nonce: 1 });
        game.step(&mut []).unwrap();
        match self.answers()[..] {
            [ToClient::Challenge { nonce: 1, token }] => token,
            ref other => panic!("{other:?}"),
        }
    }

    fn join(&mut self, game: &mut Game) -> u64 {
        let token = self.token(game);
        self.send(ToServer::Join {
            nonce: 1,
            token,
            password: String::new(),
            name: None,
        });
        game.step(&mut []).unwrap();
        let welcome = self.answers().into_iter().find_map(|m| match m {
            ToClient::Welcome { session, .. } => Some(session),
            _ => None,
        });
        welcome.unwrap()
    }
}

#[test]
fn only_the_address_that_got_a_token_can_use_it() {
    let mut game = Game::new(Network::default(), 4);
    let (mut honest, mut thief) = (Attacker::new(&game), Attacker::new(&game));
    let token = honest.token(&mut game);
    assert_eq!(game.server.player_count(), 0, "a greeting costs nothing");
    thief.send(ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
    });
    honest.send(ToServer::Join {
        nonce: 1,
        token: token ^ 1,
        password: String::new(),
        name: None,
    });
    honest.send(ToServer::Join {
        nonce: 2,
        token,
        password: String::new(),
        name: None,
    });
    game.step(&mut []).unwrap();
    assert_eq!(game.server.player_count(), 0);
    honest.send(ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
    });
    honest.send(ToServer::Join {
        nonce: 1,
        token,
        password: String::new(),
        name: None,
    });
    game.step(&mut []).unwrap();
    assert_eq!(
        game.server.player_count(),
        1,
        "a repeat is not a new player"
    );
}

#[test]
fn nobody_can_act_for_another_player() {
    let mut game = Game::new(Network::default(), 4);
    let (mut victim, mut thief) = (Attacker::new(&game), Attacker::new(&game));
    let session = victim.join(&mut game);
    thief.send(ToServer::Bye { session });
    victim.send(ToServer::Bye {
        session: session ^ 1,
    });
    game.step(&mut []).unwrap();
    assert_eq!(game.server.player_count(), 1);
    victim.send(ToServer::Bye { session });
    game.step(&mut []).unwrap();
    assert_eq!(game.server.player_count(), 0);
}

#[test]
fn sending_more_commands_does_not_make_a_player_faster() {
    let run = |commands_per_tick: u32| -> PlayerState {
        let mut game = Game::new(Network::default(), 4);
        let mut player = Attacker::new(&game);
        let session = player.join(&mut game);
        let mut last = 0;
        for _ in 0..60 {
            last += commands_per_tick;
            let walk = Command {
                forward: 127,
                yaw: 0.4,
                ..STILL
            };
            player.send(ToServer::Input {
                session,
                seen: 0,
                last,
                commands: vec![
                    Given {
                        command: walk,
                        view: Moment::default(),
                        actions: 0
                    };
                    commands_per_tick as usize
                ],
            });
            game.step(&mut []).unwrap();
        }
        let mut snapshots = player.answers().into_iter().filter_map(|m| match m {
            ToClient::Snapshot { snapshot, .. } => Some(snapshot.you),
            _ => None,
        });
        snapshots.next_back().unwrap()
    };
    let start = PlayerState::at(glam::Vec3::new(-6.0, -3.0, 0.0)).position;
    let honest = run(1).position.distance(start);
    let cheat = run(8).position.distance(start);
    assert!(honest > 5.0, "{honest}");
    // The saved-up commands, 8 at most, are all that is gained.
    let allowed = 11.0 * 8.128 * TICK_SECONDS;
    assert!(cheat < honest + allowed, "{cheat} against {honest}");
}

#[test]
fn a_flood_of_garbage_changes_nothing() {
    let mut game = Game::new(Network::default(), 4);
    let mut a = game.session();
    let mut attacker = Attacker::new(&game);
    for round in 0..120u32 {
        for i in 0..20u32 {
            let mut packet = ToServer::Hello { nonce: 0 }.encode();
            packet.truncate((i * 7 % 65) as usize);
            if let Some(byte) = packet.get_mut((round % 60) as usize) {
                *byte = (round * i) as u8;
            }
            attacker.endpoint.send(game.address, &packet).unwrap();
        }
        game.step(&mut [(&mut a, STILL)]).unwrap();
    }
    assert_eq!(game.server.player_count(), 1);
    assert!(game.server.malformed_packets() > 1000);
    assert!(a.player().unwrap().on_ground);
}

/// The same five seconds of input, whatever the picture does.
#[test]
fn frame_rate_does_not_change_movement() {
    let run = |frames_per_tick: u32, ticks_per_frame: u32| {
        let mut game = Game::new(Network::default(), 1);
        let mut a = game.session();
        for _ in 0..12 {
            game.step(&mut [(&mut a, STILL)]).unwrap();
        }
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        let start = game.now;
        let mut top = 0.0f32;
        let frames = 60 * frames_per_tick / ticks_per_frame;
        for frame in 1..=frames {
            let now = start + tick * ticks_per_frame * frame / frames_per_tick;
            let command = Command {
                forward: 127,
                yaw: 0.3,
                jump: true,
                ..STILL
            };
            game.server.update(now);
            a.update(now, command).unwrap();
            top = top.max(a.player().unwrap().position.z);
        }
        (a.player().unwrap().position, top)
    };
    let (position, top) = run(1, 1);
    assert!(top > 1.1 && position.x > -4.5, "{position} {top}");
    for (frames_per_tick, ticks_per_frame) in [(4, 1), (1, 2), (1, 4)] {
        let (other, other_top) = run(frames_per_tick, ticks_per_frame);
        assert!(
            other.distance(position) < 0.001,
            "{other} is not {position}"
        );
        // Slow pictures may miss the highest moment.
        assert!((other_top - top).abs() < 0.05, "{other_top} is not {top}");
    }
}

/// Runs the real client on the screenless platform, with a second player who
/// stands in view or does not join at all.
fn play(events: Vec<(u32, Event)>, second_player: bool) -> (Client, render_api::Image) {
    play_with(events, second_player, Settings::default())
}

fn play_with(
    events: Vec<(u32, Event)>,
    second_player: bool,
    settings: Settings,
) -> (Client, render_api::Image) {
    let mut game = Game::new(Network::default(), 4);
    let transport = Box::new(game.network.endpoint());
    let server = game.address;
    let mut other = game.session();
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics: physics_classic::BACKEND,
        load_map: load_map(),
        assets: assets::Assets::new(vec![], Default::default(), None),
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(audio_silent::Silent::default()),
        music: Default::default(),
        settings,
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| Default::default()),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })
    .unwrap();
    client
        .join(Connection {
            password: String::new(),
            transport,
            server,
            companion: Some(Box::new(move |now| {
                game.server.update(now);
                // Joins second, so the first player gets the first spawn.
                if second_player && now >= 20 * tick {
                    other.update(now, STILL).unwrap();
                }
                game.server.next_tick()
            })),
            item_scripts: Default::default(),
        })
        .unwrap();
    let platform = Scripted {
        frame_time: tick,
        frames: 80,
        events,
        scale: 1.0,
    };
    let options = WindowOptions {
        title: String::new(),
        width: 160,
        height: 90,
        icon: None,
    };
    Box::new(platform).run(options, &mut client).unwrap();
    let picture = client.capture().unwrap().unwrap();
    (client, picture)
}

fn difference(a: &render_api::Image, b: &render_api::Image) -> usize {
    assert_eq!((a.width, a.height), (b.width, b.height));
    let pixels = a
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(b.rgba.as_chunks::<4>().0);
    pixels.filter(|(a, b)| a != b).count()
}

#[test]
fn the_other_player_appears_in_the_picture() {
    // From the first spawn, turn a little right to face the second.
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    let turn = vec![(30, click), (31, Event::MouseMoved { dx: 480.0, dy: 0.0 })];
    let (_, alone) = play(turn.clone(), false);
    let (_, again) = play(turn.clone(), false);
    let (_, together) = play(turn, true);
    assert_eq!(difference(&alone, &again), 0);
    let changed = difference(&alone, &together);
    assert!((20..4000).contains(&changed), "{changed} pixels changed");
}

#[test]
fn the_mouse_turns_the_view_as_far_as_the_player_likes() {
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    let picture = |dx, sensitivity| {
        let events = vec![(30, click), (31, Event::MouseMoved { dx, dy: 0.0 })];
        play_with(
            events,
            false,
            chosen("mouse-sensitivity", Value::Number(sensitivity)),
        )
        .1
    };
    let usual = picture(480.0, 3.0);
    assert_eq!(difference(&usual, &picture(240.0, 6.0)), 0);
    assert!(difference(&usual, &picture(480.0, 6.0)) > 1000);
}

fn chosen(setting: &str, value: Value) -> Settings {
    let mut settings = Settings::default();
    settings.set(setting, value).unwrap();
    settings
}

#[test]
fn what_the_player_chose_shows_in_the_picture() {
    let click = Event::MouseButton {
        button: MouseButton::Left,
        pressed: true,
    };
    let tilt = |dy, settings| {
        let events = vec![(30, click), (31, Event::MouseMoved { dx: 0.0, dy })];
        play_with(events, false, settings).1
    };
    let usual = tilt(200.0, Settings::default());
    assert!(difference(&usual, &tilt(-200.0, Settings::default())) > 1000);
    let inverted = tilt(-200.0, chosen("invert-mouse", Value::Switch(true)));
    assert_eq!(difference(&usual, &inverted), 0);
    let wide = tilt(200.0, chosen("field-of-view", Value::Number(90.0)));
    assert!(difference(&usual, &wide) > 1000);
    // Only the crosshair grows, as far as the small picture lets it.
    let large = tilt(200.0, chosen("text-size", Value::Number(2.0)));
    assert!(difference(&usual, &large) < 1000);
}

#[test]
fn keys_move_the_player_until_released_or_unfocused() {
    let key = |pressed| Event::Key {
        key: Key::Letter('W'),
        pressed,
    };
    let x = |events| {
        play(events, false)
            .0
            .session()
            .unwrap()
            .player()
            .unwrap()
            .position
            .x
    };
    let still = x(vec![]);
    let short = x(vec![(20, key(true)), (30, key(false))]);
    let unfocused = x(vec![(20, key(true)), (30, Event::FocusLost)]);
    let long = x(vec![(20, key(true))]);
    assert!(still < short && short < long, "{still} {short} {long}");
    assert_eq!(short, unfocused);
}

/// Pushes it so far in frame 20, and lets go in frame 40.
fn push(stick: ControllerStick, x: f32, y: f32) -> Vec<(u32, Event)> {
    let at = |x, y| Event::ControllerStick { stick, x, y };
    vec![(20, at(x, y)), (40, at(0.0, 0.0))]
}

#[test]
fn the_left_stick_walks_as_fast_as_it_is_pushed() {
    let at = |events| {
        let client = play(events, false).0;
        client.session().unwrap().player().unwrap().position
    };
    let still = at(vec![]);
    let by_stick = |x, y| at(push(ControllerStick::Left, x, y));
    let by_key = |key| {
        let event = |pressed| Event::Key { key, pressed };
        at(vec![(20, event(true)), (40, event(false))])
    };
    for (key, x, y) in [
        ('W', 0.0, -1.0),
        ('S', 0.0, 1.0),
        ('A', -1.0, 0.0),
        ('D', 1.0, 0.0),
    ] {
        assert_eq!(by_stick(x, y), by_key(Key::Letter(key)), "{key}");
    }
    let fast = by_stick(0.0, -1.0).distance(still);
    let slow = by_stick(0.0, -0.4).distance(still);
    assert!(0.1 < slow && slow < 0.6 * fast, "{slow} {fast}");
}

#[test]
fn the_right_stick_looks_around_as_the_player_likes() {
    let picture = |x, y, settings| {
        let events = push(ControllerStick::Right, x, y);
        play_with(events, false, settings).1
    };
    let usual = picture(0.5, 0.0, Settings::default());
    let still = picture(0.0, 0.0, Settings::default());
    assert!(difference(&usual, &still) > 1000);
    let fast = chosen("controller-sensitivity", Value::Number(9.0));
    assert!(difference(&usual, &picture(0.5, 0.0, fast)) > 1000);

    let down = picture(0.0, 0.5, Settings::default());
    let inverted = chosen("invert-controller", Value::Switch(true));
    assert!(difference(&down, &still) > 1000);
    assert_eq!(difference(&down, &picture(0.0, -0.5, inverted)), 0);
}

#[test]
fn the_window_can_change_size() {
    let resize = Event::Resized {
        width: 100,
        height: 60,
    };
    let (_, picture) = play(vec![(40, resize)], false);
    assert_eq!((picture.width, picture.height), (100, 60));
}

#[test]
fn f3_shows_the_debug_view_and_hides_it() {
    let press = |frame| {
        let key = Key::Function(3);
        (frame, Event::Key { key, pressed: true })
    };
    let (_, without) = play(vec![], false);
    let (_, shown) = play(vec![press(40)], false);
    let (_, hidden) = play(vec![press(40), press(45), press(50), press(60)], false);
    assert_eq!(difference(&without, &hidden), 0);
    let changed = shown.rgba.as_chunks::<4>().0.iter().enumerate();
    let old = without.rgba.as_chunks::<4>().0;
    let changed: Vec<_> = changed.filter(|(i, p)| old[*i] != **p).collect();
    assert!(changed.len() > 500, "{} pixels changed", changed.len());
    // It stays in its corner.
    assert!(changed.iter().all(|(i, _)| i % 160 < 120 && i / 160 < 45));
}

/// Remembers its title.
#[derive(Default)]
struct TestWindow(String);

impl Window for TestWindow {
    fn target(&self) -> render_api::Target {
        render_api::Target::Offscreen {
            width: 160,
            height: 90,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, title: &str) {
        self.0 = title.into();
    }
    fn capture_mouse(&mut self, _: bool) {}
}

/// The game with a server inside, on a map of its own.
fn client_on(map: &'static str, assets: Assets) -> Client {
    let network = Network::default();
    let load = move || (map_text::parse(map.as_bytes()).unwrap(), 1);
    let (mut server, address) = local_server(
        &network,
        physics_classic::BACKEND,
        Default::default(),
        "test",
        load(),
        1,
    )
    .unwrap();
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics: physics_classic::BACKEND,
        load_map: Box::new(move |_| Ok(load())),
        assets,
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(audio_silent::Silent::default()),
        music: Default::default(),
        settings: Default::default(),
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| Default::default()),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })
    .unwrap();
    client
        .join(Connection {
            password: String::new(),
            transport: Box::new(network.endpoint()),
            server: address,
            companion: Some(Box::new(move |now| {
                server.update(now);
                server.next_tick()
            })),
            item_scripts: Default::default(),
        })
        .unwrap();
    client
}

/// Frames of real screens come a little early or late, and some take twice as long.
#[test]
fn nobody_who_plays_alone_is_corrected_on_a_lift_when_frames_are_uneven() {
    let map = "isotope-map 1\nspawn at 0 0 0.2\nbox min -9 -9 -1 max 9 9 0 texture a\n\
        entity lift name lift move \"0 0 8\" speed 2 wait 0\n\
        box min -2 -2 0 max 2 2 0.2 texture a entity lift";
    let mut client = client_on(map, Assets::new(vec![], Default::default(), None));
    let mut window = TestWindow::default();
    client.start(&mut window).unwrap();
    while client.is_loading() || client.session().unwrap().player().is_none() {
        client.frame(&mut window, Duration::ZERO).unwrap();
    }
    let (mut time, mut highest) = (0, 0.0f32);
    for frame in 1..600 {
        time += if frame % 47 == 0 { 33_334 } else { 16_687 };
        let now = Duration::from_micros(time + frame * 7919 % 4000);
        client.frame(&mut window, now).unwrap();
        let session = client.session().unwrap();
        highest = highest.max(session.player().unwrap().position.z);
        let corrections = session.health().unwrap().corrections;
        assert_eq!(corrections, 0.0, "frame {frame}, {highest} m high");
    }
    assert!(highest > 7.0, "{highest}");
}

#[test]
fn a_map_that_loads_slowly_can_be_joined() {
    /// The time of the client and the server, in milliseconds.
    static CLOCK: AtomicU64 = AtomicU64::new(0);
    static FRAMES: OnceLock<ThreadId> = OnceLock::new();
    const SLOW: u64 = 15_000;
    /// Longer than the server waits for a silent client.
    fn slow(_: &[u8]) -> Result<Texture, Mistake> {
        let done = CLOCK.load(Ordering::Relaxed) + SLOW;
        if FRAMES.get() == Some(&thread::current().id()) {
            // No frame can pass before this returns, only time.
            CLOCK.store(done, Ordering::Relaxed);
        }
        while CLOCK.load(Ordering::Relaxed) < done {
            thread::sleep(Duration::from_millis(1));
        }
        Texture::new(1, 1, vec![255; 4])
    }
    FRAMES.set(thread::current().id()).unwrap();
    let mut importers = Importers::default();
    importers
        .add(Importer::new("slow", 1, &["png"], slow))
        .unwrap();
    let source = Embedded(&[("textures/slow.png", b"")]);
    let map = "isotope-map 1\nambient 255 255 255\nspawn at 0 0 0\n\
        box min -9 -9 -1 max 9 9 0 texture planks\nbox min 2 -9 0 max 3 9 9 texture slow";
    let mut client = client_on(map, Assets::new(vec![Box::new(source)], importers, None));

    let mut window = TestWindow::default();
    client.start(&mut window).unwrap();
    while CLOCK.load(Ordering::Relaxed) < SLOW + 1000 || client.is_loading() {
        let now = CLOCK.fetch_add(16, Ordering::Relaxed);
        client
            .frame(&mut window, Duration::from_millis(now))
            .unwrap();
    }
    assert!(client.session().unwrap().player().unwrap().on_ground);
    assert_eq!(client.stands_on(), Some("wood"));
    let picture = client.capture().unwrap().unwrap();
    assert_eq!(picture.rgba[..4], [255; 4], "the wall fills the view");
}

/// Opens a map whose two textures this importer reads, until it is loading.
fn loading_client(import: fn(&[u8]) -> Result<Texture, Mistake>) -> (Client, TestWindow) {
    let mut importers = Importers::default();
    importers
        .add(Importer::new("test", 1, &["png"], import))
        .unwrap();
    let source = Embedded(&[("textures/a.png", b""), ("textures/b.png", b"")]);
    let map = "isotope-map 1\nspawn at 0 0 0\nbox min -9 -9 -1 max 9 9 0 texture a\n\
        box min 2 -9 0 max 3 9 9 texture b";
    let mut client = client_on(map, Assets::new(vec![Box::new(source)], importers, None));
    let mut window = TestWindow::default();
    client.start(&mut window).unwrap();
    for frame in 0.. {
        let now = Duration::from_millis(16 * frame);
        client.frame(&mut window, now).unwrap();
        if client.is_loading() {
            break;
        }
    }
    (client, window)
}

#[test]
fn loading_stops_when_the_game_is_left() {
    static READ: AtomicU64 = AtomicU64::new(0);
    static LEFT: Mutex<()> = Mutex::new(());
    static THREAD: Mutex<Weak<()>> = Mutex::new(Weak::new());
    thread_local!(static RUNS: Arc<()> = Arc::default());
    let left = LEFT.lock().unwrap();
    let (mut client, mut window) = loading_client(|_| {
        *THREAD.lock().unwrap() = RUNS.with(Arc::downgrade);
        READ.fetch_add(1, Ordering::Relaxed);
        drop(LEFT.lock());
        Err("not a picture".into())
    });
    while READ.load(Ordering::Relaxed) == 0 {
        thread::yield_now();
    }
    // Closing the window does not wait for the thread.
    let closed = client.event(&mut window, Event::CloseRequested);
    assert_eq!(closed.unwrap(), Flow::Exit);
    drop(client);
    drop(left);
    while THREAD.lock().unwrap().strong_count() > 0 {
        thread::yield_now();
    }
    assert_eq!(READ.load(Ordering::Relaxed), 1, "the second is not read");
}

#[test]
fn a_panic_while_loading_ends_the_game_with_an_error() {
    static SHOWN: Mutex<()> = Mutex::new(());
    let shown = SHOWN.lock().unwrap();
    let (mut client, mut window) = loading_client(|_| {
        // Otherwise it could fail within the frame that starts it.
        drop(SHOWN.lock());
        panic!("a mistake in an importer")
    });
    drop(shown);
    let error = loop {
        if let Err(error) = client.frame(&mut window, Duration::from_secs(1)) {
            break error;
        }
        assert!(client.is_loading());
        thread::yield_now();
    };
    assert_eq!(error.to_string(), "preparing the map failed");
}

/// The light of this map takes about a second here.
#[test]
fn loading_shows_its_progress_while_frames_go_on() {
    let mut map = String::from("isotope-map 1\nspawn at 0 0 20\n");
    for i in 0..400 {
        let (x, y) = (i % 20 * 2, i / 20 * 2);
        map += &format!(
            "box min {x} {y} 0 max {} {} 1 texture metal\n",
            x + 1,
            y + 1
        );
    }
    for i in 0..60 {
        map += &format!("light at {} {} 4 radius 30\n", i % 10 * 4, i / 10 * 6);
    }
    let mut client = client_on(map.leak(), Assets::new(vec![], Default::default(), None));
    let mut window = TestWindow::default();
    client.start(&mut window).unwrap();
    let mut seen = Vec::new();
    for frame in 0.. {
        let now = Duration::from_millis(frame);
        client.frame(&mut window, now).unwrap();
        if client.is_loading() {
            let percent = window.0.strip_prefix("Isotope - loading ").unwrap();
            let percent: u32 = percent.strip_suffix('%').unwrap().parse().unwrap();
            let picture = client.capture().unwrap().unwrap();
            // The filled part of the bar is the only thing that is not gray.
            let pixels = picture.rgba.as_chunks::<4>().0;
            let filled = pixels.iter().filter(|[r, _, b, _]| r != b).count();
            if seen.last() != Some(&(percent, filled)) {
                seen.push((percent, filled));
            }
        } else if !seen.is_empty() {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    assert!(seen.is_sorted(), "{seen:?}");
    // Textures end at 20%, so the light is being calculated between these.
    let light = seen
        .iter()
        .filter(|(percent, _)| (21..100).contains(percent));
    assert!(light.count() > 5, "{seen:?}");
    assert!(seen.last().unwrap().1 > seen[0].1 + 50, "{seen:?}");
    assert_eq!(window.0, "Isotope - click to look around");
}
