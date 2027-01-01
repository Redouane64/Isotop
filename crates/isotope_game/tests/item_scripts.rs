// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Items with scripts in a whole game: a player notices at once what their own item does,
//! before the server says so, and only once.

mod unreliable;

use animations::Look;
use assets::{Assets, Folder};
use game_client::session::Session;
use game_server::Server;
use game_shared::{TICKS_PER_SECOND, tick_time};
use glam::Vec3;
use isotope_game::{MODULES, local_server};
use item_scripts::{ItemScripts, Times};
use net_api::Transport;
use net_memory::Network;
use physics_api::Command;
use script_api::Languages;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use unreliable::Unreliable;
use world::{Detail, EntityType, EntityTypes, Item, Message, PlayerId, Value, World};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const ACTIONS: [&str; 3] = ["other", "ring", "throw"];

/// A bell that rings with each press, at most every 12 ticks.
const BELL: &str = r#"
state("rings", 0)
state("ready", 0)

function step(now)
	if pressed("ring") and now >= get("ready") then
		set("rings", get("rings") + 1)
		set("ready", now + 12)
		play_sound("ding", 40)
		play_sound("dong", 40)
		kick(5, 0, 0.2)
		tilt(get("rings"), 0)
		tell("rang", get("rings"))
	end
end"#;

/// A rattle that sounds every 3 ticks while the key is held.
const RATTLE: &str = r#"
state("rings", 0)
state("ready", 0)

function step(now)
	if held("ring") and now >= get("ready") then
		set("rings", get("rings") + 1)
		set("ready", now + 3)
		play_sound("rattle")
		tell("rang", get("rings"))
	end
end"#;

/// A pointer that asks the server who is in its way.
const POINTER: &str = r#"
function step(now)
	if pressed("ring") then
		tell("pointed")
	end
end"#;

/// A stamp that moves the arm of the player.
const STAMP: &str = r#"
function step(now)
	if pressed("ring") then
		act("swing")
	end
end"#;

/// The first player has a can in front of them, which is too low to hide the second.
const MAP: &str = "isotope-map 1\nbox min -60 -60 -1 max 60 60 0 texture a\n\
                   spawn at -5 0 0\nspawn at 0 0 0\n\
                   entity pushable name can carry true\n\
                   box min -4 -0.2 0 max -3.6 0.2 0.8 texture a entity can";
/// Both at once, as with a key for both.
const RING_AND_THROW: &[&str] = &["ring", "throw"];
const LOOK: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

const TAKE: Command = Command {
    use_key: true,
    ..LOOK
};

/// The script of the bell can be another one.
fn files(bell: &str) -> Vec<(String, String)> {
    let files = [
        ("bell.luau", bell),
        ("rattle.luau", RATTLE),
        ("pointer.luau", POINTER),
        ("stamp.luau", STAMP),
    ];
    let files = files.map(|(name, text)| (name.to_string(), text.to_string()));
    files.into()
}

fn scripts() -> ItemScripts {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let long = Duration::from_secs(20);
    let times = Times {
        step: long,
        call: long,
        load: long,
    };
    let languages = registry.slot::<Languages>();
    let (scripts, errors) =
        ItemScripts::new(files(BELL), languages, &ACTIONS.map(String::from), times);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// Players look as in the test files, where the arm has something to do.
fn assets() -> Assets {
    let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let folder = Folder::open(Path::new(files)).unwrap();
    let mut registry = modules::assemble(MODULES).unwrap();
    Assets::new(vec![Box::new(folder)], registry.take().unwrap(), None)
}

/// Of which player the one who tells this points at what, or nothing.
fn pointed_at(world: &World, message: &Message) -> Option<(PlayerId, &'static str)> {
    let [Detail::Player(player)] = message.values() else {
        panic!("{message:?}");
    };
    let way = world.player(*player)?.direction * 100.0;
    let found = world.trace_as_seen_by(*player, way)?;
    found.player.zip(found.part)
}

/// Gives the first player an item, and counts how often it tells that it rang. It also
/// remembers whom the first player pointed at.
fn host() -> EntityType {
    let host = EntityType::new("host", "").property("item", "", "Which one");
    let host = host.state("rang", 0.0, "How often");
    let host = host.state("part", "", "Of whom the first player points at");
    host.logic(|world, id| {
        let first = world.players().first().map(|player| player.id);
        if let Some(player) = first.filter(|player| world.held(*player).is_none()) {
            let item: String = world.get(id, "item")?;
            world.hold(player, Some(Item::new(&item).unwrap()));
        }
        while let Some(message) = world.take_message(id)? {
            if message.name() == "pointed" {
                let found = pointed_at(world, &message);
                assert!(found.is_none_or(|(player, _)| Some(player) != first));
                world.set(id, "part", found.map_or("nobody", |(_, part)| part))?;
                continue;
            }
            let before: f64 = world.get(id, "rang")?;
            let count = Detail::Value(Value::from(before + 1.0));
            assert_eq!(message.values()[1], count);
            world.set(id, "rang", before + 1.0)?;
        }
        Ok(())
    })
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    players: Vec<Session>,
    now: Duration,
}

impl Game {
    /// The first player holds this item. Everyone has been there for a second.
    fn new(network: Network, item: &str, players: Vec<(Box<dyn Transport>, bool)>) -> Self {
        let text = format!("{MAP}\nentity host name host item {item}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut registry = modules::assemble(MODULES).unwrap();
        let mut types: EntityTypes = registry.take().unwrap();
        types.register(host()).unwrap();
        let physics = physics_classic::BACKEND;
        let (mut server, address) =
            local_server(&network, physics, types, "yard", (map, 1), 2).unwrap();
        server.set_actions(ACTIONS.map(String::from));
        server.set_item_scripts(scripts());
        let assets = assets();
        server.set_player_body(hitboxes::Body::load(&assets));
        let animations = Look::load(&assets).animations;
        let mut game = Self {
            network,
            server,
            address,
            players: Vec::new(),
            now: Duration::ZERO,
        };
        for (transport, has_scripts) in players {
            let load = |_: &str| Ok((map_text::parse(MAP.as_bytes()).unwrap(), 1));
            let session = Session::new(transport, game.address, physics, Box::new(load));
            let mut session = session.unwrap();
            session.set_animations(animations.clone());
            if has_scripts {
                session.set_item_scripts(scripts());
            }
            game.players.push(session);
            // So that they join in this order.
            game.run(60, false);
        }
        game
    }

    fn alone(network: Network, item: &str) -> Self {
        let endpoint = Box::new(network.endpoint());
        Self::new(network, item, vec![(endpoint, true)])
    }

    /// What the players hear in each tick, in which the first one holds the key or not.
    fn run(&mut self, ticks: u32, rings: bool) -> Vec<Vec<Vec<String>>> {
        let held: &[&str] = if rings { &["ring"] } else { &[] };
        self.play(ticks, held, |_, _| LOOK)
    }

    /// The same with these actions of the first player, and any commands: they get the
    /// number of the player, and how the first one sees the others.
    fn play(
        &mut self,
        ticks: u32,
        held: &[&str],
        command: impl Fn(usize, &[Vec3]) -> Command,
    ) -> Vec<Vec<Vec<String>>> {
        let tick = |_| {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            let figures = self.players.first().map(|first| first.figures(self.now));
            let seen = figures.into_iter().flatten().map(|figure| figure.position);
            let seen: Vec<Vec3> = seen.collect();
            let players = self.players.iter_mut().enumerate();
            let heard = players.map(|(i, player)| {
                player.hold(if i == 0 { held } else { &[] });
                player.update(self.now, command(i, &seen)).unwrap();
                let sounds = player.take_sounds().into_iter();
                sounds.map(|sound| sound.name().to_string()).collect()
            });
            heard.collect()
        };
        (0..ticks).map(tick).collect()
    }

    /// The same for the first player.
    fn hear(&mut self, ticks: u32, rings: bool) -> Vec<Vec<String>> {
        let heard = self.run(ticks, rings).into_iter();
        heard.map(|mut players| players.remove(0)).collect()
    }

    /// How often it rang, as the first player knows it.
    fn rings(&self) -> f32 {
        let (_, values) = self.players[0].own_item().unwrap();
        let rings = values.iter().find(|(name, _)| *name == "rings");
        rings.unwrap().1
    }

    fn rang(&self) -> f32 {
        let world = self.server.world();
        let host = world.find("host").next().unwrap();
        world.get::<f64>(host, "rang").unwrap() as f32
    }

    /// Whether someone carries the can, and how far it is from where it was.
    fn can(&self) -> (bool, f32) {
        let world = self.server.world();
        let can = world.find("can").next().unwrap();
        let is_carried = world.body(can).unwrap().carried_by.is_some();
        (is_carried, world.pose(can).unwrap().place().x)
    }
}

#[test]
fn a_player_hears_their_own_item_with_the_key_and_once() {
    // 100 ms there and back, without and with lost packets, and then in each direction.
    for (delay, loss) in [(0, 0), (50, 0), (50, 5), (50, 20), (100, 0), (100, 20)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::alone(network, "bell");
        assert_eq!(game.rings(), 0.0);
        for ring in 1..=8 {
            let mut now = game.hear(1, true);
            assert_eq!(now.remove(0), ["ding", "dong"], "{delay} {loss}");
            assert_eq!(game.rings(), ring as f32);
            let (kick, tilt) = game.players[0].take_item_turns();
            assert_eq!(kick.map(|kick| kick.turn.up), Some(5.0));
            assert_eq!(tilt.up, ring as f32);
            let mut later = game.hear(10, true);
            later.extend(game.hear(30, false));
            assert!(later.concat().is_empty(), "{delay} {loss}: {later:?}");
            assert_eq!(game.players[0].take_item_turns().0, None);
        }
        assert_eq!((game.rings(), game.rang()), (8.0, 8.0));
    }
}

#[test]
fn an_item_that_sounds_all_the_time_agrees_with_the_server() {
    for (delay, loss) in [(0, 0), (20, 0), (50, 5), (50, 20), (100, 20)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::alone(network, "rattle");
        let first = game.hear(1, true);
        assert_eq!((first.concat().len(), game.rings()), (1, 1.0));
        let mut heard = 1 + game.hear(600, true).concat().len();
        heard += game.hear(60, false).concat().len();
        let rang = game.rang();
        assert!((190.0..=202.0).contains(&rang), "{delay} {loss}: {rang}");
        assert_eq!(game.rings(), rang, "{delay} {loss}");
        assert_eq!(heard as f32, rang, "{delay} {loss}");
    }
}

#[test]
fn packets_out_of_order_and_twice_do_not_repeat_a_sound() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let endpoint = Box::new(Unreliable::new(network.endpoint()));
    let mut game = Game::new(network, "rattle", vec![(endpoint, true)]);
    let mut heard = game.hear(300, true).concat().len();
    heard += game.hear(120, false).concat().len();
    assert_eq!((game.rings(), heard as f32), (game.rang(), game.rang()));
}

#[test]
fn others_and_a_client_without_the_script_hear_what_the_server_says() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let players = (0..2).map(|_| (Box::new(network.endpoint()) as Box<dyn Transport>, false));
    let players = players.collect();
    let mut game = Game::new(network, "bell", players);
    assert_eq!(game.players[0].own_item(), Some(("bell", vec![])));
    assert_eq!(game.players[1].own_item(), None);
    let at_once = game.run(1, true).remove(0);
    assert!(at_once.concat().is_empty());
    let later = game.run(30, false);
    for player in 0..2 {
        let mut heard: Vec<_> = later.iter().flat_map(|tick| &tick[player]).collect();
        heard.sort();
        assert_eq!(heard, ["ding", "dong"]);
    }
    assert_eq!(game.players[0].take_item_turns().1.up, 1.0);
}

#[test]
fn throwing_what_is_carried_does_not_use_the_item() {
    for delay in [0, 50] {
        let network = Network::with_faults(Duration::from_millis(delay), 0);
        let mut game = Game::alone(network, "rattle");
        game.play(12, &[], |_, _| TAKE);
        game.run(20, false);
        assert!(game.can().0);
        let sounds = game.play(60, RING_AND_THROW, |_, _| LOOK);
        let (is_carried, thrown) = game.can();
        assert!(!is_carried && thrown > 1.0, "{thrown}");
        assert_eq!((game.rings(), game.rang()), (0.0, 0.0));
        assert!(sounds.concat().concat().is_empty(), "{sounds:?}");
        // With a new press, the item works again.
        game.run(20, false);
        game.play(60, RING_AND_THROW, |_, _| LOOK);
        game.run(20, false);
        assert_eq!((game.rings(), game.rang()), (20.0, 20.0));
    }
}

#[test]
fn a_press_that_the_server_does_not_confirm_silences_no_other() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let mut game = Game::alone(network, "bell");
    // The player can't know yet that they carry something, and the server throws it.
    assert!(game.play(3, &[], |_, _| TAKE).concat().concat().is_empty());
    let sounds = game.play(3, RING_AND_THROW, |_, _| LOOK);
    assert_eq!(sounds.concat().concat(), ["ding", "dong"]);
    assert_eq!(game.rings(), 1.0);
    assert!(game.hear(18, false).concat().is_empty());
    assert_eq!((game.rings(), game.rang()), (0.0, 0.0));
    for expected in [1.0, 2.0] {
        let sounds = game.hear(6, true);
        assert_eq!(sounds[0], ["ding", "dong"]);
        assert_eq!(sounds.concat().len(), 2);
        assert!(game.hear(18, false).concat().is_empty());
        assert_eq!((game.rings(), game.rang()), (expected, expected));
    }
}

#[test]
fn an_item_finds_a_player_who_runs_as_its_holder_sees_them() {
    let run = Command { side: 127, ..LOOK };
    // Packets take 100 ms there and back, and then in each direction.
    for delay in [50, 100] {
        let network = Network::with_faults(Duration::from_millis(delay), 0);
        let players = (0..2).map(|_| (Box::new(network.endpoint()) as Box<dyn Transport>, true));
        let players = players.collect();
        let mut game = Game::new(network, "pointer", players);
        // The simple figure, whose chest stays at the same height.
        game.server.set_player_body(hitboxes::Body::default());
        game.play(30, &[], |i, _| if i == 1 { run } else { LOOK });
        game.play(6, &["ring"], |i, seen| {
            if i == 1 {
                return run;
            }
            let eye = Vec3::new(-5.0, 0.0, 1.6256);
            let way = seen[0] + Vec3::Z * 1.1 - eye;
            Command {
                yaw: way.y.atan2(way.x),
                pitch: way.z.atan2(way.truncate().length()),
                ..LOOK
            }
        });
        game.run(30, false);
        let world = game.server.world();
        let host = world.find("host").next().unwrap();
        let part = world.get::<String>(host, "part").unwrap();
        assert_eq!(part, "chest", "{delay}");
    }
}

#[test]
fn a_player_sees_their_own_action_begin_at_once_and_once() {
    let swing = Look::load(&assets()).animations.action_number("swing");
    let swing = swing.unwrap();
    for loss in [0, 20] {
        let network = Network::with_faults(Duration::from_millis(50), loss);
        let mut game = Game::alone(network, "stamp");
        // Also while the server says that the action before has just ended.
        for ticks in 8..60 {
            // How long the action has gone on, in each tick.
            let mut seen = Vec::new();
            for tick in 0..ticks {
                game.run(1, tick < 5);
                let figure = game.players[0].own_figure(game.now, 0.0, 0.0).unwrap();
                let acting = figure.acting.last();
                let acting = acting.filter(|acting| acting.action == swing);
                seen.push(acting.map_or(0.0, |acting| acting.seconds));
            }
            let goes_on = |pair: &[f64]| (pair[1] - pair[0] - tick_time(1)).abs() < 1e-6;
            // At the end of a tick, the picture is on its way there.
            let begun: Vec<f64> = seen[1..].iter().copied().take_while(|s| *s > 0.0).collect();
            assert!(
                begun.len() > 5 && begun[0] < 0.02,
                "{loss} {ticks}: {seen:?}"
            );
            assert!(begun.windows(2).all(goes_on), "{loss} {ticks}: {seen:?}");
            let rest = &seen[1 + begun.len()..];
            assert!(
                rest.iter().all(|seconds| *seconds == 0.0),
                "{loss} {ticks}: {seen:?}"
            );
        }
    }
}

#[test]
fn an_item_can_change_while_client_and_server_play() {
    let same = BELL.replace("ding", "ping").replace("dong", "pong");
    // The number of rings stands where the time was, and the other way round.
    let states = "state(\"rings\", 0)\nstate(\"ready\", 0)";
    let swapped = "state(\"ready\", 0)\nstate(\"rings\", 0)";
    assert!(same.contains(states));
    let other = same.replace(states, swapped);
    for (delay, loss) in [(0, 0), (50, 0), (50, 20)] {
        for (bell, has_same_states) in [(&same, true), (&other, false)] {
            // Who is first, and by how many ticks. A press falls in between if it is long.
            for (client_first, gap) in [(true, 0), (true, 2), (false, 2), (true, 40), (false, 40)] {
                let case = format!("{delay} {loss} {has_same_states} {client_first} {gap}");
                let network = Network::with_faults(Duration::from_millis(delay), loss);
                let mut game = Game::alone(network, "bell");
                for _ in 0..2 {
                    assert_eq!(game.hear(1, true)[0], ["ding", "dong"], "{case}");
                    game.hear(30, false);
                }
                // The server has not run this press yet when the first one changes.
                game.hear(1, true);
                for is_client in [client_first, !client_first] {
                    let errors = match is_client {
                        true => game.players[0].reload_item_scripts(files(bell)),
                        false => game.server.reload_item_scripts(files(bell)),
                    };
                    assert!(errors.is_empty(), "{errors:?}");
                    if is_client == client_first {
                        game.hear(gap / 2, false);
                        game.hear(gap / 2, true);
                    }
                }
                game.hear(60, false);
                let rang = game.rang();
                assert_eq!(rang, if gap > 2 { 4.0 } else { 3.0 }, "{case}");
                assert_eq!(game.rings(), rang, "{case}");
                for ring in 1..=3 {
                    assert_eq!(game.hear(1, true)[0], ["ping", "pong"], "{case}");
                    assert_eq!(game.rings(), rang + ring as f32, "{case}");
                    let later = game.hear(40, false);
                    assert!(later.concat().is_empty(), "{case}: {later:?}");
                    assert_eq!(game.rings(), game.rang(), "{case}");
                }
            }
        }
    }
}

#[test]
fn a_script_can_change_before_the_player_has_joined() {
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let mut game = Game::new(network.clone(), "bell", vec![]);
    let load = |_: &str| Ok((map_text::parse(MAP.as_bytes()).unwrap(), 1));
    let (endpoint, physics) = (Box::new(network.endpoint()), physics_classic::BACKEND);
    let session = Session::new(endpoint, game.address, physics, Box::new(load));
    let mut session = session.unwrap();
    session.set_item_scripts(scripts());
    let new = BELL.replace("ding", "ping");
    assert!(session.reload_item_scripts(files(&new)).is_empty());
    game.players.push(session);
    game.run(60, false);
    assert_eq!(game.hear(1, true)[0], ["ping", "dong"]);
}
