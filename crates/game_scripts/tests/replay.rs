// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A game that was recorded runs again just as it was, with scripts, chance and players
//! on a bad network.

mod common;

use common::LONG;
use game_client::session::Session;
use game_scripts::Times;
use game_server::{About, Config, Differs, Progress, ReplayError, Server, Traveler, Traveling};
use glam::Vec3;
use net_api::Network as _;
use net_api::slow::Faults;
use physics_api::Command;
use recordings::{Event, Recording, Writer};
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::Duration;
use world::{Channel, PlayerName, TalkText, Value};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// Moves by chance, both that of the engine and that of Luau, pushes whoever comes near and
/// does what players write. Players fall by chance too, get up again and leave bodies behind.
const IMP: &str = r#"
entity_type("imp", "For tests")
needs_shapes()
state("seen", "", "What it read last")
state("falls", 0, "How often someone has fallen")

function tick(self)
	local at = vector.create(random(-3, 3), math.random() * 3, 0)
	if random(0, 1) < 0.05 then
		move_to(self, at, 4)
	end
	for _, player in players() do
		if player_delay(player) > 0.02 and random(0, 1) < 0.02 then
			push(player, vector.create(random(-3, 3), 0, 3))
		end
		if player_fallen(player) then
			if random(0, 1) < 0.02 then
				player_rise(player)
			end
		elseif random(0, 1) < 0.01 then
			player_leave_body(player, 2, vector.create(0, random(-3, 3), 2))
			player_fall(player, vector.create(random(-5, 5), 0, 3))
			set(self, "falls", get(self, "falls") + 1)
		end
	end
end

function said(self, player, channel, text)
	set(self, "seen", text)
	create("relay", text)
end
"#;

const MAP: &str = "isotope-map 1
box min -11 -11 -1 max 11 11 0 texture a
box min -11 -11 0 max -10 11 4 texture a
box min 10 -11 0 max 11 11 4 texture a
box min -10 -11 0 max 10 -10 4 texture a
box min -10 10 0 max 10 11 4 texture a
box min 3 3 0 max 4 4 1 texture a entity imp
entity imp name imp
entity pushable name crate turns true
box min -0.5 1 1 max 0.3 1.8 1.8 texture a entity crate
spawn at 0 0 0 facing 90
spawn at 4 0 0 facing 180
spawn at -4 0 0";

#[derive(Clone, Default)]
struct File(Rc<RefCell<Vec<u8>>>);

impl Write for File {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Game {
    server: Server,
    network: net_memory::Network,
    now: Duration,
}

fn game(script: &str) -> Game {
    let times = Times {
        step: LONG,
        call: LONG,
    };
    let (types, errors) = common::types(&[("imp.luau", script)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let network = net_memory::Network::default();
    let any = "127.0.0.1:0".parse().unwrap();
    let map = map_text::parse(MAP.as_bytes()).unwrap();
    let config = Config {
        map: &map,
        map_name: "room".into(),
        map_checksum: 1,
        max_players: 3,
        entity_types: types,
    };
    let server = Server::new(network.open(any).unwrap(), physics_classic::BACKEND, config);
    let mut server = server.unwrap();
    server.let_fall(rigid_small::BACKEND, &map);
    Game {
        server,
        network,
        now: Duration::ZERO,
    }
}

impl Game {
    fn join(&self, name: &str) -> Session {
        let transport = self.network.open("127.0.0.1:0".parse().unwrap()).unwrap();
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let load = move |_: &str| Ok((map.clone(), 1));
        // The server was the first to open.
        let server = "127.0.0.1:1".parse().unwrap();
        let session = Session::new(transport, server, physics_classic::BACKEND, Box::new(load));
        let mut session = session.unwrap();
        session.set_name(PlayerName::new(name));
        session.set_faults(Faults {
            delay: Duration::from_millis(40),
            loss_percent: 5,
        });
        session
    }

    fn step(&mut self) {
        self.now += TICK;
        self.server.update(self.now);
    }
}

/// Two players run about for some seconds, one of whom leaves and comes back. Returns the
/// recording, and the world and the players at the end.
fn recorded(seconds: u32, has_talk: bool) -> (Vec<u8>, Vec<u8>, Vec<Vec3>) {
    let mut game = game(IMP);
    let file = File::default();
    game.server
        .set_rule("speed", Some(Value::Number(2.0)))
        .unwrap();
    game.server.allow_cheats(true);
    let about = About {
        content: 5,
        has_talk,
    };
    game.server.record(Box::new(file.clone()), about).unwrap();
    let mut players = [Some(game.join("Ada")), None];
    for step in 0..seconds * 60 {
        match step {
            50 => players[1] = Some(game.join("Grace")),
            200 => {
                let text = TalkText::new("open").unwrap();
                let all = Channel::new("all").unwrap();
                assert!(players[0].as_mut().unwrap().say(all, text));
            }
            250 => players[1].take().unwrap().leave(),
            300 => players[1] = Some(game.join("Grace")),
            _ => {}
        }
        game.step();
        for (i, player) in players.iter_mut().enumerate() {
            let Some(player) = player else { continue };
            let command = Command {
                forward: if step / 40 % 3 == 0 { -127 } else { 127 },
                side: (step / 25 % 3) as i8 * 60 - 60,
                yaw: (step as f32 * 0.02 * (i + 1) as f32).sin() * 3.0,
                pitch: 0.1,
                jump: step % 70 < 5,
                duck: step % 200 > 170,
                use_key: false,
            };
            player.update(game.now, command).unwrap();
        }
    }
    let figures = game.server.figures().map(|(_, figure)| figure.position);
    let (world, figures) = (game.server.world().save(), figures.collect());
    drop(game);
    (Rc::unwrap_or_clone(file.0).into_inner(), world, figures)
}

fn replayed(bytes: Vec<u8>, script: &str) -> (Progress, Game) {
    let mut game = game(script);
    game.server.replay(Recording::read(bytes).unwrap()).unwrap();
    while !game.server.progress().unwrap().has_ended() {
        game.step();
    }
    (game.server.progress().unwrap().clone(), game)
}

#[test]
fn a_recorded_game_ends_as_it_did() {
    let seconds = std::env::var("SECONDS").map_or(20, |seconds| seconds.parse().unwrap());
    let (bytes, world, figures) = recorded(seconds, true);
    println!("{} bytes in {seconds} s", bytes.len());
    assert!(bytes.len() < 2000 * seconds as usize, "{}", bytes.len());
    let (progress, mut game) = replayed(bytes, IMP);
    assert_eq!(progress.difference, None);
    assert_eq!((progress.farthest, progress.left_out), (0.0, 0));
    assert_eq!(progress.tick, seconds * 60);
    assert!(game.server.world().save() == world);
    let world = game.server.world();
    let crate_id = world.find("crate").next().unwrap();
    let pose = world.pose(crate_id).unwrap();
    assert!(pose.is_turned() && pose.place().length() > 1.0, "{pose:?}");
    let imp = game.server.world().find("imp").next().unwrap();
    let falls: f64 = game.server.world().get(imp, "falls").unwrap();
    assert!(falls >= 3.0, "{falls}");
    let places = |game: &Game| -> Vec<Vec3> {
        let figures = game.server.figures();
        figures.map(|(_, figure)| figure.position).collect()
    };
    assert_eq!(places(&game), figures);
    assert_eq!(figures.len(), 2);
    // At the end, it stands still.
    (0..5).for_each(|_| game.step());
    assert_eq!(places(&game), figures);
}

#[test]
fn someone_else_can_watch() {
    let (bytes, ..) = recorded(8, true);
    let mut game = game(IMP);
    game.server.replay(Recording::read(bytes).unwrap()).unwrap();
    let mut watcher = game.join("");
    watcher.set_faults(Faults::default());
    let mut most = 0;
    while !game.server.progress().unwrap().has_ended() {
        game.step();
        game.server.watch_from(Vec3::new(0.0, 0.0, 2.0));
        watcher.update(game.now, Command::default()).unwrap();
        let shown = watcher.figures(game.now);
        // After both players come the bodies that were left behind.
        most = most.max(shown.len());
        if let [first, _, ..] = &shown[..] {
            // They are shown a moment late, and nobody is as fast as this.
            let mut places = game.server.figures().map(|(_, figure)| figure.position);
            assert!(places.any(|place| place.distance(first.position) < 3.0));
        }
    }
    assert!(most >= 2, "{most}");
    assert_eq!(watcher.players().len(), 2);
    assert_eq!(game.server.progress().unwrap().difference, None);
}

#[test]
fn without_their_consent_nothing_says_who_played() {
    let (bytes, ..) = recorded(6, false);
    let text = String::from_utf8_lossy(&bytes);
    for private in ["Ada", "Grace", "open", "127.0.0.1"] {
        assert!(!text.contains(private), "{private}");
    }
    let mut recording = Recording::read(bytes.clone()).unwrap();
    while let Some(event) = recording.next_event() {
        assert!(!matches!(event, Event::Said { .. }));
    }
    // The script read it, and made something that the replay lacks.
    let (progress, _) = replayed(bytes, IMP);
    assert_eq!(progress.left_out, 1);
    let difference = progress.difference.unwrap();
    assert!((200..260).contains(&difference.tick), "{difference:?}");
}

#[test]
fn the_first_moment_that_differs_is_told() {
    let (bytes, ..) = recorded(5, true);
    let other = IMP.replace(
        "function tick(self)",
        "local ticks = 0\nfunction tick(self)\nticks += 1\nif ticks == 100 then random(0, 1) end",
    );
    let (progress, _) = replayed(bytes.clone(), &other);
    let difference = progress.difference.unwrap();
    assert_eq!((difference.tick, difference.what), (100, Differs::Players));
    // What is not in the checksum of every tick shows within a second.
    let other = IMP.replace(
        "function tick(self)",
        "local ticks = 0\nfunction tick(self)\nticks += 1\nif ticks == 130 then set(self, 'seen', 'x') end",
    );
    let (progress, _) = replayed(bytes, &other);
    let difference = progress.difference.unwrap();
    assert_eq!((difference.tick, difference.what), (180, Differs::World));
}

#[test]
fn names_that_are_left_out_are_counted() {
    for (has_talk, left_out) in [(false, 2), (true, 0)] {
        let (bytes, ..) = recorded(4, has_talk);
        assert_eq!(replayed(bytes, IMP).0.names_left_out, left_out);
    }
}

#[test]
fn a_script_can_choose_its_own_numbers() {
    let imp = |seed: &str| {
        let script = format!(
            "entity_type('imp', 'For tests')
            needs_shapes()
            state('seen', '', '')
            {seed}
            function started(self)
                set(self, 'seen', `{{math.random(1, 1000000)}}`)
            end"
        );
        let mut game = game(&script);
        (0..5).for_each(|_| game.step());
        let imp = game.server.world().find("imp").next().unwrap();
        game.server.world().get::<String>(imp, "seen").unwrap()
    };
    let own = imp("math.randomseed(42)");
    assert!(own == imp("math.randomseed(42)") && own != imp("math.randomseed(43)"));
}

#[test]
fn after_a_change_of_map_players_start_at_the_same_places() {
    let mut first = game(IMP);
    let player = Some(Traveling {
        held: None,
        item: None,
        yaw: 0.0,
        pitch: 0.0,
        velocity: Vec3::ZERO,
    });
    let traveler = Traveler {
        kept: Default::default(),
        player,
    };
    first.server.receive_traveler(traveler, None).unwrap();
    let file = File::default();
    let about = About {
        content: 5,
        has_talk: true,
    };
    first.server.record(Box::new(file.clone()), about).unwrap();
    let mut players = [first.join("Ada"), first.join("Grace")];
    for _ in 0..120 {
        first.step();
        for player in &mut players {
            player.update(first.now, Command::default()).unwrap();
        }
    }
    assert_eq!(first.server.player_count(), 2);
    drop(first);
    let (progress, _) = replayed(file.0.take(), IMP);
    assert_eq!((progress.difference, progress.farthest), (None, 0.0));
}

/// A recording as someone else could make it, with these events after its start.
fn forged(events: impl FnOnce(&mut Writer)) -> Recording {
    let (bytes, ..) = recorded(1, false);
    let mut writer = Writer::new(&Recording::read(bytes).unwrap().header);
    events(&mut writer);
    writer.add(&Event::Tick(0));
    Recording::read(writer.take()).unwrap()
}

#[test]
fn a_recording_that_starts_again_and_again_is_refused() {
    let recording = forged(|writer| {
        let start = Event::Start {
            eye: Vec3::new(0.0, 0.0, 2.0),
            yaw: 0.0,
            pitch: 0.0,
        };
        (0..1000).for_each(|_| writer.add(&start));
    });
    let refused = game(IMP).server.replay(recording);
    assert!(matches!(refused, Err(ReplayError::TooMuch)));
}
