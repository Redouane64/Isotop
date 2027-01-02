// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the scripts of items do on the server, and what their players are told.

use game_server::{Config, Server, Used};
use game_shared::protocol::{Given, Moment, OwnItem, Played, Snapshot, ToClient, ToServer, YOU};
use item_scripts::{ItemScripts, Times};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use script_api::Languages;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use world::{Detail, EntityType, EntityTypes, Item, Message, PlayerId};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// Far more than any script here needs, even on a busy computer.
const LONG: Times = Times {
    step: Duration::from_secs(20),
    call: Duration::from_secs(20),
    load: Duration::from_secs(20),
};
const ACTIONS: [&str; 2] = ["other", "click"];
/// The bit of `click`.
const CLICK: u16 = 2;

/// A crate to carry in front of the player.
const MAP: &str = "isotope-map 1
spawn at 0 0 0 facing 0
spawn at 0 5 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
entity pushable name crate carry true
box min 1 -0.2 0 max 1.4 0.2 0.4 texture a entity crate
entity host name host";

const CLICKER: &str = r#"
state("clicks", 0)
state("age", -1)
state("held", 0)

function step(now)
	set("age", now)
	set("held", if held("click") then 1 else 0)
	if pressed("click") then
		set("clicks", get("clicks") + 1)
		tilt(get("clicks"), 0)
		play_sound("click", 20)
		play_sound("clack")
		tell("clicked", get("clicks"), nil, "yes")
	end
end"#;

const LOOK: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
const AT_CRATE: Command = Command {
    pitch: -0.87,
    ..LOOK
};

type Shared<T> = Arc<Mutex<Vec<T>>>;

fn scripts(sources: &[(&str, &str)], times: Times) -> ItemScripts {
    let mut registry = modules::assemble(&[&script_luau::LuauModule]).unwrap();
    let languages = registry.slot::<Languages>();
    let files = sources.iter();
    let files = files.map(|(item, source)| (format!("{item}.luau"), source.to_string()));
    let actions = ACTIONS.map(String::from);
    let (scripts, errors) = ItemScripts::new(files.collect(), languages, &actions, times);
    assert!(errors.is_empty(), "{errors:?}");
    scripts
}

/// One who plays, of whom every packet arrives at once.
struct Client {
    endpoint: Endpoint,
    session: Option<u64>,
    last: u32,
    snapshot: Option<Snapshot>,
    /// What they were told last of what they hold.
    told: Option<(Option<String>, u8)>,
    /// Each once, oldest first.
    sounds: Vec<Played>,
    /// The last packet with commands.
    sent: Vec<u8>,
}

impl Client {
    fn item(&self) -> Option<OwnItem> {
        self.snapshot.as_ref().unwrap().item
    }

    fn values(&self) -> [f32; 8] {
        self.item().expect("an item with a script").state.values
    }

    fn receive(&mut self, server: SocketAddr) {
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.endpoint.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { nonce, token } => {
                    let join = ToServer::Join {
                        nonce,
                        token,
                        password: String::new(),
                        name: None,
                        previous: None,
                    };
                    self.endpoint.send(server, &join.encode()).unwrap();
                }
                ToClient::Welcome { session, .. } => self.session = Some(session),
                ToClient::Snapshot { snapshot, .. } => self.snapshot = Some(snapshot),
                ToClient::Items { items, taking, .. } => {
                    let own = items.iter().find(|(id, _)| *id == YOU);
                    self.told = Some((own.map(|(_, item)| item.name().into()), taking));
                }
                ToClient::Sounds { sounds, .. } => {
                    for sound in sounds.into_iter().rev() {
                        if !self.sounds.contains(&sound) {
                            self.sounds.push(sound);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

struct Game {
    server: Server,
    address: SocketAddr,
    network: Network,
    now: Duration,
    clients: Vec<Client>,
    /// What the host gives to players in the next step, by their places in the list.
    gifts: Shared<(usize, Option<&'static str>)>,
    heard: Shared<Message>,
}

impl Game {
    fn empty(sources: &[(&str, &str)], times: Times) -> Self {
        let map = map_text::parse(MAP.as_bytes()).unwrap();
        let (gifts, heard): (Shared<(usize, Option<&str>)>, Shared<_>) = Default::default();
        let modules: [&dyn modules::Module; 1] = [&pushables::PushablesModule];
        let mut entity_types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
        let (given, told) = (Arc::clone(&gifts), Arc::clone(&heard));
        let host = EntityType::new("host", "").logic(move |world, id| {
            for (player, item) in given.lock().unwrap().drain(..) {
                let player = world.players()[player].id;
                world.hold(player, item.map(|name| Item::new(name).unwrap()));
            }
            while let Some(message) = world.take_message(id)? {
                told.lock().unwrap().push(message);
            }
            Ok(())
        });
        entity_types.register(host).unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 3,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        server.set_actions(ACTIONS.map(String::from));
        server.set_item_scripts(scripts(sources, times));
        Self {
            server,
            address,
            network,
            now: Duration::ZERO,
            clients: Vec::new(),
            gifts,
            heard,
        }
    }

    fn new(sources: &[(&str, &str)], times: Times, players: usize) -> Self {
        let mut game = Self::empty(sources, times);
        for _ in 0..players {
            game.join();
        }
        game
    }

    fn join(&mut self) {
        let mut client = Client {
            endpoint: self.network.endpoint(),
            session: None,
            last: 0,
            snapshot: None,
            told: None,
            sounds: Vec::new(),
            sent: Vec::new(),
        };
        let nonce = self.clients.len() as u64;
        let hello = ToServer::Hello { nonce }.encode();
        client.endpoint.send(self.address, &hello).unwrap();
        self.clients.push(client);
        self.update();
        self.update();
        assert!(self.clients.last().unwrap().session.is_some());
    }

    fn update(&mut self) {
        self.now += TICK;
        self.server.update(self.now);
        for client in &mut self.clients {
            client.receive(self.address);
        }
    }

    /// This many commands of everyone in each tick, with these actions held.
    fn send(&mut self, ticks: u32, commands: usize, command: Command, actions: u16) {
        for _ in 0..ticks {
            self.give_commands(commands, command, actions);
            self.update();
        }
    }

    /// The same without waiting for the next tick.
    fn give_commands(&mut self, commands: usize, command: Command, actions: u16) {
        for client in &mut self.clients {
            client.last += commands as u32;
            let given = Given {
                command,
                view: Moment::new(0.0),
                actions,
            };
            let input = ToServer::Input {
                session: client.session.unwrap(),
                seen: 0,
                last: client.last,
                commands: vec![given; commands],
            };
            client.sent = input.encode();
            client.endpoint.send(self.address, &client.sent).unwrap();
        }
    }

    /// An even number of ticks, so that a snapshot has the last one.
    fn run(&mut self, ticks: u32, actions: u16) {
        self.send(ticks, 1, LOOK, actions);
    }

    fn give(&mut self, player: usize, item: Option<&'static str>) {
        self.gifts.lock().unwrap().push((player, item));
    }

    fn player(&self) -> &Client {
        &self.clients[0]
    }

    fn id(&self) -> PlayerId {
        self.server.world().players()[0].id
    }

    fn carries(&self) -> bool {
        let world = self.server.world();
        let id = world.find("crate").next().unwrap();
        world.body(id).unwrap().carried_by == Some(self.id())
    }
}

#[test]
fn an_item_counts_presses_and_tells_everyone_what_they_need() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 2);
    game.run(4, 0);
    assert_eq!(game.player().item(), None);
    game.give(0, Some("clicker"));
    game.run(4, 0);
    let item = game.player().item().unwrap();
    assert_eq!(
        game.player().told,
        Some((Some("clicker".into()), item.taking))
    );
    assert_eq!(item.state.values[..3], [0.0, 3.0, 0.0]);
    assert_eq!(game.clients[1].item(), None);

    game.run(6, CLICK);
    let press = game.player().last - 5;
    game.run(4, 0);
    // An action that this project doesn't have, and another one.
    game.run(4, 1 | 1 << 9);
    game.run(4, CLICK);
    let state = game.player().item().unwrap().state;
    assert_eq!(state.values[0], 2.0);
    assert_eq!((state.held, state.tilt.up), (CLICK, 2.0));

    let heard = game.heard.lock().unwrap();
    assert_eq!(heard.len(), 2);
    assert_eq!(heard[0].name(), "clicked");
    let values = [
        Detail::Player(game.id()),
        Detail::Value(1.0.into()),
        Detail::Value(world::Value::Entity(None)),
        Detail::Value("yes".into()),
    ];
    assert_eq!(heard[0].values(), values);

    // Only the player who caused a sound learns with which command.
    let sounds = |client: usize| {
        let sounds = game.clients[client].sounds.iter().take(2);
        let sounds = sounds.map(|s| (s.sound.name().to_string(), s.command));
        sounds.collect::<Vec<_>>()
    };
    let expected = |by| [("click".to_string(), by), ("clack".to_string(), by)];
    assert_eq!(sounds(0), expected(Some(press)));
    assert_eq!(sounds(1), expected(None));
    assert_eq!(game.clients[1].sounds.len(), 4);
}

#[test]
fn an_item_that_is_taken_again_starts_anew() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    game.give(0, Some("clicker"));
    game.run(4, 0);
    game.run(4, CLICK);
    let first = game.player().item().unwrap();
    assert_eq!(first.state.values[..2], [1.0, 7.0]);

    // The key is still held, which is no new press.
    game.give(0, Some("clicker"));
    game.run(4, CLICK);
    let second = game.player().item().unwrap();
    assert_eq!(second.state.values[..3], [0.0, 3.0, 1.0]);
    assert_eq!(second.taking, first.taking + 1);
    assert_eq!(
        game.player().told,
        Some((Some("clicker".into()), second.taking))
    );

    // Nothing has a script here.
    for item in [Some("lamp"), None] {
        game.give(0, item);
        game.run(4, CLICK);
        assert_eq!(game.player().item(), None);
        assert_eq!(game.player().told.as_ref().unwrap().0.as_deref(), item);
    }
}

#[test]
fn whoever_carries_something_has_no_hand_for_an_item() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    let grab = Command {
        use_key: true,
        ..AT_CRATE
    };
    game.give(0, Some("clicker"));
    game.send(10, 1, AT_CRATE, 0);
    game.send(1, 1, grab, 0);
    game.run(5, 0);
    assert!(game.carries());
    game.run(4, CLICK);
    assert_eq!(game.player().values()[0], 0.0);
    // It is put down while the key of the item is still held.
    let let_go = Command {
        use_key: true,
        ..LOOK
    };
    game.send(1, 1, let_go, CLICK);
    game.run(5, CLICK);
    assert!(!game.carries());
    assert_eq!(game.player().values()[..3], [0.0, 25.0, 0.0]);
    game.run(2, 0);
    game.run(2, CLICK);
    assert_eq!(game.player().values()[0], 1.0);
}

/// Finding out why a press reached nothing costs a ray and a look at every mover, which
/// players must not be able to ask of a server.
#[test]
fn a_server_keeps_what_the_use_key_reached_only_for_a_program_that_asks() {
    let press = |command: Command, explains: bool| {
        let mut game = Game::new(&[], LONG, 1);
        if explains {
            game.server.explain_use();
        }
        let pressed = Command {
            use_key: true,
            ..command
        };
        game.send(10, 1, command, 0);
        game.send(1, 1, pressed, 0);
        game.run(5, 0);
        let player = game.server.world().players()[0].id;
        (game.server.take_used(player), game.carries())
    };
    assert_eq!(press(AT_CRATE, false), (None, true));
    assert_eq!(press(LOOK, false), (None, false));
    let (used, carries) = press(AT_CRATE, true);
    assert!(
        matches!(used, Some(Used::Reached(_))) && carries,
        "{used:?}"
    );
    let (used, _) = press(LOOK, true);
    assert!(
        matches!(used, Some(Used::Past(_) | Used::Nothing)),
        "{used:?}"
    );
}

#[test]
fn a_script_that_hangs_stops_neither_the_server_nor_other_items() {
    let hanging = "function step(now) while true do end end";
    let sources = [("clicker", CLICKER), ("hanging", hanging)];
    let mut game = Game::new(&sources, Times::default(), 2);
    game.give(0, Some("hanging"));
    game.give(1, Some("clicker"));
    let start = Instant::now();
    game.run(300, 0);
    // A pause of the system can end a call of the other one too, but the press waits.
    game.run(120, CLICK);
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "{:?}",
        start.elapsed()
    );
    assert_eq!(game.clients[1].values()[0], 1.0);
    let snapshot = game.player().snapshot.as_ref().unwrap();
    assert_eq!(snapshot.command, game.player().last);
}

#[test]
fn players_take_turns_when_there_is_not_enough_time_for_all() {
    let counter = "state('steps', 0)\nfunction step(now) set('steps', get('steps') + 1) end";
    let times = Times {
        step: Duration::from_nanos(1),
        ..LONG
    };
    let mut game = Game::new(&[("counter", counter)], times, 3);
    for player in 0..3 {
        game.give(player, Some("counter"));
    }
    game.run(60, 0);
    for client in &game.clients {
        assert_eq!(client.values()[0], 20.0);
    }
}

#[test]
fn more_commands_do_not_make_time_go_faster() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    game.run(10, 0);
    game.give(0, Some("clicker"));
    for commands in 1..5 {
        game.send(30, commands, LOOK, 0);
        let age = game.player().values()[1];
        let most = 30.0 * commands as f32 - 1.0;
        assert!((most - 8.0..=most).contains(&age), "{age} {most}");
    }
}

/// How often an item works in ten seconds that needs 6 ticks each time. `play` sends what
/// it wants before each tick.
fn uses(play: impl Fn(&mut Game, u32)) -> f32 {
    let script = "state('uses', 0) state('ready', 0)
        function step(now)
            if held('click') and now >= get('ready') then
                set('uses', get('uses') + 1)
                set('ready', now + 6)
            end
        end";
    let mut game = Game::new(&[("clapper", script)], LONG, 1);
    game.give(0, Some("clapper"));
    game.run(2, 0);
    for tick in 0..600 {
        play(&mut game, tick);
        game.update();
    }
    game.run(2, 0);
    game.player().values()[0]
}

#[test]
fn a_changed_client_does_not_use_an_item_faster() {
    let honest = uses(|game, _| game.give_commands(1, LOOK, CLICK));
    assert!((99.0..=101.0).contains(&honest), "{honest}");
    // Whose packets come in bunches loses nothing.
    let bunches = uses(|game, tick| {
        if tick % 8 == 7 {
            game.give_commands(8, LOOK, CLICK);
        }
    });
    assert!((99.0..=101.0).contains(&bunches), "{bunches}");

    // One more is what was saved up at the end.
    let more = uses(|game, _| game.give_commands(4, LOOK, CLICK));
    assert!(more <= 102.0, "{more}");
    let repeated = uses(|game, _| {
        game.give_commands(1, LOOK, CLICK);
        let client = &mut game.clients[0];
        client.endpoint.send(game.address, &client.sent).unwrap();
    });
    assert!(repeated <= 101.0, "{repeated}");
    let saved_up = uses(|game, tick| {
        if tick % 30 == 29 {
            game.give_commands(16, LOOK, CLICK);
            game.give_commands(16, LOOK, CLICK);
        }
    });
    assert!(saved_up <= 102.0, "{saved_up}");
}

#[test]
fn a_saved_item_goes_on_where_it_was() {
    let saved = {
        let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
        game.give(0, Some("clicker"));
        game.run(10, 0);
        game.run(4, CLICK);
        game.server.save().unwrap()
    };
    let restored = |scripts: &[(&str, &str)]| {
        let mut game = Game::empty(scripts, LONG);
        game.server.restore(&saved).unwrap();
        // It can also be saved before the player is back.
        assert!(game.server.save().unwrap() == saved);
        game.join();
        game
    };
    let mut game = restored(&[("clicker", CLICKER)]);
    game.run(2, CLICK);
    let state = game.player().item().unwrap().state;
    assert_eq!((state.values[0], state.values[2]), (1.0, 1.0));
    assert_eq!(state.tilt.up, 1.0);
    // The first of 14 commands had the age 0, and the player took a moment to come back.
    assert!((14.0..20.0).contains(&state.values[1]), "{state:?}");
    game.run(2, 0);
    game.run(2, CLICK);
    assert_eq!(game.player().values()[0], 2.0);

    // The script has changed meanwhile.
    let other = "state('new', 7)\nstate('clicks', 9)\nfunction step(now) end";
    let mut game = restored(&[("clicker", other)]);
    game.run(2, 0);
    assert_eq!(game.player().values()[..3], [7.0, 1.0, 0.0]);

    let mut game = restored(&[]);
    game.run(2, CLICK);
    assert_eq!(game.player().item(), None);
    assert_eq!(game.player().told, Some((Some("clicker".into()), 0)));
}

/// Winds itself up while the key is held, every 6 ticks, and rests for half a second when
/// it is done.
const CLOCKWORK: &str = r#"
state("turns", 5)
state("ready", 0)

function step(now)
	if held("click") and now >= get("ready") then
		local turns = get("turns") - 1
		play_sound("click", 20)
		set("turns", if turns == 0 then 5 else turns)
		set("ready", now + if turns == 0 then 30 else 6)
	end
end"#;

#[test]
fn a_restored_item_goes_on_exactly_as_the_original() {
    let sources = [("clockwork", CLOCKWORK)];
    // Between two clicks, while it rests, and after several rounds.
    for ticks in [18, 50, 200] {
        let mut original = Game::new(&sources, LONG, 1);
        original.give(0, Some("clockwork"));
        original.run(ticks, CLICK);
        let saved = original.server.save().unwrap();
        let mut copy = Game::empty(&sources, LONG);
        copy.server.restore(&saved).unwrap();
        copy.join();
        original.update();
        // At first, no commands come, as on a bad connection.
        for step in 0..300 {
            for game in [&mut original, &mut copy] {
                match step > 3 {
                    true => game.run(1, CLICK),
                    false => game.update(),
                }
            }
            let [a, b] = [&original, &copy].map(|game| game.server.save().unwrap());
            assert!(a == b, "they differ after {step} steps");
        }
    }
}

#[test]
fn an_item_given_in_the_step_that_saves_begins_when_the_game_goes_on() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    game.run(4, CLICK);
    game.give(0, Some("clicker"));
    // Before any command has run with the item.
    game.update();
    let saved = game.server.save().unwrap();
    let traveler = game.server.traveler().unwrap();
    let mut restored = Game::empty(&[("clicker", CLICKER)], LONG);
    restored.server.restore(&saved).unwrap();
    let mut moved = Game::empty(&[("clicker", CLICKER)], LONG);
    moved.server.receive_traveler(traveler, None).unwrap();
    for game in [&mut restored, &mut moved] {
        game.join();
        // The key was held all the time.
        game.run(4, CLICK);
        let values = game.player().values();
        assert_eq!((values[0], values[2]), (0.0, 1.0));
        // The last of the ticks can be too new for a snapshot.
        assert!([2.0, 3.0].contains(&values[1]), "{values:?}");
    }
}

#[test]
fn an_item_goes_along_to_another_map() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    game.give(0, Some("clicker"));
    game.run(100, 0);
    game.run(4, CLICK);
    let traveler = game.server.traveler().unwrap();
    let mut game = Game::empty(&[("clicker", CLICKER)], LONG);
    game.server.receive_traveler(traveler, None).unwrap();
    game.join();
    game.run(2, CLICK);
    let values = game.player().values();
    assert_eq!((values[0], values[2]), (1.0, 1.0));
    assert!((104.0..110.0).contains(&values[1]), "{values:?}");
}

#[test]
fn an_item_goes_on_when_its_script_changes() {
    let mut game = Game::new(&[("clicker", CLICKER)], LONG, 1);
    game.give(0, Some("clicker"));
    game.run(4, 0);
    game.run(4, CLICK);
    game.run(4, 0);
    game.run(4, CLICK);
    let first = game.player().item().unwrap();
    assert_eq!(first.state.values[..3], [2.0, 15.0, 1.0]);

    // With the same states, nobody takes it anew.
    let files = |source: &str| vec![("clicker.luau".to_string(), source.to_string())];
    let faster = CLICKER.replace("+ 1", "+ 10");
    assert!(game.server.reload_item_scripts(files(&faster)).is_empty());
    // The key is still held, which is no new press.
    game.run(4, CLICK);
    let second = game.player().item().unwrap();
    assert_eq!(second.taking, first.taking);
    assert_eq!(second.state.values[..3], [2.0, 19.0, 1.0]);
    game.run(4, 0);
    game.run(4, CLICK);
    assert_eq!(game.player().values()[0], 12.0);

    // With others, the player keeps the numbers that still have the same name.
    let other = faster.replace(
        "state(\"clicks\", 0)",
        "state(\"new\", 7) state(\"clicks\", 0)",
    );
    assert_eq!(game.server.reload_item_scripts(files("?")).len(), 1);
    assert!(game.server.reload_item_scripts(files(&other)).is_empty());
    game.run(4, CLICK);
    let third = game.player().item().unwrap();
    assert_eq!(third.taking, first.taking + 1);
    assert_eq!(third.state.values[..4], [7.0, 12.0, 31.0, 1.0]);
    assert_eq!(third.state.tilt.up, 12.0);
    assert_eq!(
        game.player().told,
        Some((Some("clicker".into()), third.taking))
    );
}

#[test]
fn who_holds_an_item_begins_with_the_script_that_it_gets() {
    let mut game = Game::new(&[], LONG, 2);
    game.give(0, Some("clicker"));
    game.run(4, CLICK);
    assert_eq!(game.player().item(), None);
    let before = game.player().told.clone().unwrap().1;
    let files = vec![("clicker.luau".to_string(), CLICKER.to_string())];
    assert!(game.server.reload_item_scripts(files).is_empty());
    game.run(4, CLICK);
    let item = game.player().item().unwrap();
    assert_eq!(item.taking, before + 1);
    // The key was held before.
    assert_eq!(item.state.values[..3], [0.0, 3.0, 1.0]);
    assert_eq!(game.clients[1].item(), None);
    game.run(4, 0);
    game.run(4, CLICK);
    assert_eq!(game.player().values()[0], 1.0);
}
