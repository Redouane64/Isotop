// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Models that belong to entities, on a real server and for a player who sees them.

use assets::{Asset, Assets, Embedded, Importer, Importers, Model};
use game_client::loading::Contents;
use game_client::pieces::{Kind, Pieces};
use game_client::scene::{Scene, camera};
use game_client::session::Session;
use game_client::view::View;
use game_server::Server;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::local_server;
use map_api::Map;
use map_build::{Quality, Settings};
use net_memory::Network;
use physics_api::{Command, Pose};
use render_api::{Material, Renderer, Target, TextureId};
use std::time::Duration;
use world::{EntityId, EntityTypes, World};

const STILL: Command = Command {
    forward: 0,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};
const WALK: Command = Command {
    forward: 127,
    ..STILL
};
const USE: Command = Command {
    use_key: true,
    ..STILL
};

/// A yard with a player on the left who looks to the right, along +X.
const YARD: &str = "isotope-map 1
    ambient 200 200 200
    spawn at -4 0 0.1 facing 0
    box min -10 -10 -1 max 10 10 0 texture a
    box min -11 -10 0 max -10 10 9 texture a
    box min 10 -10 0 max 11 10 9 texture a
    box min -10 -11 0 max 10 -10 9 texture a
    box min -10 10 0 max 10 11 9 texture a\n";

const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];

/// A green block of one metre that stands on its origin is the only file. It glows.
fn assets() -> Assets {
    let mut importers = Importers::default();
    let read = |_: &[u8]| {
        let mut block = Model::placeholder();
        block.meshes[0].look = assets::Look {
            color: GREEN,
            glow: [1.0, 0.0, 0.0],
        };
        Ok(block)
    };
    let importer = Importer::new::<Model>("test", 1, &["glb"], read);
    importers.add(importer).unwrap();
    let files: &[(&str, &[u8])] = &[("models/block.glb", b"block")];
    Assets::new(vec![Box::new(Embedded(files))], importers, None)
}

fn entity_types() -> EntityTypes {
    let modules: [&dyn modules::Module; 2] =
        [&mechanisms::MechanismsModule, &pushables::PushablesModule];
    modules::assemble(&modules).unwrap().take().unwrap()
}

/// With its models, and how many of those have a problem.
fn load(map: &str) -> (Map, usize) {
    let mut map = map_text::parse(format!("{YARD}{map}").as_bytes()).unwrap();
    let problems = content::place_models(&mut map, &assets(), "test");
    (map, problems.len())
}

struct Game {
    network: Network,
    server: Server,
    session: Session,
    pieces: Pieces,
    /// Everything that broke, and where.
    broke: Vec<(Kind, Vec3)>,
    now: Duration,
}

impl Game {
    fn new(network: Network, map: &str) -> Self {
        let physics = physics_classic::BACKEND;
        let map = load(map).0;
        let served = (map.clone(), 1);
        let (server, address) =
            local_server(&network, physics, entity_types(), "test", served, 1).unwrap();
        let load_map = move |_: &str| Ok((map.clone(), 1));
        let transport = Box::new(network.endpoint());
        let session = Session::new(transport, address, physics, Box::new(load_map)).unwrap();
        let mut game = Self {
            network,
            server,
            session,
            pieces: Pieces::default(),
            broke: Vec::new(),
            now: Duration::ZERO,
        };
        game.run(0.8, STILL);
        game
    }

    fn run(&mut self, seconds: f32, command: Command) {
        let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            self.now += tick;
            self.network.advance(tick);
            self.server.update(self.now);
            self.session.update(self.now, command).unwrap();
            let news = self.pieces.follow(&mut self.session, self.now, |_| None);
            self.broke.extend(news);
        }
    }

    fn at(&self) -> Vec3 {
        self.session.player().unwrap().position
    }

    fn entity(&self, name: &str) -> (&World, EntityId) {
        let world = self.server.world();
        (world, world.find(name).next().unwrap())
    }

    /// How far something is from where the map puts it, for the server.
    fn moved(&self, name: &str) -> Vec3 {
        let (world, id) = self.entity(name);
        world.pose(id).unwrap().place()
    }

    /// The same for the player.
    fn seen(&self) -> Vec3 {
        self.session.movers(self.now)[0].place()
    }
}

struct Studio {
    renderer: Box<dyn Renderer>,
    scene: Scene,
}

impl Studio {
    fn new(map: &str) -> Self {
        let size = Target::Offscreen {
            width: 64,
            height: 64,
        };
        let mut renderer = (render_soft::BACKEND.create)(size).unwrap();
        let settings = Settings::new(Quality::Preview);
        let contents = Contents::load(&load(map).0, &assets(), settings, |_| true).unwrap();
        let scene = Scene::new(renderer.as_mut(), contents).unwrap();
        Self { renderer, scene }
    }

    /// The origins and textures of the models that someone at the left wall sees.
    fn models(&self, game: &Game) -> Vec<(Vec3, TextureId)> {
        let view = View::new(&camera(vec3(-9.5, 0.0, 2.0), 0.0, 0.0), 1.0);
        let movers = game.session.shown_movers(game.now);
        let draws = self
            .scene
            .draws(Some(&view), &[], &movers, Duration::ZERO)
            .into_iter();
        let models = draws.filter_map(|draw| match draw.material {
            Material::Model { albedo, .. } => Some((draw.transform.w_axis.truncate(), albedo)),
            _ => None,
        });
        models.collect()
    }
}

fn networks() -> [Network; 2] {
    let delay = Duration::from_millis(100);
    [Network::default(), Network::with_faults(delay, 10)]
}

#[test]
fn a_door_that_is_only_a_model_lets_a_player_through_once_it_is_open() {
    let map = "box min 0 -10 0 max 1 -1 9 texture a
        box min 0 1 0 max 1 10 9 texture a
        entity door name gate move \"0 0 4\" use true wait -1
        model block at 0.5 0 0 scale 2 entity gate";
    let studio = Studio::new(map);
    for network in networks() {
        let mut game = Game::new(network, map);
        game.run(2.0, WALK);
        let x = game.at().x;
        assert!((-1.2..-0.5).contains(&x), "it is closed: {x}");
        assert_eq!(studio.models(&game)[0].0, vec3(0.5, 0.0, 0.0));
        game.run(0.2, USE);
        game.run(2.8, STILL);
        assert_eq!(
            (game.moved("gate"), game.seen()),
            (Vec3::Z * 4.0, Vec3::Z * 4.0)
        );
        let [(place, _)] = studio.models(&game)[..] else {
            panic!("not one model");
        };
        assert_eq!(place, vec3(0.5, 0.0, 4.0));
        game.run(1.5, WALK);
        assert!(game.at().x > 2.0, "{}", game.at());
    }
}

#[test]
fn a_model_is_pushed_and_shows_where_it_is() {
    let map = "entity pushable name crate
        model block at -2 0 0 turn 30 entity crate";
    let studio = Studio::new(map);
    for network in networks() {
        let mut game = Game::new(network, map);
        game.run(2.0, WALK);
        game.run(1.0, STILL);
        let moved = game.moved("crate");
        assert!(moved.x > 1.5 && moved.z.abs() < 0.01, "{moved}");
        assert!(game.seen().distance(moved) < 0.01);
        assert!(game.at().x < moved.x - 2.5, "in front of it");
        let [(place, _)] = studio.models(&game)[..] else {
            panic!("not one model");
        };
        assert_eq!(place, vec3(-2.0, 0.0, 0.0) + game.seen());
    }
}

#[test]
fn a_model_is_carried_if_it_is_small_enough() {
    for (scale, is_small) in [(0.4, true), (1.0, false)] {
        let map = format!(
            "entity pushable name can carry true
            model block at -2.8 0 0 scale {scale} entity can"
        );
        let mut game = Game::new(Network::default(), &map);
        let look = Command {
            pitch: -0.7,
            ..STILL
        };
        game.run(0.3, look);
        let press = Command {
            use_key: true,
            ..look
        };
        game.run(0.3, press);
        let (world, can) = game.entity("can");
        let is_carried = world.body(can).unwrap().carried_by.is_some();
        assert_eq!(is_carried, is_small);
        assert_eq!(game.seen().z > 0.2, is_small, "{}", game.seen());
    }
}

#[test]
fn a_model_breaks_into_pieces_that_look_like_it() {
    // The second one is not solid, and the third one can't be seen at all.
    let map = "entity trigger min \"-2 -2 0\" max \"0 2 2\" target \"a b c\"
        entity breakable name a
        model block at 3 -2 0 entity a
        entity breakable name b pieces wood
        model block at 3 2 0 solid none entity b
        entity breakable name c
        model gone at 5 0 0 entity c";
    let mut studio = Studio::new(map);
    let mut game = Game::new(Network::default(), map);
    let models = studio.models(&game);
    assert_eq!(models.len(), 2);
    game.run(0.7, WALK);
    game.run(0.3, STILL);
    let expected = [
        (Kind::Stone, vec3(3.0, -2.0, 0.5)),
        (Kind::Wood, vec3(3.0, 2.0, 0.5)),
    ];
    assert_eq!(game.broke.len(), 2, "{:?}", game.broke);
    game.broke.sort_by(|(_, a), (_, b)| a.y.total_cmp(&b.y));
    for ((kind, at), (wanted, place)) in game.broke.iter().zip(expected) {
        assert_eq!(*kind, wanted);
        assert!(at.distance(place) < 0.01, "{at}");
    }
    assert!(studio.models(&game).is_empty());
    assert_eq!(game.seen(), Pose::GONE.place());
    let pieces = studio.scene.piece_draws(None, &game.pieces);
    assert!(pieces.len() >= 12);
    assert_eq!(pieces.len(), game.pieces.iter().count());
    for piece in &pieces {
        let Material::Model {
            albedo,
            color,
            glow,
            ..
        } = piece.material
        else {
            panic!("{:?}", piece.material);
        };
        assert_eq!((color, glow), (GREEN, Vec3::X));
        assert_eq!(albedo, models[0].1);
    }
    studio.scene.destroy(studio.renderer.as_mut());
}

#[test]
fn a_button_a_lift_and_a_train_can_be_models() {
    let map = "entity button name knob use true touch false target \"lift train\"
        model block at -3 0 1.2 scale 0.4 entity knob
        entity lift name lift move \"0 0 3\" wait -1
        model block at -4 0 -1.99 scale 2 entity lift
        entity train name train first there
        entity stop name there move \"0 2 0\"
        model block at 5 0 0 entity train";
    let mut game = Game::new(Network::default(), map);
    let look = Command {
        pitch: -0.2,
        ..STILL
    };
    game.run(0.3, look);
    assert_eq!(game.session.usable(), Some(0));
    let press = Command {
        use_key: true,
        ..look
    };
    game.run(0.3, press);
    game.run(3.0, STILL);
    assert_eq!(game.moved("lift"), Vec3::Z * 3.0);
    assert!((game.at().z - 3.01).abs() < 0.02, "{}", game.at());
    assert_eq!(game.moved("train"), Vec3::Y * 2.0);
}

#[test]
fn entities_without_anything_solid_harm_nobody() {
    let types = [
        "door use true touch true",
        "lift touch true",
        "train runs true first there",
        "button use true",
        "breakable touch true",
        "pushable",
        "pushable carry true",
    ];
    for model in ["block at -1 0 0 solid none", "gone at -1 0 0.5"] {
        for entity in types {
            let map = format!(
                "entity {entity} name thing
                entity stop name there move \"0 2 0\"
                model {model} entity thing"
            );
            let (parsed, problems) = load(&map);
            assert_eq!(problems, usize::from(model.starts_with("gone")));
            let step = Duration::from_secs(1) / TICKS_PER_SECOND;
            let mut world = World::new(entity_types(), step);
            let warnings = game_server::create_entities(&mut world, &parsed);
            assert_eq!(warnings.total, 0, "{entity}: {:?}", warnings.first);

            let mut game = Game::new(Network::default(), &map);
            game.run(0.5, USE);
            game.run(2.5, WALK);
            game.run(0.5, USE);
            assert!(game.at().x > 1.0, "{entity} {model}: {}", game.at());
            let (world, thing) = match game.server.world().find("thing").next() {
                Some(_) => game.entity("thing"),
                None => continue,
            };
            let place = world.pose(thing).unwrap().place();
            assert!(
                place.is_finite() && place.z > -1.1,
                "{entity} {model}: {place}"
            );
        }
    }
}
