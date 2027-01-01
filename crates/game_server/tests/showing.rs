// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The shapes for debugging that a server sends, and to whom.

use debug_shapes::{AIM, Form, MAX_SHAPES, MAX_VIEWS, SCRIPTS, Shape, TRIGGERS};
use game_server::{Config, Server};
use game_shared::protocol::*;
use game_shared::{TICKS_PER_SECOND, tick_time};
use glam::Vec3;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::net::SocketAddr;
use std::time::Duration;
use world::{EntityType, EntityTypes};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const MAP: &str = r#"isotope-map 1
box min -90 -90 -1 max 90 90 0 texture a
spawn at -9 0 0
spawn at 0 0 0
entity zone name hall min "-10 -1 0" max "-8 1 2"
entity zone min "50 50 0" max "52 52 2"
entity zone name empty
entity drawer
"#;

struct Client {
    endpoint: Endpoint,
    session: u64,
    last: u32,
    command: Command,
    /// The tick, the number of packets and the shapes of each round.
    rounds: Vec<(u32, u8, Vec<Shape>)>,
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    tick: u32,
    clients: Vec<Client>,
}

impl Game {
    /// With one player at each spawn. This is the logic of the entity `drawer`.
    fn new(logic: fn(&mut world::World)) -> Self {
        let mut entity_types = EntityTypes::default();
        let zone = EntityType::new("zone", "")
            .property("min", Vec3::ZERO, "")
            .property("max", Vec3::ZERO, "");
        entity_types.register(zone).unwrap();
        let drawer = EntityType::new("drawer", "").logic(move |world, _| {
            logic(world);
            Ok(())
        });
        entity_types.register(drawer).unwrap();
        let config = Config {
            map: &map_text::parse(MAP.as_bytes()).unwrap(),
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 2,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        server.allow_cheats(true);
        let mut game = Self {
            network,
            server,
            address,
            tick: 0,
            clients: Vec::new(),
        };
        game.join();
        game.join();
        game
    }

    fn join(&mut self) {
        let mut client = Client {
            endpoint: self.network.endpoint(),
            session: 0,
            last: 0,
            command: Command::default(),
            rounds: Vec::new(),
        };
        let mut packet = ToServer::Hello { nonce: 1 };
        while client.session == 0 {
            let bytes = packet.encode();
            client.endpoint.send(self.address, &bytes).unwrap();
            self.step(1);
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = client.endpoint.receive(&mut buffer).unwrap() {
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
                    ToClient::Welcome { session, .. } => client.session = session,
                    _ => {}
                }
            }
        }
        self.clients.push(client);
    }

    /// Everyone goes on with their command, and sees the others a little in the past.
    fn step(&mut self, ticks: u32) {
        for _ in 0..ticks {
            for client in &mut self.clients {
                client.last += 1;
                let input = ToServer::Input {
                    session: client.session,
                    seen: 0,
                    last: client.last,
                    commands: vec![Given {
                        command: client.command,
                        view: Moment::new(tick_time(self.tick + 1) - 0.2),
                        actions: 0,
                    }],
                };
                client.endpoint.send(self.address, &input.encode()).unwrap();
            }
            self.server.update(TICK * self.tick);
            self.tick += 1;
            for client in &mut self.clients {
                client.receive();
            }
        }
    }

    fn show(&mut self, client: usize, views: &[&str]) {
        let client = &mut self.clients[client];
        let views = views.iter().map(|name| (*name).into()).collect();
        let packet = ToServer::Show {
            session: client.session,
            views,
        };
        let packet = packet.encode();
        client.endpoint.send(self.address, &packet).unwrap();
    }

    /// The next round that a player gets, or nothing if none comes.
    fn round(&mut self, client: usize) -> Option<Vec<Shape>> {
        self.clients[client].rounds.clear();
        self.step(TICKS_PER_SHAPES);
        let rounds = &mut self.clients[client].rounds;
        assert!(rounds.len() <= 1);
        rounds.pop().map(|(.., shapes)| shapes)
    }
}

impl Client {
    fn receive(&mut self) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            if let ToClient::Shapes {
                session,
                tick,
                part,
                parts,
                shapes,
            } = ToClient::decode(&buffer[..size]).unwrap()
            {
                assert_eq!(session, self.session);
                if part == 0 {
                    self.rounds.push((tick, parts, Vec::new()));
                }
                let round = self.rounds.last_mut().unwrap();
                assert_eq!((round.0, round.1), (tick, parts));
                round.2.extend(shapes);
            }
        }
    }
}

/// The text and the color of each label.
fn labels(shapes: &[Shape]) -> Vec<(&str, [u8; 3])> {
    let labels = shapes.iter().filter_map(|shape| match &shape.form {
        Form::Label { text, .. } => Some((text.as_str(), shape.color)),
        _ => None,
    });
    labels.collect()
}

fn draw_label(world: &mut world::World) {
    // Only between two rounds, which come every 6th tick.
    if world.steps() % 6 == 2 {
        let text = format!("step {}", world.steps());
        debug_shapes::draw(SCRIPTS, Shape::label(Vec3::ZERO, &text));
    }
}

#[test]
fn only_whoever_asks_gets_shapes_and_only_with_cheats() {
    let mut game = Game::new(draw_label);
    game.step(30);
    assert!(game.clients.iter().all(|client| client.rounds.is_empty()));
    game.show(0, &[SCRIPTS]);
    game.step(12);
    for _ in 0..3 {
        let round = game.round(0).unwrap();
        // One, and not those of the rounds before.
        assert_eq!(round.len(), 1);
        assert!(labels(&round)[0].0.starts_with("step "));
    }
    assert!(game.clients[1].rounds.is_empty());

    // Each gets their own views.
    game.show(1, &[TRIGGERS]);
    game.step(12);
    assert_eq!(labels(&game.round(0).unwrap()).len(), 1);
    let triggers = game.round(1).unwrap();
    let names: Vec<&str> = labels(&triggers).iter().map(|(text, _)| *text).collect();
    assert_eq!(names, ["zone hall", "zone"]);

    // One says so, and the other falls silent.
    game.show(1, &[]);
    game.step(6);
    assert_eq!(game.round(1), None);
    assert!(game.round(0).is_some());
    game.step(SHOW_SECONDS as u32 * TICKS_PER_SECOND);
    assert_eq!(game.round(0), None);

    game.show(0, &[SCRIPTS]);
    game.step(6);
    assert!(game.round(0).is_some());
    game.server.allow_cheats(false);
    game.step(6);
    assert_eq!(game.round(0), None);
    game.show(0, &[SCRIPTS]);
    game.step(6);
    assert_eq!(game.round(0), None);
    // Nor do they come back.
    game.server.allow_cheats(true);
    assert_eq!(game.round(0), None);
}

#[test]
fn an_area_changes_its_color_when_someone_is_in_it() {
    let mut game = Game::new(|_| {});
    game.show(0, &[TRIGGERS]);
    game.step(6);
    let round = game.round(0).unwrap();
    assert_eq!(round.len(), 4);
    let area = Shape::cuboid(Vec3::new(-10.0, -1.0, 0.0), Vec3::new(-8.0, 1.0, 2.0));
    assert!(round.iter().any(|shape| shape.form == area.form));
    let [(_, entered), (_, empty)] = labels(&round)[..] else {
        panic!("{round:?}");
    };
    assert_ne!(entered, empty);
    game.clients[0].command.side = 127;
    game.show(0, &[TRIGGERS]);
    game.step(90);
    let round = game.round(0).unwrap();
    assert_eq!(labels(&round), [("zone hall", empty), ("zone", empty)]);
}

/// Along X from the eyes of the first player, in every step.
fn aim(world: &mut world::World) {
    if let Some(player) = world.players().first() {
        let (player, by) = (player.id, Vec3::X * 20.0);
        world.trace_as_seen_by(player, by);
    }
}

#[test]
fn a_line_shows_where_a_player_saw_the_others() {
    let mut game = Game::new(aim);
    game.show(0, &[AIM]);
    game.step(30);
    let round = game.round(0).unwrap();
    // One line, its end and its label, a box, and the three hitboxes of a simple figure.
    assert_eq!(round.len(), 7, "{round:?}");
    let [(part, hit)] = labels(&round)[..] else {
        panic!("{round:?}");
    };
    assert_eq!(part, "head");
    let boxes = |round: &[Shape]| -> Vec<(Vec3, Vec3, [u8; 3])> {
        let boxes = round.iter().filter_map(|shape| match shape.form {
            Form::Box { center, half, .. } => Some((center, half, shape.color)),
            _ => None,
        });
        boxes.collect()
    };
    let of_hit = boxes(&round).iter().filter(|b| b.2 == hit).count();
    assert_eq!(of_hit, 2, "{round:?}");
    assert!(round.iter().any(|shape| match shape.form {
        Form::Line { from, to } => from.x == -9.0 && (-0.3..0.0).contains(&to.x),
        _ => false,
    }));

    // Now the other one runs, and the line misses where they were 0.2 seconds ago.
    game.clients[1].command.side = 127;
    game.step(60);
    game.show(0, &[AIM]);
    let round = game.round(0).unwrap();
    assert_eq!(labels(&round)[0].0, "nothing");
    let found = boxes(&round);
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|b| b.2 != hit));
    let body = found.iter().max_by(|a, b| a.1.z.total_cmp(&b.1.z)).unwrap();
    let now = game.server.figures().nth(1).unwrap().1.position;
    let behind = (now - body.0).truncate().length();
    // 0.135 m in a tick, and up to 6 since the round.
    assert!((1.6..2.8).contains(&behind), "{behind}");
}

#[test]
fn thousands_of_shapes_stay_within_the_packets() {
    let mut game = Game::new(|world| {
        aim(world);
        // The nearest come last.
        for i in (0..2 * MAX_SHAPES).rev() {
            let place = Vec3::new(-9.0, i as f32 / 10.0, 1.8);
            debug_shapes::draw("many", Shape::sphere(place, 0.1));
        }
    });
    game.show(0, &["many", AIM]);
    game.step(6);
    let client = &mut game.clients[0];
    client.rounds.clear();
    game.step(TICKS_PER_SECOND);
    let rounds = &game.clients[0].rounds;
    assert_eq!(rounds.len() as u32, TICKS_PER_SECOND / TICKS_PER_SHAPES);
    for (_, parts, shapes) in rounds {
        assert_eq!(usize::from(*parts), MAX_SHAPE_PARTS);
        assert!(shapes.len() > 200);
        let spheres = shapes.iter().filter_map(|shape| match shape.form {
            Form::Sphere {
                center,
                radius: 0.1,
            } => Some(center.y),
            _ => None,
        });
        let spheres: Vec<f32> = spheres.collect();
        assert!(spheres.is_sorted());
    }
}

#[test]
fn many_views_and_packets_do_no_harm() {
    let mut game = Game::new(|_| {
        for view in ["a0", "b0", "b9"] {
            debug_shapes::draw(view, Shape::label(Vec3::ZERO, view));
        }
    });
    let views =
        |letter: &str| -> Vec<String> { (0..MAX_VIEWS).map(|i| format!("{letter}{i}")).collect() };
    let (first, second) = (views("a"), views("b"));
    let [first, second] =
        [&first, &second].map(|views| -> Vec<&str> { views.iter().map(String::as_str).collect() });
    game.show(1, &second);
    game.step(6);
    game.show(0, &first);
    game.step(6);
    // Whoever came first keeps theirs.
    let round = game.round(1).unwrap();
    assert_eq!(labels(&round).len(), 2);
    assert_eq!(game.round(0), Some(vec![]));
    game.show(1, &[]);
    game.step(6);
    assert_eq!(labels(&game.round(0).unwrap())[0].0, "a0");

    // A flood is cut off, so the last one doesn't count.
    for _ in 0..100 {
        game.show(1, &["b9"]);
    }
    game.show(1, &[]);
    game.step(6);
    assert!(game.round(1).is_some());
    assert_eq!(game.server.player_count(), 2);
}
