// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that break, as each player sees and hears them.

mod unreliable;

use assets::Assets;
use audio_api::*;
use game_client::pieces::{Kind, MAX_PIECES, Pieces};
use game_client::scene::Scene;
use game_client::session::{Contact, Session};
use game_client::{Client, Config, Connection};
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use net_api::Transport;
use net_memory::{Endpoint, Network};
use physics_api::Command;
use platform_api::{Platform, WindowOptions};
use platform_test::Scripted;
use render_api::Target;
use std::fmt::Write;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use unreliable::Unreliable;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
/// With a trigger that breaks things a second after the first player appears.
const FLOOR: &str = "isotope-map 1
    spawn at 0 0 0
    box min -20 -20 -1 max 20 20 0 texture tiles
    entity trigger min \"-1 -1 0\" max \"1 1 2\" target \"all rest\" delay 1
    entity relay name rest target nothing\n";
const CRATE: &str = "entity relay name all target crate
    entity breakable name crate
    box min 4 -0.6 2 max 5.2 0.6 3.2 texture crate entity crate";

struct Player {
    session: Session,
    pieces: Pieces,
    /// Everything that broke, and where.
    broke: Vec<(Kind, Vec3)>,
}

struct Game {
    network: Network,
    server: Server,
    address: SocketAddr,
    map: String,
    now: Duration,
    players: Vec<Player>,
}

impl Game {
    fn new(network: Network, map: &str) -> Self {
        let map = format!("{FLOOR}{map}");
        let parsed = map_text::parse(map.as_bytes()).unwrap();
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let types = registry.take().unwrap();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, types, "test", (parsed, 1), 4).unwrap();
        Self {
            network,
            server,
            address,
            map,
            now: Duration::ZERO,
            players: Vec::new(),
        }
    }

    fn join(&mut self, connect: fn(Endpoint) -> Box<dyn Transport>) {
        let map = self.map.clone();
        let load_map = move |_: &str| Ok((map_text::parse(map.as_bytes()).unwrap(), 1));
        let transport = connect(self.network.endpoint());
        let physics = physics_classic::BACKEND;
        let session = Session::new(transport, self.address, physics, Box::new(load_map));
        self.players.push(Player {
            session: session.unwrap(),
            pieces: Pieces::default(),
            broke: Vec::new(),
        });
    }

    fn run(&mut self, seconds: f32) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            for player in &mut self.players {
                player.session.update(self.now, Command::default()).unwrap();
                let textures = match player.session.map() {
                    Some((map, _)) => map.textures.clone(),
                    None => Vec::new(),
                };
                let made_of = |texture: usize| match textures[texture].as_str() {
                    "crate" => Some("wood"),
                    "metal" => Some("metal"),
                    "strange" => Some("jelly"),
                    _ => None,
                };
                let news = player.pieces.follow(&mut player.session, self.now, made_of);
                player.broke.extend(news);
            }
        }
    }

    fn count(&self, player: usize) -> usize {
        self.players[player].pieces.iter().count()
    }
}

fn good(endpoint: Endpoint) -> Box<dyn Transport> {
    Box::new(endpoint)
}

#[test]
fn a_thing_breaks_once_for_everyone_who_was_there() {
    let networks = [
        Network::default(),
        Network::with_faults(Duration::from_millis(100), 30),
    ];
    for network in networks {
        let mut game = Game::new(network, CRATE);
        game.join(good);
        game.join(|endpoint| Box::new(Unreliable::new(endpoint)));
        game.run(0.9);
        assert!(game.players.iter().all(|player| player.broke.is_empty()));
        game.run(1.6);
        // Too late: it is already broken.
        game.join(good);
        game.run(2.0);
        for player in &game.players[..2] {
            let [(Kind::Wood, at)] = player.broke[..] else {
                panic!("{:?}", player.broke);
            };
            assert!(at.distance(vec3(4.6, 0.0, 2.6)) < 0.001, "{at}");
            assert!(player.pieces.iter().count() >= 6);
        }
        let late = &game.players[2];
        assert!(late.session.player().is_some());
        // The shapes are gone for this player too.
        assert!(late.session.movers(game.now)[0].is_gone());
        assert!(late.broke.is_empty());
        game.run(20.0);
        assert_eq!(game.players[0].broke.len(), 1);
        assert_eq!(game.players[1].broke.len(), 1);
        assert_eq!(game.count(1), 0);
    }
}

#[test]
fn pieces_come_to_rest_on_floors_and_slopes_and_then_disappear() {
    // One crate high above the floor, and one above a slope that is 1 metre high.
    let map = "entity relay name all target \"high slope\"
        entity breakable name high
        box min -8 -0.6 9 max -6.8 0.6 10.2 texture crate entity high
        entity breakable name slope pieces stone
        box min 8 -0.5 4 max 9 0.5 5 texture crate entity slope
        wedge min 4 -9 0 max 13 9 6 texture tiles rises +x";
    let mut game = Game::new(Network::default(), map);
    game.join(good);
    game.run(1.5);
    let slope = |at: Vec3| (at.x - 4.0) * 6.0 / 9.0;
    let ground = |at: Vec3| match (4.0..13.0).contains(&at.x) && at.y.abs() < 9.0 {
        true => slope(at),
        false => 0.0,
    };
    let mut least = f32::MAX;
    for _ in 0..180 {
        game.run(1.1 / 60.0);
        for piece in game.players[0].pieces.iter() {
            let at = piece.position();
            least = least.min(at.z - ground(at));
        }
    }
    assert!((0.0..0.1).contains(&least), "{least}");
    let pieces: Vec<_> = game.players[0].pieces.iter().collect();
    assert!(pieces.len() > 20);
    let (mut flat, mut sloped) = (0, 0);
    for piece in &pieces {
        let at = piece.position();
        assert!(piece.is_at_rest(), "{:?} at {at}", piece.kind());
        assert!(at.z - ground(at) < 0.2, "{at}");
        match piece.kind() {
            Kind::Stone if slope(at) > 0.1 => sloped += 1,
            Kind::Wood => flat += 1,
            _ => {}
        }
    }
    assert!(flat > 10 && sloped > 5, "{flat} {sloped}");
    let before: Vec<_> = pieces.iter().map(|piece| piece.position()).collect();
    game.run(0.2);
    let after = game.players[0].pieces.iter().map(|piece| piece.position());
    assert!(after.eq(before));
    game.run(4.0);
    assert_eq!(game.count(0), 0);
}

#[test]
fn wood_floats_and_metal_sinks_in_water_that_carries_both() {
    let map = "entity relay name all target \"wood metal\"
        entity breakable name wood
        box min 5 -0.5 0.3 max 6 0.5 1.3 texture crate entity wood
        entity breakable name metal
        box min 5 4 2 max 6 5 3 texture metal entity metal
        water min 3 -9 0 max 12 9 2.5 texture a current 0.5 0 0";
    let mut game = Game::new(Network::default(), map);
    game.join(good);
    game.run(4.5);
    let (mut floats, mut sinks) = (0, 0);
    for piece in game.players[0].pieces.iter() {
        let at = piece.position();
        match piece.kind() {
            Kind::Wood => {
                assert!((at.z - 2.5).abs() < 0.05 && at.x > 5.5, "{at}");
                floats += 1;
            }
            _ => {
                assert!(at.z < 0.3 && piece.is_at_rest(), "{at}");
                sinks += 1;
            }
        }
    }
    assert!(floats > 5 && sinks > 5, "{floats} {sinks}");
}

#[test]
fn a_piece_rides_on_what_it_lies_on() {
    let map = "entity relay name all target crate
        entity relay name nothing target lift delay 2
        entity breakable name crate
        box min 4 -0.6 1 max 5.2 0.6 2.2 texture crate entity crate
        entity lift name lift move \"0 0 3\" wait -1
        box min 1.5 -4 0 max 9 4 0.2 texture metal entity lift";
    let mut game = Game::new(Network::default(), map);
    game.join(good);
    game.run(2.9);
    let heights = |game: &Game| -> Vec<f32> {
        let pieces = game.players[0].pieces.iter();
        pieces.map(|piece| piece.position().z).collect()
    };
    let low = heights(&game);
    assert!(low.iter().filter(|z| (0.2..0.4).contains(*z)).count() > 10);
    game.run(2.4);
    let high = heights(&game);
    assert!(!high.is_empty());
    let risen = high.iter().filter(|z| (3.2..3.4).contains(*z)).count();
    assert!(risen * 10 > high.len() * 8, "{high:?}");
}

#[test]
fn a_rising_lift_takes_the_pieces_along() {
    let map = "entity relay name all target \"crate lift\"
        entity breakable name crate
        box min 4 -0.6 0.2 max 5.2 0.6 1.4 texture crate entity crate
        entity lift name lift move \"0 0 6\" wait -1
        box min 1.5 -4 0 max 9 4 0.2 texture metal entity lift";
    let mut game = Game::new(Network::default(), map);
    game.join(good);
    game.run(1.5);
    let all = game.count(0);
    assert!(all > 10);
    game.run(3.0);
    let pieces = game.players[0].pieces.iter();
    let risen = pieces.filter(|piece| (6.2..6.4).contains(&piece.position().z));
    assert!(risen.count() * 10 > all * 8);
}

#[test]
fn the_map_or_the_material_decides_what_the_pieces_are() {
    let mut map = String::from("entity relay name all target \"a b c d e\"\n");
    let things = [
        ("a", "crate", ""),
        ("b", "metal", ""),
        ("c", "crate", "pieces glass"),
        ("d", "strange", ""),
        ("e", "metal", "pieces cheese"),
    ];
    for (i, (name, texture, pieces)) in things.into_iter().enumerate() {
        let y = i as f32 * 2.0 - 5.0;
        writeln!(
            map,
            "entity breakable name {name} {pieces}
            box min 5 {y} 0 max 6 {} 1 texture {texture} entity {name}",
            y + 1.0
        )
        .unwrap();
    }
    let mut game = Game::new(Network::default(), &map);
    game.join(good);
    game.run(2.0);
    let mut broke = game.players[0].broke.clone();
    broke.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y));
    let kinds: Vec<_> = broke.iter().map(|(kind, _)| *kind).collect();
    let expected = [
        Kind::Wood,
        Kind::Metal,
        Kind::Glass,
        Kind::Stone,
        Kind::Metal,
    ];
    assert_eq!(kinds, expected);
}

#[test]
fn a_hundred_things_at_once_stay_within_the_limit() {
    let mut map = String::new();
    for (relay, first) in [("all", 0), ("rest", 50)] {
        let names: Vec<_> = (first..first + 50).map(|i| format!("c{i}")).collect();
        let relay = if relay == "rest" { "nothing" } else { relay };
        writeln!(
            map,
            "entity relay name {relay} target \"{}\"",
            names.join(" ")
        )
        .unwrap();
    }
    for i in 0..100 {
        let (x, y) = ((i % 10) as f32 * 2.0 - 9.5, (i / 10) as f32 * 2.0 - 19.0);
        writeln!(
            map,
            "entity breakable name c{i}
            box min {x} {y} 2.5 max {} {} 3.5 texture crate entity c{i}",
            x + 1.0,
            y + 1.0
        )
        .unwrap();
    }
    let mut game = Game::new(Network::default(), &map);
    game.join(good);
    game.run(0.5);
    let map = map_text::parse(game.map.as_bytes()).unwrap();
    let target = Target::Offscreen {
        width: 64,
        height: 36,
    };
    let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
    let assets = Assets::new(Vec::new(), Default::default(), None);
    let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
    let (mut most, mut moving, mut drawing) = (0, Duration::ZERO, Duration::ZERO);
    for _ in 0..180 {
        game.run(1.1 / 60.0);
        let Player {
            session, pieces, ..
        } = &mut game.players[0];
        most = most.max(pieces.iter().count());
        // The session stands still here, so this only moves pieces.
        let start = Instant::now();
        pieces.follow(session, game.now + TICK, |_| None);
        moving = moving.max(start.elapsed());
        let start = Instant::now();
        let draws = scene.piece_draws(None, pieces);
        drawing = drawing.max(start.elapsed());
        assert_eq!(draws.len(), pieces.iter().count());
    }
    println!("{most} pieces: {moving:?} to move them, {drawing:?} to list what to draw");
    assert_eq!(game.players[0].broke.len(), 100);
    assert_eq!(most, MAX_PIECES);
}

/// Writes down what is played: which sound, and where.
#[derive(Clone, Default)]
struct Recorder {
    sounds: u32,
    played: Arc<Mutex<Vec<(SoundId, Vec3)>>>,
}

impl Audio for Recorder {
    fn create_sound(&mut self, _: &SoundData) -> Result<SoundId, AudioError> {
        self.sounds += 1;
        Ok(SoundId(self.sounds))
    }
    fn play(&mut self, play: &Play) -> Result<PlayingId, AudioError> {
        let place = play.place.unwrap().position;
        self.played.lock().unwrap().push((play.sound, place));
        Ok(PlayingId(0))
    }
    fn muffle(&mut self, _: PlayingId, _: f32) {}
    fn change_volume(&mut self, _: PlayingId, _: f32) {}
    fn play_stream(
        &mut self,
        _: Box<dyn Stream>,
        _: Group,
        _: bool,
    ) -> Result<PlayingId, AudioError> {
        Ok(PlayingId(0))
    }
    fn set_listener(&mut self, _: Listener) {}
    fn destroy_sound(&mut self, _: SoundId) {}
    fn stop(&mut self, _: PlayingId) {}
    fn is_playing(&self, _: PlayingId) -> bool {
        false
    }
    fn move_to(&mut self, _: PlayingId, _: Vec3) {}
    fn set_volume(&mut self, _: Group, _: f32) {}
}

#[test]
fn the_game_shows_and_plays_what_breaks_also_without_sound_files() {
    let mut game = Game::new(Network::default(), CRATE);
    let map = game.map.clone();
    let recorder = Recorder::default();
    let mut client = Client::new(Config {
        views: Default::default(),
        title: "Isotope".into(),
        physics: physics_classic::BACKEND,
        load_map: Box::new(move |_| Ok((map_text::parse(map.as_bytes()).unwrap(), 1))),
        assets: Assets::new(Vec::new(), Default::default(), None),
        open_renderer: Box::new(render_soft::BACKEND.create),
        audio: Box::new(recorder.clone()),
        music: Default::default(),
        settings: Default::default(),
        load_view_scripts: Box::new(|_| Default::default()),
        load_controls: Box::new(|_| Default::default()),
        load_menus: Box::new(Default::default),
        load_texts: Box::new(Default::default),
        start_menu: None,
        load_play: Box::new(|_| Default::default()),
        save_report: None,
        console: None,
        list_maps: Box::new(Vec::new),
        cameras: Default::default(),
    })
    .unwrap();
    client
        .join(Connection {
            password: String::new(),
            contact: Contact::new(Box::new(game.network.endpoint()), game.address),
            companion: Some(Box::new(move |now| {
                while game.now < now {
                    game.run(1.1 / 60.0);
                }
                None
            })),
            item_scripts: Default::default(),
        })
        .unwrap();
    let platform = Scripted {
        frame_time: TICK,
        frames: 150,
        events: Vec::new(),
        scale: 1.0,
    };
    let window = WindowOptions {
        title: String::new(),
        width: 64,
        height: 36,
        icon: None,
    };
    Box::new(platform).run(window, &mut client).unwrap();
    // A click, three for machines and buttons, and then one for each kind.
    let wood = SoundId(5 + Kind::Wood as u32);
    let played = recorder.played.lock().unwrap();
    let [(sound, at)] = played[..] else {
        panic!("{played:?}");
    };
    assert_eq!(sound, wood);
    assert!(at.distance(vec3(4.6, 0.0, 2.6)) < 0.001, "{at}");
}
