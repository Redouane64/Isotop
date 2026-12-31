// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Entities that scripts define, from the text of a map to players far away.

mod common;

use common::LONG;
use game_client::session::Session;
use game_scripts::Times;
use game_server::{Config, Server};
use glam::Vec3;
use net_api::Network as _;
use physics_api::{Command, Motion};
use std::net::SocketAddr;
use std::time::Duration;
use world::{EffectKind, ScreenPlace, World};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

struct Game {
    network: net_memory::Network,
    server: Server,
    address: SocketAddr,
    players: Vec<Session>,
    map: String,
    now: Duration,
}

impl Game {
    /// Two players on a slow network that loses packets.
    fn new(script: (&str, &str), text: &str) -> Self {
        Self::with(&[script], text)
    }

    fn with(scripts: &[(&str, &str)], text: &str) -> Self {
        let times = Times {
            step: LONG,
            call: LONG,
        };
        let (entity_types, errors) = common::types(scripts, times);
        assert!(errors.is_empty(), "{errors:?}");
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut checked = World::new(common::types(scripts, times).0, TICK);
        let warnings = game_server::create_entities(&mut checked, &map);
        assert_eq!(warnings.total, 0, "{warnings:?}");

        let network = net_memory::Network::with_faults(Duration::from_millis(100), 2);
        let transport = network.open(([127, 0, 0, 1], 0).into()).unwrap();
        let address = transport.address().unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 3,
            entity_types,
        };
        let physics = physics_classic::BACKEND;
        let server = Server::new(transport, physics, config).unwrap();
        let mut game = Self {
            network,
            server,
            address,
            players: Vec::new(),
            map: text.into(),
            now: Duration::ZERO,
        };
        game.join();
        game.join();
        game
    }

    fn join(&mut self) {
        let map = map_text::parse(self.map.as_bytes()).unwrap();
        let load_map = move |_: &str| Ok((map.clone(), 1));
        let transport = Box::new(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, Box::new(load_map));
        self.players.push(session.unwrap());
    }

    /// The first player holds the use key or not, and the others do nothing.
    fn play(&mut self, seconds: f32, use_key: bool) {
        self.command(
            seconds,
            Command {
                use_key,
                ..Command::default()
            },
        );
    }

    /// The first player does this, and the others do nothing.
    fn command(&mut self, seconds: f32, first: Command) {
        for _ in 0..(seconds * 60.0) as u32 {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for (i, player) in self.players.iter_mut().enumerate() {
                let command = if i == 0 { first } else { Command::default() };
                player.update(self.now, command).unwrap();
            }
        }
    }

    /// The first player walks straight there, in at most this many seconds.
    fn walk(&mut self, to: Vec3, seconds: f32) {
        for _ in 0..(seconds * 60.0) as u32 {
            let way = to - self.players[0].player().unwrap().position;
            if way.truncate().length() < 0.5 {
                return;
            }
            self.command(
                1.5 / 60.0,
                Command {
                    forward: 127,
                    yaw: way.y.atan2(way.x),
                    // Over what is in the way.
                    jump: self.now.as_millis() % 500 < 250,
                    ..Command::default()
                },
            );
        }
        let at = self.players[0].player().unwrap().position;
        panic!("got to {at}, not to {to}");
    }

    /// What a player reads in a place on the screen.
    fn read(&self, player: usize, place: ScreenPlace) -> &str {
        let mut texts = self.players[player].texts().iter();
        let text = texts.find(|(other, _)| *other == place);
        text.map_or("", |(_, text)| text.as_str())
    }

    /// The names of what each player heard since the last call.
    fn heard(&mut self) -> Vec<Vec<String>> {
        let names = |player: &mut Session| {
            let sounds = player.take_sounds();
            sounds.iter().map(|sound| sound.name().into()).collect()
        };
        self.players.iter_mut().map(names).collect()
    }

    /// Whether every player sees the shapes of the first entity here.
    fn check_seen(&self, expected: Vec3) {
        for player in &self.players {
            let seen = player.movers(self.now)[0];
            assert!(seen.distance(expected) < 0.001, "{seen}, not {expected}");
        }
    }
}

const ROOM: &str = "isotope-map 1
spawn at 0 0 0
spawn at 0 3 0
box min -9 -9 -1 max 9 9 0 texture a";

#[test]
fn a_type_in_the_language_for_tests_works_for_every_player() {
    let script = r#"
        entity_type "switch" "Starts_others_a_little_later"
        needs_shapes
        links "target" "What_it_starts"
        state "used_at" 0 "When"
        function used self
            let now = time
            set self "used_at" now
            set_timer self 0.5
        end
        function timer self
            activate_links self "target"
        end"#;
    let map = format!(
        "{ROOM}
        entity door name hatch move \"0 0 2\" speed 8 wait -1
        box min 5 5 0 max 6 6 2 texture a entity hatch
        entity switch name switch target hatch
        box min 1 -1 0 max 1.2 1 2 texture a entity switch"
    );
    let mut game = Game::new(("scripts/switch.toy", script), &map);
    game.play(1.0, false);
    game.check_seen(Vec3::ZERO);
    game.play(2.0, true);
    game.check_seen(Vec3::Z * 2.0);
    let world = game.server.world();
    let switch = world.find("switch").next().unwrap();
    assert!(world.get::<f64>(switch, "used_at").unwrap() > 0.5);
}

#[test]
fn own_actions_of_each_player_reach_scripts_by_name() {
    let script = "entity_type('flares', 'x')
        local count = {}
        function tick(self)
            for _, player in players() do
                if was_pressed(player, 'flare') then
                    count[player] = (count[player] or 0) + 1
                    show_text('top', `{count[player]} flares`, player)
                end
                show_text('bottom', if is_held(player, 'boost') then 'fast' else 'slow', player)
            end
        end";
    let map = format!("{ROOM}\nentity flares name flares");
    let mut game = Game::new(("scripts/flares.luau", script), &map);
    let names = ["boost", "flare"].map(String::from);
    game.server.set_actions(names);
    game.play(1.0, false);
    let seen = |game: &Game, player| {
        [ScreenPlace::Top, ScreenPlace::Bottom].map(|place| game.read(player, place).to_string())
    };
    assert_eq!(seen(&game, 0), ["", "slow"]);

    // For a single command, on a network that loses packets.
    for _ in 0..3 {
        game.players[1].hold(&["flare"]);
        game.play(1.0 / 60.0, false);
        game.players[1].hold(&[]);
        game.play(0.1, false);
    }
    game.play(1.0, false);
    assert_eq!(seen(&game, 0), ["", "slow"]);
    assert_eq!(seen(&game, 1), ["3 flares", "slow"]);

    // The first client has other files, where another action comes first. The server
    // knows only one of the two.
    game.players[0].hold(&["anchor", "boost"]);
    game.play(1.0, false);
    assert_eq!(seen(&game, 0), ["", "fast"]);
    assert_eq!(seen(&game, 1), ["3 flares", "slow"]);
}

/// The first blocks of code in `docs/scripts.md` below this heading.
fn tutorial(heading: &str) -> [String; 2] {
    let text = include_str!("../../../docs/scripts.md").replace("\r\n", "\n");
    let (_, text) = text.split_once(heading).unwrap();
    let block = |start: &str| {
        let (_, rest) = text.split_once(start).unwrap();
        rest.split_once("```").unwrap().0.to_string()
    };
    [block("```luau\n"), block("```text\n")]
}

#[test]
fn the_tutorial_works_for_every_player() {
    let [script, entity] = tutorial("## Your first script");
    let map = format!("{ROOM}\n{entity}");
    let mut game = Game::new(("scripts/pillar.luau", &script), &map);
    game.play(1.0, false);
    game.check_seen(Vec3::ZERO);
    assert_eq!(game.players[0].usable(), Some(0));
    game.play(1.5, true);
    let down = Vec3::new(0.0, 0.0, -1.9);
    game.check_seen(down);
    let uses = |game: &Game| -> f64 {
        let world = game.server.world();
        let pillar = world.find("pillar").next().unwrap();
        world.get(pillar, "uses").unwrap()
    };
    assert_eq!(uses(&game), 1.0);
    // The timer brings it back, and holding the key is not another press.
    game.play(4.0, true);
    game.check_seen(Vec3::ZERO);
    assert_eq!(uses(&game), 1.0);
}

#[test]
fn a_player_who_joins_later_sees_the_same() {
    let script = "entity_type('wall', 'x')
        property('goes', false, 'Whether it is removed')
        function used(self)
            if get(self, 'goes') then remove(self) else move_to(self, vector.create(0, 0, -1), 4) end
        end";
    for (goes, seen) in [(false, -Vec3::Z), (true, Vec3::splat(-2000.0))] {
        let map = format!(
            "{ROOM}
            entity wall name wall goes {goes}
            box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity wall"
        );
        let mut game = Game::new(("scripts/wall.luau", script), &map);
        game.play(1.0, false);
        game.play(1.5, true);
        game.check_seen(seen);
        game.join();
        game.play(1.5, false);
        assert_eq!(game.players.len(), 3);
        game.check_seen(seen);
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
    fire: false,
    reload: false,
};

#[test]
fn everyone_sees_a_thing_break_once_where_it_was() {
    let script = "entity_type('crate', 'x')
        function used(self) move_to(self, vector.create(0, 0, 1), 4) set_timer(self, 1) end
        function timer(self) shatter(self) end";
    let map = format!(
        "{ROOM}
        entity crate name crate
        box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity crate"
    );
    let mut game = Game::new(("scripts/crate.luau", script), &map);
    game.play(1.0, false);
    game.play(3.0, true);
    game.join();
    game.play(1.5, false);
    let breaks = game.players.iter_mut().map(|player| {
        let breaks = player.take_breaks();
        breaks.iter().map(|broken| broken.place).collect()
    });
    let breaks: Vec<Vec<Vec3>> = breaks.collect();
    // Who joins later only sees that it is gone.
    assert_eq!(breaks, [vec![Vec3::Z], vec![Vec3::Z], vec![]]);
    game.check_seen(Vec3::splat(-2000.0));
}

#[test]
fn what_comes_back_can_break_again() {
    let script = "entity_type('pane', 'x')
        function used(self) shatter(self, true) set_timer(self, 1) end
        function timer(self) show(self) end";
    let map = format!(
        "{ROOM}
        entity pane name pane
        box min 1 -0.5 0 max 1.5 0.5 2 texture glass entity pane"
    );
    let mut game = Game::new(("scripts/pane.luau", script), &map);
    let mut breaks = [0; 3];
    let mut count = |game: &mut Game| {
        for (count, player) in breaks.iter_mut().zip(&mut game.players) {
            *count += player.take_breaks().len();
        }
        breaks
    };
    game.play(1.0, false);
    game.play(0.5, true);
    game.check_seen(Motion::gone().end());
    assert_eq!(count(&mut game), [1, 1, 0]);
    game.join();
    game.play(1.5, false);
    game.check_seen(Vec3::ZERO);
    assert_eq!(count(&mut game), [1, 1, 0]);
    game.play(0.5, true);
    game.check_seen(Motion::gone().end());
    assert_eq!(count(&mut game), [2, 2, 1]);
}

#[test]
fn the_alarm_sounds_once_for_every_player_when_one_crosses_its_beam() {
    let [script, entity] = tutorial("## An alarm");
    let map = format!("{ROOM}\n{entity}");
    let mut game = Game::new(("scripts/alarm.luau", &script), &map);
    game.play(1.0, false);
    assert_eq!(game.heard(), [[""; 0]; 2]);
    // To the other side of the beam, which is 2.1 metres ahead.
    game.command(1.0, FORWARD);
    game.play(0.5, false);
    assert!(game.players[0].player().unwrap().position.x > 3.0);
    assert_eq!(game.heard(), [["alarm"]; 2]);
    game.play(3.0, false);
    assert_eq!(game.heard(), [[""; 0]; 2]);
    // And back again.
    let yaw = std::f32::consts::PI;
    game.command(1.0, Command { yaw, ..FORWARD });
    game.play(0.5, false);
    assert_eq!(game.heard(), [["alarm"]; 2]);
}

#[test]
fn only_players_near_a_sound_hear_it_and_who_joins_later_does_not() {
    let script = "entity_type('bell', 'x')
        function used(self)
            play_sound('near', player_place(user(self)), 2.5)
            play_sound('far', self, 100)
        end";
    // The second player is 3 metres from the first.
    let map = format!(
        "{ROOM}
        entity bell name bell
        box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity bell"
    );
    let mut game = Game::new(("scripts/bell.luau", script), &map);
    game.play(1.0, false);
    game.play(1.5, true);
    let [first, second] = &game.heard()[..] else {
        panic!("two play");
    };
    let mut first = first.clone();
    first.sort();
    assert_eq!(
        (&first[..], &second[..]),
        (&["far".into(), "near".into()][..], &["far".into()][..])
    );
    game.join();
    game.play(1.5, true);
    assert_eq!(game.heard()[2], [""; 0]);
}

#[test]
fn effects_reach_whom_they_are_for_once_and_never_change_where_one_aims() {
    let script = "entity_type('bomb', 'x')
        function used(self)
            show_message('for all', 5)
            show_message('for one', 5, user(self))
            shake_screen(place(self), 10, 3, 50)
            flash_screen(vector.create(255, 0, 0), 1)
        end";
    let map = format!(
        "{ROOM}
        entity bomb name bomb
        box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity bomb"
    );
    let mut game = Game::new(("scripts/bomb.luau", script), &map);
    game.play(1.0, false);
    let before = *game.players[0].player().unwrap();
    game.play(1.5, true);
    game.join();
    game.play(1.5, true);
    let shown = game.players.iter_mut().map(|player| {
        let effects = player.take_effects();
        let count = |text: &str| {
            let text = EffectKind::Message(text.into());
            effects.iter().filter(|e| *e.kind() == text).count()
        };
        [effects.len(), count("for all"), count("for one")]
    });
    let shown: Vec<_> = shown.collect();
    // Who joins later has missed them.
    assert_eq!(shown, [[4, 1, 1], [3, 1, 0], [0, 0, 0]]);
    let after = game.players[0].player().unwrap();
    assert_eq!(
        (before.position, before.velocity),
        (after.position, after.velocity)
    );
}

#[test]
fn texts_stay_on_the_screens_they_are_for() {
    let script = "entity_type('score', 'x')
        local uses = 0
        function used(self)
            uses = uses + 1
            show_text('top', `uses: {uses}`)
            show_text('bottom', 'for all')
            show_text('bottom', 'for one', user(self))
            show_text('top left', if uses == 1 then 'first' else nil)
        end";
    let map = format!(
        "{ROOM}
        entity score name score
        box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity score"
    );
    let seen = |game: &Game| -> Vec<String> {
        let texts = game.players.iter().map(|player| {
            let texts = player.texts().iter();
            let texts = texts.map(|(place, text)| format!("{}={}", place.name(), text.as_str()));
            texts.collect::<Vec<_>>().join(" ")
        });
        texts.collect()
    };
    let mut game = Game::new(("scripts/score.luau", script), &map);
    game.play(1.0, false);
    assert_eq!(seen(&game), ["", ""]);
    game.play(1.0, true);
    let one = "top left=first top=uses: 1 bottom=for one";
    let other = "top left=first top=uses: 1 bottom=for all";
    assert_eq!(seen(&game), [one, other]);
    // Long after it was written.
    game.play(3.0, false);
    game.join();
    game.play(2.0, false);
    assert_eq!(seen(&game), [one, other, other]);
    game.play(1.0, true);
    let other = "top=uses: 2 bottom=for all";
    assert_eq!(seen(&game), ["top=uses: 2 bottom=for one", other, other]);
}

/// A file of the project with the two game modes.
macro_rules! mode {
    ($file:literal) => {
        (
            $file,
            include_str!(concat!("../../../examples/game-modes/", $file)),
        )
    };
}

fn messages(player: &mut Session) -> Vec<String> {
    let effects = player.take_effects().into_iter();
    let texts = effects.filter_map(|effect| match effect.kind() {
        EffectKind::Message(text) => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

#[test]
fn whoever_holds_the_hill_alone_wins_the_round() {
    let map = mode!("maps/hill.map").1.replace("goal 30", "goal 5");
    let mut game = Game::with(&[mode!("scripts/hill.luau")], &map);
    game.play(2.0, false);
    assert_eq!(game.read(0, ScreenPlace::Top), "Nobody holds the hill");
    game.walk(Vec3::new(-1.0, -1.0, 1.0), 5.0);
    game.play(3.0, false);
    assert_eq!(game.read(1, ScreenPlace::Top), "The hill is held");
    game.play(4.0, false);
    assert_eq!(messages(&mut game.players[0]), ["You win!"]);
    assert_eq!(messages(&mut game.players[1]), ["Another player wins"]);
    assert_eq!(game.read(0, ScreenPlace::TopRight), "You: 5 of 5\nBest: 5");
    assert_eq!(game.read(1, ScreenPlace::TopRight), "You: 0 of 5\nBest: 5");
    assert!(game.read(1, ScreenPlace::Top).starts_with("Next round in "));
    // They still stand there when the next round starts.
    game.play(6.5, false);
    let score = game.read(0, ScreenPlace::TopRight);
    assert!(
        score.ends_with("Best: 2") || score.ends_with("Best: 3"),
        "{score}"
    );
}

#[test]
fn a_race_counts_flags_in_their_order_and_keeps_the_best_time() {
    let map = mode!("maps/race.map").1.replace("laps 2", "laps 1");
    let scripts = [mode!("scripts/race.luau"), mode!("scripts/flag.luau")];
    let mut game = Game::with(&scripts, &map);
    game.play(1.0, false);
    assert_eq!(game.read(0, ScreenPlace::Top), "Run to flag 1 to start");
    assert_eq!(game.read(0, ScreenPlace::TopRight), "No time yet");
    let track = [
        Vec3::new(0.0, -7.2, 0.0),
        Vec3::new(12.5, -7.0, 0.0),
        Vec3::new(12.0, 6.5, 0.0),
        Vec3::new(4.0, 9.0, 0.0),
        Vec3::new(-1.5, 5.3, 0.0),
        Vec3::new(-12.0, 6.5, 0.0),
        Vec3::new(-12.0, -6.5, 0.0),
    ];
    for (place, flag) in track.into_iter().zip([2, 2, 3, 3, 3, 4, 1]) {
        game.walk(place, 8.0);
        game.play(0.5, false);
        let text = format!("Lap 1 of 1, on to flag {flag}");
        assert_eq!(game.read(0, ScreenPlace::Top), text, "at {place}");
    }
    game.walk(track[0], 8.0);
    game.play(1.0, false);
    let [message] = &messages(&mut game.players[0])[..] else {
        panic!("not one message");
    };
    let (seconds, rest) = message.split_once(' ').unwrap();
    assert_eq!(rest, "seconds, the best time!");
    assert!(seconds.parse::<f32>().unwrap() > 5.0);
    let best = format!("Best: {seconds} s");
    assert_eq!(game.read(1, ScreenPlace::TopRight), best);
    // The other one never started.
    assert_eq!(game.read(1, ScreenPlace::Top), "Run to flag 1 to start");
}

#[test]
fn a_flood_of_effects_stays_small() {
    let script = "entity_type('spam', 'x')
        function activated(self) end
        function tick(self)
            for i = 1, 100 do show_message(`{i} {time()}`, 5) end
        end";
    let map = format!("{ROOM}\nentity spam name spam");
    let mut game = Game::new(("scripts/spam.luau", script), &map);
    game.play(2.0, false);
    let count = game.players[0].take_effects().len();
    assert!((1..=32).contains(&count), "{count}");
    assert!(game.server.world().effects().len() <= 64);
}

#[test]
fn a_push_moves_a_player_the_same_way_on_both_sides() {
    let script = "entity_type('fan', 'x')
        state('landed', vector.zero, 'x')
        function used(self)
            push(user(self), vector.create(-3, 0, 8))
            set_timer(self, 3)
        end
        function timer(self)
            set(self, 'landed', (player_place(user(self))))
        end";
    let map = format!(
        "{ROOM}
        entity fan name fan
        box min 1 -0.5 0 max 1.5 0.5 2 texture metal entity fan"
    );
    let mut game = Game::new(("scripts/fan.luau", script), &map);
    game.play(1.0, false);
    let mut top = 0.0f32;
    for _ in 0..60 {
        game.play(1.0 / 60.0, true);
        top = top.max(game.players[0].player().unwrap().position.z);
    }
    // As high as 8 metres per second go, less the time until the player knew.
    assert!((0.8..1.7).contains(&top), "{top}");
    game.play(4.0, false);
    let world = game.server.world();
    let fan = world.find("fan").next().unwrap();
    let landed: Vec3 = world.get(fan, "landed").unwrap();
    assert!(landed.x < -1.5 && landed.z.abs() < 0.01, "{landed}");
    let seen = game.players[0].player().unwrap().position;
    assert!(seen.distance(landed) < 0.01, "{seen}, not {landed}");
    // The other one stood still.
    assert!(game.players[1].player().unwrap().position.x.abs() < 0.01);
}

#[test]
fn a_door_that_is_held_open_shuts_on_nobody() {
    let script = "entity_type('hatch', 'x')
        state('blocks', 0, 'x')
        function used(self) move_to(self, vector.create(0, 0, 2.2), 4) end
        function released(self) move_to(self, vector.zero, 1) end
        function blocked(self)
            set(self, 'blocks', get(self, 'blocks') + 1)
            move_to(self, vector.create(0, 0, 2.2), 4)
        end";
    let map = format!(
        "{ROOM}
        entity hatch name hatch
        box min 1 -1 0 max 1.5 1 2 texture metal entity hatch"
    );
    let mut game = Game::new(("scripts/hatch.luau", script), &map);
    game.play(1.0, false);
    game.play(1.5, true);
    game.check_seen(Vec3::Z * 2.2);
    game.play(3.0, false);
    game.check_seen(Vec3::ZERO);
    // Now below it when it comes down.
    game.play(1.5, true);
    game.command(0.08, FORWARD);
    game.play(2.0, false);
    let x = game.players[0].player().unwrap().position.x;
    assert!((0.7..1.8).contains(&x), "{x}");
    let world = game.server.world();
    let hatch = world.find("hatch").next().unwrap();
    assert_eq!(world.get::<f64>(hatch, "blocks").unwrap(), 1.0);
    game.check_seen(Vec3::Z * 2.2);
}

const BARRIER: (&str, &str) = (
    "scripts/barrier.luau",
    r#"entity_type("barrier", "Hides and shows itself when used, or by itself")
needs_shapes()
property("shown_after", 0, "Seconds until it is shown again")
state("uses", 0, "")

function used(self)
	set(self, "uses", get(self, "uses") + 1)
	hide(self)
	set_timer(self, get(self, "shown_after"))
end

function timer(self)
	show(self)
end"#,
);

#[test]
fn what_is_hidden_is_gone_for_everyone_until_it_is_shown() {
    let map = format!(
        "{ROOM}
entity barrier name barrier shown_after 4
box min 1 -1 0 max 1.2 1 2 texture a entity barrier"
    );
    let mut game = Game::new(BARRIER, &map);
    let gone = Motion::gone().end();
    game.play(1.0, false);
    game.check_seen(Vec3::ZERO);
    game.play(0.5, true);
    game.check_seen(gone);
    // Whoever joins now never sees it, and the key does not find it.
    game.join();
    for _ in 0..30 {
        game.play(1.0 / 60.0, true);
        let late = &game.players[2];
        assert!(late.player().is_none() || late.movers(game.now) == [gone]);
    }
    game.play(0.5, false);
    game.play(0.5, true);
    let uses = |game: &Game| {
        let world = game.server.world();
        world.get::<f64>(world.find("barrier").next().unwrap(), "uses")
    };
    assert_eq!(uses(&game), Ok(1.0));
    // Nothing is in the way, until it stands around the player who walks there.
    let walk = Command {
        forward: 100,
        ..Command::default()
    };
    let x = |game: &Game| game.players[0].player().unwrap().position.x;
    let slowly = Command {
        forward: 40,
        ..walk
    };
    while x(&game) < 0.8 {
        game.command(1.0 / 60.0, slowly);
    }
    game.play(4.0, false);
    let inside = x(&game);
    assert!((0.8..1.5).contains(&inside), "{inside}");
    game.check_seen(gone);
    // Once the player has left, it stops them.
    game.command(1.0, walk);
    game.check_seen(Vec3::ZERO);
    assert!(x(&game) > 2.0);
    let back = Command {
        yaw: std::f32::consts::PI,
        ..walk
    };
    game.command(2.0, back);
    assert!((x(&game) - 1.6064).abs() < 0.01, "{}", x(&game));
}

#[test]
fn a_jump_is_never_seen_as_a_movement() {
    let script = r#"entity_type("jumper", "Goes somewhere else at once")
needs_shapes()
state("begun", false, "")

function tick(self)
	if not get(self, "begun") then
		set(self, "begun", true)
		move_to(self, vector.create(0, 0, 1.5))
	end
end

function used(self)
	move_to(self, vector.zero)
end"#;
    // More than fit in one snapshot.
    let mut map = format!(
        "{ROOM}
entity jumper name first
box min 1 -1 0 max 1.2 1 2 texture a entity first"
    );
    for i in 0..30 {
        map += &format!(
            "\nentity jumper name j{i}\nbox min {i} 5 0 max {i}.9 6 1 texture a entity j{i}"
        );
    }
    let mut game = Game::new(("scripts/jumper.luau", script), &map);
    let far = Vec3::Z * 1.5;
    let check = |game: &Game| {
        for player in &game.players {
            for seen in player.movers(game.now) {
                assert!(seen == Vec3::ZERO || seen == far, "{seen}");
            }
        }
    };
    for tick in 0..240 {
        if tick == 100 {
            game.join();
        }
        game.play(1.0 / 60.0, false);
        check(&game);
    }
    game.check_seen(far);
    for _ in 0..120 {
        game.play(1.0 / 60.0, true);
        check(&game);
    }
    game.check_seen(Vec3::ZERO);
}

#[test]
fn a_jump_pushes_nobody_even_if_a_movement_follows_at_once() {
    let script = "entity_type('wall', 'x')
        function used(self)
            move_to(self, vector.create(-1.1, 0, 0))
            move_to(self, vector.create(-1.1, 0, 3), 4)
        end";
    let map = format!(
        "{ROOM}
        entity wall name wall
        box min 1 -1 0 max 1.2 1 2 texture a entity wall"
    );
    let mut game = Game::new(("scripts/wall.luau", script), &map);
    game.play(1.0, false);
    let place = |game: &Game| game.players[0].player().unwrap().position;
    let before = place(&game);
    game.play(1.5, true);
    // It jumps to where the player stands, and appears once it is above them.
    game.check_seen(Vec3::new(-1.1, 0.0, 3.0));
    assert!(place(&game).distance(before) < 0.001, "{}", place(&game));
}

#[test]
fn nobody_touches_what_waits_to_appear() {
    let script = "entity_type('block', 'x')
        state('touches', 0, 'x')
        function started(self) hide(self) set_timer(self, 1) end
        function timer(self) show(self) end
        function touched(self) set(self, 'touches', get(self, 'touches') + 1) end";
    let map = format!(
        "{ROOM}
        entity block name block
        box min -0.5 -1 0 max 0.5 1 2 texture a entity block"
    );
    let mut game = Game::new(("scripts/block.luau", script), &map);
    let touches = |game: &Game| {
        let world = game.server.world();
        world.get::<f64>(world.find("block").next().unwrap(), "touches")
    };
    game.play(2.0, false);
    game.check_seen(Motion::gone().end());
    assert_eq!(touches(&game), Ok(0.0));
    // It appears once the player has left, who then comes back to it.
    game.command(1.0, FORWARD);
    game.play(0.5, false);
    game.check_seen(Vec3::ZERO);
    let yaw = std::f32::consts::PI;
    let before = touches(&game).unwrap();
    game.command(2.0, Command { yaw, ..FORWARD });
    assert_eq!(touches(&game), Ok(before + 1.0));
}
