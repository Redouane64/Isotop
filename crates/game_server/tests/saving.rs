// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Someone who plays alone goes on from a saved game, or on another map.

use game_server::{Config, SaveError, Server, Traveler, Traveling};
use game_shared::protocol::{Given, Moment, ToClient, ToServer};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::time::Duration;
use world::{
    Ask, EntityType, EntityTypes, Error, Item, Player, Projectile, ScreenPlace, ScreenText, Value,
    Vec3, World,
};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / 60);

/// A crate to carry in front of the player, and a lift behind it.
const MAP: &str = "isotope-map 1
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
entity pushable name crate carry true
box min 1 -0.2 0 max 1.4 0.2 0.4 texture a entity crate
entity lift name lift move \"0 0 5\" speed 1.5 wait 1 touch true
box min 3 -2 0 max 7 2 0.2 texture a entity lift
entity host name host";

/// Welcomes the player in every way that names them, and throws something for them again
/// and again.
fn host() -> EntityType {
    EntityType::new("host", "").logic(|world, _| {
        let Some(player) = world.players().first().copied() else {
            return Ok(());
        };
        match world.steps() {
            5 => {
                let text = ScreenText::new("Only for you").unwrap();
                world.write(ScreenPlace::Bottom, Some(text), Some(player.id));
                world.hold(player.id, Item::new("lamp").ok());
            }
            steps if steps % 100 == 0 => launch_from(world, &player),
            _ => {}
        }
        Ok(())
    })
}

fn launch_from(world: &mut World, player: &Player) {
    let launched = world.launch(Projectile {
        model: Item::new("grenade").unwrap(),
        position: player.state.eye(),
        velocity: Vec3::new(2.0, 0.5, 9.0),
        by: Some(player.id),
        owner: None,
        after_ticks: None,
        falls: true,
        bounces: true,
        damage: 1.0,
        explosion: None,
    });
    launched.unwrap();
}

fn types() -> EntityTypes {
    let modules: [&dyn modules::Module; 2] =
        [&mechanisms::MechanismsModule, &pushables::PushablesModule];
    let mut types: EntityTypes = modules::assemble(&modules).unwrap().take().unwrap();
    types.register(host()).unwrap();
    types
}

/// A server, and one player of whom every packet arrives at once.
struct Game {
    server: Server,
    client: Endpoint,
    address: std::net::SocketAddr,
    network: Network,
    now: Duration,
    session: Option<u64>,
    look: Option<[f32; 2]>,
    last: u32,
    /// Those that the player holds.
    actions: u16,
}

impl Game {
    fn new(map: &str, entity_types: EntityTypes) -> Self {
        let map = map_text::parse(map.as_bytes()).unwrap();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 0,
            max_players: 2,
            entity_types,
        };
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let mut server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        server.set_actions(["throw".to_string()]);
        Self {
            server,
            client: network.endpoint(),
            address,
            network,
            now: Duration::ZERO,
            session: None,
            look: None,
            last: 0,
            actions: 0,
        }
    }

    fn restored(map: &str, saved: &[u8]) -> Self {
        let mut game = Self::new(map, types());
        game.server.restore(saved).unwrap();
        game
    }

    /// One tick, unless the server waits for a player.
    fn update(&mut self, command: Option<Command>) {
        if let (Some(session), Some(command)) = (self.session, command) {
            self.last += 1;
            let view = Moment::new(0.0);
            let input = ToServer::Input {
                session,
                last: self.last,
                commands: vec![Given {
                    command,
                    view,
                    actions: self.actions,
                }],
            };
            self.client.send(self.address, &input.encode()).unwrap();
        }
        self.now += TICK;
        self.server.update(self.now);
        let mut buffer = [0; MAX_PACKET];
        while let Some((size, _)) = self.client.receive(&mut buffer).unwrap() {
            match ToClient::decode(&buffer[..size]).unwrap() {
                ToClient::Challenge { nonce, token } => {
                    let join = ToServer::Join { nonce, token };
                    self.client.send(self.address, &join.encode()).unwrap();
                }
                ToClient::Welcome {
                    session,
                    yaw,
                    pitch,
                    ..
                } => {
                    self.session = Some(session);
                    self.look = Some([yaw, pitch]);
                }
                _ => {}
            }
        }
    }

    /// The update in which the player joins is also the first tick.
    fn join(&mut self) {
        let hello = ToServer::Hello { nonce: 1 };
        self.client.send(self.address, &hello.encode()).unwrap();
        for _ in 0..2 {
            assert_eq!(self.session, None);
            self.update(None);
        }
        assert!(self.session.is_some());
    }

    fn run(&mut self, ticks: u32, command: Command) {
        for _ in 0..ticks {
            self.update(Some(command));
        }
    }

    fn world(&self) -> &World {
        self.server.world()
    }

    fn player(&self) -> Player {
        self.world().players()[0]
    }

    fn height(&self, name: &str) -> f32 {
        let id = self.world().find(name).next().unwrap();
        let motion = self.world().body(id).unwrap().motion;
        motion.at(self.world().tick()).z
    }

    fn carries(&self) -> bool {
        let id = self.world().find("crate").next().unwrap();
        self.world().body(id).unwrap().carried_by == Some(self.player().id)
    }

    /// The player takes the crate and rides the lift until it is half way up.
    fn on_the_lift(map: &str) -> Self {
        let mut game = Self::new(map, types());
        game.join();
        game.run(10, look(0.0, -0.87));
        game.run(1, USE);
        game.run(5, look(0.0, -0.2));
        assert!(game.carries());
        let ahead = Command {
            forward: 127,
            ..look(0.0, -0.2)
        };
        while game.player().state.position.x < 4.5 {
            game.run(1, ahead);
        }
        while game.height("lift") < 2.0 {
            game.run(1, look(0.4, -0.2));
        }
        while game.world().flying().is_empty() {
            game.run(1, look(0.4, -0.2));
        }
        assert!((2.0..4.0).contains(&game.height("lift")));
        assert!(game.carries());
        game
    }
}

const fn look(yaw: f32, pitch: f32) -> Command {
    Command {
        forward: 0,
        side: 0,
        yaw,
        pitch,
        jump: false,
        duck: false,
        use_key: false,
        fire: false,
        reload: false,
    }
}

const USE: Command = Command {
    use_key: true,
    ..look(0.0, -0.87)
};

/// What the player does after the game was saved: turns, ducks, and jumps off
/// while the lift goes down.
fn later(step: u32) -> Command {
    Command {
        forward: if step > 250 { 127 } else { 0 },
        duck: (20..60).contains(&step),
        jump: step > 260 && step % 40 < 5,
        ..look(0.4 + step as f32 * 0.01, 0.1)
    }
}

#[test]
fn a_game_saved_on_a_lift_goes_on_as_if_nothing_had_happened() {
    let mut original = Game::on_the_lift(MAP);
    let saved = original.server.save().unwrap();
    let mut copy = Game::restored(MAP, &saved);
    // Nothing moves until the player is back, however long that takes.
    for _ in 0..100 {
        copy.update(None);
    }
    assert!(copy.server.save().unwrap() == saved);
    copy.join();
    assert_eq!(copy.look, Some([0.4, -0.2]));
    original.update(None);

    let (mut top, mut thrown) = (0.0f32, false);
    for step in 0..600 {
        let [a, b] = [&original, &copy].map(|game| game.server.save().unwrap());
        assert!(a == b, "they differ after {step} steps");
        for game in [&mut original, &mut copy] {
            // Throws the crate.
            game.actions = u16::from(step == 90);
            game.update(Some(later(step)));
        }
        let (a, b) = (original.player(), copy.player());
        assert_eq!((a.state, a.direction), (b.state, b.direction));
        let id = b.id;
        assert_eq!(copy.world().held(id).unwrap().name(), "lamp");
        assert_eq!(copy.world().written(id)[0].1.as_str(), "Only for you");
        top = top.max(copy.height("lift"));
        thrown |= !copy.carries();
        assert!(thrown || step <= 100);
    }
    assert_eq!((top, copy.height("lift")), (5.0, 0.0));
    assert!(copy.player().state.position.distance(Vec3::ZERO) > 1.0);
}

#[test]
fn a_key_that_was_held_is_no_new_press() {
    let holding = "isotope-map 1
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
entity pushable name crate
box min 1 -0.5 0 max 2 0.5 1 texture a entity crate";
    let at_the_crate = |use_key| Command {
        use_key,
        ..look(0.0, -0.5)
    };
    let mut original = Game::new(holding, types());
    original.join();
    original.run(10, at_the_crate(false));
    original.run(5, at_the_crate(true));
    let is_pulled = |game: &Game| {
        let id = game.world().find("crate").next().unwrap();
        game.world().get::<bool>(id, "pulled").unwrap()
    };
    assert!(is_pulled(&original));
    let mut copy = Game::restored(holding, &original.server.save().unwrap());
    copy.join();
    original.update(None);
    let back = |use_key| Command {
        forward: -40,
        ..at_the_crate(use_key)
    };
    for use_key in [true, false] {
        for _ in 0..20 {
            for game in [&mut original, &mut copy] {
                game.update(Some(back(use_key)));
            }
            assert!(original.server.save().unwrap() == copy.server.save().unwrap());
        }
        assert_eq!(is_pulled(&copy), use_key);
    }
}

#[test]
fn only_a_new_server_and_a_lone_player_will_do() {
    let mut game = Game::on_the_lift(MAP);
    let saved = game.server.save().unwrap();
    assert_eq!(game.server.restore(&saved), Err(SaveError::NotNew));
    let mut copy = Game::restored(MAP, &saved);
    assert_eq!(copy.server.restore(&saved), Err(SaveError::NotNew));

    game.client = game.network.endpoint();
    game.session = None;
    game.join();
    assert_eq!(game.server.player_count(), 2);
    assert_eq!(game.server.save(), Err(SaveError::SeveralPlayers));
    assert_eq!(game.server.traveler(), Err(SaveError::SeveralPlayers));

    // Without anyone, the world is still worth saving, and waits for nobody.
    let mut empty = Game::new(MAP, types());
    empty.run(20, Command::default());
    let mut copy = Game::restored(MAP, &empty.server.save().unwrap());
    copy.update(None);
    assert_eq!(copy.world().steps(), 21);
}

#[test]
fn a_map_can_change_a_little() {
    let saved = Game::on_the_lift(MAP).server.save().unwrap();
    // Another floor, and something in the corner that the save knows nothing about.
    let little = format!(
        "{}
entity door name new
box min 8 8 0 max 9 9 1 texture a entity new",
        MAP.replace("-9 -9 -1", "-9 -9 -2")
    );
    let mut game = Game::restored(&little, &saved);
    game.join();
    let before = game.player().state.position;
    assert!(before.x > 4.0 && before.z > 2.0, "{before}");
    assert_eq!(game.world().find("new").count(), 0);
    game.run(30, look(0.0, 0.0));
    assert!(game.player().state.position.z > before.z + 0.4);

    // A block where the player was.
    let blocked = format!("{MAP}\nbox min 3 -2 1 max 7 2 9 texture a");
    let mut game = Game::restored(&blocked, &saved);
    game.join();
    assert_eq!(game.look, Some([0.0, 0.0]));
    assert!(game.player().state.position.length() < 0.1);
    assert!(game.carries());

    let without_lift: Vec<&str> = MAP.lines().filter(|line| !line.contains("lift")).collect();
    let mut game = Game::new(&without_lift.join("\n"), types());
    let before = game.server.save().unwrap();
    let lacks = Error::BadSave("the map lacks the shapes of an entity");
    assert_eq!(game.server.restore(&saved), Err(SaveError::World(lacks)));
    assert!(game.server.save().unwrap() == before);
}

#[test]
fn bytes_from_strangers_do_no_harm() {
    let saved = Game::on_the_lift(MAP).server.save().unwrap();
    let mut game = Game::new(MAP, types());
    let new = game.server.save().unwrap();
    for length in 0..saved.len() {
        assert!(game.server.restore(&saved[..length]).is_err(), "{length}");
    }
    let mut other = saved.clone();
    other[0] += 1;
    let version = SaveError::Damaged("it is from another version");
    assert_eq!(game.server.restore(&other), Err(version));
    other[0] -= 1;
    other[4] = 2;
    assert_eq!(game.server.restore(&other), Err(SaveError::SeveralPlayers));

    let mut refused = 0;
    for at in 0..saved.len() {
        for change in [1, 0x80, 0xff] {
            let mut bad = saved.clone();
            bad[at] ^= change;
            if game.server.restore(&bad).is_err() {
                refused += 1;
                continue;
            }
            let mut other = std::mem::replace(&mut game, Game::new(MAP, types()));
            other.server.save().unwrap();
            other.join();
            other.run(3, USE);
        }
    }
    assert!(refused > saved.len());
    game = Game::new(MAP, types());
    // Only the random numbers of a new game differ.
    assert_eq!(game.server.save().unwrap().len(), new.len());
}

/// Fires every 6 ticks and reloads in 30.
const RIFLE: &str = "kind = 'bullets'
model = 'rifle'
automatic = true
seconds_between_shots = 0.1
magazine = 5
spare = 20
reload_seconds = 0.5";

/// Gives the player a weapon once.
fn armory() -> EntityTypes {
    let armorer = EntityType::new("armorer", "").logic(|world, _| {
        if world.steps() == 5 {
            let id = world.players()[0].id;
            world.arm(id, Some("rifle"))?;
        }
        Ok(())
    });
    let mut types = EntityTypes::default();
    types.register(armorer).unwrap();
    types
}

const RANGE: &str = "isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity armorer";

fn armed_game() -> Game {
    let mut game = Game::new(RANGE, armory());
    let rifle = weapons::Weapon::read(RIFLE.as_bytes(), 60).unwrap();
    game.server.set_weapons([("rifle".into(), rifle)].into());
    game
}

#[test]
fn a_weapon_goes_on_firing_and_reloading() {
    let fire = Command {
        fire: true,
        ..look(0.0, 0.0)
    };
    // Between two shots, during a reload, and when nothing is due.
    for (ticks, rounds) in [(18, (2, 20)), (50, (0, 20)), (200, (2, 5))] {
        let mut original = armed_game();
        original.join();
        original.run(ticks, fire);
        let weapon = |game: &Game| game.server.traveler().unwrap().player.unwrap().weapon;
        let found = weapon(&original).unwrap();
        assert_eq!((found.magazine, found.spare), rounds, "{found:?}");

        let saved = original.server.save().unwrap();
        let mut copy = armed_game();
        copy.server.restore(&saved).unwrap();
        assert!(copy.server.save().unwrap() == saved);
        copy.join();
        original.update(None);
        // At first, no commands come, as on a bad connection.
        for step in 0..300 {
            for game in [&mut original, &mut copy] {
                game.update((step > 3).then_some(fire));
            }
            let [a, b] = [&original, &copy].map(|game| game.server.save().unwrap());
            assert!(a == b, "they differ after {step} steps");
        }
        let id = copy.player().id;
        assert_eq!(copy.world().held(id).unwrap().name(), "rifle");
        assert_eq!(weapon(&copy).unwrap().spare, 0);
    }
}

#[test]
fn a_weapon_goes_along_to_another_map_that_knows_it() {
    let mut old = armed_game();
    old.join();
    old.run(50, look(0.0, 0.0));
    old.run(
        8,
        Command {
            fire: true,
            ..look(0.0, 0.0)
        },
    );
    let traveler = old.server.traveler().unwrap();
    let mut game = armed_game();
    game.server
        .receive_traveler(traveler.clone(), None)
        .unwrap();
    game.join();
    game.run(2, look(0.0, 0.0));
    let arrived = game.server.traveler().unwrap().player.unwrap();
    let weapon = arrived.weapon.unwrap();
    assert_eq!(
        (weapon.magazine, weapon.spare, weapon.reloaded),
        (3, 20, None)
    );
    assert_eq!(arrived.held, None);

    // The project has no such weapon any more.
    for restore in [false, true] {
        let mut game = Game::new(RANGE, armory());
        match restore {
            true => game.server.restore(&old.server.save().unwrap()),
            false => game.server.receive_traveler(traveler.clone(), None),
        }
        .unwrap();
        game.join();
        assert_eq!(game.world().weapon(game.player().id), None);
        assert_eq!(game.world().held(game.player().id), None);
    }
}

const CELLAR: &str = "isotope-map 1
spawn at 0 0 0 facing 90
box min -9 -9 -1 max 9 9 0 texture a
entity lift name plate
box min 4 4 0 max 6 6 0.2 texture a entity plate
entity mark name corner place \"-5 -5 0\"
entity mark name wall place \"5 5 0\"";

#[test]
fn a_player_goes_along_to_another_map() {
    let mut old = Game::on_the_lift(MAP);
    old.server.keep("chapter", 2.0.into()).unwrap();
    let ahead = Command {
        forward: 127,
        ..look(0.4, -0.2)
    };
    old.run(20, ahead);
    let traveler = old.server.traveler().unwrap();
    let player = traveler.player.clone().unwrap();
    assert_eq!((player.yaw, player.pitch), (0.4, -0.2));
    assert!(player.velocity.x > 3.0);

    let mark = || EntityType::new("mark", "").property("place", Vec3::ZERO, "");
    let arrive = |place| {
        let mut types = types();
        types.register(mark()).unwrap();
        let mut game = Game::new(CELLAR, types);
        let arrived = game.server.receive_traveler(traveler.clone(), place);
        arrived.unwrap();
        game.join();
        let id = game.player().id;
        assert_eq!(game.world().held(id).unwrap().name(), "lamp");
        assert_eq!(game.world().kept()["chapter"], 2.0.into());
        assert_eq!(game.world().steps(), 1);
        game
    };
    let up = std::f32::consts::FRAC_PI_2;
    // Nothing has this name, or the player has no room there.
    for (place, position, chosen) in [
        (None, Vec3::ZERO, false),
        (Some("nowhere"), Vec3::ZERO, false),
        (Some("wall"), Vec3::ZERO, false),
        (Some("corner"), Vec3::new(-5.0, -5.0, 0.0), true),
        (Some("plate"), Vec3::new(5.0, 5.0, 0.21), true),
    ] {
        let game = arrive(place);
        let state = game.player().state;
        assert!(state.position.distance(position) < 1e-3, "{place:?}");
        let (look, velocity) = match chosen {
            true => ([0.4, -0.2], player.velocity),
            false => ([up, 0.0], Vec3::ZERO),
        };
        assert_eq!(game.look, Some(look), "{place:?}");
        assert_eq!(state.velocity, velocity);
    }

    let mut game = Game::new(CELLAR, types());
    let nobody = Traveler {
        kept: [("note".into(), Value::from("a"))].into(),
        player: None::<Traveling>,
    };
    game.server.receive_traveler(nobody, None).unwrap();
    game.update(None);
    assert_eq!((game.world().steps(), game.world().kept().len()), (1, 1));
}

#[test]
fn nothing_happens_between_an_ask_and_the_program() {
    let asker = EntityType::new("asker", "").logic(|world, _| {
        if world.steps() == 4 {
            world.ask(Ask::Save("quick".into()));
        }
        Ok(())
    });
    let mut types = EntityTypes::default();
    types.register(asker).unwrap();
    let map = "isotope-map 1\nspawn at 0 0 0\nentity asker";
    let mut server = Game::new(map, types).server;
    server.update(Duration::ZERO);
    assert_eq!((server.world().steps(), server.take_asks()), (1, vec![]));
    // Late, so that several steps are due.
    let now = TICK * 9;
    assert_eq!(server.update(now), Duration::ZERO);
    assert_eq!(server.world().steps(), 5);
    assert_eq!(server.take_asks(), [Ask::Save("quick".into())]);
    assert_eq!(server.update(now), TICK);
    assert_eq!(server.world().steps(), 10);
    assert_eq!(server.take_asks(), []);
}
