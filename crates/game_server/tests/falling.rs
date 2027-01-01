// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who go limp and get up again, and bodies left behind, with the packets that tell
//! of them.

use assets::{Assets, Embedded, Importers};
use game_server::{Config, Server};
use game_shared::protocol::*;
use hitboxes::Body;
use map_visibility::Visibility;
use net_api::{MAX_DATAGRAM, MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PlayerState};
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use world::{Arrival, EntityType, EntityTypes, PlayerId, Trace, Vec3, World};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// A floor with a wall around it.
const FIELD: &str = "isotope-map 1
box min -20 -20 -1 max 20 20 0 texture a
box min -20 -20 0 max -19 20 4 texture a
box min 19 -20 0 max 20 20 4 texture a
box min -19 -20 0 max 19 -19 4 texture a
box min -19 19 0 max 19 20 4 texture a
entity host name host
";
const TWO: &str = "spawn at 0 0 0 facing 0\nspawn at 4 0 0 facing 180\n";

const A: PlayerId = PlayerId::from_bits(1);
const B: PlayerId = PlayerId::from_bits(2);

/// The default player, whose ragdoll has many parts.
fn body() -> Arc<Body> {
    static BODY: OnceLock<Arc<Body>> = OnceLock::new();
    let load = || {
        const PLAYER: &[u8] = include_bytes!("../../../test-files/models/player.glb");
        const BOXES: &[u8] = include_bytes!("../../../test-files/models/player.hitboxes.toml");
        let modules: [&dyn modules::Module; 2] = [&texture_png::PngModule, &model_gltf::GltfModule];
        let importers: Importers = modules::assemble(&modules).unwrap().take().unwrap();
        const FILES: &[(&str, &[u8])] = &[
            ("models/player.glb", PLAYER),
            ("models/player.hitboxes.toml", BOXES),
        ];
        let files = vec![Box::new(Embedded(FILES)) as _];
        let body = Body::load(&Assets::new(files, importers, None));
        assert!(body.part_count() > 8);
        Arc::new(body)
    };
    Arc::clone(BODY.get_or_init(load))
}

type Deed = Box<dyn FnMut(&mut World) + Send>;

struct Client {
    endpoint: Endpoint,
    session: u64,
    last: u32,
    command: Command,
    snapshot: Option<Snapshot>,
    /// What the packets say: which bodies there are, and the last of each.
    all: (u32, u64),
    bodies: BTreeMap<u8, (u32, SeenBody)>,
    /// Of packets with bodies, as they are on the way.
    bytes: usize,
}

impl Client {
    fn you(&self) -> PlayerState {
        self.snapshot.as_ref().unwrap().you
    }

    fn has_fallen(&self) -> bool {
        self.snapshot.as_ref().unwrap().fallen
    }

    fn seen(&self) -> Vec<&SeenBody> {
        let bodies = self.bodies.iter();
        let there = bodies.filter(|(number, _)| self.all.1 & 1 << **number != 0);
        there.map(|(_, (_, body))| body).collect()
    }
}

struct Game {
    server: Server,
    address: SocketAddr,
    network: Network,
    now: Duration,
    clients: Vec<Client>,
    deeds: Arc<Mutex<Vec<Deed>>>,
}

impl Game {
    fn new(map: &str, players: usize, falls: bool) -> Self {
        Self::prepared(map, players, falls, |_| {})
    }

    fn prepared(map: &str, players: usize, falls: bool, prepare: impl FnOnce(&mut Server)) -> Self {
        let map = map_text::parse(map.as_bytes()).unwrap();
        let modules: [&dyn modules::Module; 2] =
            [&mechanisms::MechanismsModule, &pushables::PushablesModule];
        let mut entity_types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
        let deeds = Arc::<Mutex<Vec<Deed>>>::default();
        let to_do = deeds.clone();
        let host = EntityType::new("host", "").logic(move |world, _| {
            for mut deed in to_do.lock().unwrap().drain(..) {
                deed(world);
            }
            Ok(())
        });
        entity_types.register(host).unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: MAX_PLAYERS,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        server.set_player_body(body());
        if falls {
            server.let_fall(rigid_small::BACKEND, &map);
        }
        prepare(&mut server);
        let mut game = Self {
            server,
            address,
            network,
            now: Duration::ZERO,
            clients: Vec::new(),
            deeds,
        };
        for _ in 0..players {
            game.join();
        }
        game
    }

    fn join(&mut self) {
        let mut endpoint = self.network.endpoint();
        let mut packet = ToServer::Hello { nonce: 1 };
        loop {
            endpoint.send(self.address, &packet.encode()).unwrap();
            self.step(1);
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join {
                            nonce,
                            token,
                            password: String::new(),
                            name: None,
                            previous: None,
                        };
                    }
                    ToClient::Welcome { session, yaw, .. } => {
                        self.clients.push(Client {
                            endpoint,
                            session,
                            last: 0,
                            command: Command {
                                yaw,
                                ..Command::default()
                            },
                            snapshot: None,
                            all: (0, 0),
                            bodies: BTreeMap::new(),
                            bytes: 0,
                        });
                        return;
                    }
                    _ => {}
                }
            }
        }
    }

    /// Everyone goes on with their command.
    fn step(&mut self, ticks: u32) {
        for _ in 0..ticks {
            for client in &mut self.clients {
                client.last += 1;
                let seen = client.snapshot.as_ref().map_or(0, |last| last.tick);
                let input = ToServer::Input {
                    session: client.session,
                    // So every snapshot has everything.
                    seen: 0,
                    last: client.last,
                    commands: vec![Given {
                        command: client.command,
                        view: Moment::new(f64::from(seen) / 60.0),
                        actions: 0,
                    }],
                };
                client.endpoint.send(self.address, &input.encode()).unwrap();
            }
            self.now += TICK;
            self.server.update(self.now);
            for client in &mut self.clients {
                client.receive();
            }
        }
    }

    /// Does this in the next step of the world.
    fn act(&mut self, deed: impl FnOnce(&mut World) + Send + 'static) {
        let mut deed = Some(deed);
        let once = move |world: &mut World| {
            if let Some(deed) = deed.take() {
                deed(world);
            }
        };
        self.deeds.lock().unwrap().push(Box::new(once));
        self.step(1);
    }

    fn fall(&mut self, player: PlayerId, push: Vec3) {
        self.act(move |world| assert!(world.fall(player, push, None)));
    }

    fn ask<T: Send + 'static>(&mut self, ask: impl FnOnce(&mut World) -> T + Send + 'static) -> T {
        let answer = Arc::new(Mutex::new(None));
        let to = answer.clone();
        self.act(move |world| *to.lock().unwrap() = Some(ask(world)));
        answer.lock().unwrap().take().unwrap()
    }

    fn state(&self, player: PlayerId) -> PlayerState {
        self.server.world().player(player).unwrap().state
    }

    /// The middle of their body.
    fn lies(&self, player: PlayerId) -> Vec3 {
        self.server.world().fallen(player).unwrap()
    }
}

impl Client {
    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Snapshot { snapshot, .. } => self.snapshot = Some(snapshot),
                ToClient::Bodies {
                    tick, all, bodies, ..
                } => {
                    self.bytes += size + MAX_DATAGRAM - MAX_PACKET + 28;
                    self.all = (tick, all);
                    for body in bodies {
                        self.bodies.insert(body.number, (tick, body));
                    }
                }
                _ => {}
            }
        }
    }
}

const FORWARD: Command = Command {
    forward: 127,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

#[test]
fn who_falls_comes_to_rest_where_the_packets_say_and_gets_up_there() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.step(30);
    game.clients[0].command = FORWARD;
    game.step(20);
    let before = game.clients[0].you();
    assert!(before.velocity.x > 4.0, "{before:?}");
    game.fall(A, Vec3::new(0.0, 0.0, 2.0));
    assert!(game.server.world().fallen(A).is_some());
    game.step(2);
    for client in &game.clients {
        assert_eq!(client.seen().len(), 1);
    }
    assert!(game.clients[0].has_fallen() && !game.clients[1].has_fallen());
    assert_eq!(game.clients[0].seen()[0].of, Some(YOU));
    assert_eq!(game.clients[1].seen()[0].of, Some(0));
    // They keep their speed, and their keys move them no more.
    game.step(600);
    let you = game.clients[0].you();
    assert!(you.ducked && !you.on_ground);
    let middle = game.lies(A);
    assert!((0.05..0.4).contains(&middle.z), "{middle}");
    assert!(
        (0.5..5.0).contains(&(middle.x - before.position.x)),
        "{middle}"
    );
    assert!((you.position - middle + Vec3::Z * 0.15).length() < 1e-4);
    assert!(you.velocity.length() < 0.01, "{you:?}");
    // What the last packets say is exactly where the server has them.
    let figures: Vec<_> = game.server.figures().collect();
    let limp = figures[0].1.limp.as_ref().unwrap();
    for client in &game.clients {
        let seen = client.seen()[0];
        let turns: Vec<_> = seen.turns.iter().map(|turn| turn.quat()).collect();
        let read = body().limp_from_turns(seen.position, &turns).unwrap();
        assert_eq!(read, **limp);
        assert!(read.position.distance(middle) < 0.01);
    }
    // At rest, they are told about once in a second.
    game.clients[1].bytes = 0;
    game.step(300);
    assert!(game.clients[1].bytes < 5 * 200, "{}", game.clients[1].bytes);

    game.clients[0].command = Command::default();
    game.act(|world| assert!(world.rise(A)));
    game.step(20);
    let risen = game.clients[0].you();
    assert!(!game.clients[0].has_fallen() && !risen.ducked && risen.on_ground);
    assert!(risen.position.distance(middle) < 1.3, "{risen:?}");
    assert!(game.clients.iter().all(|client| client.seen().is_empty()));
    game.clients[0].command = Command {
        yaw: 1.5,
        ..FORWARD
    };
    game.step(60);
    let way = game.clients[0].you().position - risen.position;
    assert!(way.y > 3.0, "{way}");
}

/// Two who run about among doors and boxes, and push each other.
fn run_about(falls: bool) -> Vec<PlayerState> {
    let map = format!(
        "{FIELD}{TWO}box min 2 -3 0 max 2.4 3 3 texture a entity lift
entity lift name lift move \"0 0 2\" speed 2 wait 0.2 touch true
entity pushable name crate
box min -2 -2 0 max -1 -1 1 texture a entity crate
"
    );
    let mut game = Game::new(&map, 2, falls);
    let mut states = Vec::new();
    for step in 0..900u32 {
        for (i, client) in game.clients.iter_mut().enumerate() {
            client.command = Command {
                forward: if step / 40 % 3 == 0 { -127 } else { 127 },
                side: (step / 25 % 3) as i8 * 60 - 60,
                yaw: (step as f32 * 0.02 * (i + 1) as f32).sin() * 3.0,
                jump: step % 70 < 5,
                duck: step % 200 > 170,
                ..Command::default()
            };
        }
        if step % 50 == 7 {
            game.act(|world| assert!(world.push_player(B, Vec3::new(3.0, -2.0, 4.0))));
        } else {
            game.step(1);
        }
        states.extend(
            game.clients
                .iter()
                .filter_map(|c| Some(c.snapshot.as_ref()?.you)),
        );
    }
    states
}

#[test]
fn whoever_does_not_fall_moves_exactly_as_in_a_game_where_nobody_can() {
    let states = run_about(false);
    assert!(states.len() > 1700);
    assert!(states == run_about(true));
}

#[test]
fn who_lies_there_is_in_nobodys_way() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.fall(B, Vec3::ZERO);
    game.step(300);
    let lies = game.lies(B);
    game.clients[0].command = FORWARD;
    let mut heights = 0.0f32;
    for _ in 0..90 {
        game.step(1);
        heights = heights.max(game.clients[0].you().position.z);
    }
    let you = game.clients[0].you().position;
    assert!(you.x > lies.x + 2.0 && heights < 0.05, "{you} {heights}");
    // Not in the way of who starts there either.
    assert!(game.lies(B).distance(lies) < 0.01);
}

#[test]
fn a_door_closes_on_who_lies_there_and_pushes_them() {
    let map = format!(
        "{FIELD}spawn at 0 0 0 facing 0
entity door name door move \"3 0 0\" speed 2 wait -1
box min -5 -2 0 max -4 2 3 texture a entity door
"
    );
    let mut game = Game::new(&map, 1, true);
    let open = |world: &mut World| {
        let door = world.find("door").next().unwrap();
        world.activate(door).unwrap();
    };
    game.act(|world| {
        let feet = Vec3::new(-2.0, 0.0, 0.01);
        let arrival = Arrival {
            feet,
            yaw: None,
            keeps_speed: false,
        };
        assert!(world.put_player(A, arrival) && world.fall(A, Vec3::ZERO, None));
    });
    game.step(240);
    let before = game.lies(A);
    game.act(open);
    game.step(240);
    let bounds = game.ask(|world| {
        let door = world.find("door").next().unwrap();
        world.bounds(door).unwrap()
    });
    assert!((bounds.max.x + 1.0).abs() < 0.01, "{bounds:?}");
    let after = game.lies(A);
    assert!(
        after.x > before.x + 0.3 && after.x > -1.1,
        "{before} {after}"
    );
}

#[test]
fn bodies_left_behind_go_after_their_time_and_the_oldest_makes_room() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    let leave = |seconds| {
        move |world: &mut World| {
            assert!(world.leave_body(A, seconds, Vec3::X, None));
            assert_eq!(world.fallen(A), None);
        }
    };
    game.act(leave(2.0));
    game.step(100);
    assert!(!game.clients[0].has_fallen());
    for client in &game.clients {
        assert_eq!(
            client.seen().iter().map(|b| b.of).collect::<Vec<_>>(),
            [None]
        );
    }
    game.step(30);
    assert!(game.clients.iter().all(|client| client.seen().is_empty()));

    for _ in 0..16 {
        game.act(leave(60.0));
        game.step(7);
    }
    let began = |game: &Game| -> Vec<u32> {
        let mut began: Vec<_> = game.clients[1].seen().iter().map(|b| b.began).collect();
        began.sort();
        began
    };
    let before = began(&game);
    assert_eq!(before.len(), 16);
    game.act(leave(60.0));
    game.step(5);
    let after = began(&game);
    assert_eq!(after.len(), 16);
    assert_eq!(after[..15], before[1..]);
}

#[test]
fn a_body_stays_where_its_player_was_who_is_somewhere_else_from_now_on() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.step(30);
    let to = |x| Arrival {
        feet: Vec3::new(x, 8.0, 0.0),
        yaw: Some(2.0),
        keeps_speed: false,
    };
    game.act(move |world| {
        assert!(world.leave_body(A, 60.0, Vec3::ZERO, None));
        assert!(world.put_player(A, to(-8.0)));
    });
    game.act(move |world| {
        assert!(world.put_player(A, to(8.0)));
        assert!(world.leave_body(A, 60.0, Vec3::ZERO, None));
    });
    game.step(2);
    let seen = game.clients[1].seen();
    let mut places: Vec<_> = seen.iter().map(|b| b.position.truncate()).collect();
    places.sort_by(|a, b| a.x.total_cmp(&b.x));
    assert!(places[0].length() < 1.0, "{places:?}");
    assert!(
        (places[1] - to(8.0).feet.truncate()).length() < 1.0,
        "{places:?}"
    );
}

#[test]
fn a_body_can_be_left_behind_while_everyone_lies_and_all_bodies_are_there() {
    let spawns: String = (0..MAX_PLAYERS as i32)
        .map(|i| format!("spawn at {} {} 0\n", (i % 8) * 4 - 14, (i / 8) * 4 - 6))
        .collect();
    let mut game = Game::new(&format!("{FIELD}{spawns}"), MAX_PLAYERS, true);
    for _ in 0..16 {
        game.act(|world| assert!(world.leave_body(A, 60.0, Vec3::ZERO, None)));
    }
    for i in 0..MAX_PLAYERS as u64 {
        game.fall(PlayerId::from_bits(i + 1), Vec3::ZERO);
    }
    let newest = |game: &Game| {
        let seen = game.clients[0].seen();
        let left = seen.iter().filter(|body| body.of.is_none());
        left.map(|body| body.began).max()
    };
    game.step(20);
    assert_eq!(game.clients[0].seen().len(), MAX_BODIES);
    let before = newest(&game);
    game.act(|world| assert!(world.leave_body(A, 60.0, Vec3::ZERO, None)));
    game.step(20);
    assert_eq!(game.clients[0].seen().len(), MAX_BODIES);
    assert!(newest(&game) > before);
}

#[test]
fn a_line_finds_who_lies_where_they_lie_and_not_where_they_stood() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.step(30);
    let sees = |game: &mut Game, to: Vec3| -> Option<Trace> {
        game.ask(move |world| {
            let eye = world.player(A).unwrap().state.eye();
            world.trace_as_seen_by(A, (to - eye) * 1.05)
        })
    };
    let chest = Vec3::new(4.0, 0.0, 1.2);
    let is_b = |hit: Option<Trace>| hit.is_some_and(|hit| hit.player == Some(B));
    assert!(is_b(sees(&mut game, chest)));
    game.fall(B, Vec3::new(0.0, 6.0, 1.0));
    // At this moment, the first player has not seen it yet.
    assert!(is_b(sees(&mut game, chest)));
    game.step(300);
    assert!(!is_b(sees(&mut game, chest)));
    let lies = game.lies(B);
    assert!(lies.y > 0.5, "{lies}");
    assert!(is_b(sees(&mut game, lies)));
    assert!(!is_b(sees(&mut game, lies + Vec3::Z)));
    let from = lies + Vec3::Z * 2.0;
    let hit = game.server.trace_players(from, lies, None).unwrap();
    assert_eq!(hit.player, B);
}

/// Two closed rooms.
const ROOMS: &str = "isotope-map 1
box min -1 -1 -1 max 15 5 0 texture a
box min -1 -1 4 max 15 5 5 texture a
box min -1 -1 0 max 0 5 4 texture a
box min 14 -1 0 max 15 5 4 texture a
box min 0 -1 0 max 14 0 4 texture a
box min 0 4 0 max 14 5 4 texture a
box min 6 0 0 max 8 4 4 texture a
entity host name host
spawn at 2 2 0\nspawn at 11.5 2 0\n";

#[test]
fn nobody_is_told_of_who_lies_behind_a_wall() {
    let map = map_text::parse(ROOMS.as_bytes()).unwrap();
    let hide = |server: &mut Server| server.hide_unseen(Visibility::new(&map, &[]), 0.0);
    let mut game = Game::prepared(ROOMS, 2, true, hide);
    game.step(60);
    game.fall(B, Vec3::ZERO);
    game.step(240);
    assert!(game.clients[0].bodies.is_empty());
    assert_eq!(game.clients[1].seen().len(), 1);
    // In the same room, they are.
    game.act(|world| {
        let arrival = Arrival {
            feet: Vec3::new(3.5, 2.0, 0.01),
            yaw: None,
            keeps_speed: false,
        };
        assert!(world.put_player(B, arrival) && world.fall(B, Vec3::ZERO, None));
    });
    game.step(4);
    assert_eq!(game.clients[0].seen()[0].of, Some(1));
}

#[test]
fn a_saved_game_goes_on_with_all_bodies() {
    let map = format!("{FIELD}{TWO}");
    let mut game = Game::new(&map, 1, true);
    game.act(|world| assert!(world.leave_body(A, 4.0, Vec3::X * 3.0, None)));
    game.step(20);
    game.fall(A, Vec3::new(4.0, 1.0, 3.0));
    game.step(10);
    let saved = game.server.save().unwrap();

    let restored = |falls| {
        let restore = |server: &mut Server| server.restore(&saved).unwrap();
        Game::prepared(&map, 1, falls, restore)
    };
    let mut later = restored(true);
    assert!(
        later
            .server
            .world()
            .fallen(later.server.world().players()[0].id)
            .is_some()
    );
    for game in [&mut game, &mut later] {
        game.step(190);
        let both: Vec<_> = game.clients[0].seen().iter().map(|b| b.of).collect();
        assert_eq!(both.len(), 2, "{both:?}");
        // The first one has had its time.
        game.step(25);
        let left: Vec<_> = game.clients[0].seen().iter().map(|b| b.of).collect();
        assert_eq!(left, [Some(YOU)]);
        game.step(300);
    }
    let [a, b] = [game.lies(A), later.lies(A)];
    assert!(a.distance(b) < 0.3, "{a} {b}");
    later.act(|world| assert!(world.rise(A)));

    // Exactly the same can be saved again, and nothing that is cut off or wrong is taken.
    let mut again = Game::new(&map, 0, true);
    again.server.restore(&saved).unwrap();
    assert!(again.server.save().unwrap() == saved);
    for length in 0..saved.len() {
        let mut new = Game::new(&map, 0, true);
        assert!(new.server.restore(&saved[..length]).is_err());
    }
    // Nobody can pull a body apart in a save.
    game.step(2);
    let saved = game.server.save().unwrap();
    let first = game.clients[0].seen()[0].position;
    let first = first.to_array().map(f32::to_le_bytes).concat();
    let first = saved.windows(12).position(|bytes| *bytes == first).unwrap();
    let mut apart = saved.clone();
    // Of the second part, after the 13 numbers of the first.
    let number = first + 13 * 4;
    apart[number..number + 4].copy_from_slice(&500f32.to_le_bytes());
    for (saved, falls) in [(saved, true), (apart, false)] {
        let mut new = Game::new(&map, 0, true);
        new.server.restore(&saved).unwrap();
        new.join();
        new.step(2);
        assert_eq!(new.clients[0].has_fallen(), falls);
    }
    // A program that lacks the simulation lets the player stand.
    let mut without = restored(false);
    without.step(30);
    let you = without.clients[0].you();
    assert!(!without.clients[0].has_fallen() && you.on_ground, "{you:?}");
}

#[test]
fn who_leaves_takes_their_body_along() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.fall(B, Vec3::ZERO);
    game.step(10);
    assert_eq!(game.clients[0].seen().len(), 1);
    let gone = game.clients.pop().unwrap();
    let session = gone.session;
    let mut endpoint = gone.endpoint;
    let bye = ToServer::Bye { session };
    endpoint.send(game.address, &bye.encode()).unwrap();
    game.step(10);
    assert_eq!(game.server.player_count(), 1);
    assert!(game.clients[0].seen().is_empty());
}

#[test]
fn with_another_model_everyone_lies_on() {
    let mut game = Game::new(&format!("{FIELD}{TWO}"), 2, true);
    game.fall(B, Vec3::ZERO);
    game.step(200);
    let before = game.lies(B);
    let parts = game.clients[0].seen()[0].turns.len();
    game.server.set_player_body(Body::default());
    game.step(100);
    let seen = game.clients[0].seen();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].turns.len() < parts);
    assert!(
        game.lies(B).distance(before) < 1.5,
        "{} {before}",
        game.lies(B)
    );
}

#[test]
fn who_falls_out_of_the_map_starts_again_and_other_bodies_are_gone() {
    let map = "isotope-map 1
box min -2 -2 -1 max 2 2 0 texture a
entity host name host
spawn at 0 0 0 facing 0\n";
    let mut game = Game::new(map, 1, true);
    game.act(|world| {
        assert!(world.leave_body(A, 600.0, Vec3::X * 15.0, None));
        assert!(world.fall(A, Vec3::Y * 15.0, None));
    });
    game.step(600);
    assert!(game.lies(A).z < -100.0);
    // 2000 metres at 40 metres a second.
    game.step(3000);
    assert_eq!(game.server.world().fallen(A), None);
    assert!(game.state(A).position.distance(Vec3::ZERO) < 0.1);
    assert!(!game.clients[0].has_fallen() && game.clients[0].seen().is_empty());
}

#[test]
fn a_body_floats_a_little_and_goes_with_the_water_and_a_lift() {
    let map = format!(
        "{FIELD}spawn at 0 0 0 facing 0
entity lift name lift move \"0 0 9\" speed 3 wait -1
box min -3 -3 0 max 3 3 0.2 texture a entity lift
water min 8 8 0 max 16 16 3.5 texture a current 0 1 0
"
    );
    let map = map.replace("spawn at 0 0 0", "spawn at 0 0 0.2");
    let mut game = Game::new(&map, 1, true);
    game.act(|world| {
        let lift = world.find("lift").next().unwrap();
        world.activate(lift).unwrap();
    });
    game.step(30);
    game.fall(A, Vec3::ZERO);
    game.step(20);
    // They rise with the lift from the start.
    let velocity = game.state(A).velocity;
    assert!(velocity.z > -2.0, "{velocity}");
    game.step(200);
    assert!(game.lies(A).z > 9.0, "{}", game.lies(A));

    game.act(|world| {
        let arrival = Arrival {
            feet: Vec3::new(12.0, 10.0, 1.5),
            yaw: None,
            keeps_speed: false,
        };
        assert!(world.put_player(A, arrival) && world.fall(A, Vec3::ZERO, None));
    });
    let start = game.lies(A);
    game.step(120);
    let by = game.lies(A) - start;
    assert!((-1.5..-0.1).contains(&by.z) && by.y > 1.0, "{by}");
}

/// How much it costs: `cargo test --release -p game_server --test falling -- --ignored
/// --nocapture`.
#[test]
#[ignore = "only measures"]
fn costs() {
    let spawns = (0..17).map(|i| format!("spawn at {} {} 0\n", i % 5 * 2, i / 5 * 2));
    let map = format!("{FIELD}{}", spawns.collect::<String>());
    for falling in [0, 1, 16u64] {
        for falls in [false, true] {
            if !falls && falling > 0 {
                continue;
            }
            let mut game = Game::new(&map, 17, falls);
            game.step(60);
            let mut fastest = [Duration::MAX; 180];
            let mut bytes = [0; 3];
            for round in 0..8 {
                game.act(move |world| {
                    for i in 0..falling {
                        let id = PlayerId::from_bits(i + 1);
                        let way = Vec3::new((i as f32).sin(), (i as f32).cos(), 1.0);
                        assert!(world.fall(id, way * 4.0, None));
                    }
                });
                for client in &mut game.clients {
                    client.bytes = 0;
                }
                for (tick, fastest) in fastest.iter_mut().enumerate() {
                    for client in &mut game.clients {
                        client.receive();
                    }
                    game.now += TICK;
                    let start = Instant::now();
                    game.server.update(game.now);
                    *fastest = start.elapsed().min(*fastest);
                    if tick % 60 == 59 && round == 0 {
                        game.clients[16].receive();
                        bytes[tick / 60] = std::mem::take(&mut game.clients[16].bytes);
                    }
                }
                // So that snapshots come at the same ticks in each round.
                game.step(401);
            }
            let average = fastest.iter().sum::<Duration>() / 180;
            let slowest = fastest.iter().max().unwrap();
            println!(
                "{falling} of 17 fall (module: {falls}): a tick needs {average:?} on average \
                 and at most {slowest:?}; bytes in each second for one viewer: {bytes:?}"
            );
        }
    }
}
