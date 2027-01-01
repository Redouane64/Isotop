// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

use super::*;
use glam::Quat;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

const STAND: Command = Command { forward: 0, ..RUN };

fn pose(place: Vec3, turn: Quat, pivot: Vec3) -> Pose {
    Pose::new(place, turn, pivot).unwrap()
}

/// Turned to the left around `pivot`.
fn yaw(angle: f32, pivot: Vec3) -> Pose {
    pose(Vec3::ZERO, Quat::from_rotation_z(angle), pivot)
}

/// As in a game: the mover goes on, and then the player moves.
fn tick(world: &mut Classic, to: Pose, player: &mut PlayerState, command: &Command) -> bool {
    let before = world.movers.list[0].pose;
    let moved = world.move_mover(0, to, &mut [player]);
    world.set_before(0, before, TICK);
    world.move_player(player, command, &[], TICK);
    assert!(world.step(None).fits(player), "{player:?}");
    moved
}

/// Where the player is on the mover, as the map puts it.
fn place_on(world: &Classic, player: &PlayerState) -> Vec3 {
    world.movers.list[0].pose.undo(player.position)
}

/// Goes on by the same angle around the middle of the room, again and again.
fn spin(world: &mut Classic, ticks: u32, angle: f32, player: &mut PlayerState, command: &Command) {
    let start = world.movers.list[0].pose.yaw();
    for i in 1..=ticks {
        let to = yaw(start + angle * i as f32, Vec3::ZERO);
        assert!(tick(world, to, player, command));
    }
}

const TABLE: &str = "entity table name table
    box min -4 -4 0 max 4 4 0.2 texture wood entity table";

/// 16 metres long and 2 wide.
const PLATFORM: &str = "entity platform name platform
    box min -8 -1 0 max 8 1 0.2 texture wood entity platform";

const ARM: &str = "entity arm name arm
    box min 0 -0.1 0.5 max 5 0.1 1.5 texture a entity arm";

#[test]
fn a_turned_shape_is_like_one_that_the_map_turns() {
    let mut random = Random(31);
    let mut hits = 0;
    let middle = Vec3::new(2.5, 3.0, 3.5);
    let tilts = [("turn", Vec3::Z), ("pitch", Vec3::Y), ("roll", Vec3::X)];
    for shape in ["box", "wedge rises +x", "cylinder sides 7", "sphere"] {
        for (tilt, axis) in tilts {
            for degrees in [-170, -90, -35, 1, 20, 45, 90, 133] {
                let world = |more: &str| {
                    let text = format!(
                        "isotope-map 1\nspawn at 0 0 0\nentity mover name m
                        {shape} min 1 2 3 max 4 4 4 texture a entity m {more}"
                    );
                    Classic::new(&map_text::parse(text.as_bytes()).unwrap())
                };
                let (expected, mut turned) = (world(&format!("{tilt} {degrees}")), world(""));
                let turn = Quat::from_axis_angle(axis, (degrees as f32).to_radians());
                turned.place_mover(0, pose(Vec3::ZERO, turn, middle));
                for _ in 0..300 {
                    let mut near = || Vec3::from([(); 3].map(|()| random.between(-3.0, 3.0)));
                    let (from, by, half) = (middle + near(), near() * 2.0, near().abs() / 3.0);
                    let far = |world: &Classic| {
                        let hit = world.sweep(from, by, half);
                        hit.map_or(1.0, |hit| hit.share) * by.length()
                    };
                    let (expected, turned) = (far(&expected), far(&turned));
                    hits += u32::from(expected < by.length());
                    assert!(
                        (expected - 0.01..expected + 0.05).contains(&turned),
                        "{shape} {tilt} {degrees}: {expected} {turned}"
                    );
                }
            }
        }
    }
    assert!(hits > 1000, "{hits}");
}

#[test]
fn what_turns_back_is_as_before() {
    let mut world = world(TABLE);
    let planes = |world: &Classic| format!("{:?}", world.movers.list[0].solids()[0].planes);
    let before = planes(&world);
    world.place_mover(0, yaw(1.0, Vec3::X));
    assert_ne!(planes(&world), before);
    let turned = planes(&world);
    world.place_mover(0, Pose::HOME.around(Vec3::X));
    assert_eq!(planes(&world), before);
    world.place_mover(0, yaw(1.0, Vec3::X));
    assert_eq!(planes(&world), turned);
}

#[test]
fn ten_turns_end_where_they_began() {
    for (map, at) in [
        (TABLE, Vec3::new(0.3, 0.2, 0.3)),
        (TABLE, Vec3::new(3.5, -3.0, 0.3)),
        (PLATFORM, Vec3::new(7.8, 0.9, 0.3)),
    ] {
        for angle in [0.004f32, -0.04] {
            let mut world = world(map);
            let mut player = walk(&world, at, STAND, 30);
            let start = player.position;
            let ticks = (10.0 * TAU / angle.abs()).round();
            for i in 1..=ticks as u32 {
                let to = yaw(10.0 * TAU * i as f32 / ticks * angle.signum(), Vec3::ZERO);
                assert!(tick(&mut world, to, &mut player, &STAND));
                assert!(
                    player.on_ground && player.velocity.length() < 1e-3,
                    "{player:?}"
                );
                let off = place_on(&world, &player).distance(start);
                assert!(off < 0.01, "{off} in tick {i}");
            }
            assert!(player.position.distance(start) < 0.01, "{player:?}");
        }
    }
}

/// In a bend, a wagon moves and turns at once.
#[test]
fn a_wagon_in_a_bend_takes_its_riders_along() {
    let mut world = world(
        "entity wagon name wagon
        box min -3 -1 0.5 max 3 1 0.7 texture a entity wagon",
    );
    let mut player = walk(&world, Vec3::new(2.8, 0.7, 0.8), STAND, 30);
    let start = player.position;
    for i in 1..=300 {
        let angle = i as f32 * 0.02;
        let place = Vec3::new(5.0 * angle.sin(), 5.0 - 5.0 * angle.cos(), 0.0);
        let to = pose(place, Quat::from_rotation_z(angle), Vec3::ZERO);
        // It goes through the walls, which stop nobody but the riders.
        if place.length() < 3.0 {
            assert!(tick(&mut world, to, &mut player, &STAND));
            assert!(place_on(&world, &player).distance(start) < 0.01);
        }
    }
}

#[test]
fn an_arm_pushes_players_aside() {
    for direction in [1.0, -1.0] {
        for (x, z) in [(1.0, 0.0), (3.0, 0.0), (4.9, 0.0), (5.3, 0.0), (3.0, 1.0)] {
            let mut world = world(ARM);
            let mut player = PlayerState::at(Vec3::new(x, direction * 1.5, z));
            for i in 1..=60 {
                // At the end of it, this is 0.5 metres a tick.
                let to = yaw(direction * i as f32 * 0.1, Vec3::ZERO);
                assert!(tick(&mut world, to, &mut player, &STAND), "{x}, tick {i}");
                let went = f32::atan2(player.position.y, player.position.x) * direction;
                if x < 4.0 && i < 25 {
                    assert!(went > i as f32 * 0.1 || i < 3, "{went} in tick {i}");
                }
            }
        }
    }
}

#[test]
fn an_arm_stops_if_someone_has_no_room() {
    // It comes from above, and turns down onto the floor.
    let mut world = world(ARM);
    let turned = |angle: f32| {
        let turn = Quat::from_rotation_y(angle);
        pose(Vec3::Z * 1.5, turn, Vec3::ZERO)
    };
    world.place_mover(0, turned(-0.5));
    let mut player = walk(&world, Vec3::new(3.0, 0.0, 0.0), STAND, 1);
    let mut other = PlayerState::at(Vec3::new(4.8, 0.0, 0.0));
    let mut stopped = None;
    for i in 1..30 {
        let before = (player, other, world.movers.list[0].pose);
        let to = turned(-0.5 + i as f32 * 0.05);
        world.set_before(0, before.2, TICK);
        let latest = world.movers.list[0].before;
        if !world.move_mover(0, to, &mut [&mut other, &mut player]) {
            assert_eq!((player, other, world.movers.list[0].pose), before);
            assert_eq!(world.movers.list[0].before, latest);
            stopped = Some(i);
            break;
        }
        assert!(world.step(None).fits(&player) && world.step(None).fits(&other));
    }
    // It has come closer first.
    assert!(stopped.is_some_and(|i| i > 2), "{stopped:?}");

    // Between the arm and the wall, someone slides along the wall until the corner.
    let mut world = self::world(&format!("{ARM}\nbox min -3 7 0 max 1 9 5 texture a"));
    let mut player = PlayerState::at(Vec3::new(3.0, 8.5, 0.0));
    let long = |angle| {
        pose(
            Vec3::new(0.0, 6.0, 0.0),
            Quat::from_rotation_z(angle),
            Vec3::ZERO,
        )
    };
    let turns = (1..100).take_while(|i| {
        let to = long(*i as f32 * 0.02);
        tick(&mut world, to, &mut player, &STAND)
    });
    let (turns, end) = (turns.count(), player.position);
    assert!(
        (30..60).contains(&turns) && (1.4..1.5).contains(&end.x),
        "{turns} {end}"
    );
}

#[test]
fn players_walk_on_what_turns() {
    let mut world = world(TABLE);
    let mut player = walk(&world, Vec3::new(-3.0, 0.0, 0.3), STAND, 30);
    spin(&mut world, 60, 0.005, &mut player, &STAND);
    let start = place_on(&world, &player);
    // Always ahead, as they see it.
    for i in 1..=40 {
        let angle = 0.3 + i as f32 * 0.005;
        let ahead = Command { yaw: angle, ..RUN };
        assert!(tick(
            &mut world,
            yaw(angle, Vec3::ZERO),
            &mut player,
            &ahead
        ));
        assert!(player.on_ground, "{player:?}");
    }
    let went = place_on(&world, &player) - start;
    assert!(
        went.x > 4.0 && went.y.abs() < 0.6 && went.z.abs() < 0.01,
        "{went}"
    );
}

#[test]
fn a_jump_keeps_the_speed_of_what_turns() {
    let mut world = world(TABLE);
    let mut player = walk(&world, Vec3::new(3.0, 0.0, 0.3), STAND, 30);
    let angle = 0.01;
    spin(&mut world, 60, angle, &mut player, &STAND);
    let (start, turned) = (player.position, 60.0 * angle);
    let jump = Command {
        jump: true,
        ..STAND
    };
    spin(&mut world, 1, angle, &mut player, &jump);
    assert!(!player.on_ground);
    let mut ticks = 1;
    while !player.on_ground {
        spin(&mut world, 1, angle, &mut player, &STAND);
        ticks += 1;
    }
    assert!((39..=43).contains(&ticks), "{ticks}");
    // Straight on, while the table goes around.
    let speed = Vec3::new(-turned.sin(), turned.cos(), 0.0) * 3.0 * angle;
    let expected = start + speed * ticks as f32;
    assert!(
        player.position.distance(expected) < 0.06,
        "{player:?} {expected}"
    );
    // The speed wears off until they turn with it again.
    spin(&mut world, 60, angle, &mut player, &STAND);
    assert!(
        player.on_ground && player.velocity.length() < 0.01,
        "{player:?}"
    );
}

#[test]
fn whoever_steps_off_keeps_the_speed_of_the_edge() {
    let mut world = world(PLATFORM);
    let mut player = walk(&world, Vec3::new(7.0, 0.0, 0.3), STAND, 30);
    spin(&mut world, 30, 0.01, &mut player, &STAND);
    let speed = world.velocity_below(&player);
    assert!((speed.length() - 7.0 * 0.01 / TICK).abs() < 0.05, "{speed}");
    // Without `set_before`, it stands still.
    world.place_mover(0, yaw(0.31, Vec3::ZERO));
    assert_eq!(world.velocity_below(&player), Vec3::ZERO);
}

/// It tilts up and down by 25 degrees around one of its ends, or around its middle.
#[test]
fn a_rider_stays_on_a_ramp_that_tilts() {
    const MOST: f32 = 25.0 / 180.0 * PI;
    let ramp = "isotope-map 1
        spawn at 0 0 0
        entity ramp name ramp
        box min -4 -1 -0.2 max 4 1 0 texture wood entity ramp";
    let ramp = map_text::parse(ramp.as_bytes()).unwrap();
    for pivot in [Vec3::X * -4.0, Vec3::X * 4.0, Vec3::ZERO] {
        for x in [-3.9, 0.0, 3.0] {
            // The first is about the fastest that `Motion` allows this far from the pivot.
            for ticks in [15.0, 400.0] {
                let mut world = Classic::new(&ramp);
                let mut player = walk(&world, Vec3::new(x, 0.3, 0.01), STAND, 30);
                let start = player.position;
                for i in 1..=(4.0 * ticks) as u32 {
                    let angle = MOST * (i as f32 / ticks * FRAC_PI_2).sin();
                    let to = pose(Vec3::ZERO, Quat::from_rotation_y(angle), pivot);
                    assert!(tick(&mut world, to, &mut player, &STAND));
                    let on = format!("{pivot} {x} {ticks}, tick {i}: {player:?}");
                    assert!(player.on_ground, "{on}");
                    assert_eq!(world.ridden(&player), Some(0), "{on}");
                    let off = place_on(&world, &player) - start;
                    assert!(off.truncate().length() < 0.12, "{on}: {off}");
                    // The box around the player is upright, so their feet are higher.
                    assert!((-0.01..0.25).contains(&off.z), "{on}: {off}");
                }
                let off = player.position - start;
                assert!(off.length() < 0.03, "{off}");
            }
        }
    }
}

#[test]
fn whoever_stands_on_a_head_turns_too() {
    let mut world = world(TABLE);
    let mut low = walk(&world, Vec3::new(2.0, 0.0, 0.3), STAND, 30);
    let height = STANDING_HEIGHT + GAP;
    let mut high = low;
    high.position += Vec3::new(0.6, 0.6, height);
    let off = high.position - low.position;
    for i in 1..=100 {
        let to = yaw(i as f32 * 0.05, Vec3::ZERO);
        assert!(world.move_mover(0, to, &mut [&mut high, &mut low]));
        assert!(world.stands_on(&high, &low.bounds()));
        assert!((high.position - low.position).distance(off) < 1e-3);
    }
}

/// Rounding leaves them up to half a millimetre in it, or a little more.
#[test]
fn whoever_is_barely_in_a_floor_still_goes_along() {
    let raised = pose(Vec3::new(0.1, 0.0, 0.05), Quat::IDENTITY, Vec3::ZERO);
    let tilted = pose(Vec3::ZERO, Quat::from_rotation_y(-0.05), Vec3::X * -4.0);
    for depth in 0..20 {
        for to in [raised, tilted] {
            let mut world = world(TABLE);
            let mut player = walk(&world, Vec3::new(2.0, 0.0, 0.3), STAND, 30);
            let floor = player.position.z;
            player.position.z -= GAP + depth as f32 * 1e-4;
            tick(&mut world, to, &mut player, &STAND);
            assert!(player.position.z > floor + 0.04, "{depth}: {player:?}");
        }
    }
}

#[test]
fn someone_inside_does_not_stop_a_turn_and_can_get_out() {
    let mut world = world(TABLE);
    let mut player = PlayerState::at(Vec3::new(3.5, 0.0, 0.1));
    let start = player;
    for i in 1..=5 {
        let to = yaw(i as f32 * 0.02, Vec3::ZERO);
        assert!(world.move_mover(0, to, &mut [&mut player]));
        assert_eq!(player, start);
    }
    world.place_mover(0, yaw(0.1, Vec3::new(-9.0, 0.0, 0.0)).moved(Vec3::Z * -3.0));
    for _ in 0..30 {
        world.move_player(&mut player, &STAND, &[], TICK);
    }
    assert!(player.on_ground);
}

#[test]
fn searches_see_what_has_turned() {
    let mut world = world(
        "entity door name door
        box min 2 0 0 max 6 0.2 3 texture front entity door on +y back",
    );
    let quarter = yaw(FRAC_PI_2, Vec3::new(2.0, 0.0, 0.0));
    let eye = Vec3::new(0.0, 2.0, 1.5);
    let ahead = Vec3::X * 6.0;
    assert_eq!(world.looked_at(eye, ahead), None);
    world.place_mover(0, quarter);
    // It now goes from y = 0 to 4, at x = 1.8 to 2.
    assert_eq!(world.looked_at(eye, ahead), Some(0));
    let hit = world.trace(eye, ahead).unwrap();
    assert!((hit.share * 6.0 - 1.8).abs() < 0.01 && hit.normal.distance(Vec3::NEG_X) < 1e-5);
    assert_eq!(
        world.sweep(eye, ahead, Vec3::splat(0.1)).unwrap().mover,
        Some(0)
    );
    assert_eq!(world.trace(Vec3::new(4.0, -2.0, 1.5), Vec3::Y * 4.0), None);

    // The box around the turned door gets to the wall at 9 after 5 metres.
    let hit = Physics::sweep_mover(&world, 0, quarter, Vec3::Y * 8.0, None).unwrap();
    assert!((hit.share * 8.0 - 5.0).abs() < 0.01, "{hit:?}");
    assert_eq!(hit.normal, Vec3::NEG_Y);

    // Its side is up now, so players stand on another texture.
    let lies = Quat::from_rotation_x(FRAC_PI_2);
    world.place_mover(0, pose(Vec3::Z, lies, Vec3::new(2.0, 0.0, 0.0)));
    let mut player = PlayerState::at(Vec3::new(4.0, -1.0, 1.25));
    let touched = world.move_player(&mut player, &STAND, &[], TICK);
    let back = world.movers.list[0].home[0].texture(Vec3::Y);
    assert_ne!(back, world.movers.list[0].home[0].texture(Vec3::Z));
    assert_eq!((touched.ground, player.on_ground), (back, true));
}

#[test]
fn a_mover_knows_what_is_in_it_when_it_has_turned() {
    let mut world = world(
        "entity arm name arm
        box min 0 -0.1 0 max 5 0.1 1 texture a entity arm
        entity crate name crate
        box min -0.5 2 0 max 0.5 3 1 texture a entity crate",
    );
    assert!(!world.is_in_mover(0, 1));
    world.place_mover(0, yaw(FRAC_PI_2, Vec3::ZERO));
    assert!(world.is_in_mover(0, 1) && world.is_in_mover(1, 0));
    world.place_mover(0, yaw(PI, Vec3::ZERO));
    assert!(!world.is_in_mover(0, 1));
}

/// Movers turn and tilt around any point near them, and go on at the same time.
#[test]
fn random_turns_never_leave_anyone_in_a_shape_or_outside() {
    let mut random = Random(5);
    let (mut moved, mut blocked, mut ridden) = (0, 0, 0);
    for room in 0..ROOMS {
        let middle = if room % 2 == 0 { 0.0 } else { 900.0 };
        let mut world = random_room(&mut random, middle, 8);
        let mut players = Vec::new();
        for _ in 0..4 {
            let mut place = || middle + random.between(-3.5, 3.5);
            let start = Vec3::new(place(), place(), random.between(0.0, 3.0));
            if world.check_start(start).is_ok() {
                players.push(PlayerState::at(start));
            }
        }
        let mut speeds = [(Vec3::ZERO, Vec3::ZERO); 8];
        let mut pivots = [Vec3::ZERO; 8];
        let mut command = RUN;
        for tick in 0..600 {
            for (mover, speed) in speeds.iter_mut().enumerate() {
                let Mover { bounds, pose, .. } = world.movers.list[mover];
                if random.chance(60) {
                    let most = if random.chance(3) { 0.3 } else { 0.03 };
                    let mut way =
                        |most: f32| Vec3::from([(); 3].map(|()| random.between(-most, most)));
                    *speed = (way(most), way(most / 3.0));
                    if random.chance(2) {
                        speed.0 = Vec3::ZERO;
                    }
                    if random.chance(2) {
                        // Only to the sides, like a turntable.
                        speed.1 *= Vec3::Z;
                    }
                }
                let middle = (bounds.min + bounds.max) / 2.0;
                if random.chance(200) || pose == Pose::HOME {
                    pivots[mover] =
                        middle + Vec3::from([(); 3].map(|()| random.between(-2.0, 2.0)));
                }
                let from = pose.around(pivots[mover]);
                let turn = Quat::from_scaled_axis(speed.1) * from.turn();
                let to = self::pose(from.place() + speed.0, turn.normalize(), from.pivot());
                let is_near = to.apply(middle).distance(middle) < 2.0;
                let start = players.clone();
                let mut all: Vec<_> = players.iter_mut().collect();
                if is_near && world.move_mover(mover, to, &mut all) {
                    world.set_before(mover, pose, TICK);
                    moved += u32::from(players != start);
                } else {
                    blocked += u32::from(is_near);
                    *speed = (-speed.0, -speed.1);
                }
            }
            for player in &mut players {
                if random.chance(20) {
                    command = match random.chance(2) {
                        true => random.command(),
                        false => STAND,
                    };
                }
                world.move_player(player, &command, &[], TICK);
                let p = player.position - Vec3::new(middle, middle, 0.0);
                let inside = p.x.abs() < 4.0 && p.y.abs() < 4.0 && p.z > -0.01 && p.z < 5.0;
                assert!(inside, "room {room}, tick {tick}: {player:?}");
                let step = world.step(None);
                assert!(step.fits(player), "room {room}, tick {tick}: {player:?}");
                ridden += u32::from(world.ridden(player).is_some());
            }
        }
    }
    assert!(
        moved > 10_000 && blocked > 100 && ridden > 10_000,
        "{moved} {blocked} {ridden}"
    );
}

#[test]
fn a_floor_that_tilts_says_how_far_a_box_is_sunk_into_it() {
    let mut world = world(
        "entity floor name floor
        box min -2 -1 -0.2 max 2 1 0 texture a entity floor
        entity crate name crate
        box min 1 -0.5 0.001 max 2 0.5 1 texture a entity crate
        entity load name load
        box min 1 -0.5 1.001 max 2 0.5 1.5 texture a entity load",
    );
    let sunk = |world: &Classic| world.sunk_into(1, Pose::HOME, 0.02);
    assert!(sunk(&world).is_none_or(|(_, up)| up < 1e-4));
    // At 2 m from the middle, it comes up by 1 cm.
    world.place_mover(
        0,
        pose(Vec3::ZERO, Quat::from_rotation_y(-0.005), Vec3::ZERO),
    );
    let (floor, up) = sunk(&world).unwrap();
    assert!(floor == 0 && (up - 0.01).abs() < 5e-4, "{floor} {up}");
    // And by 4 cm, which is too much.
    world.place_mover(
        0,
        pose(Vec3::ZERO, Quat::from_rotation_y(-0.02), Vec3::ZERO),
    );
    assert_eq!(sunk(&world), None);
}

/// A closed wagon with a bench, which goes around bends and over hills.
#[test]
fn riders_who_lean_on_things_never_stop_their_wagon() {
    const WAGON: &str = "isotope-map 1
        spawn at 0 0 0
        entity wagon name wagon
        box min -2.2 -1.2 0 max 2.2 1.2 0.14 texture a entity wagon
        box min -2.2 -1.2 0.14 max 2.2 -1.1 2.34 texture a entity wagon
        box min -2.2 1.1 0.14 max 2.2 1.2 2.34 texture a entity wagon
        box min -2.2 -1.1 0.14 max -2.1 1.1 2.34 texture a entity wagon
        box min 2.1 -1.1 0.14 max 2.2 1.1 2.34 texture a entity wagon
        box min -2.2 -1.2 2.34 max 2.2 1.2 2.44 texture a entity wagon
        box min -0.9 -1.1 0.14 max 0.9 -0.7 0.58 texture a entity wagon";
    let map = map_text::parse(WAGON.as_bytes()).unwrap();
    let mut random = Random(77);
    for ride in 0..40 {
        let mut world = Classic::new(&map);
        let start = Vec3::new(random.between(-1.6, 1.6), 0.3, 0.2);
        let mut player = walk(&world, start, STAND, 30);
        let (mut place, mut yaw, mut pitch) = (Vec3::ZERO, 0.0, 0.0);
        let (mut bend, mut climb, mut command) = (0.0, 0.0, STAND);
        for i in 0..1200 {
            if i % 60 == 0 {
                // Bends of at least 8 metres, at 6 metres a second.
                bend = random.between(-1.0, 1.0) * 6.0 / 8.0 * TICK;
                climb = random.between(-0.2, 0.2);
                let forward = [0, 127][(random.between(0.0, 2.0)) as usize % 2];
                let yaw = random.between(-PI, PI);
                command = Command {
                    forward,
                    yaw,
                    ..RUN
                };
            }
            yaw += bend;
            pitch += f32::clamp(climb - pitch, -0.01, 0.01);
            let turn = Quat::from_rotation_z(yaw) * Quat::from_rotation_y(-pitch);
            place += turn * Vec3::X * 6.0 * TICK;
            let moved = tick(
                &mut world,
                pose(place, turn, Vec3::ZERO),
                &mut player,
                &command,
            );
            assert!(moved, "{ride}: {i} {}", place_on(&world, &player));
            let inside = place_on(&world, &player);
            let is_inside = inside.x.abs() < 2.1 && inside.y.abs() < 1.1;
            assert!(
                is_inside && (0.1..1.0).contains(&inside.z),
                "{ride}: {i} {inside}"
            );
        }
    }
}
