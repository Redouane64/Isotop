// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players far away who control something other than themselves.

mod common;

use common::LONG;
use game_client::session::Session;
use game_scripts::Times;
use game_server::{Config, Server};
use glam::Vec3;
use map_api::Map;
use map_visibility::Visibility;
use net_api::Network as _;
use physics_api::{Command, PlayerState};
use std::net::SocketAddr;
use std::time::Duration;
use world::{PlayerId, Value, World};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// A camera that runs along while its player wants to go forward. Whoever presses the use
/// key while nobody has it gets it, and then lets go of it the same way.
const CAMERA: &str = r#"
entity_type("camera", "Shows a room")
needs_shapes()
property("sees_itself", true, "Whether the view goes along")
state("uses", 0, "How often it was used")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
	local player = user(self)
	if player and player_controls(player) == self then
		player_control(player)
	end
end

function tick(self)
	local player = controller(self)
	if not player then
		for _, other in players() do
			if was_pressed(other, "take") then
				local at = if get(self, "sees_itself") then place(self) else nil
				player_control(other, self, at, vector.create(0, -1, 0), 60, 30)
			end
		end
	elseif was_pressed(player, "take") then
		remove(self)
	else
		local forward = player_wish(player)
		move_to(self, offset(self) + vector.create(forward * 0.05, 0, 0))
	end
end
"#;

/// Moves a little all the time.
const LEAF: &str = r#"
entity_type("leaf", "Moves in the wind")
needs_shapes()

function tick(self)
	move_to(self, vector.create(math.random() * 0.1, 0, 0))
end
"#;

/// Two rooms without a way between them. The camera hangs in the second one.
const MAP: &str = "isotope-map 1
box min -1 -1 -1 max 21 11 0 texture a
box min -1 -1 4 max 21 11 5 texture a
box min -1 -1 0 max 0 11 4 texture a
box min 20 -1 0 max 21 11 4 texture a
box min 0 -1 0 max 20 0 4 texture a
box min 0 10 0 max 20 11 4 texture a
box min 9 0 0 max 11 10 4 texture a
spawn at 4 5 0 facing 90
spawn at 16 5 0 facing 90
spawn at 4 2 0 facing 90
entity camera name camera sees_itself ";
const SHAPE: &str = "\nbox min 15 9 3 max 15.4 9.4 3.4 texture a entity camera";

const TAKE: &[&str] = &["take"];

struct Game {
    network: net_memory::Network,
    server: Server,
    address: SocketAddr,
    map: Map,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    fn new(sees_itself: bool, players: usize) -> Self {
        Self::on(&format!("{MAP}{sees_itself}{SHAPE}"), players)
    }

    fn on(map: &str, players: usize) -> Self {
        let map = map_text::parse(map.as_bytes()).unwrap();
        // 100 ms both ways, and some packets get lost.
        let network = net_memory::Network::with_faults(Duration::from_millis(100), 2);
        let (server, address) = serve(&network, &map);
        let mut game = Self {
            network,
            server,
            address,
            map,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for _ in 0..players {
            game.join();
        }
        game
    }

    fn join(&mut self) {
        let map = self.map.clone();
        let load = Box::new(move |_: &str| Ok((map.clone(), 1)));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, load);
        self.players.push(session.unwrap());
        self.play(1.5, &[], Command::default());
    }

    fn step(&mut self, held: &[&str], first: Command) {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
        for (i, player) in self.players.iter_mut().enumerate() {
            player.hold(if i == 0 { held } else { &[] });
            let command = if i == 0 { first } else { Command::default() };
            player.update(self.now, command).unwrap();
        }
    }

    /// The first player does this, and the others nothing.
    fn play(&mut self, seconds: f32, held: &[&str], first: Command) {
        for _ in 0..(seconds * 60.0) as u32 {
            self.step(held, first);
        }
    }

    /// The first player presses the key that gives them the camera.
    fn take(&mut self) {
        self.play(0.1, TAKE, Command::default());
        self.play(0.9, &[], Command::default());
        assert!(self.players[0].is_controlling());
    }

    fn world(&self) -> &World {
        self.server.world()
    }

    fn controller(&self) -> Option<PlayerId> {
        let camera = self.world().find("camera").next()?;
        self.world().controller(camera)
    }

    fn uses(&self) -> f64 {
        let camera = self.world().find("camera").next().unwrap();
        match self.world().value(camera, "uses").unwrap() {
            Value::Number(uses) => *uses,
            other => panic!("{other:?}"),
        }
    }

    fn state(&self) -> PlayerState {
        *self.players[0].player().unwrap()
    }
}

fn serve(network: &net_memory::Network, map: &Map) -> (Server, SocketAddr) {
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (entity_types, errors) =
        common::types(&[("camera.luau", CAMERA), ("leaf.luau", LEAF)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let transport = network.open(([127, 0, 0, 1], 0).into()).unwrap();
    let address = transport.address().unwrap();
    let config = Config {
        map,
        map_name: "test".into(),
        map_checksum: 1,
        max_players: 3,
        entity_types,
    };
    let mut server = Server::new(transport, physics_classic::BACKEND, config).unwrap();
    server.set_actions(["take".into()]);
    (server, address)
}

fn running() -> Command {
    Command {
        forward: 127,
        jump: true,
        ..Command::default()
    }
}

#[test]
fn whoever_controls_a_camera_stands_still_and_sees_from_it() {
    let mut game = Game::new(true, 2);
    game.play(0.5, &[], Command::default());
    let before = game.state();
    game.take();
    let first = game.players[0].controlled_camera(game.now).unwrap();
    assert!(first.distance(Vec3::new(15.2, 9.2, 3.2)) < 0.01, "{first}");
    // They run and jump in vain, but the camera goes along with their keys.
    let mut last = first;
    for tick in 0..90 {
        game.step(&[], running());
        let camera = game.players[0].controlled_camera(game.now).unwrap();
        let by = camera.x - last.x;
        // It comes late, and then never stops or jumps.
        assert!((-0.001..0.12).contains(&by), "{by} at {tick}");
        assert!(tick < 40 || by > 0.0, "{by} at {tick}");
        last = camera;
    }
    assert!(last.x > first.x + 2.0, "{last}");
    assert!(before.position.distance(game.state().position) < 1e-4);
    let server = &game.world().players()[0];
    assert!(before.position.distance(server.state.position) < 1e-4);

    // The use key reaches the camera, and the script then ends it.
    assert_eq!(game.uses(), 0.0);
    let using = Command {
        use_key: true,
        ..Command::default()
    };
    game.play(0.5, &[], using);
    assert_eq!((game.uses(), game.controller()), (1.0, None));
    assert!(!game.players[0].is_controlling());
    assert_eq!(game.players[0].controlled_camera(game.now), None);
    game.play(1.0, &[], running());
    let walked = before.position.distance(game.state().position);
    assert!(walked > 1.0, "{walked}");
}

/// Maps say `use false` for a camera that only a button or a script gives to players.
#[test]
fn whoever_controls_it_can_leave_where_nobody_can_use_it() {
    let using = Command {
        use_key: true,
        ..Command::default()
    };
    for (can_use, uses) in [(true, 1.0), (false, 0.0)] {
        // In front of the eyes of the first player.
        let shape = "box min 5 4.8 1.4 max 5.4 5.2 1.9 texture a entity camera";
        let mut game = Game::on(&format!("{MAP}true use {can_use}\n{shape}"), 1);
        game.play(0.2, &[], using);
        game.play(0.5, &[], Command::default());
        assert_eq!(game.uses(), uses, "use {can_use}");
        game.take();
        game.play(0.2, &[], using);
        game.play(0.5, &[], Command::default());
        assert_eq!((game.uses(), game.controller()), (uses + 1.0, None));
        assert!(!game.players[0].is_controlling());
    }
}

#[test]
fn the_look_begins_in_the_middle_and_stays_within_its_limits() {
    let mut game = Game::new(true, 1);
    let look = |degrees: f32, pitch: f32| Command {
        yaw: degrees.to_radians(),
        pitch,
        ..Command::default()
    };
    let yaw = |game: &Game| game.world().players()[0].yaw.to_degrees().rem_euclid(360.0);
    // Like a client, which turns along. What it was turned by stays.
    let mut turned = 0.0f32;
    let mut play = |game: &mut Game, seconds: f32, held: &[&str], degrees: f32, pitch| {
        for _ in 0..(seconds * 60.0) as u32 {
            game.step(held, look(degrees + turned, pitch));
            turned += game.players[0].take_turn(game.now).to_degrees();
        }
    };
    play(&mut game, 0.5, &[], 20.0, 0.0);
    play(&mut game, 0.1, TAKE, 20.0, 0.0);
    play(&mut game, 0.9, &[], 20.0, 0.0);
    assert!((yaw(&game) - 270.0).abs() < 0.1, "{}", yaw(&game));
    assert_eq!(game.players[0].take_pitch(1.0), 0.0);
    assert_eq!(game.players[0].take_pitch(1.0), 1.0);
    // 30 degrees to the left are allowed, and not 90, whatever the client says.
    play(&mut game, 0.5, &[], 50.0, 0.1);
    assert!((yaw(&game) - 300.0).abs() < 0.1, "{}", yaw(&game));
    play(&mut game, 0.5, &[], 110.0, 1.5);
    assert!((yaw(&game) - 330.0).abs() < 0.1, "{}", yaw(&game));
    let pitch = game.world().players()[0].pitch().to_degrees();
    assert!((pitch - 30.0).abs() < 0.1, "{pitch}");
    let (limited, pitch) = game.players[0].limit_look(0.0, -1.5);
    assert!((limited.to_degrees() - 330.0 + 360.0).rem_euclid(360.0) < 0.1);
    assert!((pitch.to_degrees() + 30.0).abs() < 0.1);

    // Once the camera is gone, they look where they did before.
    play(&mut game, 0.1, TAKE, 20.0, 0.0);
    play(&mut game, 0.9, &[], 20.0, 0.0);
    assert!(game.world().find("camera").next().is_none());
    assert!(!game.players[0].is_controlling());
    assert!((yaw(&game) - 20.0).abs() < 0.1, "{}", yaw(&game));
    assert_ne!(game.players[0].take_pitch(9.0), 9.0);
}

#[test]
fn commands_on_their_way_do_not_tilt_the_look_back() {
    let mut game = Game::new(true, 1);
    let mut command = Command {
        pitch: 0.4,
        ..Command::default()
    };
    // Like a client, which looks where it is told.
    let mut step = |game: &mut Game, held: &[&str]| {
        game.step(held, command);
        command.yaw += game.players[0].take_turn(game.now);
        command.pitch = game.players[0].take_pitch(command.pitch);
        game.world().players()[0].pitch()
    };
    for (pitch, before) in [(0.0, 0.4), (0.4, 0.0)] {
        for _ in 0..30 {
            step(&mut game, &[]);
        }
        let had = game.controller().is_some();
        let mut ticks_after = 0;
        for tick in 0..90 {
            let is = step(&mut game, if tick < 6 { TAKE } else { &[] });
            // The world hears of the look at the next tick.
            let changed = game.controller().is_some() != had;
            ticks_after += u32::from(changed);
            let wanted = if ticks_after > 1 { pitch } else { before };
            let close = (is - wanted).abs() < 0.001;
            assert!(close || ticks_after == 1, "{is}, not {wanted}, at {tick}");
        }
        assert!(ticks_after > 30);
    }
}

#[test]
fn a_camera_far_away_moves_smoothly_among_much_that_moves_nearby() {
    let mut map = format!("{MAP}true{SHAPE}");
    for leaf in 0..80 {
        let (x, y) = (1 + leaf % 8, 1 + leaf / 10);
        map += &format!(
            "\nentity leaf name leaf{leaf}
box min {x} {y} 3 max {x}.2 {y}.2 3.2 texture a entity leaf{leaf}"
        );
    }
    let mut game = Game::on(&map, 1);
    game.take();
    game.play(1.0, &[], running());
    let mut still = 0;
    let mut last = Vec3::ZERO;
    for tick in 0..60 {
        game.step(&[], running());
        let camera = game.players[0].controlled_camera(game.now).unwrap();
        still = if camera.x > last.x { 0 } else { still + 1 };
        // As long as a few lost packets.
        assert!(still < 8, "{still} at {tick}");
        last = camera;
    }
}

#[test]
fn only_one_player_has_it_until_they_leave() {
    let mut game = Game::new(false, 2);
    game.take();
    let first = game.controller().unwrap();
    assert_eq!(game.players[0].controlled_camera(game.now), None);
    // The second one wants it too.
    game.players.swap(0, 1);
    game.play(0.1, TAKE, Command::default());
    game.play(0.5, &[], Command::default());
    assert_eq!(game.controller(), Some(first));
    assert!(!game.players[0].is_controlling() && game.players[1].is_controlling());
    game.players[1].leave();
    game.players.truncate(1);
    game.play(0.3, &[], Command::default());
    assert_eq!(game.controller(), None);
    game.take();
    assert!(game.controller().is_some_and(|second| second != first));
}

#[test]
fn others_near_the_camera_are_seen() {
    let mut game = Game::new(true, 2);
    let visibility = Visibility::new(&game.map, &[]);
    game.server.hide_unseen(visibility, 0.0);
    game.play(1.5, &[], Command::default());
    assert_eq!(game.players[0].figures(game.now).len(), 0);
    game.take();
    assert_eq!(game.players[0].figures(game.now).len(), 1);
    assert_eq!(game.players[1].figures(game.now).len(), 0);
    let using = Command {
        use_key: true,
        ..Command::default()
    };
    game.play(1.5, &[], using);
    assert_eq!(game.players[0].figures(game.now).len(), 0);
}

#[test]
fn a_saved_game_goes_on_with_it() {
    let mut game = Game::new(true, 1);
    game.take();
    game.play(0.5, &[], running());
    game.play(1.5, &[], Command::default());
    let camera = game.players[0].controlled_camera(game.now).unwrap();
    let saved = game.server.save().unwrap();
    let (server, address) = serve(&game.network, &game.map);
    (game.server, game.address) = (server, address);
    game.server.restore(&saved).unwrap();
    assert_eq!(game.server.save().unwrap(), saved);
    game.players.clear();
    game.join();
    assert!(game.controller().is_some() && game.players[0].is_controlling());
    let now = game.players[0].controlled_camera(game.now).unwrap();
    assert!(now.distance(camera) < 0.001, "{now}, not {camera}");
    // Where a client looks, which knows the limits.
    let looking = Command {
        yaw: (-90.0f32).to_radians(),
        ..Command::default()
    };
    game.play(0.5, &[], looking);
    let using = Command {
        use_key: true,
        ..looking
    };
    game.play(0.5, &[], using);
    assert!(!game.players[0].is_controlling());
    // As at the spawn, before they took it.
    let yaw = game.world().players()[0].yaw.to_degrees().rem_euclid(360.0);
    assert!(
        (yaw - 0.0).abs() < 0.1 || (yaw - 360.0).abs() < 0.1,
        "{yaw}"
    );
}
