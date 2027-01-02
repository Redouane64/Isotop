// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! How much a full game sends to each player, and how smooth it stays when packets get
//! lost.

use assets::{Assets, Embedded};
use game_client::session::Session;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use hitboxes::Body;
use isotope_game::{MODULES, local_server};
use map_visibility::Visibility;
use net_api::{MAX_DATAGRAM, MAX_PACKET, Transport};
use net_memory::Network;
use physics_api::Command;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::f32::consts::TAU;
use std::io;
use std::net::SocketAddr;
use std::rc::Rc;
use std::time::Duration;

const PLAYERS: usize = 16;
/// What encryption, UDP and IP add to a packet, in bytes.
const ADDED: usize = MAX_DATAGRAM - MAX_PACKET + 28;

/// Two halls and a corridor between them, with doorways that no straight line leads
/// through from one hall to the other. Each has a door and a box to push.
fn halls() -> Vec<u8> {
    let mut map = String::from(
        "isotope-map 1
        box min -13 -9 -1 max 13 9 0 texture a
        box min -13 -9 5 max 13 9 6 texture a
        box min -13 -9 0 max -12 9 5 texture a
        box min 12 -9 0 max 13 9 5 texture a
        box min -12 -9 0 max 12 -8 5 texture a
        box min -12 8 0 max 12 9 5 texture a
        box min -2.5 -8 0 max -2 6 5 texture a
        box min -2.5 6 3 max -2 8 5 texture a
        box min 2 -6 0 max 2.5 8 5 texture a
        box min 2 -8 3 max 2.5 -6 5 texture a
        box min -2 -0.2 0 max 0.8 0.2 5 texture a
        box min 0.8 -0.2 3 max 2 0.2 5 texture a\n",
    );
    for (i, side) in [-1.0, 1.0].into_iter().enumerate() {
        for spawn in 0..PLAYERS / 2 {
            let (x, y) = (side * (3.5 + (spawn % 2) as f32 * 5.5), (spawn / 2) as f32);
            map += &format!("spawn at {x} {} 0\n", y * 3.5 - 6.0);
        }
        let x = side * 6.0;
        map += &format!(
            "entity door name door{i} touch true
            box min {} 0 0 max {} 1.5 2.5 texture a entity door{i}
            entity pushable name box{i}
            box min {} -2 0 max {} -1 1 texture a entity box{i}\n",
            x - 0.1,
            x + 0.1,
            x - 0.5,
            x + 0.5,
        );
    }
    map.into_bytes()
}

/// Players whose steps make a sound.
fn body() -> Body {
    let steps =
        b"[moves.run]\nevents = [{ at = 0.0, sound = \"left\" }, { at = 0.3, sound = \"right\" }]";
    let player = include_bytes!("../../../test-files/models/player.glb");
    let files: &'static _ = Box::leak(Box::new([
        ("models/player.glb", &player[..]),
        ("models/player.animations.toml", &steps[..]),
    ]));
    let files = vec![Box::new(Embedded(files)) as _];
    let importers = modules::assemble(MODULES).unwrap().take().unwrap();
    Body::load(&Assets::new(files, importers, None))
}

/// Bytes that left for each address in this second.
type Sent = Rc<RefCell<BTreeMap<SocketAddr, usize>>>;

/// Counts what the server sends.
struct Counted {
    network: Network,
    sent: Sent,
}

struct Counter {
    transport: Box<dyn Transport>,
    sent: Sent,
}

impl net_api::Network for Counted {
    fn open(&self, address: SocketAddr) -> io::Result<Box<dyn Transport>> {
        Ok(Box::new(Counter {
            transport: self.network.open(address)?,
            sent: self.sent.clone(),
        }))
    }
}

impl Transport for Counter {
    fn send(&mut self, to: SocketAddr, packet: &[u8]) -> io::Result<()> {
        *self.sent.borrow_mut().entry(to).or_default() += packet.len() + ADDED;
        self.transport.send(to, packet)
    }

    fn receive(&mut self, buffer: &mut [u8]) -> io::Result<Option<(usize, SocketAddr)>> {
        self.transport.receive(buffer)
    }

    fn address(&self) -> io::Result<SocketAddr> {
        self.transport.address()
    }
}

struct Game {
    network: Network,
    sent: Sent,
    server: game_server::Server,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    fn new(map: Vec<u8>, count: usize, network: Network) -> Self {
        let map: Rc<[u8]> = map.into();
        let parsed = |map: &[u8]| (map_text::parse(map).unwrap(), 1);
        let physics = physics_classic::BACKEND;
        let modules: [&dyn modules::Module; 2] =
            [&mechanisms::MechanismsModule, &pushables::PushablesModule];
        let types = modules::assemble(&modules).unwrap().take().unwrap();
        let sent = Sent::default();
        let counted = Counted {
            network: network.clone(),
            sent: sent.clone(),
        };
        let (mut server, address) =
            local_server(&counted, physics, types, "halls", parsed(&map), count).unwrap();
        server.hide_unseen(Visibility::new(&parsed(&map).0, &[]), 0.0);
        let body = body();
        let animations = body.animations().clone();
        server.set_player_body(body);
        let join = |_| {
            let map = map.clone();
            let load = Box::new(move |_: &str| Ok(parsed(&map)));
            let transport = Box::new(network.endpoint());
            let mut session = Session::new(transport, address, physics, load).unwrap();
            session.set_animations(animations.clone());
            session
        };
        let mut game = Self {
            players: (0..count).map(join).collect(),
            network,
            sent,
            server,
            now: Duration::ZERO,
        };
        game.run(2 * TICKS_PER_SECOND, |_, _| Command::default(), |_| {});
        game
    }

    fn run(
        &mut self,
        ticks: u32,
        mut command: impl FnMut(usize, u32) -> Command,
        mut look: impl FnMut(&mut Self),
    ) {
        for tick in 0..ticks {
            let step = Duration::from_secs(1) / TICKS_PER_SECOND;
            self.now += step;
            self.network.advance(step);
            self.server.update(self.now);
            for (i, player) in self.players.iter_mut().enumerate() {
                player.update(self.now, command(i, tick)).unwrap();
            }
            look(self);
        }
    }

    /// Where a player sees all others.
    fn seen_by(&self, player: usize) -> Vec<Vec3> {
        let figures = self.players[player].figures(self.now).into_iter();
        figures.map(|figure| figure.position).collect()
    }
}

/// The same numbers every time.
fn roll(dice: &mut u32, sides: u32) -> u32 {
    *dice ^= *dice << 13;
    *dice ^= *dice >> 17;
    *dice ^= *dice << 5;
    *dice % sides
}

#[test]
fn sixteen_players_who_wander_get_little() {
    let network = Network::with_faults(Duration::from_millis(50), 5);
    let mut game = Game::new(halls(), PLAYERS, network);
    let mut dice = 134;
    let mut commands = [Command::default(); PLAYERS];
    let wander = |player: usize, tick: u32| {
        if tick.is_multiple_of(30) {
            let command = &mut commands[player];
            let turn = [0, 0, 20, 340, 90, 270, 180][roll(&mut dice, 7) as usize];
            *command = Command {
                forward: 127,
                yaw: (command.yaw + (turn as f32).to_radians()) % 6.3,
                jump: roll(&mut dice, 6) == 0,
                duck: roll(&mut dice, 8) == 0,
                ..Default::default()
            };
        }
        commands[player]
    };
    let (mut most, mut total, mut hidden) = (0, 0, 0);
    let mut ticks = 0;
    game.sent.borrow_mut().clear();
    game.run(20 * TICKS_PER_SECOND, wander, |game| {
        ticks += 1;
        if ticks % TICKS_PER_SECOND == 0 {
            for bytes in std::mem::take(&mut *game.sent.borrow_mut()).into_values() {
                most = most.max(bytes);
                total += bytes;
            }
            hidden += (0..PLAYERS)
                .map(|player| PLAYERS - 1 - game.seen_by(player).len())
                .sum::<usize>();
        }
    });
    let average = total / 20 / PLAYERS;
    println!("{average} bytes a second for a player, {most} at most, {hidden} hidden");
    // The limit is 64,000. Everything in every snapshot would take twice as much as this.
    assert!(most < 16_000, "{most} bytes in a second");
    assert!(hidden > 0, "the wall hides nobody");
}

/// Everyone runs in a circle and jumps, without getting in the way of the others.
#[test]
fn nobody_jumps_ahead_when_packets_get_lost() {
    let place = |player: usize| vec3((player % 4) as f32, (player / 4) as f32, 0.0) * 8.0;
    let mut map = String::from("isotope-map 1\nbox min -9 -9 -1 max 33 33 0 texture a\n");
    for Vec3 { x, y, .. } in (0..PLAYERS).map(place) {
        map += &format!("spawn at {x} {y} 0\n");
    }
    let network = Network::with_faults(Duration::from_millis(50), 5);
    let mut game = Game::new(map.into(), PLAYERS, network);
    let circle = |_, tick: u32| Command {
        forward: 127,
        yaw: tick as f32 * 0.07 % TAU,
        jump: tick.is_multiple_of(50),
        ..Command::default()
    };
    let mut before: Vec<Vec<Vec3>> = Vec::new();
    let (mut own, mut others) = (0.0f32, 0.0f32);
    game.run(20 * TICKS_PER_SECOND, circle, |game| {
        let now: Vec<Vec<Vec3>> = (0..PLAYERS)
            .map(|player| {
                let eye = game.players[player].eye(game.now).unwrap();
                [vec![eye], game.seen_by(player)].concat()
            })
            .collect();
        for (now, before) in now.iter().zip(&before) {
            assert_eq!(now.len(), PLAYERS);
            let mut ways = now
                .iter()
                .zip(before)
                .map(|(now, before)| now.distance(*before));
            own = own.max(ways.next().unwrap());
            others = ways.fold(others, f32::max);
        }
        before = now;
    });
    println!("largest movement in a tick: {own} own, {others} others");
    // Running covers 0.14 m a tick, and jumping up another 0.11 m. The commands of three
    // ticks can reach the server at once.
    assert!(own < 0.25, "the view jumped by {own} m");
    assert!(others < 0.45, "someone jumped by {others} m");
}

/// Someone runs up and down behind a wall, where only the server knows of them.
#[test]
fn the_steps_of_someone_behind_a_wall_are_heard_from_there() {
    let map = String::from_utf8(halls()).unwrap();
    let mut map: String = (map.lines().filter(|line| !line.trim().starts_with("spawn")))
        .flat_map(|line| [line, "\n"])
        .collect();
    map += "spawn at -3 -5 0\nspawn at 8 -5 0";
    let mut game = Game::new(map.into(), 2, Network::default());
    let runs = |player, tick| Command {
        forward: if player == 1 { 127 } else { 0 },
        yaw: if tick / 40 % 2 == 0 { 1.57 } else { -1.57 },
        ..Command::default()
    };
    let mut heard = Vec::new();
    game.run(6 * TICKS_PER_SECOND, runs, |game| {
        assert_eq!(game.seen_by(0), [], "seen through the wall");
        assert!(!game.players[0].is_alone());
        heard.extend(game.players[0].take_steps(game.now));
    });
    // Two steps in a round of 0.6 seconds or less, less some at the turns.
    assert!((12..=26).contains(&heard.len()), "{heard:?}");
    for step in heard {
        let place = step.place;
        assert!(place.distance(vec3(8.0, -2.5, 0.0)) < 4.0, "{place}");
    }
}

/// Four trains brake at stops and go on, for players who have been there for a while.
#[test]
fn a_wagon_costs_nothing_once_players_know_it() {
    let sent = |wagons: usize| {
        let mut map = String::from(
            "isotope-map 1\nspawn at 0 -4 0\nspawn at 9 -4 0\n\
             box min -99 -9 -1 max 99 40 0 texture a\n",
        );
        for train in 0..4 {
            let (y, back) = (train * 10, train * 10 + 6);
            map += &format!(
                "path p{train} at 0 {y} 0 radius 3 at 80 {y} 0 radius 3 at 80 {back} 0 radius 3 \
                 at 0 {back} 0 radius 3 closed\n\
                 entity stop path p{train} at \"40 {back} 0\" wait 1\n\
                 entity train name t{train} path p{train} speed 9 gain 4 runs true\n\
                 box min 70 {y} 0.1 max 74 {} 1 texture a entity t{train}\n",
                y + 1
            );
            for wagon in 1..=wagons {
                let (name, x) = (format!("t{train}w{wagon}"), 70 - 5 * wagon);
                map += &format!(
                    "entity follower name {name} leader t{train}\n\
                     box min {x} {y} 0.1 max {} {} 1 texture a entity {name}\n",
                    x + 4,
                    y + 1
                );
            }
        }
        let mut game = Game::new(map.into(), 2, Network::default());
        let bytes = |game: &Game| game.sent.borrow().values().sum::<usize>();
        let before = bytes(&game);
        game.run(20 * TICKS_PER_SECOND, |_, _| Command::default(), |_| {});
        bytes(&game) - before
    };
    let (none, all) = (sent(0), sent(10));
    println!("{none} bytes without wagons, {all} with 40");
    assert_eq!(all, none);
}
