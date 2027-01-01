// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What a player sees of those who have fallen, from packets made by hand. Nothing takes time
//! on the way, so the others are shown as they were 6 ticks ago.

use game_client::session::Session;
use game_shared::protocol::*;
use game_shared::{Figure, TICKS_PER_SECOND, TICKS_PER_SNAPSHOT, tick_time};
use glam::{Quat, Vec3, vec3};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::{Command, PlayerState};
use std::net::SocketAddr;
use std::time::Duration;

/// A room with a wall across, at 4 metres.
const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -50 -50 -1 max 50 50 0 texture a
box min 4 -50 0 max 5 50 9 texture a";
const SESSION: u64 = 5;
const DELAY: u32 = 6;

struct Game {
    server: Endpoint,
    session: Session,
    client: Option<(SocketAddr, u32)>,
    tick: u32,
    command: Command,
    you: PlayerState,
    jumps: u8,
    fallen: bool,
    others: Vec<Other>,
    /// Whether no snapshots come.
    is_silent: bool,
}

impl Game {
    /// Another player stands 2 metres away from this one.
    fn new() -> Self {
        let network = Network::default();
        let server = network.endpoint();
        let load = |_: &str| Ok((map_text::parse(ROOM).unwrap(), 1));
        let session = Session::new(
            Box::new(network.endpoint()),
            server.address(),
            physics_classic::BACKEND,
            Box::new(load),
        );
        let mut game = Self {
            server,
            session: session.unwrap(),
            client: None,
            tick: 0,
            command: Command::default(),
            you: PlayerState {
                on_ground: true,
                ..PlayerState::at(Vec3::ZERO)
            },
            jumps: 0,
            fallen: false,
            others: vec![Other {
                position: Vec3::Y * 2.0,
                ..Other::unknown(1)
            }],
            is_silent: false,
        };
        game.run_to(60);
        assert!(game.session.player().is_some());
        game
    }

    fn now(&self) -> Duration {
        Duration::from_secs_f64(tick_time(self.tick))
    }

    fn run_to(&mut self, tick: u32) {
        while self.tick < tick {
            self.step();
        }
    }

    fn step(&mut self) {
        self.tick += 1;
        self.listen();
        if self.tick.is_multiple_of(TICKS_PER_SNAPSHOT) && !self.is_silent {
            self.send_snapshot();
        }
        self.session.update(self.now(), self.command).unwrap();
    }

    fn listen(&mut self) {
        let mut buffer = [0; MAX_PACKET + 1];
        while let Some((size, from)) = self.server.receive(&mut buffer).unwrap() {
            let answer = match ToServer::decode(&buffer[..size]).unwrap() {
                ToServer::Hello { nonce } => ToClient::Challenge { nonce, token: 1 },
                ToServer::Join { nonce, .. } => ToClient::Welcome {
                    nonce,
                    session: SESSION,
                    server: "Friday".into(),
                    map: "room".into(),
                    checksum: 1,
                    yaw: 0.0,
                    pitch: 0.0,
                    allows_cheats: false,
                    actions: Vec::new(),
                    goes_on: false,
                },
                ToServer::Input { last, .. } => {
                    self.client = Some((from, last));
                    continue;
                }
                _ => continue,
            };
            self.server.send(from, &answer.encode()).unwrap();
        }
    }

    fn send(&mut self, packet: ToClient) {
        if let Some((client, _)) = self.client {
            self.server.send(client, &packet.encode()).unwrap();
        }
    }

    fn send_snapshot(&mut self) {
        let others = self.others.iter();
        let snapshot = Snapshot {
            tick: self.tick,
            base: None,
            command: self.client.map_or(0, |(_, last)| last),
            you: self.you,
            jumps: self.jumps,
            turned: 0.0,
            fallen: self.fallen,
            is_alone: false,
            others: others.map(|other| Change::new(None, other)).collect(),
            motions: Vec::new(),
            shared: Vec::new(),
            presses: Vec::new(),
            usable: None,
            carried: Vec::new(),
            doing: None,
            item: None,
            control: None,
            tilt: None,
        };
        self.send(ToClient::Snapshot {
            session: SESSION,
            snapshot,
        });
    }

    /// The player hears of it with the next step.
    fn tell(&mut self, tick: u32, all: u64, bodies: &[SeenBody]) {
        self.send(ToClient::Bodies {
            session: SESSION,
            tick,
            all,
            bodies: bodies.to_vec(),
        });
    }

    fn figures(&self) -> Vec<Figure> {
        // Rounding would otherwise decide what is seen at the moment of a packet.
        self.session.figures(self.now() + Duration::from_micros(1))
    }

    /// Where and how far turned the only other figure lies, when others are shown as they
    /// were at this tick. `None` if it stands.
    fn lies(&mut self, tick: u32) -> Option<(f32, f32)> {
        self.run_to(tick + DELAY);
        let [figure] = &self.figures()[..] else {
            panic!("{:?}", self.figures());
        };
        let place = figure.limp.as_ref()?.bones[0].1;
        Some((place.position.x, place.turn.angle_between(Quat::IDENTITY)))
    }

    fn eye(&self, after: f32) -> Vec3 {
        let seconds = tick_time(self.tick) + f64::from(after) / f64::from(TICKS_PER_SECOND);
        self.session.eye(Duration::from_secs_f64(seconds)).unwrap()
    }
}

/// The simple figure, which is a single part. Its eyes are 1.6 metres from its feet, and it
/// starts at 0 metres as it stands.
fn body(of: Option<u8>, x: f32, angle: f32) -> SeenBody {
    SeenBody {
        number: 0,
        began: 60,
        of,
        position: vec3(x, 2.0, 0.2),
        turns: vec![SmallTurn::new(Quat::from_rotation_y(angle))],
    }
}

fn assert_lies(found: Option<(f32, f32)>, x: f32, angle: f32) {
    let (at, turned) = found.expect("it stands");
    assert!((at - x).abs() < 1e-3, "{at} instead of {x}");
    assert!((turned - angle).abs() < 0.01, "{turned} instead of {angle}");
}

#[test]
fn a_body_is_shown_between_two_moments_and_stays_where_it_came_to_rest() {
    let mut game = Game::new();
    game.tell(62, 1, &[body(Some(1), 0.0, 0.0)]);
    game.tell(64, 1, &[body(Some(1), 1.0, 1.0)]);
    assert_eq!(game.lies(61), None);
    assert_lies(game.lies(62), 0.0, 0.0);
    assert_lies(game.lies(63), 1.0 / 2.0, 0.5);
    assert_lies(game.lies(64), 1.0, 1.0);
    // Nothing more is said of it, until something pushes it.
    game.tell(70, 1, &[]);
    assert_lies(game.lies(120), 1.0, 1.0);
    game.tell(126, 1, &[body(Some(1), 2.0, 1.0)]);
    assert_lies(game.lies(121), 1.0 + 1.0 / 6.0, 1.0);
    assert_lies(game.lies(126), 2.0, 1.0);
}

#[test]
fn whoever_stands_up_goes_from_how_they_lay_to_how_they_stand() {
    let mut game = Game::new();
    game.tell(62, 1, &[body(Some(1), 3.0, 1.5)]);
    assert_lies(game.lies(80), 3.0, 1.5);
    game.tell(90, 0, &[]);
    assert_lies(game.lies(89), 3.0, 1.5);
    let mut last = 3.0;
    for tick in 91..108 {
        let (x, _) = game.lies(tick).unwrap();
        assert!(x <= last && last - x < 0.4, "{last} {x}");
        last = x;
    }
    assert!(last < 0.1, "{last}");
    assert_eq!(game.lies(109), None);
    let figure = &game.figures()[0];
    assert_eq!((figure.position, figure.ducked), (Vec3::Y * 2.0, false));
}

/// Such as at a spawn. Nobody sees them fly there, nor do they themselves.
#[test]
fn whoever_stands_up_far_away_is_there_at_once() {
    let mut game = Game::new();
    game.fallen = true;
    let own = SeenBody {
        number: 1,
        ..body(Some(YOU), 0.0, 1.5)
    };
    game.tell(62, 3, &[body(Some(1), 3.0, 1.5), own]);
    assert_lies(game.lies(80), 3.0, 1.5);
    game.fallen = false;
    game.jumps = 1;
    game.you.position = vec3(-20.0, 0.0, 0.0);
    game.others[0].position = vec3(-20.0, 2.0, 0.0);
    game.others[0].jumps = 1;
    game.run_to(89);
    game.tell(90, 0, &[]);
    game.run_to(90);
    // The own player stands there with the snapshot, and the other one is shown later.
    assert!((game.eye(0.0).x + 20.0).abs() < 1e-3, "{}", game.eye(0.0));
    let figure = game.session.own_figure(game.now(), 0.0, 0.0).unwrap();
    assert!(figure.limp.is_none());
    assert_eq!(game.lies(91), None);
}

#[test]
fn another_body_with_the_same_number_is_not_mistaken_for_the_first() {
    let mut game = Game::new();
    game.tell(62, 1, &[body(None, 0.0, 0.0)]);
    let next = SeenBody {
        began: 64,
        ..body(None, 3.0, 0.0)
    };
    game.tell(64, 1, std::slice::from_ref(&next));
    game.others.clear();
    assert_lies(game.lies(63), 0.0, 0.0);
    assert_lies(game.lies(64), 3.0, 0.0);
    // Packets about the first come late.
    game.tell(61, 1, &[body(None, 9.0, 0.0)]);
    assert_lies(game.lies(65), 3.0, 0.0);
    game.tell(74, 0, &[]);
    game.tell(72, 1, &[next]);
    assert_lies(game.lies(73), 3.0, 0.0);
    game.run_to(74 + DELAY);
    assert!(game.figures().is_empty());
}

#[test]
fn packets_can_get_lost_and_overtake_each_other() {
    let mut game = Game::new();
    let at = |tick: u32| body(Some(1), (tick - 60) as f32, 0.0);
    for tick in [66, 62, 68, 60] {
        game.tell(tick, 1, &[at(tick)]);
    }
    // 64 is missing.
    for tick in 60..68 {
        assert_lies(game.lies(tick), (tick - 60) as f32, 0.0);
    }
    // The end is known before how it lay then.
    game.tell(80, 0, &[]);
    game.tell(78, 1, &[at(78)]);
    assert_lies(game.lies(78), 18.0, 0.0);
    assert_lies(game.lies(79), 18.0, 0.0);
    assert!(game.lies(110).is_none());
}

#[test]
fn a_body_of_another_model_is_not_shown() {
    let mut game = Game::new();
    let mut other = body(Some(1), 3.0, 0.0);
    other.turns.push(SmallTurn::default());
    let left = SeenBody {
        number: 1,
        of: None,
        ..other.clone()
    };
    game.tell(62, 3, &[other, left]);
    assert_eq!(game.lies(70), None);
    // It fits again.
    game.tell(78, 3, &[body(Some(1), 3.0, 0.0)]);
    assert_lies(game.lies(78), 3.0, 0.0);
}

#[test]
fn bodies_left_behind_are_shown_besides_the_players() {
    let mut game = Game::new();
    let left = SeenBody {
        number: 3,
        ..body(None, 3.0, 0.0)
    };
    game.tell(62, 0b1000, &[left]);
    game.run_to(80);
    let figures = game.figures();
    let [player, left] = &figures[..] else {
        panic!("{figures:?}");
    };
    assert!(player.limp.is_none() && left.limp.is_some());
    game.others.clear();
    game.run_to(90);
    assert_eq!(game.figures().len(), 1);
}

/// The server says where someone is who has fallen, and nothing they do changes that.
#[test]
fn whoever_has_fallen_moves_only_as_the_server_says() {
    let mut game = Game::new();
    game.command.forward = 127;
    let feet = |game: &Game| game.session.player().unwrap().position;
    // The server lets this player walk a bit, and then fall.
    game.is_silent = true;
    game.run_to(70);
    assert!(feet(&game).x > 0.3);
    game.is_silent = false;
    let lies = |x: f32| PlayerState {
        ducked: true,
        on_ground: false,
        ..PlayerState::at(vec3(x, 0.0, 0.85))
    };
    (game.fallen, game.you) = (true, lies(0.5));
    game.run_to(72);
    for tick in 72..140 {
        game.you = lies(0.5 + (tick - 72) as f32 * 0.02);
        game.step();
        // At once after each snapshot, and it stays until the next one.
        let apart = game.you.position - feet(&game);
        assert!((0.0..0.021).contains(&apart.x) && apart.z == 0.0, "{apart}");
        assert!(game.session.own_figure(game.now(), 0.0, 0.0).is_some());
    }
    let health = game.session.health().unwrap();
    assert_eq!(health.corrections, 0.0);

    // Back on their feet, they walk as ever.
    game.you = PlayerState {
        on_ground: true,
        ..PlayerState::at(Vec3::X)
    };
    (game.fallen, game.jumps) = (false, 1);
    game.command.forward = 0;
    game.run_to(144);
    assert_eq!(feet(&game), Vec3::X);
    game.is_silent = true;
    game.command.forward = 127;
    game.run_to(154);
    assert!(feet(&game).x > 1.3);
}

/// Shown at every quarter of a tick, as on a fast screen.
#[test]
fn the_eye_goes_into_the_ragdoll_and_back_without_a_jump_or_through_a_wall() {
    let mut game = Game::new();
    let standing = game.eye(0.0);
    let mut last = standing;
    let look = |game: &mut Game, until: u32, last: &mut Vec3| {
        while game.tick < until {
            game.step();
            for quarter in 0..4 {
                let eye = game.eye(quarter as f32 / 4.0 - 1.0);
                assert!(eye.distance(*last) < 0.12, "{} {last} {eye}", game.tick);
                assert!(eye.x < 3.95, "{eye}");
                *last = eye;
            }
        }
    };
    // It tips over, towards the wall, with its feet 3 metres from it. Its head would be in
    // the wall.
    game.fallen = true;
    game.you = PlayerState {
        ducked: true,
        ..PlayerState::at(vec3(1.5, 0.0, 0.1))
    };
    for step in 0..20u32 {
        let tick = 62 + 2 * step;
        let share = step.min(15) as f32 / 15.0;
        let fallen = SeenBody {
            began: 62,
            position: vec3(2.8 * share, 0.0, 0.2 * share),
            ..body(Some(YOU), 0.0, share * 1.5)
        };
        game.tell(tick, 1, &[fallen]);
        look(&mut game, tick, &mut last);
    }
    // Before the ragdoll is shown, nothing moves.
    look(&mut game, 120, &mut last);
    assert!(last.x > 3.7 && last.z < 0.5, "{last}");
    let own = game.session.own_figure(game.now(), 0.0, 0.0).unwrap();
    assert!(own.limp.is_some() && own.item.is_none());

    game.fallen = false;
    game.jumps = 1;
    game.you = PlayerState {
        on_ground: true,
        ..PlayerState::at(vec3(3.0, 0.0, 0.0))
    };
    game.tell(122, 0, &[]);
    // That is the eye as it was, and the way back to its feet is a quick one.
    let before = last;
    game.run_to(122);
    assert!(game.eye(-1.0).distance(before) < 0.1);
    game.run_to(150);
    assert_eq!(game.eye(0.0), standing + Vec3::X * 3.0);
    let own = game.session.own_figure(game.now(), 0.0, 0.0).unwrap();
    assert!(own.limp.is_none());
}

#[test]
fn players_walk_over_whoever_lies_in_their_way() {
    let walk = |lies: bool| {
        let mut game = Game::new();
        game.others[0].position = Vec3::X;
        game.others[0].jumps = 1;
        if lies {
            game.tell(60, 1, &[body(Some(1), 1.0, 1.5)]);
        }
        game.run_to(64);
        game.is_silent = true;
        game.command.forward = 127;
        game.run_to(84);
        game.session.player().unwrap().position.x
    };
    let (past, stopped) = (walk(true), walk(false));
    assert!(stopped < 0.6 && past > 0.9, "{stopped} {past}");
}
