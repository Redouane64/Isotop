// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! What the animations of a model say about its shapes, whether they repeat, and what
//! is heard during them, in a running game.

use assets::{Animation, Assets, Event, Folder, Model, Offset, Shape, ShapeTrack, Skeleton, Skin};
use game_client::scene::{Figure, Scene, camera};
use game_client::session::Session;
use game_client::view::View;
use game_shared::TICKS_PER_SECOND;
use game_shared::gait::IDLE;
use glam::{Vec3, vec3};
use hitboxes::Player;
use isotope_game::{MODULES, local_server};
use net_memory::Network;
use physics_api::Command;
use render_api::{Draw, Frame, Image, Overlay, Renderer, Target};
use std::path::{Path, PathBuf};
use std::time::Duration;
use world::{EntityType, EntityTypes, Item};

const YARD: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0
spawn at 3 0 0
box min -9 -9 -1 max 9 9 0 texture a
entity director";

const PLAYER: &str = "models/player.glb";
const FILE: &str = "models/player.animations.toml";
/// `grow` says nothing itself.
const ACTIONS: &str = "[actions.grow]
[actions.once]
animation = \"grow\"
repeats = false
events = []
[actions.lean]";

/// A project of its own, which is deleted at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str) -> Self {
        let name = format!("isotope-shapes-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        std::fs::create_dir_all(folder.join("models")).unwrap();
        Self(folder)
    }

    fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
        std::fs::write(self.0.join(name), bytes).unwrap();
    }

    fn assets(&self) -> Assets {
        assets_in(&self.0)
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn assets_in(folder: &Path) -> Assets {
    let importers = modules::assemble(MODULES).unwrap().take().unwrap();
    let folder = Folder::open(folder).unwrap();
    Assets::new(vec![Box::new(folder)], importers, None)
}

fn shape(name: &str, rest: f32) -> Shape {
    Shape {
        name: name.into(),
        rest,
    }
}

/// Moves one shape for half a second, again and again, with a sound in the middle.
fn animation(name: &str, shape: u32) -> Animation {
    Animation {
        name: name.into(),
        repeats: true,
        events: vec![Event {
            at: 0.25,
            name: format!("{name}-sound"),
        }],
        tracks: Vec::new(),
        shapes: vec![ShapeTrack {
            shape,
            step: false,
            times: vec![0.0, 0.5],
            weights: vec![0.0, 1.0],
        }],
        looks: Vec::new(),
    }
}

/// The default player, which `up` makes higher and `aside` moves to the side.
fn player() -> Model {
    let files = concat!(env!("CARGO_MANIFEST_DIR"), "/../../test-files");
    let mut model = Model::clone(&assets_in(Path::new(files)).load(PLAYER).get());
    let skeleton = model.skeleton.as_mut().unwrap();
    skeleton.shapes = vec![shape("up", 0.0), shape("aside", 0.0)];
    skeleton.animations.push(animation("grow", 0));
    skeleton.animations.push(animation("lean", 1));
    for mesh in &mut model.meshes {
        let moved = |by: Vec3| {
            let points = mesh.points.iter().zip(0..);
            let offsets = points.map(|(at, point)| Offset {
                point,
                position: (by * at.position[2]).into(),
                normal: [0.0; 3],
            });
            offsets.filter(Offset::is_visible).collect()
        };
        mesh.shapes = vec![moved(Vec3::Z * 0.5), moved(Vec3::X * 0.5)];
    }
    Model::new(model.meshes, model.textures, model.skeleton).unwrap()
}

struct Studio {
    renderer: Box<dyn Renderer>,
    scene: Scene,
}

impl Studio {
    fn new(assets: &Assets, figures: &[Figure]) -> Self {
        let target = Target::Offscreen {
            width: 160,
            height: 160,
        };
        let mut renderer = (render_soft::BACKEND.create)(target).unwrap();
        let map = map_text::parse(YARD).unwrap();
        let mut scene = Scene::load(renderer.as_mut(), &map, assets).unwrap();
        (scene.load_items(renderer.as_mut(), assets, figures)).unwrap();
        Self { renderer, scene }
    }

    fn picture(&mut self, figure: &Figure) -> Image {
        let posed = self.scene.pose(std::slice::from_ref(figure), None);
        let draws = self.scene.draws(None, &posed, &[], Duration::ZERO);
        let frame = Frame {
            camera: camera(figure.position + vec3(-2.5, 0.0, 1.0), 0.0, 0.0),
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

    /// Stands, and has done this for so many seconds.
    fn doing(&self, name: &str, seconds: f64) -> Figure {
        let action = self.scene.animations().action_number(name).unwrap();
        Figure {
            acting: vec![animations::Acting {
                action,
                seconds,
                share: 1.0,
            }],
            ..standing()
        }
    }
}

fn standing() -> Figure {
    Figure {
        position: Vec3::ZERO,
        yaw: -1.5,
        pitch: 0.0,
        ducked: false,
        animations: vec![IDLE],
        acting: Vec::new(),
        item: None,
        limp: None,
    }
}

/// The share of the pixels that clearly differ.
fn difference(a: &Image, b: &Image) -> f32 {
    let pixels = |image: &Image| image.rgba.as_chunks::<4>().0.to_vec();
    let pairs = pixels(a).into_iter().zip(pixels(b));
    let differ = |(a, b): &([u8; 4], [u8; 4])| (0..3).any(|i| a[i].abs_diff(b[i]) > 12);
    pairs.filter(differ).count() as f32 / (a.width * a.height) as f32
}

fn shaped(draws: &[Draw]) -> usize {
    draws
        .iter()
        .filter(|draw| !draw.vertices.is_empty())
        .count()
}

#[test]
fn an_action_changes_the_shape_of_a_player() {
    let project = Project::new("picture");
    project.write(PLAYER, model_gltf::write(&player(), None));
    project.write(FILE, ACTIONS);
    let mut studio = Studio::new(&project.assets(), &[]);
    let [grown, leant] = ["grow", "lean"].map(|name| studio.doing(name, 0.4));
    let [still, up, aside] = [&standing(), &grown, &leant].map(|figure| studio.picture(figure));
    for (a, b) in [(&still, &up), (&still, &aside), (&up, &aside)] {
        assert!(difference(a, b) > 0.01, "{}", difference(a, b));
    }

    // It begins again if the model says so, and stays at its end if the file does.
    let [first, later] = [0.1, 5.1].map(|second| studio.doing("grow", second));
    assert_eq!(studio.picture(&first).rgba, studio.picture(&later).rgba);
    let [end, later] = [0.5, 5.1].map(|second| studio.doing("once", second));
    assert_eq!(studio.picture(&end).rgba, studio.picture(&later).rgba);
}

#[test]
fn only_what_shapes_move_now_and_can_be_seen_gets_new_vertices() {
    let project = Project::new("cost");
    let mut model = player();
    model.skeleton.as_mut().unwrap().shapes[0].rest = 0.3;
    project.write(PLAYER, model_gltf::write(&model, None));
    project.write(FILE, ACTIONS);
    let studio = Studio::new(&project.assets(), &[]);
    let figures = [standing(), studio.doing("grow", 0.4)];
    let posed = studio.scene.pose(&figures, None);
    let vertices =
        |view: Option<&View>| shaped(&studio.scene.draws(view, &posed, &[], Duration::ZERO));
    assert_eq!(vertices(None), model.meshes.len());
    for (yaw, seen) in [(0.0, model.meshes.len()), (std::f32::consts::PI, 0)] {
        let eye = vec3(-4.0, 0.0, 1.0);
        let view = View::new(&camera(eye, yaw, 0.0), 1.0);
        assert_eq!(vertices(Some(&view)), seen);
    }
}

#[test]
fn what_rests_with_a_shape_shows_it() {
    let project = Project::new("rest");
    let [mut plain, mut resting] = [player(), player()];
    let shapes = &mut resting.skeleton.as_mut().unwrap().shapes;
    shapes.iter_mut().for_each(|shape| shape.rest = 1.0);
    // Without the bones, which nothing moves there.
    let ball = |model: &Model| {
        let mut ball = model.clone();
        ball.skeleton = Some(Skeleton {
            shapes: model.skeleton.as_ref().unwrap().shapes.clone(),
            ..Skeleton::still()
        });
        for mesh in &mut ball.meshes {
            mesh.skins.fill(Skin::one(0));
        }
        model_gltf::write(&ball, None)
    };
    let holding = Figure {
        item: Some(Item::new("ball").unwrap()),
        ..standing()
    };
    let picture = |held: Vec<u8>, model: &Model, figure: &Figure| {
        project.write("models/ball.glb", held);
        project.write(PLAYER, model_gltf::write(model, None));
        let figures = std::slice::from_ref(figure);
        Studio::new(&project.assets(), figures).picture(figure)
    };
    let small = picture(ball(&plain), &plain, &standing());
    let high = picture(ball(&plain), &resting, &standing());
    let held = picture(ball(&plain), &plain, &holding);
    let held_high = picture(ball(&resting), &plain, &holding);
    assert!(difference(&small, &high) > 0.01);
    assert!(difference(&small, &held) > 0.01, "nothing is held");
    assert!(difference(&held, &held_high) > 0.01);
    // With a skeleton of its own, it is shown as at rest.
    plain.skeleton.as_mut().unwrap().attachments.clear();
    let other = picture(model_gltf::write(&plain, None), &player(), &holding);
    assert!(difference(&held, &other) < 0.001);
}

/// Everyone grows, from the second second on.
fn director() -> EntityType {
    EntityType::new("director", "").logic(|world, _| {
        let players: Vec<_> = world.players().iter().map(|player| player.id).collect();
        for player in players {
            if world.tick() == 2 * TICKS_PER_SECOND {
                world.animate(player, Some("grow"));
            }
        }
        Ok(())
    })
}

/// How many sounds of `grow` each of two players heard within two seconds, from the
/// other and from themselves, and whether it still goes on then.
fn play(project: &Project) -> (usize, bool) {
    let map = || map_text::parse(YARD).unwrap();
    let network = Network::default();
    let physics = physics_classic::BACKEND;
    let mut types = EntityTypes::default();
    types.register(director()).unwrap();
    let (mut server, address) =
        local_server(&network, physics, types, "yard", (map(), 1), 2).unwrap();
    // Each reads the files itself, as on two computers.
    server.set_player_body(Player::load(&project.assets()).body);
    let look = Player::load(&project.assets()).look;
    let mut players = [(); 2].map(|()| {
        let load = move |_: &str| Ok((map(), 1));
        let transport = Box::new(network.endpoint());
        let mut session = Session::new(transport, address, physics, Box::new(load)).unwrap();
        session.set_animations(look.animations.clone());
        session
    });
    let tick = Duration::from_secs(1) / TICKS_PER_SECOND;
    // A little longer, because players see each other a little late.
    let ticks = 4 * TICKS_PER_SECOND + 6;
    let mut heard = [0; 2];
    for count in 1..=ticks {
        network.advance(tick);
        server.update(tick * count);
        for (player, heard) in players.iter_mut().zip(&mut heard) {
            player.update(tick * count, Command::default()).unwrap();
            let sounds = player.take_steps(tick * count).into_iter();
            *heard += sounds.filter(|step| step.sound == "grow-sound").count();
        }
    }
    assert_eq!(heard[0], heard[1]);
    let seen = players[0].figures(tick * ticks).remove(0);
    let (_, known) = server.figures().nth(1).unwrap();
    assert_eq!(seen.acting.is_empty(), known.acting.is_empty());
    (heard[0], !seen.acting.is_empty())
}

#[test]
fn markers_are_heard_and_a_looping_action_goes_on() {
    let project = Project::new("play");
    project.write(PLAYER, model_gltf::write(&player(), None));
    project.write(FILE, ACTIONS);
    // Four rounds of half a second, from both players.
    let (sounds, goes_on) = play(&project);
    assert!((6..=8).contains(&sounds), "{sounds}");
    assert!(goes_on);
    project.write(FILE, "[actions.grow]\nrepeats = false");
    assert_eq!(play(&project), (2, false));
    project.write(FILE, "[actions.grow]\nevents = []");
    assert_eq!(play(&project), (0, true));
}

#[test]
fn a_model_that_lends_an_animation_lends_all_that_it_says() {
    let project = Project::new("lent");
    project.write("models/other.glb", model_gltf::write(&player(), None));
    // Without the animation, and with its shapes in another order.
    let mut own = player();
    let skeleton = own.skeleton.as_mut().unwrap();
    skeleton
        .animations
        .retain(|a| a.name != "grow" && a.name != "lean");
    skeleton.shapes.reverse();
    own.meshes.iter_mut().for_each(|mesh| mesh.shapes.reverse());
    project.write(PLAYER, model_gltf::write(&own, None));
    project.write(FILE, format!("share = [\"models/other.glb\"]\n{ACTIONS}"));
    let mut studio = Studio::new(&project.assets(), &[]);
    let set = studio.scene.animations();
    let grow = set.action(set.action_number("grow").unwrap()).unwrap();
    assert!(grow.repeats());
    assert_eq!(grow.events()[0].sound, "grow-sound");
    let lent = studio.picture(&studio.doing("grow", 0.4));

    project.write(PLAYER, model_gltf::write(&player(), None));
    let mut studio = Studio::new(&project.assets(), &[]);
    let own = studio.picture(&studio.doing("grow", 0.4));
    let still = studio.picture(&standing());
    assert!(difference(&lent, &own) < 0.001);
    assert!(difference(&lent, &still) > 0.01);
}
