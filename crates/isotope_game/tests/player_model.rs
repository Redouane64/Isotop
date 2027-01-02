// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What players look like to each other, in every renderer of the game.

use assets::{Assets, Embedded, Playing, Source};
use game_client::scene::{Figure, Scene, camera};
use game_client::session::Session;
use game_shared::TICKS_PER_SECOND;
use glam::{Vec3, vec3};
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::Command;
use render_api::{Backend, Frame, Image, Overlay, Renderer, Renderers, Target};
use std::f32::consts::PI;
use std::sync::Arc;
use std::time::Duration;

type Files = &'static [(&'static str, &'static [u8])];

const PERSON: Files = &[(
    "models/player.glb",
    include_bytes!("../../../test-files/models/player.glb"),
)];

/// The left half lies in the dark, below a roof. A ladder leads up a wall.
const YARD: &[u8] = b"isotope-map 1
ambient 90 90 90
light at 6 0 4 color 255 255 255 brightness 3 radius 9
spawn at 6 0 0
spawn at 1 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min 2 6 0 max 9 7 4 texture a
ladder min 3 5.7 0 max 4 6 4 facing 90
box min -9 -9 3 max -3 9 3.2 texture a
box min -3 -9 0 max -2.8 9 3.2 texture a";

const WALK: Command = Command {
    forward: 50,
    side: 0,
    yaw: 0.0,
    pitch: 0.0,
    jump: false,
    duck: false,
    use_key: false,
};

/// On Windows, OpenGL only draws to windows, and tests have none.
fn backends() -> impl Iterator<Item = Backend> {
    let mut registry = modules::assemble(MODULES).unwrap();
    let renderers = registry.take::<Renderers>().unwrap().0;
    renderers
        .into_iter()
        .filter(|backend| backend.name != "gl" || !cfg!(windows))
}

struct Studio {
    renderer: Box<dyn Renderer>,
    scene: Scene,
}

impl Studio {
    fn new(backend: &Backend, files: Files) -> Self {
        let mut registry = modules::assemble(MODULES).unwrap();
        let assets = Assets::new(
            vec![Box::new(Embedded(files))],
            registry.take().unwrap(),
            None,
        );
        let mut renderer = (backend.create)(Target::Offscreen {
            width: 200,
            height: 200,
        })
        .unwrap();
        let map = map_text::parse(YARD).unwrap();
        let scene = Scene::load(renderer.as_mut(), &map, &assets).unwrap();
        Self { renderer, scene }
    }

    /// From 3 metres to the side of a place.
    fn picture(&mut self, at: Vec3, figures: &[Figure]) -> Image {
        let posed = self.scene.pose(figures, None);
        let draws = self.scene.draws(None, &posed, &[], Duration::ZERO);
        let frame = Frame {
            camera: camera(at + vec3(0.0, -3.0, 1.0), PI / 2.0, 0.0),
            area: None,
            clear: [0.0; 3],
            sky: None,
            fog: None,
            draws: &draws,
            sprites: &[],
            overlay: &Overlay::default(),
            lights: &[],
        };
        self.renderer.render(&frame).unwrap();
        self.renderer.capture().unwrap()
    }
}

/// The share of the pixels that clearly differ.
fn difference(a: &Image, b: &Image) -> f32 {
    let pixels = |image: &Image| image.rgba.as_chunks::<4>().0.to_vec();
    let pairs = pixels(a).into_iter().zip(pixels(b));
    let differ = |(a, b): &([u8; 4], [u8; 4])| (0..3).any(|i| a[i].abs_diff(b[i]) > 12);
    pairs.filter(differ).count() as f32 / (a.width * a.height) as f32
}

/// Two players, of whom the first sees what the second does.
struct Game {
    network: Network,
    server: game_server::Server,
    players: [Session; 2],
    now: Duration,
}

impl Game {
    fn new() -> Self {
        let map = || map_text::parse(YARD).unwrap();
        let network = Network::default();
        let physics = physics_classic::BACKEND;
        let (server, address) =
            local_server(&network, physics, Default::default(), "yard", (map(), 1), 2).unwrap();
        let session = || {
            let load = move |_: &str| Ok((map(), 1));
            let transport = Box::new(network.endpoint());
            Session::new(transport, address, physics, Box::new(load)).unwrap()
        };
        let players = [session(), session()];
        let mut game = Self {
            network,
            server,
            players,
            now: Duration::ZERO,
        };
        game.play(1.0, Command::default());
        game
    }

    /// Returns what the first player sees of the second in the end.
    fn play(&mut self, seconds: f32, command: Command) -> Figure {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32).round() as u32 {
            let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
            self.now += tick;
            self.network.advance(tick);
            self.server.update(self.now);
            let [viewer, walker] = &mut self.players;
            viewer.update(self.now, Command::default()).unwrap();
            walker.update(self.now, command).unwrap();
        }
        self.players[0].figures(self.now).remove(0)
    }
}

/// What a figure does, once everything before has faded.
fn animation(figure: &Figure) -> (&'static str, f64) {
    let last = figure.animations.last().unwrap();
    (last.clip.name, last.seconds)
}

#[test]
fn a_player_sees_another_one_walk() {
    let mut game = Game::new();
    let first = game.play(0.5, WALK);
    let second = game.play(0.15, WALK);
    assert_eq!(
        (animation(&first).0, animation(&second).0),
        ("walk", "walk")
    );
    // In the same place, only arms and legs can differ.
    let at = first.position;
    let second = Figure {
        position: at,
        ..second
    };
    for backend in backends() {
        let name = backend.name;
        let mut studio = Studio::new(&backend, PERSON);
        let nobody = studio.picture(at, &[]);
        let shown = [&first, &second].map(|f| studio.picture(at, std::slice::from_ref(f)));
        assert!(difference(&nobody, &shown[0]) > 0.02, "{name} shows nobody");
        let moved = difference(&shown[0], &shown[1]);
        assert!(moved > 0.005, "{name}: only {moved} of the picture moved");

        let mut plain = Studio::new(&backend, &[]);
        let boxes = plain.picture(at, std::slice::from_ref(&first));
        assert!(difference(&nobody, &boxes) > 0.02, "{name} shows no boxes");
        assert!(difference(&shown[0], &boxes) > 0.01, "{name} shows boxes");
    }
}

#[test]
fn a_ragdoll_is_drawn_where_its_parts_are() {
    let walks = Game::new().play(0.5, WALK);
    let at = walks.position;
    for files in [PERSON, &[]] {
        let mut registry = modules::assemble(MODULES).unwrap();
        let sources: Vec<Box<dyn Source>> = vec![Box::new(Embedded(files))];
        let assets = Assets::new(sources, registry.take().unwrap(), None);
        let body = hitboxes::Body::load(&assets);
        let assembly = body.assembly(&walks, None, Vec3::ZERO).unwrap();
        let places = assembly.parts.iter().map(|part| part.moving.place);
        let mut places: Vec<_> = places.collect();
        let limp = |places: &[_]| Figure {
            limp: Some(Arc::new(body.limp(places).unwrap())),
            ..walks.clone()
        };
        let still = limp(&places);
        places.iter_mut().for_each(|place| place.position.z += 0.5);
        let higher = limp(&places);
        for backend in backends() {
            let mut studio = Studio::new(&backend, files);
            let shown = [&walks, &still, &higher]
                .map(|figure| studio.picture(at, std::slice::from_ref(figure)));
            let name = backend.name;
            assert!(difference(&shown[0], &shown[1]) < 0.002, "{name}");
            assert!(difference(&shown[0], &shown[2]) > 0.02, "{name}");
        }
    }
}

#[test]
fn what_a_player_does_chooses_the_animation() {
    let mut game = Game::new();
    let ladder = vec3(3.5, 5.0, 0.0);
    let run = Command {
        forward: 127,
        ..WALK
    };
    let duck = |command| Command {
        duck: true,
        ..command
    };
    let jump = Command {
        jump: true,
        ..Command::default()
    };
    let still = Command::default();
    let shown = |game: &mut Game, seconds, command| animation(&game.play(seconds, command)).0;
    assert_eq!(shown(&mut game, 0.1, still), "idle");
    assert_eq!(shown(&mut game, 0.4, run), "run");
    assert_eq!(shown(&mut game, 1.0, duck(still)), "crouch_idle");
    let back = Command {
        yaw: PI,
        ..duck(run)
    };
    assert_eq!(shown(&mut game, 0.5, back), "crouch_walk");
    assert_eq!(shown(&mut game, 1.0, still), "idle");
    assert_eq!(shown(&mut game, 0.3, jump), "jump");
    assert_eq!(shown(&mut game, 1.0, still), "idle");

    for _ in 0..4 * TICKS_PER_SECOND {
        let at = game.players[1].player().unwrap().position;
        let way = ladder - at;
        if way.truncate().length() < 0.2 {
            break;
        }
        let step = Command {
            yaw: way.y.atan2(way.x),
            ..WALK
        };
        game.play(1.0 / TICKS_PER_SECOND as f32, step);
    }
    let up = Command {
        yaw: PI / 2.0,
        pitch: 0.5,
        ..run
    };
    let before = game.play(0.35, up);
    let after = game.play(0.1, up);
    assert_eq!(
        (animation(&before).0, animation(&after).0),
        ("climb", "climb")
    );
    assert!(animation(&after).1 > animation(&before).1);
    // Holding on.
    assert_eq!(shown(&mut game, 0.5, still), "climb");
}

#[test]
fn a_model_without_the_animation_or_a_broken_one_is_no_problem() {
    let at = vec3(6.0, 0.0, 0.0);
    let mut figure = Game::new().play(0.1, Command::default());
    figure.position = at;
    for backend in backends() {
        let mut studio = Studio::new(&backend, PERSON);
        let nobody = studio.picture(at, &[]);
        let mut unknown = figure.clone();
        unknown.animations[0].clip.name = "somersault";
        assert!(difference(&nobody, &studio.picture(at, &[unknown])) > 0.02);

        let boxes = Studio::new(&backend, &[]).picture(at, std::slice::from_ref(&figure));
        const BROKEN: Files = &[("models/player.glb", b"glTF")];
        let shown = Studio::new(&backend, BROKEN).picture(at, std::slice::from_ref(&figure));
        assert!(difference(&nobody, &boxes) > 0.02, "{}", backend.name);
        // Not every driver draws the same frame twice without any difference.
        let share = difference(&shown, &boxes);
        assert!(share < 0.005, "{}: {share} differs", backend.name);
    }
}

#[test]
fn players_are_darker_in_the_dark() {
    let figure = Game::new().play(0.1, Command::default());
    for backend in backends() {
        let mut studio = Studio::new(&backend, PERSON);
        let mut light = [6.0, -6.0].map(|x| {
            let at = vec3(x, 0.0, 0.0);
            let nobody = studio.picture(at, &[]);
            let shown = studio.picture(
                at,
                &[Figure {
                    position: at,
                    ..figure.clone()
                }],
            );
            let pairs = nobody.rgba.iter().zip(&shown.rgba);
            let (count, sum) = pairs
                .filter(|(a, b)| a != b)
                .fold((0, 0), |(n, sum), (_, b)| (n + 1, sum + u32::from(*b)));
            sum as f32 / count as f32
        });
        light[1] *= 1.5;
        assert!(light[0] > light[1], "{}: {light:?}", backend.name);
    }
}

/// From the wall to the lamp.
#[test]
fn the_light_on_a_player_changes_smoothly() {
    let figure = Game::new().play(0.1, Command::default());
    let backend = backends().find(|backend| backend.name == "soft").unwrap();
    let scene = Studio::new(&backend, PERSON).scene;
    let brightness: Vec<f32> = (0..=200)
        .map(|i| {
            let position = vec3(i as f32 * 0.04 - 2.2, 0.0, 0.0);
            let figure = Figure {
                position,
                ..figure.clone()
            };
            let posed = scene.pose(&[figure], None);
            let draws = scene.draws(None, &posed, &[], Duration::ZERO);
            let render_api::Material::Model { light, .. } = draws.last().unwrap().material else {
                panic!("the player comes last");
            };
            (light.shadow + light.direct).element_sum() / 3.0
        })
        .collect();
    assert!(brightness[200] > 1.4 * brightness[0], "{brightness:?}");
    for pair in brightness.windows(2) {
        assert!((pair[0] - pair[1]).abs() < 0.05, "{brightness:?}");
    }
}

/// Runs, stops, ducks and jumps, and looks 180 times a second.
#[test]
fn what_a_player_does_fades_into_the_next() {
    let mut game = Game::new();
    let still = Command::default();
    let run = Command {
        forward: 127,
        ..WALK
    };
    let duck = Command {
        duck: true,
        ..still
    };
    let jump = Command {
        jump: true,
        ..still
    };
    let mut faded = 0;
    let mut last: Vec<(&str, f32)> = vec![("idle", 1.0)];
    for (command, seconds) in [
        (WALK, 0.5),
        (run, 0.5),
        (still, 0.1),
        (duck, 0.5),
        (jump, 1.0),
    ] {
        for _ in 0..(seconds * TICKS_PER_SECOND as f32) as u32 {
            game.play(1.0 / TICKS_PER_SECOND as f32, command);
            for frame in 0..3 {
                let now = game.now + Duration::from_secs(1) * frame / (3 * TICKS_PER_SECOND);
                let playing = &game.players[0].figures(now)[0].animations;
                let mut shown: Vec<(&str, f32)> = Vec::new();
                for Playing { clip, share, .. } in playing {
                    shown
                        .iter_mut()
                        .for_each(|(_, weight)| *weight *= 1.0 - share);
                    shown.push((clip.name, *share));
                }
                let whole: f32 = shown.iter().map(|(_, weight)| weight).sum();
                assert!((whole - 1.0).abs() < 1e-5);
                // How much of the pose became another animation.
                let sum = |all: &[(&str, f32)], name: &str| -> f32 {
                    let same = all.iter().filter(|(other, _)| *other == name);
                    same.map(|(_, weight)| weight).sum()
                };
                for (name, _) in shown.iter().chain(&last) {
                    let change = (sum(&shown, name) - sum(&last, name)).abs();
                    assert!(change < 0.2, "{last:?} and then {shown:?}");
                }
                faded += usize::from(shown.len() > 1);
                last = shown;
            }
        }
    }
    assert!(faded > 100, "{faded}");
}
