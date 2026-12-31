// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Weapons in the hands of players: what they hit, and that nobody gets more out of
//! them than their files say. A player knows what their own weapon does before the server
//! says so.

use animations::Look;
use assets::{Assets, Folder};
use game_client::session::Session;
use game_server::Server;
use game_shared::protocol::*;
use game_shared::{TICKS_PER_SECOND, tick_time};
use glam::Vec3;
use isotope_game::{MODULES, local_server};
use net_api::{MAX_PACKET, Transport};
use net_memory::{Endpoint, Network};
use physics_api::Command;
use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;
use weapons::Weapon;
use world::{EntityType, EntityTypes, PlayerId, Value};

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

const FIRE: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
    fire: true,
    reload: false,
};
const STILL: Command = Command {
    fire: false,
    ..FIRE
};

const WEAPONS: &[(&str, &str)] = &[
    (
        "pistol",
        "kind = \"bullets\"\nmodel = \"pistol\"\ndamage = 8\nseconds_between_shots = 0.2\n\
         magazine = 3\nspare = 2\nreload_seconds = 0.5\n\
         sounds = { fire = \"shot\", empty = \"click\", reload = \"pump\" }",
    ),
    (
        "rifle",
        "kind = \"bullets\"\nmodel = \"rifle\"\ndamage = 1\nseconds_between_shots = 0.1\n\
         automatic = true\nmagazine = 1000\nsounds.fire = \"rattle\"",
    ),
    (
        "shotgun",
        "kind = \"bullets\"\nmodel = \"shotgun\"\ndamage = 5\npellets = 8\nspread = 5",
    ),
    (
        "crowbar",
        "kind = \"melee\"\nmodel = \"crowbar\"\ndamage = 20\nrange = 1.2",
    ),
    (
        "launcher",
        "kind = \"projectile\"\nmodel = \"launcher\"\ndamage = 50",
    ),
];

fn weapons() -> BTreeMap<String, Weapon> {
    let read = |(name, text): &(&str, &str)| {
        let weapon = Weapon::read(text.as_bytes(), TICKS_PER_SECOND).unwrap();
        (name.to_string(), weapon)
    };
    WEAPONS.iter().map(read).collect()
}

/// Gives the first player a weapon at once.
fn armer() -> EntityType {
    let armer = EntityType::new("armer", "").property("weapon", "", "Which one");
    armer.logic(|world, id| {
        let first = world.players().first().map(|player| player.id);
        match first.filter(|player| world.weapon(*player).is_none()) {
            Some(player) => {
                let weapon: String = world.get(id, "weapon")?;
                world.arm(player, Some(&weapon))
            }
            None => Ok(()),
        }
    })
}

/// Adds up the damage that players do to its shapes.
fn target() -> EntityType {
    let target = EntityType::new("target", "").state("damage", 0.0, "");
    target.logic(|world, id| {
        while let Some((_, damage)) = world.take_shot(id)? {
            let before: f64 = world.get(id, "damage")?;
            world.set(id, "damage", before + f64::from(damage))?;
        }
        Ok(())
    })
}

/// Adds up the damage that players do to each other.
fn judge() -> EntityType {
    let judge = EntityType::new("judge", "").state("damage", 0.0, "");
    let judge = judge.state("part", "", "Which was hit last");
    judge.logic(|world, id| {
        while let Some(hit) = world.take_player_hit(id)? {
            assert_ne!(Some(hit.victim), hit.shooter);
            let before: f64 = world.get(id, "damage")?;
            world.set(id, "damage", before + f64::from(hit.damage))?;
            world.set(id, "part", hit.part)?;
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
    /// The first player has this weapon.
    fn new(network: Network, weapon: &str, map: &str) -> Self {
        let text = format!(
            "isotope-map 1\nbox min -60 -60 -1 max 60 60 0 texture a\n\
             entity judge name judge\nentity armer weapon {weapon}\n{map}"
        );
        let map = map_text::parse(text.as_bytes()).unwrap();
        let mut registry = modules::assemble(MODULES).unwrap();
        let mut types: EntityTypes = registry.take().unwrap();
        for entity_type in [armer(), target(), judge()] {
            types.register(entity_type).unwrap();
        }
        let physics = physics_classic::BACKEND;
        let (mut server, address) =
            local_server(&network, physics, types, "yard", (map, 1), 2).unwrap();
        server.set_weapons(weapons());
        server.set_actions(["throw".to_string()]);
        Self {
            network,
            server,
            address,
            players: Vec::new(),
            now: Duration::ZERO,
        }
    }

    /// With these players, who have been there for a second.
    fn with_players(network: Network, weapon: &str, players: usize, map: &str) -> Self {
        Self::new(network, weapon, map).join(players, map, |session| {
            session.set_weapons(weapons());
        })
    }

    fn join(mut self, players: usize, map: &str, prepare: impl Fn(&mut Session)) -> Self {
        let game = &mut self;
        let text = format!("isotope-map 1\nbox min -60 -60 -1 max 60 60 0 texture a\n{map}");
        for _ in 0..players {
            let map = map_text::parse(text.as_bytes()).unwrap();
            let load = move |_: &str| Ok((map.clone(), 1));
            let transport = Box::new(game.network.endpoint());
            let physics = physics_classic::BACKEND;
            let session = Session::new(transport, game.address, physics, Box::new(load));
            let mut session = session.unwrap();
            prepare(&mut session);
            game.players.push(session);
            // So that they join in this order.
            game.run(0.5, |_, _| STILL);
        }
        game.run(0.5, |_, _| STILL);
        self
    }

    fn step_server(&mut self) {
        self.now += TICK;
        self.network.advance(TICK);
        self.server.update(self.now);
    }

    fn run(&mut self, seconds: f32, command: impl Fn(&Self, usize) -> Command) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            self.step_server();
            for i in 0..self.players.len() {
                let command = command(self, i);
                // The same key does both.
                let actions: &[&str] = if command.fire { &["throw"] } else { &[] };
                self.players[i].hold(actions);
                self.players[i].update(self.now, command).unwrap();
            }
        }
    }

    /// The first player presses the button once, looking there.
    fn shoot(&mut self, at: Vec3) {
        self.run(0.1, |game, i| match i {
            0 => game.aim(at),
            _ => STILL,
        });
        self.run(0.5, |_, _| STILL);
    }

    fn aim(&self, at: Vec3) -> Command {
        let way = at - self.players[0].eye(self.now).unwrap();
        Command {
            yaw: way.y.atan2(way.x),
            pitch: way.z.atan2(way.truncate().length()),
            ..FIRE
        }
    }

    fn damage(&self, name: &str) -> f64 {
        let world = self.server.world();
        world
            .get(world.find(name).next().unwrap(), "damage")
            .unwrap()
    }

    fn is_there(&self, name: &str) -> bool {
        self.server.world().find(name).next().is_some()
    }

    fn first(&self) -> PlayerId {
        self.server.world().players()[0].id
    }
}

const TWO: &str = "spawn at -5 0 0 facing 0\nspawn at 0 0 0 facing 0";

#[test]
fn a_shot_hits_a_player_who_runs_as_the_shooter_sees_them() {
    // Packets take 100 ms there and back, and then in each direction.
    for delay in [50, 100] {
        let network = Network::with_faults(Duration::from_millis(delay), 0);
        let mut game = Game::with_players(network, "pistol", 2, TWO);
        let run = Command { side: 127, ..STILL };
        game.run(0.5, |_, i| if i == 1 { run } else { STILL });
        game.run(0.1, |game, i| match i {
            0 => {
                let seen = &game.players[0].figures(game.now)[0];
                game.aim(seen.position + Vec3::Z * 1.1)
            }
            _ => run,
        });
        game.run(0.5, |_, _| STILL);
        assert_eq!(game.damage("judge"), 8.0, "{delay}");
        let world = game.server.world();
        let part = world.value(world.find("judge").next().unwrap(), "part");
        assert_eq!(part, Ok(&Value::Text("chest".into())));
    }
}

#[test]
fn walls_and_things_in_front_of_a_player_stop_a_shot() {
    let chest = Vec3::Z * 1.1;
    let wall = format!("{TWO}\nbox min -3 -1 0 max -2.9 1 2 texture a");
    let mut game = Game::with_players(Network::default(), "pistol", 2, &wall);
    game.shoot(chest);
    assert_eq!(game.damage("judge"), 0.0);

    let thing = format!("{wall} entity thing\nentity target name thing");
    let mut game = Game::with_players(Network::default(), "pistol", 2, &thing);
    game.shoot(chest);
    assert_eq!((game.damage("judge"), game.damage("thing")), (0.0, 8.0));
}

#[test]
fn a_shotgun_fires_all_pellets_at_once() {
    let near = "spawn at -1 0 0\nspawn at 0 0 0";
    let mut game = Game::with_players(Network::default(), "shotgun", 2, near);
    game.shoot(Vec3::Z * 1.1);
    assert_eq!(game.damage("judge"), 40.0);

    // Far away, they spread over a circle of 3 metres, and some miss.
    let far = "spawn at -34 0 0\nentity target name plate\n\
               box min 0 -1.5 0 max 1 1.5 3 texture a entity plate";
    let mut game = Game::with_players(Network::default(), "shotgun", 1, far);
    for _ in 0..5 {
        game.shoot(Vec3::Z * 1.6);
        game.run(0.1, |_, _| STILL);
    }
    let damage = game.damage("plate");
    assert!((20.0..180.0).contains(&damage), "{damage}");
}

#[test]
fn a_melee_weapon_does_not_reach_far() {
    for (distance, damage) in [(1.0, 20.0), (1.8, 0.0)] {
        let map = format!("spawn at -{distance} 0 0\nspawn at 0 0 0");
        let mut game = Game::with_players(Network::default(), "crowbar", 2, &map);
        game.shoot(Vec3::Z * 1.3);
        assert_eq!(game.damage("judge"), damage, "{distance}");
    }
}

#[test]
fn a_breakable_breaks_when_it_is_shot() {
    let map = "spawn at -5 0 0\n\
               entity breakable name pane target gate\nentity door name gate wait -1\n\
               box min 0 -1 0 max 0.1 1 2 texture a entity pane\n\
               box min 3 9 0 max 4 10 1 texture a entity gate\n\
               entity breakable name plate shot false\n\
               box min 0 4 0 max 0.1 6 2 texture a entity plate";
    let mut game = Game::with_players(Network::default(), "pistol", 1, map);
    game.shoot(Vec3::new(0.0, 5.0, 1.0));
    game.shoot(Vec3::new(0.0, 0.0, 1.0));
    assert!(game.is_there("plate") && !game.is_there("pane"));
    let world = game.server.world();
    let gate = world.find("gate").next().unwrap();
    assert_eq!(world.user(gate), Ok(Some(game.first())));
}

#[test]
fn everyone_hears_it_and_its_owner_knows_how_much_is_left() {
    let network = Network::with_faults(Duration::from_millis(50), 20);
    let mut game = Game::with_players(network, "pistol", 2, TWO);
    let mut heard = [Vec::new(), Vec::new()];
    let mut listen = |game: &mut Game| {
        for (heard, player) in heard.iter_mut().zip(&mut game.players) {
            heard.extend(
                player
                    .take_sounds()
                    .into_iter()
                    .map(|s| s.name().to_string()),
            );
        }
    };
    let up = Vec3::new(5.0, 9.0, 9.0);
    for _ in 0..3 {
        game.shoot(up);
        listen(&mut game);
    }
    let own = game.players[0].gun().unwrap();
    assert_eq!((own.gun.magazine, own.gun.spare), (0, 2));
    // It reloads by itself, and in the end it clicks.
    for _ in 0..4 {
        game.shoot(up);
        listen(&mut game);
    }
    let expected = ["shot", "shot", "shot", "pump", "shot", "shot", "click"];
    assert_eq!(heard, [expected, expected]);
    let own = game.players[0].gun().unwrap();
    assert_eq!((own.gun.magazine, own.gun.spare), (0, 0));
    assert_eq!(game.players[0].weapon(), Some("pistol"));
    assert_eq!(
        (game.players[1].weapon(), game.players[1].gun()),
        (None, None)
    );
    let seen = &game.players[1].figures(game.now)[0];
    assert_eq!(seen.item.as_ref().unwrap().name(), "pistol");
    assert_eq!(game.players[0].held(), seen.item);
    assert_eq!(game.players[1].held(), None);
}

#[test]
fn the_reload_key_fills_the_magazine() {
    let mut game = Game::with_players(Network::default(), "pistol", 1, TWO);
    game.shoot(Vec3::Z);
    let reload = Command {
        reload: true,
        ..STILL
    };
    game.run(0.1, |_, _| reload);
    assert!(game.players[0].gun().unwrap().gun.reloaded.is_some());
    game.run(0.6, |_, _| STILL);
    let gun = game.players[0].gun().unwrap().gun;
    assert_eq!((gun.magazine, gun.spare, gun.reloaded), (3, 1, None));
}

#[test]
fn throwing_what_is_carried_does_not_fire() {
    let map = "spawn at -4 0 0 facing 0\n\
               entity pushable name can carry true\n\
               box min -3 -0.2 0 max -2.6 0.2 0.8 texture a entity can";
    let mut game = Game::with_players(Network::default(), "rifle", 1, map);
    let left = |game: &Game| game.players[0].gun().unwrap().gun.magazine;
    let place = |game: &Game| {
        let world = game.server.world();
        let body = world.body(world.find("can").next().unwrap()).unwrap();
        (body.carried_by.is_some(), body.motion.at(world.tick()).x)
    };
    let take = Command {
        use_key: true,
        ..STILL
    };
    game.run(0.2, |_, _| take);
    assert!(place(&game).0);
    game.run(1.0, |_, _| FIRE);
    let (is_carried, thrown) = place(&game);
    assert!(!is_carried && thrown > 1.0, "{thrown}");
    assert_eq!(left(&game), 1000);
    game.run(0.1, |_, _| STILL);
    game.run(1.0, |_, _| FIRE);
    assert!(left(&game) < 995);
}

#[test]
fn a_launcher_sends_something_flying() {
    let mut game = Game::with_players(Network::default(), "launcher", 1, TWO);
    let look = Command {
        yaw: 1.0,
        pitch: 0.5,
        ..FIRE
    };
    game.run(1.0, |_, _| look);
    let world = game.server.world();
    let [flying] = world.flying() else {
        panic!("{:?}", world.flying())
    };
    let launch = flying.projectile();
    assert_eq!(launch.by, Some(game.first()));
    assert_eq!((launch.damage, launch.falls), (50.0, false));
    let ahead = launch.velocity.normalize();
    assert!(ahead.distance(look.direction()) < 1e-3);
    let eye = world.players()[0].state.eye();
    assert!(launch.position.distance(eye) < 0.01);
}

/// What the player `i` hears in each of the next ticks, in which the first player does
/// this.
fn heard(game: &mut Game, i: usize, seconds: f32, command: Command) -> Vec<Vec<String>> {
    let ticks = 0..(seconds * TICKS_PER_SECOND as f32).round() as u32;
    let listen = |_| {
        game.run(1.0 / TICKS_PER_SECOND as f32, |_, i| match i {
            0 => command,
            _ => STILL,
        });
        let sounds = game.players[i].take_sounds().into_iter();
        sounds.map(|sound| sound.name().to_string()).collect()
    };
    ticks.map(listen).collect()
}

#[test]
fn a_player_hears_their_own_weapon_at_once_and_once() {
    let silence = vec![Vec::<String>::new(); 11];
    // 100 ms there and back, without and with lost packets, and then in each direction.
    for (delay, loss) in [(50, 0), (50, 5), (50, 20), (100, 0)] {
        let network = Network::with_faults(Duration::from_millis(delay), loss);
        let mut game = Game::with_players(network, "pistol", 1, TWO);
        let shots = [
            "shot", "shot", "shot", "pump", "shot", "shot", "click", "click",
        ];
        for expected in shots {
            let mut now = heard(&mut game, 0, 0.2, FIRE);
            assert_eq!(now.remove(0), [expected], "{loss}");
            assert_eq!(now, silence, "{loss}");
            let later = heard(&mut game, 0, 0.4, STILL);
            assert!(later.iter().all(Vec::is_empty), "{loss}: {later:?}");
        }
        let gun = game.players[0].gun().unwrap().gun;
        assert_eq!((gun.magazine, gun.spare), (0, 0));
    }
}

#[test]
fn the_predicted_ammunition_is_that_of_the_server() {
    let map = "spawn at -5 0 0\nentity target name plate\n\
               box min 0 -2 0 max 1 2 4 texture a entity plate";
    for loss in [0, 5, 20] {
        let network = Network::with_faults(Duration::from_millis(50), loss);
        let mut game = Game::with_players(network, "rifle", 1, map);
        let left = |game: &Game| game.players[0].gun().unwrap().gun.magazine;
        assert_eq!(left(&game), 1000);
        // The first shot counts before the server knows of it.
        let first = heard(&mut game, 0, 1.0 / 60.0, FIRE);
        assert_eq!((first.concat().len(), left(&game)), (1, 999));
        assert_eq!(game.damage("plate"), 0.0);
        let others = heard(&mut game, 0, 10.0, FIRE);
        let last = heard(&mut game, 0, 1.0, STILL);
        let shots = 1000 - usize::from(left(&game));
        assert!((95..=101).contains(&shots), "{loss}: {shots}");
        assert_eq!(game.damage("plate"), shots as f64, "{loss}");
        let sounds = 1 + others.concat().len() + last.concat().len();
        assert_eq!(sounds, shots, "{loss}");
    }
}

#[test]
fn another_player_and_a_client_without_the_file_hear_what_the_server_says() {
    let network = || Network::with_faults(Duration::from_millis(50), 0);
    let mut both = Game::with_players(network(), "pistol", 2, TWO);
    let mut stranger = Game::new(network(), "pistol", TWO).join(1, TWO, |_| ());
    for (game, i) in [(&mut both, 1), (&mut stranger, 0)] {
        for _ in 0..3 {
            let sounds = heard(game, i, 0.3, FIRE);
            let first = sounds.iter().position(|sounds| !sounds.is_empty()).unwrap();
            assert!((6..12).contains(&first), "{first}");
            assert_eq!(sounds.concat(), ["shot"]);
            assert!(heard(game, i, 0.3, STILL).concat().is_empty());
        }
        assert_eq!(game.players[0].gun().unwrap().gun.magazine, 0);
    }
}

#[test]
fn a_shot_that_the_server_does_not_confirm_silences_no_other() {
    let map = "spawn at -4 0 0 facing 0\n\
               entity pushable name can carry true\n\
               box min -3 -0.2 0 max -2.6 0.2 0.8 texture a entity can";
    let network = Network::with_faults(Duration::from_millis(50), 0);
    let mut game = Game::with_players(network, "pistol", 1, map);
    let left = |game: &Game| game.players[0].gun().unwrap().gun.magazine;
    let take = Command {
        use_key: true,
        ..STILL
    };
    // The player can't know yet that they carry something, and the server throws it.
    assert!(heard(&mut game, 0, 0.05, take).concat().is_empty());
    assert_eq!(heard(&mut game, 0, 0.05, FIRE).concat(), ["shot"]);
    assert_eq!(left(&game), 2);
    assert!(heard(&mut game, 0, 0.3, STILL).concat().is_empty());
    assert_eq!(left(&game), 3);
    for expected in [2, 1] {
        let sounds = heard(&mut game, 0, 0.1, FIRE);
        assert_eq!(
            (&sounds[0], sounds.concat().len()),
            (&vec!["shot".into()], 1)
        );
        assert!(heard(&mut game, 0, 0.3, STILL).concat().is_empty());
        assert_eq!(left(&game), expected);
    }
}

#[test]
fn a_player_sees_their_own_action_begin_at_once_and_once() {
    let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let folder = Folder::open(Path::new(files)).unwrap();
    let mut registry = modules::assemble(MODULES).unwrap();
    let assets = Assets::new(vec![Box::new(folder)], registry.take().unwrap(), None);
    let animations = Look::load(&assets).animations;
    let fire = animations.action_number("fire").unwrap();
    let mut weapons = weapons();
    for weapon in weapons.values_mut() {
        weapon.actions.fire = Some("fire".into());
        weapon.ticks_between_shots = 6;
    }
    for loss in [0, 20] {
        let network = Network::with_faults(Duration::from_millis(50), loss);
        let mut game = Game::new(network, "crowbar", TWO);
        game.server.set_player_body(hitboxes::Body::load(&assets));
        game.server.set_weapons(weapons.clone());
        let mut game = game.join(1, TWO, |session| {
            session.set_animations(animations.clone());
            session.set_weapons(weapons.clone());
        });
        // Also while the server says that the action before has just ended.
        for ticks in 8..60 {
            // How long the action has gone on, in each tick.
            let mut seen = Vec::new();
            for tick in 0..ticks {
                let command = if tick < 5 { FIRE } else { STILL };
                game.run(1.0 / TICKS_PER_SECOND as f32, |_, _| command);
                let figure = game.players[0].own_figure(game.now, 0.0).unwrap();
                let acting = figure.acting.last().filter(|acting| acting.action == fire);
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

/// Speaks the protocol by hand.
struct Client {
    endpoint: Endpoint,
    session: u64,
    last: u32,
}

impl Client {
    fn join(game: &mut Game) -> Self {
        let mut endpoint = game.network.endpoint();
        let mut packet = ToServer::Hello { nonce: 1 };
        loop {
            endpoint.send(game.address, &packet.encode()).unwrap();
            game.step_server();
            let mut buffer = [0; MAX_PACKET];
            while let Some((size, _)) = endpoint.receive(&mut buffer).unwrap() {
                match ToClient::decode(&buffer[..size]).unwrap() {
                    ToClient::Challenge { nonce, token } => {
                        packet = ToServer::Join { nonce, token };
                    }
                    ToClient::Welcome { session, .. } => {
                        return Self {
                            endpoint,
                            session,
                            last: 0,
                        };
                    }
                    _ => {}
                }
            }
        }
    }

    /// Sends as many new commands in one packet.
    fn send(&mut self, game: &Game, count: u32, command: impl Fn(u32) -> Command) -> Vec<u8> {
        let first = self.last + 1;
        self.last += count;
        let view = Moment::new(tick_time(0));
        let commands = (first..=self.last).map(|number| Given {
            command: command(number),
            view,
            actions: 0,
        });
        let input = ToServer::Input {
            session: self.session,
            last: self.last,
            commands: commands.collect(),
        };
        let packet = input.encode();
        self.endpoint.send(game.address, &packet).unwrap();
        packet
    }
}

/// How often a weapon hits the plate in front of the player in ten seconds. `play`
/// sends what it wants before each tick.
fn shots(weapon: &str, damage: f64, play: impl Fn(&mut Client, &Game, u32)) -> f64 {
    let map = "spawn at -5 0 0\nentity target name plate\n\
               box min 0 -2 0 max 1 2 4 texture a entity plate";
    let mut game = Game::new(Network::default(), weapon, map);
    let mut client = Client::join(&mut game);
    for tick in 0..10 * TICKS_PER_SECOND {
        play(&mut client, &game, tick);
        game.step_server();
    }
    game.step_server();
    game.damage("plate") / damage
}

#[test]
fn a_changed_client_does_not_fire_faster() {
    let rifle = |play: &dyn Fn(&mut Client, &Game, u32)| shots("rifle", 1.0, play);
    let honest = rifle(&|client, game, _| {
        client.send(game, 1, |_| FIRE);
    });
    assert!((99.0..=101.0).contains(&honest), "{honest}");
    // Whose packets come in bunches loses nothing.
    let bunches = rifle(&|client, game, tick| {
        if tick % 8 == 7 {
            client.send(game, 8, |_| FIRE);
        }
    });
    assert!((99.0..=101.0).contains(&bunches), "{bunches}");

    // One more is what was saved up at the end.
    let more = rifle(&|client, game, _| {
        client.send(game, 4, |_| FIRE);
    });
    assert!(more <= 102.0, "{more}");
    let repeated = rifle(&|client, game, _| {
        let packet = client.send(game, 1, |_| FIRE);
        client.endpoint.send(game.address, &packet).unwrap();
    });
    assert!(repeated <= 101.0, "{repeated}");
    let saved_up = rifle(&|client, game, tick| {
        if tick % 30 == 29 {
            client.send(game, 16, |_| FIRE);
            client.send(game, 16, |_| FIRE);
        }
    });
    assert!(saved_up <= 102.0, "{saved_up}");
}

#[test]
fn a_changed_client_does_not_fire_without_ammunition() {
    let held = shots("pistol", 8.0, |client, game, _| {
        client.send(game, 1, |_| FIRE);
    });
    assert_eq!(held, 1.0);
    // Three in the magazine, and two more.
    for count in [1, 4] {
        let pressed = shots("pistol", 8.0, |client, game, _| {
            client.send(game, count, |number| Command {
                fire: number % 2 == 0,
                reload: number % 3 == 0,
                ..STILL
            });
        });
        assert_eq!(pressed, 5.0, "{count}");
    }
}
