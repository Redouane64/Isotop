// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Whether the server judges shots by what the players see.

use animations::Ground;
use assets::{Assets, Embedded};
use game_client::session::Session;
use game_server::Server;
use game_shared::{Figure, MapGround, TICKS_PER_SECOND, tick_time};
use glam::{Mat4, Vec3, vec3};
use hitboxes::{Body, BodyPart};
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::{Command, Motion, Pose};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use world::{EntityType, EntityTypes, Item};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

/// A yard with a ladder and a step.
const YARD: &[u8] = b"isotope-map 1
light at 6 0 4 color 255 255 255 brightness 3 radius 9
spawn at 6 0 0
spawn at 1 0 0
box min -300 -300 -1 max 300 300 0 texture a
box min -4 -300 0 max -3 300 0.3 texture a
box min 2 6 0 max 9 7 4 texture a
entity waver
ladder min 3 5.7 0 max 4 6 4 facing 90";

/// Arms that climb while the legs do something else, and arms that swing until the
/// logic ends that.
const ACTIONS: &[u8] = b"
[moves.walk]
events = [{ at = 0.0, sound = \"left\" }, { at = 0.45, sound = \"right\" }]
[moves.run]
events = [{ at = 0.0, sound = \"left\" }, { at = 0.3, sound = \"right\" }]
[actions.grab]
animation = \"climb\"
bones = [\"spine\"]
fade = 0.15
events = [{ at = 0.0, sound = \"grab\" }, { at = 0.2, sound = \"hold\" }]
[actions.swing]
animation = \"run\"
bones = [\"upper_arm.L\", \"upper_arm.R\"]
repeats = true
[actions.hold]
bones = [\"upper_arm.R\"]
repeats = true
[[adjust]]
kind = \"aim\"
front = \"head\"
bones = { spine = 0.2, chest = 0.2, neck = 0.2, head = 0.4 }
acting = { \"upper_arm.R\" = 0.6 }
[[adjust]]
kind = \"feet\"
legs = [[\"thigh.L\", \"shin.L\", \"foot.L\", \"toe.L\"],
    [\"thigh.R\", \"shin.R\", \"foot.R\", \"toe.R\"]]";

/// Gives everyone a wrench after two seconds, and takes it away after six.
fn giver() -> EntityType {
    EntityType::new("giver", "Lets players hold things").logic(|world, _| {
        let item = match world.tick() {
            120 => Some(Item::new("wrench").unwrap()),
            360 => None,
            _ => return Ok(()),
        };
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            world.hold(player, item.clone());
        }
        Ok(())
    })
}

/// Goes up and down.
fn lift() -> EntityType {
    EntityType::new("lift", "").logic(|world, id| {
        let now = world.tick();
        let here = world.pose(id)?;
        let motion = &mut world.body_mut(id)?.motion;
        if motion.has_arrived(now) {
            let to = if here == Pose::HOME { 6.0 } else { 0.0 };
            *motion = Motion::line(here, Vec3::Z * to, now, 3.0 / 60.0);
        }
        Ok(())
    })
}

/// Every player does something every two thirds of a second.
fn waver() -> EntityType {
    EntityType::new("waver", "Lets players do things").logic(|world, _| {
        let action = match world.tick() % 160 {
            0 | 120 => Some("grab"),
            40 => Some("swing"),
            80 => None,
            _ => return Ok(()),
        };
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            world.animate(player, action);
        }
        Ok(())
    })
}

fn body() -> Body {
    let player = include_bytes!("../../../test-files/models/player.glb");
    let boxes = include_bytes!("../../../test-files/models/player.hitboxes.toml");
    let files: &'static _ = Box::leak(Box::new([
        ("models/player.glb", &player[..]),
        ("models/player.hitboxes.toml", &boxes[..]),
        ("models/player.animations.toml", ACTIONS),
    ]));
    let mut registry = modules::assemble(MODULES).unwrap();
    let importers = registry.take().unwrap();
    Body::load(&Assets::new(
        vec![Box::new(Embedded(files))],
        importers,
        None,
    ))
}

/// The first player watches the second.
struct Game {
    network: Network,
    server: Server,
    players: [Session; 2],
    now: Duration,
}

impl Game {
    fn new(network: Network, body: Body) -> Self {
        Self::on(YARD, network, body)
    }

    fn on(map: &'static [u8], network: Network, body: Body) -> Self {
        let map = move || map_text::parse(map).unwrap();
        let physics = physics_classic::BACKEND;
        let loaded = (map(), 1);
        let mut types = EntityTypes::default();
        types.register(waver()).unwrap();
        types.register(giver()).unwrap();
        types.register(lift()).unwrap();
        let (mut server, address) =
            local_server(&network, physics, types, "yard", loaded, 2).unwrap();
        let animations = Arc::clone(body.animations());
        server.set_player_body(body);
        let session = || {
            let load = move |_: &str| Ok((map(), 1));
            let transport = Box::new(network.endpoint());
            let mut session = Session::new(transport, address, physics, Box::new(load)).unwrap();
            session.set_animations(Arc::clone(&animations));
            session
        };
        let players = [session(), session()];
        Self {
            network,
            server,
            players,
            now: Duration::ZERO,
        }
    }

    fn tick(&mut self, command: Command) {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
        let [viewer, mover] = &mut self.players;
        viewer.update(self.now, Command::default()).unwrap();
        mover.update(self.now, command).unwrap();
    }
}

/// Runs, turns, ducks, jumps, climbs and stands.
fn command(second: f32) -> Command {
    let still = Command {
        yaw: second * 2.0,
        pitch: (second * 1.7).sin(),
        ..Command::default()
    };
    let run = Command {
        forward: 127,
        ..still
    };
    match second as u32 % 9 {
        0 => still,
        1 | 2 => run,
        3 => Command { duck: true, ..run },
        4 => Command { jump: true, ..run },
        5 => Command {
            forward: -50,
            ..run
        },
        6 => Command {
            duck: second.fract() < 0.5,
            ..still
        },
        // Changes every quarter of a second.
        7 => Command {
            forward: if ((second * 4.0) as u32).is_multiple_of(2) {
                127
            } else {
                -127
            },
            ..run
        },
        _ => Command {
            side: 127,
            forward: 0,
            ..run
        },
    }
}

/// The furthest that a corner of a hitbox is from the same corner.
fn furthest(body: &Body, a: &[Mat4], b: &[Mat4]) -> f32 {
    let mut furthest = 0.0f32;
    for ((hitbox, a), b) in body.hitboxes().iter().zip(a).zip(b) {
        for corner in 0..8 {
            let at = |axis: usize| [hitbox.min, hitbox.max][corner >> axis & 1][axis];
            let corner = vec3(at(0), at(1), at(2));
            let (a, b) = (a.transform_point3(corner), b.transform_point3(corner));
            furthest = furthest.max(a.distance(b));
        }
    }
    furthest
}

/// How far apart the hitboxes are for the server and for the player who looks,
/// at the same time, in metres: at every snapshot for half a minute, sorted.
fn differences(network: Network) -> Vec<f32> {
    let body = body();
    let strips = (-40..40).map(|i| {
        let x = i as f32 * 1.1;
        let height = 0.1 + 0.05 * (i & 3) as f32;
        format!("\nbox min {x} -90 0 max {} 90 {height} texture a", x + 0.5)
    });
    let yard = str::from_utf8(YARD)
        .unwrap()
        .replace("at 1 0 0", "at 1 0 1");
    let yard = yard.replace("at 6 0 0", "at 6 0 1") + &strips.collect::<String>();
    let mut game = Game::on(yard.leak().as_bytes(), network, body.clone());
    // What the server decided, by the tick.
    let mut decided: BTreeMap<u32, Figure> = BTreeMap::new();
    let (mut found, mut uneven) = (Vec::new(), 0);
    for tick in 1..=33 * TICKS_PER_SECOND {
        let seconds = tick as f32 / TICKS_PER_SECOND as f32;
        game.tick(command(seconds));
        if let Some((_, mover)) = game.server.figures().nth(1) {
            decided.insert(tick - tick % 2, mover);
        }
        let viewer = &game.players[0];
        let Some(time) = viewer.view_time(game.now).filter(|_| seconds > 3.0) else {
            continue;
        };
        // The next snapshot tick that this player shows.
        let shown = (time * f64::from(TICKS_PER_SECOND) / 2.0).ceil() as u32 * 2;
        let Some(server) = decided.remove(&shown) else {
            continue;
        };
        let wait = Duration::from_secs_f64(tick_time(shown) - time);
        let client = viewer.figures(game.now + wait).remove(0);
        let physics = game.server.world().physics().unwrap();
        let known = MapGround::new(physics.as_ref());
        let shown = viewer.map_ground(game.now + wait).unwrap();
        let places = [
            body.places(&server, Some(&known)),
            body.places(&client, Some(&shown)),
        ];
        uneven += u32::from(furthest(&body, &places[0], &body.places(&server, None)) > 0.05);
        found.push(furthest(&body, &places[0], &places[1]));
    }
    assert!(found.len() > 800, "{}", found.len());
    assert!(uneven > 200, "{uneven}");
    found.sort_by(f32::total_cmp);
    found
}

#[test]
fn without_loss_server_and_client_agree() {
    let found = differences(Network::with_faults(Duration::from_millis(100), 0));
    let most = found[found.len() - 1];
    assert!(most < 0.002, "{most} m");
}

/// Every snapshot that arrives brings both together again. The worst comes from
/// two lost in a row, while someone who walks back starts to run.
#[test]
fn with_loss_only_the_lost_moments_differ() {
    let found = differences(Network::with_faults(Duration::from_millis(100), 5));
    let same = found.iter().filter(|away| **away < 0.002).count();
    let part = |share: f32| found[(found.len() as f32 * share) as usize];
    // The network loses 5 of 100 packets.
    assert!(same < found.len(), "nothing was lost");
    assert!(part(0.93) < 0.002, "{} m", part(0.93));
    assert!(
        part(1.0 - f32::EPSILON) < 0.6,
        "{} m",
        found[found.len() - 1]
    );
}

#[test]
fn the_server_says_who_was_hit_and_where() {
    let mut game = Game::new(Network::default(), body());
    for _ in 0..TICKS_PER_SECOND {
        game.tick(Command::default());
    }
    let ids: Vec<_> = game.server.figures().map(|(id, _)| id).collect();
    let seen = game.players[0].figures(game.now).remove(0);
    // At the head that the first player sees, past both.
    let head = seen.position + Vec3::Z * 1.7;
    let (from, to) = (head - Vec3::X * 9.0, head + Vec3::X * 9.0);
    let hit = |except| game.server.trace_players(from, to, except);
    let first = hit(None).unwrap();
    assert_eq!((first.player, first.hit.part), (ids[1], BodyPart::Head));
    assert!(first.hit.place.distance(head) < 0.2);
    // Then the other one is the first in the way.
    let next = hit(Some(ids[1])).unwrap();
    assert_eq!((next.player, next.hit.part), (ids[0], BodyPart::Head));
    let above = Vec3::Z * 0.5;
    assert_eq!(
        game.server.trace_players(from + above, to + above, None),
        None
    );
}

/// Whoever has few pictures a second, or a bad network, still hears every step and
/// every action of someone else once.
#[test]
fn what_happens_in_animations_is_heard_once() {
    let heard = |every: u32, delay: u64| {
        let network = Network::with_faults(Duration::from_millis(delay), 0);
        let mut game = Game::new(network, body());
        let run = Command {
            forward: 127,
            yaw: 1.0,
            ..Command::default()
        };
        let mut all: Vec<(u32, String)> = Vec::new();
        for tick in 1..=12 * TICKS_PER_SECOND {
            // Until everything has arrived.
            let runs = (120..600).contains(&tick);
            game.tick(if runs { run } else { Command::default() });
            if tick % every == 0 {
                let own = game.players[0].player().map(|player| player.position);
                let steps = game.players[0].take_steps(game.now).into_iter();
                let others = steps.filter(|step| Some(step.place) != own);
                all.extend(others.map(|step| (tick, step.sound)));
            }
        }
        all
    };
    let count = |all: &[(u32, String)], name| {
        let news = all.iter().filter(|(tick, _)| *tick > 60);
        news.filter(|(_, sound)| sound == name).count()
    };
    let often = heard(1, 0);
    let feet = |all: &[(u32, String)]| -> Vec<String> {
        let feet = all.iter().map(|(_, sound)| sound.clone());
        feet.filter(|s| s == "left" || s == "right").collect()
    };
    // Eight seconds with two steps every 0.6 seconds, in turns.
    let steps = feet(&often);
    assert!((25..=28).contains(&steps.len()), "{steps:?}");
    assert!(steps.windows(2).all(|two| two[0] != two[1]), "{steps:?}");
    assert!(count(&often, "grab") >= 8, "{often:?}");
    for (every, delay) in [(15, 0), (1, 100), (15, 100), (47, 100)] {
        let seldom = heard(every, delay);
        assert_eq!(feet(&seldom), steps, "{every} {delay}");
        for name in ["grab", "hold"] {
            let off = count(&seldom, name).abs_diff(count(&often, name));
            assert!(off <= 1, "{every} {delay} {name}: {seldom:?}");
        }
    }
}

/// Also with a bad network, and for players who come later.
#[test]
fn others_see_what_a_player_holds() {
    let map = b"isotope-map 1
spawn at 6 0 0
spawn at 1 0 0
box min -300 -300 -1 max 300 300 0 texture a
entity giver";
    let body = body();
    let hold = body.animations().action_number("hold").unwrap();
    for (delay, loss) in [(0, 0), (100, 20)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::on(map, network, body.clone());
        let mut seen = Vec::new();
        for tick in 1..=9 * TICKS_PER_SECOND {
            game.tick(Command::default());
            if [90, 330, 530].contains(&tick) {
                let figure = game.players[0].figures(game.now).remove(0);
                let item = figure.item.map(|item| item.name().to_owned());
                let holds = figure.acting.iter().any(|acting| acting.action == hold);
                seen.push((item, holds));
            }
        }
        let wrench = Some("wrench".to_owned());
        assert_eq!(seen, [(None, false), (wrench, true), (None, false)]);
    }
}

/// The first player aims at the head of the second as they see it, for ten seconds.
/// Returns the share of the shots that find it when the server goes back in time, and
/// when it doesn't. A picture is drawn every few ticks.
fn heads(map: &'static [u8], network: Network, every: u32, run: fn(f32) -> Command) -> [f32; 2] {
    let body = body();
    let is_head = |hitbox: &hitboxes::Hitbox| hitbox.part == BodyPart::Head;
    let head = body.hitboxes().iter().position(is_head).unwrap();
    let mut game = Game::on(map, network, body.clone());
    let mut aim = Command::default();
    // Which shots would have hit after the last tick of the server. The world only
    // says one tick later which of the commands it was.
    let mut shots: Vec<(Vec3, [bool; 2])> = Vec::new();
    let mut looks: Vec<(Vec3, Vec3)> = Vec::new();
    let (mut hits, mut count) = ([0; 2], 0);
    for tick in 1..=12 * TICKS_PER_SECOND {
        game.now += TICK;
        game.network.advance(TICK);
        game.server.update(game.now);
        let players = game.server.world().players();
        let shooter = players.first().map(|player| (player.id, player.direction));
        if let Some((id, look)) = shooter {
            let shot = shots.iter().rev().find(|(aimed, _)| *aimed == look);
            if let Some((_, hit)) = shot.filter(|_| tick > 2 * TICKS_PER_SECOND) {
                count += 1;
                (0..2).for_each(|i| hits[i] += u32::from(hit[i]));
            }
            let recent = looks.iter().skip(looks.len().saturating_sub(60));
            let recent = recent.map(|(eye, look)| {
                let to = *eye + *look * 100.0;
                let hits = [
                    game.server.trace_players_as_seen_by(id, *eye, to),
                    game.server.trace_players(*eye, to, Some(id)),
                ];
                let found = hits.map(|hit| hit.is_some_and(|hit| hit.hit.part == BodyPart::Head));
                (*look, found)
            });
            shots = recent.collect();
        }
        let [viewer, runner] = &mut game.players;
        if tick < TICKS_PER_SECOND || tick % every == 0 {
            viewer.update(game.now, aim).unwrap();
            let seen = viewer.eye(game.now).zip(viewer.figures(game.now).pop());
            if let Some((eye, figure)) = seen {
                let hitbox = &body.hitboxes()[head];
                let middle = (hitbox.min + hitbox.max) / 2.0;
                let ground = viewer.map_ground(game.now).unwrap();
                let ground: Option<&dyn Ground> = Some(&ground);
                let way = body.places(&figure, ground)[head].transform_point3(middle) - eye;
                aim.yaw = way.y.atan2(way.x);
                aim.pitch = way.z.atan2(way.truncate().length());
                let look = aim.direction();
                let hit = body.trace(&figure, ground, eye, eye + look * 100.0);
                // Not if an arm is in the way.
                if hit.is_some_and(|hit| hit.part == BodyPart::Head) {
                    looks.push((eye, look));
                }
            }
        }
        let seconds = tick as f32 / TICKS_PER_SECOND as f32;
        runner.update(game.now, run(seconds)).unwrap();
    }
    assert!(count > 7 * TICKS_PER_SECOND, "{count}");
    hits.map(|hits| hits as f32 / count as f32)
}

/// To the side, and back every two seconds.
fn sideways(second: f32) -> Command {
    let is_back = (second as u32 / 2).is_multiple_of(2);
    Command {
        side: if is_back { 127 } else { -127 },
        ..Command::default()
    }
}

#[test]
fn a_shot_hits_what_the_shooter_saw() {
    // How long packets take there and back, in milliseconds, the percentage that gets
    // lost, and the ticks from one picture to the next.
    for (trip, loss, every) in [
        (0, 0, 1),
        (100, 0, 1),
        (200, 0, 1),
        // Several commands at once.
        (100, 0, 3),
        (0, 5, 1),
        (100, 5, 1),
        (200, 5, 1),
        (350, 0, 1),
    ] {
        let network = Network::with_faults(Duration::from_millis(trip / 2), loss);
        let [seen, now] = heads(YARD, network, every, sideways);
        // The edge of an arm can decide.
        assert!(seen > 0.99, "{trip} ms, {loss}%, every {every}: {seen}");
        assert!(now < 0.05, "{trip} ms, {loss}%, every {every}: {now}");
    }
}

#[test]
fn a_shot_hits_someone_on_a_lift() {
    let map = b"isotope-map 1
spawn at 6 0 0
spawn at 1 0 0.1
box min -9 -9 -8 max 9 9 -6 texture a
box min 5 -1 -6 max 7 1 0 texture a
entity lift name lift
box min 0 -1 -0.5 max 2 1 0 texture a entity lift";
    let network = Network::with_faults(Duration::from_millis(100), 0);
    let [seen, _] = heads(map, network, 1, |_| Command::default());
    assert!(seen > 0.99, "{seen}");
}
