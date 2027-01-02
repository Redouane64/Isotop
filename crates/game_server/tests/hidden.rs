// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the packets for a player say about others behind walls.

use game_server::{Config, Server};
use game_shared::protocol::{
    Course, Given, Holder, MAX_CARRIED, MAX_PLAYERS, Moment, SeenOngoing, Snapshot, ToClient,
    ToServer, YOU,
};
use glam::Vec3;
use map_api::Map;
use map_visibility::Visibility;
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, Motion, Physics, PlayerState};
use std::net::SocketAddr;
use std::time::Duration;
use world::{Carrier, EntityType, EntityTypes, Item, OngoingSound, Owner, SoundArea};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// Four rooms of 4 metres in a row, with doorways at opposite sides, and spawns that each
/// test adds. No straight line leads through all three doorways.
const ROOMS: &str = "isotope-map 1
box min -0.5 -0.5 -0.5 max 18 4.5 0 texture floor
box min -0.5 -0.5 3 max 18 4.5 3.5 texture floor
box min -0.5 -0.5 0 max 0 4.5 3 texture wall
box min 17.5 -0.5 0 max 18 4.5 3 texture wall
box min 0 -0.5 0 max 17.5 0 3 texture wall
box min 0 4 0 max 17.5 4.5 3 texture wall
box min 4 0 0 max 4.5 3 3 texture wall
box min 4 3 2 max 4.5 4 3 texture wall
box min 8.5 1 0 max 9 4 3 texture window
box min 8.5 0 2 max 9 1 3 texture wall
box min 13 0 0 max 13.5 3 3 texture window
box min 13 3 2 max 13.5 4 3 texture wall
entity giver
entity pushable name crate carry true
box min 16.5 0.8 0 max 16.9 1.2 0.4 texture a entity crate
";
const FIRST_ROOM: &str = "spawn at 1.2 3.5 0 facing 0\n";
const LAST_ROOM: &str = "spawn at 15.5 1 0 facing 0\n";
const STAND: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

struct Client {
    endpoint: Endpoint,
    session: u64,
    last: u32,
    command: Command,
    snapshot: Option<Snapshot>,
    /// Who holds something, as the client was told last.
    holders: Vec<u8>,
    /// The sounds that go on, and the numbers of the areas with one, as told last.
    sounds: Vec<SeenOngoing>,
    areas: Vec<u32>,
}

impl Client {
    fn position(&self) -> Vec3 {
        self.snapshot.as_ref().unwrap().you.position
    }

    /// Whether any packet lately said that there is a player with this number.
    fn knows(&self, id: u8) -> bool {
        let snapshot = self.snapshot.as_ref().unwrap();
        let sees = snapshot.others.iter().any(|other| other.id == id);
        let holds = self.holders.contains(&id);
        let carries = snapshot.carried.iter().any(|(_, by)| *by == id);
        // Everyone here holds something.
        assert_eq!(sees, holds, "{snapshot:?}");
        assert!(sees || !carries, "{snapshot:?}");
        assert!(!snapshot.is_alone);
        sees
    }
}

struct Game {
    server: Server,
    address: SocketAddr,
    network: Network,
    now: Duration,
    clients: Vec<Client>,
}

impl Game {
    fn new(map: &Map, players: usize) -> Self {
        let modules: [&dyn modules::Module; 1] = [&pushables::PushablesModule];
        let mut entity_types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
        let giver = EntityType::new("giver", "").logic(|world, _| {
            let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
            for player in players {
                if world.held(player).is_none() {
                    world.hold(player, Item::new("lamp").ok());
                }
            }
            Ok(())
        });
        entity_types.register(giver).unwrap();
        // Everyone hums, in an area with an echo.
        let hummer = EntityType::new("hummer", "").logic(|world, id| {
            let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
            for player in players {
                let hum = OngoingSound::new("hum", 50.0, 1.0, 0.0).unwrap();
                world.set_ongoing(Owner::Player(player), Carrier::Player(player), hum)?;
            }
            let corners = [Vec3::ZERO, Vec3::splat(9.0)];
            let echo = SoundArea::new(corners, None, 1.0, 0.5, 1.0).unwrap();
            world.set_sound_area(id, Some(echo))
        });
        entity_types.register(hummer).unwrap();
        let config = Config {
            map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: MAX_PLAYERS,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let mut game = Self {
            server: Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap(),
            address,
            network,
            now: Duration::ZERO,
            clients: Vec::new(),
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
                    ToClient::Welcome { session, .. } => {
                        self.clients.push(Client {
                            endpoint,
                            session,
                            last: 0,
                            command: STAND,
                            snapshot: None,
                            holders: Vec::new(),
                            sounds: Vec::new(),
                            areas: Vec::new(),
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
                let input = ToServer::Input {
                    session: client.session,
                    // So every snapshot has everything.
                    seen: 0,
                    last: client.last,
                    commands: vec![Given {
                        command: client.command,
                        view: Moment::default(),
                        actions: 0,
                    }],
                };
                client.endpoint.send(self.address, &input.encode()).unwrap();
            }
            self.now += TICK;
            self.server.update(self.now);
            for client in &mut self.clients {
                let mut buffer = [0; MAX_PACKET];
                while let Some((size, _)) = client.endpoint.receive(&mut buffer).unwrap() {
                    match ToClient::decode(&buffer[..size]).unwrap() {
                        ToClient::Snapshot { snapshot, .. } => client.snapshot = Some(snapshot),
                        ToClient::Items { items, .. } => {
                            let others = items.iter().map(|(id, _)| *id);
                            client.holders = others.filter(|id| *id != YOU).collect();
                        }
                        ToClient::Ongoing { sounds, .. } => client.sounds = sounds,
                        ToClient::SoundAreas { areas, .. } => {
                            client.areas = areas.iter().map(|(number, _)| *number).collect();
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

fn map(spawns: &[&str]) -> Map {
    map_text::parse(format!("{ROOMS}{}", spawns.concat()).as_bytes()).unwrap()
}

/// `see_through` is what can be looked through, besides doorways.
fn visibility(map: &Map, see_through: &str) -> Visibility {
    let see_through = map.textures.iter().map(|name| name == see_through);
    Visibility::new(map, &see_through.collect::<Vec<_>>())
}

/// Whether a straight line leads from the eyes of one player to the body of another.
fn is_in_sight(physics: &dyn Physics, from: Vec3, to: Vec3) -> bool {
    let eye = PlayerState::at(from).eye();
    let body = PlayerState::at(to).bounds();
    let shares = [0.0, 0.5, 1.0];
    let points = shares.into_iter().flat_map(|x| {
        shares.into_iter().flat_map(move |y| {
            let heights = (0..=8).map(|z| z as f32 / 8.0);
            heights.map(move |z| body.min + (body.max - body.min) * Vec3::new(x, y, z))
        })
    });
    points
        .into_iter()
        .any(|point| physics.trace(eye, point - eye).is_none())
}

#[test]
fn a_player_behind_walls_is_in_no_packet_until_a_moment_before_they_can_be_seen() {
    let map = map(&[FIRST_ROOM, LAST_ROOM]);
    let physics = (physics_classic::BACKEND.create)(&map);
    let mut game = Game::new(&map, 2);
    game.server.hide_unseen(visibility(&map, ""), 0.0);
    // The other one takes the crate.
    let at_crate = Command {
        pitch: -0.87,
        ..STAND
    };
    game.clients[1].command = at_crate;
    game.step(10);
    game.clients[1].command.use_key = true;
    game.step(1);
    game.clients[1].command = at_crate;
    // Long enough to forget who was seen before the walls counted.
    game.step(60);
    let own = &game.clients[1].snapshot.as_ref().unwrap().carried;
    assert_eq!(own[..], [(0, YOU)]);
    assert!(!game.clients[0].knows(1) && !game.clients[1].knows(0));

    let mut appeared = None;
    let mut in_sight = None;
    let mut tick = 0;
    for goal in [
        (6.5, 3.5),
        (6.5, 0.5),
        (10.5, 0.5),
        (11.0, 3.5),
        (13.7, 3.5),
    ] {
        let goal = Vec3::new(goal.0, goal.1, 0.0);
        loop {
            let way = (goal - game.clients[0].position()).with_z(0.0);
            if way.length() < 0.3 {
                break;
            }
            game.clients[0].command = Command {
                forward: 127,
                yaw: way.y.atan2(way.x),
                ..STAND
            };
            game.step(2);
            tick += 2;
            assert!(tick < 600, "stuck at {}", game.clients[0].position());
            let [viewer, other] = [0, 1].map(|i| game.clients[i].position());
            let knows = game.clients[0].knows(1);
            if knows {
                appeared.get_or_insert((tick, viewer));
            }
            if is_in_sight(physics.as_ref(), viewer, other) {
                in_sight.get_or_insert(tick);
                assert!(knows, "at {viewer}");
            }
        }
    }
    let (appeared, from) = appeared.expect("they never met");
    let in_sight = in_sight.expect("the walk has to end in sight");
    // As far ahead as a snapshot takes, from the doorway of the first room. From within that
    // room, no straight line leads to the other one.
    assert!(appeared + 18 <= in_sight, "{appeared} and {in_sight}");
    assert!((3.0..4.5).contains(&from.x), "{from}");
    let snapshot = game.clients[0].snapshot.as_ref().unwrap();
    assert_eq!(snapshot.carried, [(0, 1)]);
}

#[test]
fn whoever_was_seen_stays_so_for_half_a_second() {
    // Lines lead to the last room from the east of the second one, but not from its west.
    let map = map(&["spawn at 7.5 1 0\n", LAST_ROOM]);
    let mut game = Game::new(&map, 2);
    game.server.hide_unseen(visibility(&map, ""), 0.0);
    game.step(60);
    assert!(game.clients[0].knows(1) && game.clients[1].knows(0));
    // Back to where they can't be seen from.
    let (mut left, mut hidden) = (None, None);
    let mut tick = 0;
    for goal in [(7.5, 3.5), (1.0, 3.5)] {
        let goal = Vec3::new(goal.0, goal.1, 0.0);
        for _ in 0..200 {
            let way = (goal - game.clients[0].position()).with_z(0.0);
            game.clients[0].command = Command {
                forward: if way.length() < 0.3 { 0 } else { 127 },
                yaw: way.y.atan2(way.x),
                ..STAND
            };
            game.step(2);
            tick += 2;
            if game.clients[0].position().x < 6.5 {
                left.get_or_insert(tick);
            }
            if !game.clients[0].knows(1) {
                hidden.get_or_insert(tick);
            }
        }
    }
    let left = left.expect("they never got to the west");
    let hidden = hidden.expect("they are still seen");
    assert!(
        (left + 28..left + 60).contains(&hidden),
        "{left} and {hidden}"
    );
    assert!(!game.clients[0].knows(1) && !game.clients[1].knows(0));
}

/// Someone else gets the number of a player who was seen.
#[test]
fn a_newcomer_is_not_seen_for_the_one_before() {
    let map = map(&[FIRST_ROOM, "spawn at 1.2 1 0\n", LAST_ROOM]);
    let mut game = Game::new(&map, 2);
    game.server.hide_unseen(visibility(&map, ""), 0.0);
    game.step(4);
    assert!(game.clients[0].knows(1));
    let mut gone = game.clients.pop().unwrap();
    let session = gone.session;
    let bye = ToServer::Bye { session }.encode();
    gone.endpoint.send(game.address, &bye).unwrap();
    game.join();
    game.step(4);
    assert_eq!(game.clients[1].position().x, 15.5);
    assert!(!game.clients[0].knows(1) && !game.clients[1].knows(0));
}

#[test]
fn whoever_may_see_the_other_does() {
    let map = map(&[FIRST_ROOM, LAST_ROOM]);
    for (hides, see_through, reach) in [
        (false, "", 0.0),
        (true, "window", 0.0),
        // A camera that gets into the second room, and one that gets anywhere.
        (true, "", 6.5),
        (true, "", f32::INFINITY),
    ] {
        let mut game = Game::new(&map, 2);
        if hides {
            game.server
                .hide_unseen(visibility(&map, see_through), reach);
        }
        game.step(60);
        let case = format!("{hides} {see_through:?} {reach}");
        assert!(game.clients[0].knows(1), "{case}");
    }
}

/// More than a snapshot has room for. The rest is at least where it was held.
#[test]
fn nothing_that_is_carried_in_sight_disappears() {
    let count = MAX_CARRIED + 1;
    let mut text = "isotope-map 1\nbox min -2 -2 -1 max 40 9 0 texture a\n".to_string();
    text += "spawn at 0 7 0\n";
    for i in 0..count {
        let x = 3 * i;
        text += &format!("spawn at {x} 0 0 facing 90\nentity pushable name c{i} carry true\n");
        text += &format!("box min {x}.3 1 0 max {x}.7 1.4 0.4 texture a entity c{i}\n");
    }
    let map = map_text::parse(text.as_bytes()).unwrap();
    let mut game = Game::new(&map, count + 1);
    for use_key in [false, true, false] {
        for client in &mut game.clients[1..] {
            client.command = Command {
                yaw: std::f32::consts::FRAC_PI_2,
                pitch: -0.87,
                use_key,
                ..STAND
            };
        }
        game.step(20);
    }
    let snapshot = game.clients[0].snapshot.as_ref().unwrap();
    assert_eq!(snapshot.carried.len(), MAX_CARRIED);
    let is_told = |mover: u16| snapshot.carried.iter().any(|(told, _)| *told == mover);
    let left_out = (0..count as u16).find(|mover| !is_told(*mover)).unwrap();
    let motion = snapshot
        .motions
        .iter()
        .find(|(mover, _)| *mover == left_out);
    let (_, motion) = motion.expect("nobody was told where it is");
    assert_ne!(*motion, Course::Own(Motion::gone()));
}

#[test]
fn someone_behind_walls_is_still_heard_and_late_players_hear_all() {
    let map = map(&["entity hummer\n", FIRST_ROOM, LAST_ROOM]);
    let mut game = Game::new(&map, 1);
    game.server.hide_unseen(visibility(&map, ""), 0.0);
    game.step(120);
    game.join();
    game.step(60);
    assert!(!game.clients[0].knows(1) && !game.clients[1].knows(0));
    for (own, other) in [(0, 1), (1, 0)] {
        let sounds = game.clients[own].sounds.iter();
        let mut holders: Vec<_> = sounds.map(|sound| sound.holder).collect();
        let you = holders
            .iter()
            .position(|holder| *holder == Holder::Player(YOU));
        holders.remove(you.expect("nobody hears themselves"));
        let eye = PlayerState::at(game.clients[other].position()).eye();
        assert_eq!(holders, [Holder::Place(eye.round())]);
        assert_eq!(game.clients[own].areas.len(), 1);
    }
}
