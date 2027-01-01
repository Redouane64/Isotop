// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The cameras of the game: that they stay out of walls, and
//! that players use what is under the crosshair.

use camera_api::{Axes, CAMERA_HALF, CameraType, Cameras, FIRST_PERSON, Player, aim};
use cameras::{CamerasModule, FOLLOW, SHOULDER};
use game_client::session::Contact;
use game_client::{Client, Config, Connection};
use game_server::Server;
use game_shared::{TICK_SECONDS, TICKS_PER_SECOND, USE_REACH};
use glam::{Vec3, vec3};
use isotope_game::local_server;
use map_api::Map;
use net_memory::Network;
use physics_api::{Command, Physics, PlayerState};
use platform_api::{App, Event, Key, MouseButton, Window};
use render_api::Target;
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use std::rc::Rc;
use std::time::Duration;
use world::{EntityType, EntityTypes, LookLimits, View};

/// Two halls with pillars, steps and a ramp, and between them a tunnel with corners and a
/// room with a low ceiling.
const HALLS: &[u8] = b"isotope-map 1
spawn at -12 0 0
spawn at -6 5 0
spawn at 0 -9 0
spawn at 0 6 0
spawn at 12 0 0
spawn at 8 -5 0
box min -18 -12 -1 max 18 12 0 texture a
box min -18 -12 5 max 18 12 6 texture a
box min -18 -12 0 max -17.5 12 5 texture a
box min 17.5 -12 0 max 18 12 5 texture a
box min -18 -12 0 max 18 -11.5 5 texture a
box min -18 11.5 0 max 18 12 5 texture a
box min -4 -7.5 0 max -3.5 4 5 texture a
box min 3.5 -7.5 0 max 4 4 5 texture a
box min -4 -7.5 0 max 4 -7 5 texture a
box min -4 3.5 0 max 4 4 5 texture a
box min -4 -11.5 2.8 max 4 -7.5 5 texture a
box min -4 4 2.2 max 4 11.5 5 texture a
box min -4 8 0 max 4 11.5 2.2 texture a
cylinder min -12 4 0 max -11 5 5 texture a
cylinder min -12 -6 0 max -11 -5 5 texture a
box min -16 -3 0 max -14.5 -1.5 1.2 texture a turn 20
wedge min 8 -10 0 max 12 -8 1.5 rises +x texture a
box min 12 -10 0 max 15 -8 1.5 texture a
box min 15 2 0 max 17.5 6 0.4 texture a";
const TICK: Duration = Duration::from_nanos(1_000_000_000 / TICKS_PER_SECOND as u64);

fn world(map: &[u8]) -> (Map, Box<dyn Physics>) {
    let map = map_text::parse(map).unwrap();
    let physics = (physics_classic::BACKEND.create)(&map);
    (map, physics)
}

/// Numbers that look random and are the same every time.
struct Dice(u32);

impl Dice {
    /// From -1 to 1.
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / (1 << 23) as f32 - 1.0
    }
}

/// How a player wanders about.
#[derive(Clone, Copy)]
struct Manner {
    /// Of 127.
    speed: f32,
    /// Radians a second.
    turn: f32,
    /// Seconds until they do something else.
    patience: f32,
}

const CALM: Manner = Manner {
    speed: 50.0,
    turn: 1.0,
    patience: 1.5,
};
/// Changes direction in the middle of a run, all the time.
const WILD: Manner = Manner {
    speed: 127.0,
    turn: 3.0,
    patience: 0.75,
};

/// How far the camera was from the eyes in each picture. Panics if it ever was
/// in a wall.
fn wander(
    physics: &dyn Physics,
    from: Vec3,
    camera: &CameraType,
    seed: u32,
    manner: Manner,
) -> Vec<f32> {
    let mut mode = (camera.create)();
    let mut dice = Dice(seed);
    let mut state = PlayerState::at(from);
    let (mut command, mut turn, mut nod) = (Command::default(), 0.0, 0.0);
    command.yaw = dice.roll() * PI;
    let mut distances = Vec::new();
    let mut left = 0.0;
    for _ in 0..40 * TICKS_PER_SECOND {
        left -= TICK_SECONDS;
        if left <= 0.0 {
            left = manner.patience;
            let forward = if dice.roll() > -0.6 { 1.0 } else { -1.0 };
            command.forward = (forward * manner.speed) as i8;
            command.side = (dice.roll() * manner.speed) as i8;
            (turn, nod) = (dice.roll() * manner.turn, dice.roll() * manner.turn / 2.0);
        }
        command.yaw += turn * TICK_SECONDS;
        command.pitch = (command.pitch + nod * TICK_SECONDS).clamp(-1.5, 1.5);
        physics.move_player(&mut state, &command, &[], TICK_SECONDS);
        let player = Player {
            feet: state.position,
            eye: state.eye(),
            yaw: command.yaw,
            pitch: command.pitch,
        };
        let placement = mode.place(&player, physics, TICK_SECONDS);
        let looks = (placement.yaw, placement.pitch);
        assert_eq!(looks, (command.yaw, command.pitch));
        let at = placement.position;
        let half = Vec3::splat(CAMERA_HALF - 0.01);
        assert_eq!(
            physics.sweep(at, Vec3::ZERO, half),
            None,
            "{} at {at} is in a wall, for a player at {}",
            camera.name,
            state.position
        );
        distances.push(at.distance(player.eye));
    }
    distances
}

fn wander_everywhere(manner: Manner) -> Vec<Vec<f32>> {
    let mut all = Vec::new();
    let (map, physics) = world(HALLS);
    let spawns = map.spawns.iter().map(|spawn| spawn.position);
    for (i, from) in spawns.cycle().take(20).enumerate() {
        for camera in [&FOLLOW, &SHOULDER] {
            let distances = wander(physics.as_ref(), from, camera, i as u32, manner);
            let longest = distances.iter().copied().fold(0.0, f32::max);
            let furthest = camera.reach - 0.01..=camera.reach;
            assert!(furthest.contains(&longest), "{}: {longest}", camera.name);
            let held_back = distances.iter().filter(|far| **far < longest * 0.8);
            println!(
                "{} from {from}: {} held back",
                camera.name,
                held_back.count()
            );
            all.push(distances);
        }
    }
    all
}

/// How much closer to the eyes the camera got from one picture to the next.
fn jumps(all: &[Vec<f32>]) -> impl Iterator<Item = f32> {
    let pairs = all.iter().flat_map(|distances| distances.windows(2));
    pairs.map(|pair| pair[0] - pair[1])
}

/// Nothing can announce every corner: a player can start to run right beside
/// one. Then only a jump keeps the wall out of the picture.
#[test]
fn cameras_stay_out_of_walls_and_hardly_ever_jump() {
    let all = wander_everywhere(CALM);
    let pictures: usize = all.iter().map(Vec::len).sum();
    let more_than = |metres| jumps(&all).filter(|by| *by > metres).count();
    let (some, large) = (more_than(0.3), more_than(0.5));
    println!("{some} jumps in {pictures} pictures, {large} of them large");
    assert!(some * 1000 < pictures && large * 5000 < pictures);
}

#[test]
fn cameras_stay_out_of_walls_in_a_wild_run() {
    let all = wander_everywhere(WILD);
    let pictures: usize = all.iter().map(Vec::len).sum();
    let large = jumps(&all).filter(|by| *by > 0.5).count();
    println!("{large} large jumps in {pictures} pictures");
    assert!(large * 2000 < pictures);
    // They get back out as well, but never at once.
    let out = -jumps(&all).fold(0.0, f32::min);
    assert!((0.05..0.3).contains(&out), "{out}");
}

/// Under a low ceiling, or beside a wall that is not quite straight ahead, the
/// camera keeps its distance.
#[test]
fn a_ceiling_or_a_wall_nearby_leaves_room_behind_the_player() {
    let (_, physics) = world(
        b"isotope-map 1
spawn at 0 0 0
box min -9 -2 -1 max 9 2 0 texture a
box min -9 -2 2 max 9 2 3 texture a
box min -9 -0.5 0 max 9 -0.41 2 texture a",
    );
    for camera in [FOLLOW, SHOULDER] {
        for (yaw, pitch) in [(0.0, 0.0), (0.0, -0.1), (0.1, 0.0), (0.05, -0.05)] {
            let player = Player {
                feet: Vec3::ZERO,
                eye: PlayerState::at(Vec3::ZERO).eye(),
                yaw,
                pitch,
            };
            let mut mode = (camera.create)();
            let placement = mode.place(&player, physics.as_ref(), 0.0);
            let far = placement.position.distance(player.eye);
            assert!(far > 1.2, "{} at {yaw} {pitch}: {far}", camera.name);
            assert!(placement.shows_player);
        }
    }
}

/// A room with a wall behind the player.
const ROOM: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min -2 -9 0 max -1.8 9 5 texture a";

#[test]
fn a_wall_shortens_the_way_at_once_and_it_grows_again_slowly() {
    let (_, physics) = world(ROOM);
    let mut mode = (FOLLOW.create)();
    let mut place = |x: f32, seconds| {
        let state = PlayerState::at(vec3(x, 0.0, 0.0));
        let player = Player {
            feet: state.position,
            eye: state.eye(),
            yaw: 0.0,
            pitch: 0.0,
        };
        let placement = mode.place(&player, physics.as_ref(), seconds);
        x - placement.position.x
    };
    assert!((place(5.0, 0.0) - 3.0).abs() < 0.01);
    // As close to the wall as its box allows.
    let near = place(0.0, 0.01);
    assert!((near - (1.8 - CAMERA_HALF)).abs() < 0.01, "{near}");
    let mut last = near;
    for _ in 0..5 {
        let next = place(5.0, 0.016);
        assert!(next > last && next < last + 0.2, "{next} after {last}");
        last = next;
    }
    assert!((place(5.0, 5.0) - 3.0).abs() < 0.01);
}

#[test]
fn the_player_is_hidden_from_a_camera_in_their_head() {
    // The wall is right behind the player.
    let (_, physics) = world(ROOM);
    for camera in [FOLLOW, SHOULDER] {
        let shown = |x: f32| {
            let state = PlayerState::at(vec3(x, 0.0, 0.0));
            let player = Player {
                feet: state.position,
                eye: state.eye(),
                yaw: 0.0,
                pitch: 0.0,
            };
            let placement = (camera.create)().place(&player, physics.as_ref(), 0.0);
            let half = Vec3::splat(CAMERA_HALF - 0.01);
            assert_eq!(physics.sweep(placement.position, Vec3::ZERO, half), None);
            placement.shows_player
        };
        assert!(shown(3.0));
    }
    let player = Player {
        feet: Vec3::ZERO,
        eye: vec3(0.0, 0.0, 1.6),
        yaw: 0.0,
        pitch: 0.0,
    };
    for (camera, is_too_close) in [
        (vec3(-0.2, 0.0, 2.0), true),
        (vec3(-0.3, 0.0, 0.8), true),
        (vec3(-1.0, 0.0, 1.6), false),
        (vec3(0.0, 0.0, 2.4), false),
    ] {
        assert_eq!(player.is_too_close(camera), is_too_close, "{camera}");
    }
}

#[test]
fn aiming_finds_what_is_under_the_crosshair() {
    // A post stands between the camera and the player, beside their head.
    let (_, physics) = world(
        b"isotope-map 1
spawn at 0 0 0
box min -9 -9 -1 max 9 9 0 texture a
box min -1 -0.8 0 max -0.7 -0.3 3 texture a
box min 3 -9 0 max 4 9 5 texture a",
    );
    let eye = vec3(0.0, 0.0, 1.6);
    for behind in [0.0, 1.5, 3.0] {
        let camera = camera_api::Placement {
            position: eye + vec3(-behind, -0.5, 0.2),
            yaw: 0.0,
            pitch: 0.0,
            shows_player: true,
        };
        let found = aim(&camera, eye, physics.as_ref());
        assert!(
            found.point.distance(vec3(3.0, -0.5, 1.8)) < 0.02,
            "{found:?}"
        );
        let way = Axes::new(found.yaw, found.pitch).forward;
        let straight = (found.point - eye).normalize();
        assert!(way.distance(straight) < 1e-4);
        assert!(found.contact.unwrap().normal.distance(Vec3::NEG_X) < 1e-4);
        // At the sky, the camera and the player look the same way.
        let axes = Axes::new(0.0, 1.0);
        let up = camera_api::Placement {
            position: eye + axes.right * 0.5 - axes.forward * behind,
            pitch: 1.0,
            ..camera
        };
        let found = aim(&up, eye, physics.as_ref());
        assert_eq!(found.contact, None);
        assert!((found.pitch - 1.0).abs() < 0.01 && found.yaw.abs() < 0.01);
    }
}

/// Two buttons on a wall, close to each other, and one behind a grating that
/// only a camera beside the player looks past.
const BUTTONS: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
box min 1.7 -9 0 max 2 9 5 texture a
entity door  name one  move 0 0 1  touch false  use false  wait -1
box min 8 0 8 max 8.5 1 9 texture a entity one
entity door  name two  move 0 0 1  touch false  use false  wait -1
box min 8 2 8 max 8.5 3 9 texture a entity two
entity button  name left  target one  touch false  use true
box min 1.6 0.05 1.4 max 1.7 0.35 1.7 texture a entity left
entity button  name right  target two  touch false  use true
box min 1.6 -0.35 1.4 max 1.7 -0.05 1.7 texture a entity right";

/// Whoever plays sees from high up on it while it is active, until they press the use key.
fn watchtower() -> EntityType {
    EntityType::new("watchtower", "")
        .property("shows", true, "Whether the view goes there")
        .state("used", false, "")
        .activatable()
        .logic(|world, id| {
            let Some(player) = world.players().first().map(|player| player.id) else {
                return Ok(());
            };
            if world.take_activation(id)? {
                let view = match world.get(id, "shows")? {
                    true => View {
                        camera: Some(vec3(-5.0, 0.0, 4.0)),
                        limits: LookLimits::new(vec3(0.0, 1.0, -1.0), 0.5, 0.25),
                    },
                    false => View::default(),
                };
                assert!(world.control(player, id, view)?);
            }
            if world.take_press(id)? {
                world.end_control(player);
            }
            Ok(())
        })
}

struct TestWindow;

impl Window for TestWindow {
    fn target(&self) -> Target {
        Target::Offscreen {
            width: 32,
            height: 18,
        }
    }
    fn scale(&self) -> f32 {
        1.0
    }
    fn set_title(&mut self, _: &str) {}
    fn capture_mouse(&mut self, _: bool) {}
}

/// The real client and server, played with keys and a mouse.
struct Played {
    client: Client,
    server: Rc<RefCell<Server>>,
    now: Duration,
}

impl Played {
    fn new(map: &'static [u8], cameras: Cameras) -> Self {
        Self::on(Network::default(), map, cameras)
    }

    fn on(network: Network, map: &'static [u8], cameras: Cameras) -> Self {
        let parsed = move || map_text::parse(map).unwrap();
        let physics = physics_classic::BACKEND;
        let mut registry = modules::assemble(&[&mechanisms::MechanismsModule]).unwrap();
        let mut types: EntityTypes = registry.take().unwrap();
        types.register(watchtower()).unwrap();
        let (server, address) =
            local_server(&network, physics, types, "test", (parsed(), 1), 1).unwrap();
        let server = Rc::new(RefCell::new(server));
        let companion = server.clone();
        let mut client = Client::new(Config {
            views: Default::default(),
            title: "Isotope".into(),
            physics,
            load_map: Box::new(move |_| Ok((parsed(), 1))),
            assets: assets::Assets::new(vec![], Default::default(), None),
            open_renderer: Box::new(render_soft::BACKEND.create),
            audio: Box::new(audio_silent::Silent::default()),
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
            cameras,
        })
        .unwrap();
        client
            .join(Connection {
                password: String::new(),
                contact: Contact::new(Box::new(network.endpoint()), address),
                companion: Some(Box::new(move |now| {
                    network.advance(TICK);
                    let mut server = companion.borrow_mut();
                    server.update(now);
                    server.next_tick()
                })),
                item_scripts: Default::default(),
            })
            .unwrap();
        let mut played = Self {
            client,
            server,
            now: Duration::ZERO,
        };
        played.client.start(&mut TestWindow).unwrap();
        while played.client.placement().is_none() {
            played.frames(1);
            std::thread::sleep(Duration::from_millis(1));
        }
        played.event(Event::MouseButton {
            button: MouseButton::Left,
            pressed: true,
        });
        played
    }

    fn event(&mut self, event: Event) {
        self.client.event(&mut TestWindow, event).unwrap();
    }

    fn key(&mut self, letter: char, pressed: bool) {
        self.event(Event::Key {
            key: Key::Letter(letter),
            pressed,
        });
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.now += TICK;
            self.client.frame(&mut TestWindow, self.now).unwrap();
        }
    }

    fn at(&self) -> Vec3 {
        self.client.session().unwrap().player().unwrap().position
    }

    /// Moves the mouse until this place is under the crosshair.
    fn look_at(&mut self, place: Vec3) {
        // At the usual sensitivity.
        const STEP: f64 = 3.0 * 0.022 * std::f64::consts::PI / 180.0;
        for _ in 0..40 {
            let camera = *self.client.placement().unwrap();
            let way = place - camera.position;
            let turn = (way.y.atan2(way.x) - camera.yaw + PI).rem_euclid(TAU) - PI;
            let nod = way.z.atan2(way.truncate().length()) - camera.pitch;
            self.event(Event::MouseMoved {
                dx: (f64::from(-turn) / STEP) as _,
                dy: (f64::from(-nod) / STEP) as _,
            });
            self.frames(2);
        }
        let camera = self.client.placement().unwrap();
        let way = (place - camera.position).normalize();
        let forward = Axes::new(camera.yaw, camera.pitch).forward;
        assert!(way.dot(forward) > 0.9999, "{camera:?} looks past {place}");
    }

    /// Which of the doors have moved after a press of the use key.
    fn press(&mut self) -> [bool; 2] {
        self.key('E', true);
        self.frames(6);
        self.key('E', false);
        self.frames(30);
        let server = self.server.borrow();
        let world = server.world();
        ["one", "two"].map(|name| {
            let entity = world.find(name).next().unwrap();
            world.pose(entity).unwrap().place().length() > 0.1
        })
    }
}

fn all_cameras() -> Cameras {
    let mut registry = modules::assemble(&[&CamerasModule]).unwrap();
    registry.take().unwrap()
}

fn only(camera: CameraType) -> Cameras {
    all_cameras().only(&[camera.name]).unwrap()
}

#[test]
fn every_camera_uses_what_is_under_its_crosshair() {
    for camera in [FIRST_PERSON, FOLLOW, SHOULDER] {
        for (y, moved) in [(0.2, [true, false]), (-0.2, [false, true])] {
            let mut played = Played::new(BUTTONS, only(camera));
            played.look_at(vec3(1.6, y, 1.55));
            assert_eq!(played.press(), moved, "{} at {y}", camera.name);
        }
    }
}

#[test]
fn no_camera_reaches_further_than_the_player() {
    for camera in [FIRST_PERSON, FOLLOW, SHOULDER] {
        let mut played = Played::new(BUTTONS, only(camera));
        // Backwards, until the button is just too far from the eyes.
        played.key('S', true);
        while 1.6 - played.at().x < USE_REACH + 0.1 {
            played.frames(1);
        }
        played.key('S', false);
        played.frames(30);
        played.look_at(vec3(1.6, 0.2, 1.55));
        assert_eq!(played.press(), [false; 2], "{}", camera.name);
    }
}

/// A post hides the button from the eyes, but not from the camera beside them.
#[test]
fn no_camera_uses_things_through_walls() {
    const POST: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
box min 1.7 -9 0 max 2 9 5 texture a
box min 0.6 -0.25 0 max 0.7 0.6 5 texture a
entity door  name one  move 0 0 1  touch false  use false  wait -1
box min 8 0 8 max 8.5 1 9 texture a entity one
entity door  name two  move 0 0 1  touch false  use false  wait -1
box min 8 2 8 max 8.5 3 9 texture a entity two
entity button  name left  target one  touch false  use true
box min 1.6 -0.4 1.4 max 1.7 -0.2 1.7 texture a entity left";
    let mut played = Played::new(POST, only(SHOULDER));
    played.look_at(vec3(1.6, -0.3, 1.55));
    let camera = *played.client.placement().unwrap();
    let physics = played.client.session().unwrap().physics().unwrap();
    let eye = played.client.session().unwrap().player().unwrap().eye();
    let found = aim(&camera, eye, physics);
    assert!(found.contact.unwrap().mover.is_some(), "{found:?}");
    assert_eq!(played.press(), [false; 2]);
}

#[test]
fn walking_stays_straight_while_the_use_key_is_held() {
    let end = |camera, use_key| {
        let mut played = Played::new(BUTTONS, only(camera));
        // Along the wall, and looking at it: there the directions differ most.
        played.look_at(vec3(1.7, 1.2, 1.5));
        let start = played.at();
        played.key('E', use_key);
        played.key('A', true);
        played.frames(30);
        played.at() - start
    };
    for camera in [FIRST_PERSON, FOLLOW, SHOULDER] {
        let (without, with) = (end(camera, false), end(camera, true));
        assert!(without.length() > 1.0, "{without}");
        let apart = without.distance(with);
        assert!(apart < 0.03, "{}: {without} and {with}", camera.name);
        if camera.name == FIRST_PERSON.name {
            assert_eq!(apart, 0.0);
        }
    }
}

#[test]
fn v_goes_through_the_cameras_that_the_game_allows() {
    let mut played = Played::new(ROOM, all_cameras());
    for (name, shows_player) in [
        ("first_person", false),
        ("follow", true),
        ("shoulder", true),
        ("first_person", false),
    ] {
        played.frames(2);
        assert_eq!(played.client.camera(), name);
        let session = played.client.session().unwrap();
        let placement = played.client.placement().unwrap();
        assert_eq!(placement.shows_player, shows_player, "{name}");
        if name == "first_person" {
            assert_eq!(Some(placement.position), session.eye(played.now));
        }
        played.key('V', true);
        // Holding a key down can send it many times.
        played.key('V', true);
        played.key('V', false);
    }
    let mut played = Played::new(ROOM, Cameras::default());
    played.key('V', true);
    played.frames(2);
    assert_eq!(played.client.camera(), "first_person");
}

const TOWER: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
entity button  name switch  target tower  touch false  use true
box min 1.6 -0.3 1.4 max 1.7 0.3 1.7 texture a entity switch
entity watchtower  name tower
box min -5.2 -0.2 3 max -4.8 0.2 3.4 texture a entity tower";

fn assert_close(angle: f32, other: f32) {
    let off = (angle - other + PI).rem_euclid(TAU) - PI;
    assert!(off.abs() < 1e-3, "{angle}, not {other}");
}

/// The key is up again before the client hears what it did.
#[test]
fn a_short_press_far_away_turns_the_view_there_and_back() {
    for camera in [FIRST_PERSON, FOLLOW, SHOULDER] {
        let network = Network::with_faults(Duration::from_millis(100), 0);
        let mut played = Played::on(network, TOWER, only(camera));
        played.look_at(vec3(1.6, 0.0, 1.55));
        let before = *played.client.placement().unwrap();
        for (yaw, pitch) in [(PI / 2.0, -PI / 4.0), (before.yaw, before.pitch)] {
            played.key('E', true);
            played.frames(5);
            played.key('E', false);
            played.frames(60);
            let after = played.client.placement().unwrap();
            assert_close(after.yaw, yaw);
            assert_close(after.pitch, pitch);
        }
    }
}

/// Such as a gun on a stand: the view is still up to the player's own camera.
#[test]
fn every_camera_aims_what_the_player_controls() {
    const GUN: &[u8] = b"isotope-map 1
ambient 200 200 200
spawn at 0 0 0 facing 0
box min -9 -9 -1 max 9 9 0 texture a
entity button  name switch  target gun  touch false  use true
box min 1.6 -0.3 1.4 max 1.7 0.3 1.7 texture a entity switch
entity watchtower  name gun  shows false
box min -5.2 -0.2 3 max -4.8 0.2 3.4 texture a entity gun";
    for camera in [FIRST_PERSON, FOLLOW, SHOULDER] {
        let mut played = Played::new(GUN, only(camera));
        played.look_at(vec3(1.6, 0.0, 1.55));
        let before = *played.client.placement().unwrap();
        played.key('E', true);
        played.frames(30);
        played.key('E', false);
        played.frames(10);
        assert!(played.client.session().unwrap().is_controlling());
        let after = *played.client.placement().unwrap();
        assert_close(after.yaw, before.yaw);
        assert_close(after.pitch, before.pitch);

        let target = vec3(1.6, 0.25, 1.6);
        played.look_at(target);
        let server = played.server.borrow();
        let player = server.world().players()[0];
        let way = (target - player.state.eye()).normalize();
        let off = player.direction.angle_between(way);
        assert!(off < 0.02, "{}: {off}", camera.name);
    }
}

#[test]
fn a_game_can_put_the_view_somewhere_else() {
    for camera in [FIRST_PERSON, FOLLOW] {
        let mut played = Played::new(TOWER, only(camera));
        played.look_at(vec3(1.6, 0.0, 1.55));
        let before = *played.client.placement().unwrap();
        played.key('E', true);
        played.frames(30);
        played.key('E', false);
        let tower = *played.client.placement().unwrap();
        assert_eq!(tower.position, vec3(-5.0, 0.0, 4.0));
        assert!(tower.shows_player);
        assert_close(tower.yaw, PI / 2.0);
        assert_close(tower.pitch, -PI / 4.0);
        // Against the limits, however long the mouse goes on.
        for (dx, dy, yaw, pitch) in [(3e2, 3e2, -0.5, -0.25), (-3e2, -3e2, 0.5, 0.25)] {
            for _ in 0..30 {
                played.event(Event::MouseMoved { dx, dy });
                played.frames(1);
            }
            let edge = *played.client.placement().unwrap();
            assert_close(edge.yaw, PI / 2.0 + yaw);
            assert_close(edge.pitch, -PI / 4.0 + pitch);
        }
        played.key('W', true);
        played.frames(30);
        played.key('W', false);
        assert!(played.at().length() < 1e-3);
        played.key('E', true);
        played.frames(30);
        played.key('E', false);
        let after = *played.client.placement().unwrap();
        assert!(
            after.position.distance(before.position) < 0.01,
            "{before:?} {after:?}"
        );
        assert_close(after.yaw, before.yaw);
        assert_close(after.pitch, before.pitch);
    }
}

#[test]
fn a_game_can_add_replace_and_choose_cameras() {
    let mut cameras = all_cameras();
    assert_eq!(cameras.names(), ["first_person", "follow", "shoulder"]);
    assert!(cameras.add(FOLLOW).is_err());
    let mine = CameraType {
        name: "follow",
        ..SHOULDER
    };
    cameras.replace(mine).unwrap();
    let new = CameraType {
        name: "mine",
        ..FOLLOW
    };
    assert!(cameras.replace(new).is_err());
    cameras.add(new).unwrap();
    let some = cameras.only(&["mine", "follow"]).unwrap();
    assert_eq!(some.names(), ["mine", "follow"]);
    assert_eq!(some.reach(), FOLLOW.reach);
    assert_eq!(cameras.allowed(None).unwrap().reach(), 0.0);
    assert!(cameras.only(&[]).is_err() && cameras.only(&["other"]).is_err());
}

/// Between ticks, over a step, and when a bad connection corrects the player.
#[test]
fn the_own_model_moves_smoothly_on_a_bad_connection() {
    let map = b"isotope-map 1
spawn at -8 0 0
box min -90 -90 -1 max 90 90 0 texture a
box min -4 -90 0 max 0 90 0.3 texture a";
    let parsed = move || map_text::parse(map).unwrap();
    let network = Network::with_faults(Duration::from_millis(60), 10);
    let physics = physics_classic::BACKEND;
    let types = Default::default();
    let (mut server, address) =
        local_server(&network, physics, types, "test", (parsed(), 1), 1).unwrap();
    let load = Box::new(move |_: &str| Ok((parsed(), 1)));
    let endpoint = Box::new(network.endpoint());
    let mut session = game_client::session::Session::new(endpoint, address, physics, load).unwrap();
    // Not a multiple of the ticks.
    let frame = Duration::from_micros(6944);
    let mut now = Duration::ZERO;
    let mut last: Option<(Vec3, Vec<assets::Playing>)> = None;
    let (mut largest, mut steps) = (0.0f32, 0);
    for i in 0..2000 {
        now += frame;
        network.advance(frame);
        server.update(now);
        let walks = i > 300;
        let command = Command {
            forward: if walks { 127 } else { 0 },
            yaw: (i as f32 / 700.0).sin() * 0.8,
            ..Default::default()
        };
        session.update(now, command).unwrap();
        let Some(figure) = session.own_figure(now, command.yaw, command.pitch) else {
            continue;
        };
        assert_eq!(figure.yaw, command.yaw);
        if let Some((position, animations)) = last {
            let by = figure.position.distance(position);
            largest = largest.max(by);
            steps += u32::from(walks && by > 0.01);
            for (a, b) in animations.iter().zip(&figure.animations) {
                if a.clip == b.clip && animations.len() == figure.animations.len() {
                    // Never back, and no more than a bit ahead.
                    let ahead = b.seconds - a.seconds;
                    assert!(
                        (-0.001..0.05).contains(&ahead) || ahead.abs() > 0.3,
                        "{ahead}"
                    );
                }
            }
        }
        last = Some((figure.position, figure.animations));
    }
    println!("largest movement in one picture: {largest}");
    // Running covers 0.057 m in this time.
    assert!(largest < 0.1, "{largest}");
    assert!(steps > 1000, "{steps}");
}

/// Frames of real screens come a little early or late, and some take twice as long.
#[test]
fn nobody_who_plays_alone_is_corrected_on_a_lift_when_frames_are_uneven() {
    const LIFT: &[u8] = b"isotope-map 1
spawn at 0 0 0.2
box min -9 -9 -1 max 9 9 0 texture a
entity lift name lift move \"0 0 8\" speed 2 wait -1
entity trigger min \"-1 -1 0\" max \"1 1 0.5\" target lift
box min -2 -2 0 max 2 2 0.2 texture a entity lift";
    let mut played = Played::new(LIFT, only(SHOULDER));
    let (start, mut time, mut highest) = (played.now, 0, 0.0f32);
    for frame in 1..600 {
        time += if frame % 47 == 0 { 33_334 } else { 16_687 };
        played.now = start + Duration::from_micros(time + frame * 7919 % 4000);
        played.client.frame(&mut TestWindow, played.now).unwrap();
        highest = highest.max(played.at().z);
        let health = played.client.session().unwrap().health().unwrap();
        assert_eq!(health.corrections, 0.0, "frame {frame}, {highest} m high");
    }
    assert!(highest > 7.0, "{highest}");
}
