// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Lamps that are switched and doors that open change the light of a small map, from the
//! server to the picture, and the same in every renderer.

use game_client::scene::{Scene, camera};
use game_client::session::Session;
use game_server::{Config, Server};
use game_shared::TICKS_PER_SECOND;
use glam::Vec3;
use modules::assemble;
use net_memory::Network;
use physics_api::Command;
use render_api::*;
use std::time::Duration;
use world::EntityTypes;

const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);
const SIZE: u32 = 64;
/// As much as three white pixels make. Apple's software renderer draws one or two wrong
/// now and then, in the dark and in the light.
const NOTHING: f32 = 3.0 * 255.0 / (SIZE * SIZE) as f32;

/// A closed room and one without a ceiling, with a doorway between them. Players start in
/// the first, and touch the button if they walk ahead.
const ROOMS: &str = "isotope-map 1
spawn at -2 -2 0 facing 180
box min -4 -3 -0.2 max 4 3 0 texture wall
box min -4 -3 3 max 0.1 3 3.2 texture wall
box min -4.2 -3 0 max -4 3 3 texture wall
box min 4 -3 0 max 4.2 3 3 texture wall
box min -4 -3.2 0 max 4 -3 3 texture wall
box min -4 3 0 max 4 3.2 3 texture wall
box min -0.1 -3 0 max 0.1 -0.6 3 texture wall
box min -0.1 0.6 0 max 0.1 3 3 texture wall
box min -0.1 -0.6 2.4 max 0.1 0.6 3 texture wall
entity button name start touch true target goal
box min -4 -2.5 0.5 max -3.9 -1.5 1.5 texture wall entity start
";

struct Game {
    network: Network,
    server: Server,
    session: Session,
    now: Duration,
    views: Vec<(Box<dyn Renderer>, Scene)>,
}

impl Game {
    fn new(rest: &str) -> Self {
        let text = format!("{ROOMS}{rest}");
        let parse = |text: &str| map_text::parse(text.as_bytes()).unwrap();
        let map = parse(&text);
        let mut registry = assemble(isotope_editor::MODULES).unwrap();
        let network = Network::default();
        let endpoint = network.endpoint();
        let address = endpoint.address();
        let config = Config {
            map: &map,
            map_name: "test".into(),
            map_checksum: 1,
            max_players: 1,
            entity_types: registry.take::<EntityTypes>().unwrap(),
        };
        let server = Server::new(Box::new(endpoint), physics_classic::BACKEND, config).unwrap();
        let session = Session::new(
            Box::new(network.endpoint()),
            address,
            physics_classic::BACKEND,
            Box::new(move |_| Ok((parse(&text), 1))),
        );
        let assets = assets::Assets::new(vec![], Default::default(), None);
        let renderers = registry.take::<Renderers>().unwrap().0.into_iter();
        // On Windows, OpenGL only draws to windows, and tests have none.
        let renderers = renderers.filter(|b| b.name != "gl" || !cfg!(windows));
        let views = renderers.map(|backend| {
            let target = Target::Offscreen {
                width: SIZE,
                height: SIZE,
            };
            let mut renderer = (backend.create)(target).unwrap();
            let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
            (renderer, scene)
        });
        Self {
            network,
            server,
            session: session.unwrap(),
            now: Duration::ZERO,
            views: views.collect(),
        }
    }

    fn run(&mut self, seconds: f32, forward: i8) {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            self.now += TICK;
            self.network.advance(TICK);
            self.server.update(self.now);
            let command = Command {
                forward,
                yaw: std::f32::consts::PI,
                ..Command::default()
            };
            self.session.update(self.now, command).unwrap();
        }
    }

    /// Walks to the button, and back.
    fn press(&mut self) {
        self.run(1.0, 127);
        self.run(1.0, -127);
        self.run(0.5, 0);
    }

    /// How bright the floor of the second room is, from 0 to 255 for eyes, which is about
    /// the same in every renderer.
    fn brightness(&mut self) -> f32 {
        let (lamps, movers) = (self.session.lamps(), self.session.movers(self.now));
        let shown = self.views.iter_mut().map(|(renderer, scene)| {
            scene.set_light(renderer.as_mut(), &lamps, &movers).unwrap();
            // From above, with nothing behind the camera. Apple's software renderer loses
            // parts of triangles that reach there.
            let frame = Frame {
                camera: camera(Vec3::new(2.0, 0.0, 4.6), 0.0, -1.5),
                area: None,
                clear: [0.0; 3],
                sky: None,
                fog: None,
                draws: &scene.draws(None, &[], &movers, Duration::ZERO),
                sprites: &[],
                overlay: &Overlay::default(),
                lights: &[],
            };
            renderer.render(&frame).unwrap();
            let image = renderer.capture().unwrap();
            let colors = image.rgba.as_chunks::<4>().0.iter();
            let sum: f32 = colors.map(|[r, ..]| f32::from(*r)).sum();
            sum / (SIZE * SIZE) as f32
        });
        let shown: Vec<f32> = shown.collect();
        assert!(
            shown.iter().all(|one| (one - shown[0]).abs() < 1.0),
            "{shown:?}"
        );
        shown[0]
    }
}

#[test]
fn a_button_switches_a_lamp_off_and_on() {
    let lamp = "light at 1.5 0 2.5 brightness 4 radius 8 entity goal\nentity lamp name goal\n";
    let mut game = Game::new(lamp);
    game.run(0.5, 0);
    let on = game.brightness();
    assert!(on > 20.0, "{on}");
    game.press();
    let dark = game.brightness();
    assert!(dark < NOTHING, "{dark}");
    game.press();
    let again = game.brightness();
    assert!((again - on).abs() < NOTHING, "{again} {on}");
}

#[test]
fn a_room_is_dark_until_its_door_opens() {
    let door = "light at -1.5 0 2.5 brightness 6 radius 9\n\
        entity door name goal wait -1 move \"0 1.3 0\"\n\
        box min -0.05 -0.6 0 max 0.05 0.6 2.4 texture wall entity goal shadow\n";
    let mut game = Game::new(door);
    game.run(0.5, 0);
    let dark = game.brightness();
    assert!(dark < NOTHING, "{dark}");
    game.press();
    let open = game.brightness();
    assert!(open > 8.0, "{open}");
    // Without the word, the door never blocked anything.
    let mut game = Game::new(&door.replace(" shadow", ""));
    game.run(0.5, 0);
    let always = game.brightness();
    assert!((always - open).abs() < 5.0, "{always} {open}");
}
