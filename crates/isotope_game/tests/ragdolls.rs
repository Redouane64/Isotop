// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Players who fall and stand up again in a whole game, on a bad connection, with the model
//! that people see.

use assets::{Assets, Embedded, Importers};
use game_client::session::Session;
use game_server::Server;
use game_shared::{Figure, Limp, TICKS_PER_SECOND, tick_time};
use glam::{Vec3, vec3};
use hitboxes::{Body, BodyPart};
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::Command;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use world::{EntityType, EntityTypes, PlayerId, World};

/// A floor with a few steps down, and a wall near the first spawn.
const YARD: &[u8] = b"isotope-map 1
box min -20 -20 -3 max 6 20 0 texture a
box min 6 -20 -3 max 6.4 20 -0.3 texture a
box min 6.4 -20 -3 max 6.8 20 -0.6 texture a
box min 6.8 -20 -3 max 7.2 20 -0.9 texture a
box min 7.2 -20 -3 max 20 20 -1.2 texture a
box min -3 -20 0 max -2.8 20 4 texture a
entity host name host
spawn at 0 0 0 facing 0
spawn at 3 3 0 facing 180";

const RUN: Command = Command {
    forward: 127,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

fn body() -> Arc<Body> {
    static BODY: OnceLock<Arc<Body>> = OnceLock::new();
    let load = || {
        const FILES: &[(&str, &[u8])] = &[
            (
                "models/player.glb",
                include_bytes!("../../../test-files/models/player.glb"),
            ),
            (
                "models/player.hitboxes.toml",
                include_bytes!("../../../test-files/models/player.hitboxes.toml"),
            ),
        ];
        let importers: Importers = modules::assemble(MODULES).unwrap().take().unwrap();
        let body = Body::load(&Assets::new(
            vec![Box::new(Embedded(FILES))],
            importers,
            None,
        ));
        assert!(body.part_count() > 8);
        Arc::new(body)
    };
    Arc::clone(BODY.get_or_init(load))
}

type Deed = Box<dyn FnOnce(&mut World) + Send>;

/// Two players. The first one falls, and the second one sees it.
struct Game {
    network: Network,
    server: Server,
    players: [Session; 2],
    now: Duration,
    deeds: Arc<Mutex<Vec<Deed>>>,
    /// The first player. Either can join first.
    id: PlayerId,
    /// How the first player lies on the server, by tick.
    history: BTreeMap<u32, Option<Arc<Limp>>>,
}

impl Game {
    fn new(network: Network) -> Self {
        let map = || map_text::parse(YARD).unwrap();
        let physics = physics_classic::BACKEND;
        let deeds = Arc::<Mutex<Vec<Deed>>>::default();
        let to_do = Arc::clone(&deeds);
        let host = EntityType::new("host", "").logic(move |world, _| {
            to_do.lock().unwrap().drain(..).for_each(|deed| deed(world));
            Ok(())
        });
        let mut types = EntityTypes::default();
        types.register(host).unwrap();
        let (mut server, address) =
            local_server(&network, physics, types, "yard", (map(), 1), 2).unwrap();
        server.set_player_body(body());
        server.let_fall(rigid_small::BACKEND, &map());
        let session = || {
            let load = move |_: &str| Ok((map(), 1));
            let endpoint = Box::new(network.endpoint());
            let mut session = Session::new(endpoint, address, physics, Box::new(load)).unwrap();
            session.set_body(&body());
            session
        };
        let players = [session(), session()];
        let mut game = Self {
            network,
            server,
            players,
            now: Duration::ZERO,
            deeds,
            id: PlayerId::from_bits(1),
            history: BTreeMap::new(),
        };
        for _ in 0..3 * TICKS_PER_SECOND {
            game.step(Command::default());
        }
        assert_eq!(game.server.player_count(), 2);
        let place = game.players[0].player().unwrap().position;
        let mut players = game.server.world().players().iter();
        let is_there = |at: Vec3| at.distance(place) < 0.1;
        game.id = players.find(|p| is_there(p.state.position)).unwrap().id;
        game
    }

    /// A tick in which the first player does this.
    fn step(&mut self, command: Command) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        self.now += tick;
        self.network.advance(tick);
        self.server.update(self.now);
        let figure = self.server.figures().find(|(id, _)| *id == self.id);
        let limp = figure.and_then(|(_, figure)| figure.limp);
        self.history.insert(self.server.world().tick(), limp);
        let [a, b] = &mut self.players;
        a.update(self.now, command).unwrap();
        b.update(self.now, Command::default()).unwrap();
    }

    /// Where the first player sees from.
    fn eye(&self) -> Vec3 {
        self.players[0].eye(self.now).unwrap()
    }

    fn act(&self, deed: impl FnOnce(&mut World) + Send + 'static) {
        self.deeds.lock().unwrap().push(Box::new(deed));
    }
}

/// Where the parts of the first player were on the server at this time. `None` if they stood.
fn lay(game: &Game, time: f64) -> Option<Vec<Vec3>> {
    let of = |tick| Some(parts(game.history.get(&tick)?.as_ref()?));
    let tick = (time * f64::from(TICKS_PER_SECOND)) as u32 / 2 * 2;
    let (from, to) = (of(tick)?, of(tick + 2)?);
    let share = ((time - tick_time(tick)) / (tick_time(tick + 2) - tick_time(tick))) as f32;
    Some(
        from.iter()
            .zip(&to)
            .map(|(a, b)| a.lerp(*b, share))
            .collect(),
    )
}

fn parts(limp: &Limp) -> Vec<Vec3> {
    limp.bones.iter().map(|(_, place)| place.position).collect()
}

fn farthest(a: &[Vec3], b: &[Vec3]) -> f32 {
    assert_eq!(a.len(), b.len());
    a.iter()
        .zip(b)
        .map(|(a, b)| a.distance(*b))
        .fold(0.0, f32::max)
}

/// The height of the map below a place.
fn floor(at: Vec3) -> f32 {
    let steps = [(6.0, 0.0), (6.4, -0.3), (6.8, -0.6), (7.2, -0.9)];
    steps
        .into_iter()
        .find(|(end, _)| at.x < *end)
        .map_or(-1.2, |(_, z)| z)
}

fn head(figure: &Figure) -> Vec3 {
    let body = body();
    let head = body
        .hitboxes()
        .iter()
        .position(|h| h.part == BodyPart::Head)
        .unwrap();
    let middle = (body.hitboxes()[head].min + body.hitboxes()[head].max) / 2.0;
    body.places(figure, None)[head].transform_point3(middle)
}

#[test]
fn others_see_who_fell_where_they_lie_and_they_see_from_their_head() {
    for (delay, loss) in [(100, 2), (40, 15)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        fall_and_rise(Game::new(network));
    }
}

/// They run down the steps, fall there, lie, stand up, and run again.
fn fall_and_rise(mut game: Game) {
    let id = game.id;
    for _ in 0..30 {
        game.step(RUN);
    }
    let velocity = game.players[0].player().unwrap().velocity;
    assert!(velocity.length() > 4.0, "{velocity}");
    game.act(move |world| assert!(world.fall(id, vec3(2.0, 0.5, 2.0), None)));
    let mut eye = game.eye();
    let (mut off, mut lying) = (0.0f32, 0);
    let (mut last_head, mut inside) = (None, 0);
    for tick in 0..5 * TICKS_PER_SECOND {
        // They try everything.
        game.step(Command {
            yaw: tick as f32 * 0.05,
            jump: tick % 20 < 10,
            duck: tick % 50 < 10,
            use_key: tick % 30 < 10,
            ..RUN
        });
        let [own, viewer] = &game.players;
        let seen = viewer.figures(game.now).remove(0);
        let time = viewer.view_time(game.now).unwrap();
        if let (Some(limp), Some(there)) = (&seen.limp, lay(&game, time)) {
            off = off.max(farthest(&parts(limp), &there));
            lying += 1;
        }
        let before = std::mem::replace(&mut eye, game.eye());
        assert!(eye.z > floor(eye) + 0.05, "{eye}");
        let figure = own.own_figure(game.now, 0.0, 0.0).unwrap();
        if figure.limp.is_some() {
            let head = head(&figure);
            let way = last_head.map_or(0.0, |last| head.distance(last));
            last_head = Some(head);
            inside += 1;
            // It first goes back to where the server let them fall.
            let most = if inside < 12 { 0.25 } else { way + 0.01 };
            assert!(eye.distance(before) < most, "{before} {eye} {way}");
            assert!(inside < 12 || eye.distance(head) < 0.01, "{eye} {head}");
        }
    }
    // Packets that got lost leave gaps.
    assert!(lying > 270 && inside > 270 && off < 0.1, "{lying} {off}");
    // Or these keys would still count after they stand up, as they are on their way.
    for _ in 0..TICKS_PER_SECOND / 2 {
        game.step(Command::default());
    }
    eye = game.eye();
    let middle = game.server.world().fallen(id).unwrap();
    assert!(middle.x > 6.0 && middle.z < 0.0, "{middle}");

    game.act(move |world| assert!(world.rise(id)));
    for _ in 0..TICKS_PER_SECOND {
        game.step(Command::default());
        let before = std::mem::replace(&mut eye, game.eye());
        assert!(eye.distance(before) < 0.22, "{before} {eye}");
    }
    let figure = game.players[1].figures(game.now).remove(0);
    assert!(figure.limp.is_none() && !figure.ducked);
    let start = game.players[0].player().unwrap().position;
    assert!(start.distance(middle) < 1.5, "{start} {middle}");
    for tick in 0..3 * TICKS_PER_SECOND {
        let yaw = 1.0 + tick as f32 * 0.02;
        game.step(if tick < 60 {
            Command { yaw, ..RUN }
        } else {
            Command::default()
        });
        let health = game.players[0].health().unwrap();
        assert_eq!(health.corrections, 0.0, "{} m", health.farthest);
    }
    let here = game.players[0].player().unwrap().position;
    assert!(here.distance(start) > 3.0, "{start} {here}");
    let there = game.server.world().player(id).unwrap().state.position;
    assert!(here.distance(there) < 1e-3, "{here} {there}");
}

#[test]
fn a_body_left_behind_lies_where_everyone_sees_it_until_its_time_is_over() {
    let network = Network::with_faults(Duration::from_millis(60), 10);
    let mut game = Game::new(network);
    let id = game.id;
    game.act(move |world| assert!(world.leave_body(id, 4.0, Vec3::X * 3.0, None)));
    let run = |game: &mut Game, ticks| (0..ticks).for_each(|_| game.step(RUN));
    run(&mut game, 210);
    let left = |game: &Game, player: usize| -> Vec<Vec<Vec3>> {
        let figures = game.players[player].figures(game.now).split_off(1);
        figures
            .iter()
            .map(|figure| parts(figure.limp.as_ref().unwrap()))
            .collect()
    };
    let (a, b) = (left(&game, 0), left(&game, 1));
    assert_eq!(a.len(), 1);
    assert!(farthest(&a[0], &b[0]) < 0.01, "{a:?} {b:?}");
    // Whose it was ran on.
    let you = game.players[0].player().unwrap().position;
    assert!(you.distance(a[0][0]) > 5.0, "{you} {a:?}");
    run(&mut game, 60);
    assert!([0, 1].map(|player| left(&game, player).len()) == [0, 0]);
}
