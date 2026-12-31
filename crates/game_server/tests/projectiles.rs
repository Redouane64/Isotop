// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Things that fly and bounce, and what is near a place, in a world without clients.

use game_server::create_entities;
use physics_api::{Motion, PlayerState};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};
use world::{
    EntityId, EntityType, EntityTypes, Item, MAX_PROJECTILES, Player, PlayerId, Projectile, Vec3,
    World,
};

const THROWER: PlayerId = PlayerId::from_bits(1);
const OTHER: PlayerId = PlayerId::from_bits(2);
/// A floor with two very thin walls, 5 metres to each side.
const ROOM: &str = "isotope-map 1
    spawn at 0 0 0
    box min -20 -20 -1 max 20 20 0 texture a
    box min 5 -20 0 max 5.01 20 9 texture a
    box min -5.01 -20 0 max -5 20 9 texture a\n";

fn world(more: &str) -> World {
    let map = map_text::parse(format!("{ROOM}{more}").as_bytes()).unwrap();
    let mut types = EntityTypes::default();
    types.register(EntityType::new("thing", "")).unwrap();
    let mut world = World::new(types, Duration::from_secs(1) / 60);
    assert_eq!(create_entities(&mut world, &map).total, 0);
    let physics = (physics_classic::BACKEND.create)(&map);
    world.set_physics(Rc::new(RefCell::new(physics)));
    world
}

/// It bounces for three seconds.
fn ball() -> Projectile {
    Projectile {
        model: Item::new("ball").unwrap(),
        position: Vec3::Z,
        velocity: Vec3::new(9.0, 3.0, 4.0),
        by: None,
        owner: None,
        falls: true,
        bounces: true,
        after_ticks: Some(180),
    }
}

/// It flies straight on until it hits something.
fn dart(velocity: Vec3) -> Projectile {
    Projectile {
        velocity,
        falls: false,
        bounces: false,
        after_ticks: None,
        ..ball()
    }
}

/// Where the flights ended of which the owner has not heard.
fn ends(world: &mut World, owner: EntityId) -> Vec<Vec3> {
    let mut places = Vec::new();
    while let Some((_, place)) = world.take_flight_end(owner).unwrap() {
        places.push(place);
    }
    places
}

fn player(id: PlayerId, feet: Vec3) -> Player {
    Player::new(id, PlayerState::at(feet), Vec3::X)
}

/// Where the only thing that flies is now.
fn place(world: &World) -> Vec3 {
    world.flying()[0].path().at(world.tick().into())
}

#[test]
fn a_ball_bounces_the_same_way_every_time_and_comes_to_rest() {
    let fly = |saves: bool| {
        let new = || world("");
        let mut world = new();
        // Later in the game, where times are larger.
        for _ in 0..1234 {
            world.step();
        }
        let owner = world.create("thing").unwrap();
        let flight = Projectile {
            owner: Some(owner),
            ..ball()
        };
        world.launch(flight).unwrap();
        let mut places = Vec::new();
        for _ in 0..179 {
            world.step();
            places.push(place(&world));
            if saves {
                let saved = world.save();
                world = new();
                world.restore(&saved).unwrap();
            }
        }
        assert!(world.ended().is_empty());
        world.step();
        let [ended] = *world.ended() else {
            panic!("{:?}", world.ended());
        };
        assert_eq!((ended.tick, ended.part), (world.tick(), 0));
        assert!(world.flying().is_empty());
        (places, ends(&mut world, owner))
    };
    let (places, ends) = fly(false);
    assert_eq!((places.clone(), ends.clone()), fly(true));
    let highest = places.iter().map(|at| at.z).fold(0.0, f32::max);
    assert!((1.3..1.45).contains(&highest), "{highest}");
    // It came back from the wall, and got to rest on the floor.
    let last = places[178];
    assert!(places.iter().any(|at| at.x > 4.9) && last.x < 4.5, "{last}");
    assert_eq!(places[150], last);
    assert!((0.04..0.07).contains(&last.z), "{last}");
    assert!(ends.len() == 1 && ends[0].distance(last) < 0.001);
}

#[test]
fn nothing_passes_through_a_thin_wall() {
    for bounces in [true, false] {
        for tilt in 0..200 {
            let mut world = world("");
            let owner = world.create("thing").unwrap();
            // Another part of a tick until the wall each time.
            let turn = tilt as f32 * 0.005;
            let direction = Vec3::new(turn.cos(), turn.sin(), 0.02).normalize();
            let projectile = Projectile {
                bounces,
                owner: Some(owner),
                ..dart(direction * Projectile::MAX_SPEED)
            };
            world.launch(projectile).unwrap();
            let mut ended = Vec::new();
            for _ in 0..60 {
                world.step();
                ended.extend_from_slice(world.ended());
                for flying in world.flying() {
                    let at = flying.path().at(world.tick().into());
                    let is_past_its_end = at.y.abs() > 20.0 || at.z > 9.0;
                    assert!(at.x.abs() < 5.0 || is_past_its_end, "{tilt}: {at}");
                }
            }
            if !bounces {
                let place = ends(&mut world, owner)[0];
                assert!((4.9..5.0).contains(&place.x), "{place}");
                // Clients are told the very moment, not only the tick.
                let when = f64::from(ended[0].tick) + f64::from(ended[0].part) / 256.0;
                let speed = Projectile::MAX_SPEED / 60.0;
                let way = when as f32 * speed;
                assert!((way - place.distance(Vec3::Z)).abs() < 0.02, "{ended:?}");
            }
        }
    }
}

#[test]
fn a_wall_protects_and_distance_helps() {
    let mut world = world(
        "box min 2 -1 0 max 3 1 1 texture a entity near
        entity thing name near
        box min 6 -1 0 max 7 1 1 texture a entity behind
        entity thing name behind",
    );
    let feet = [
        Vec3::new(4.0, 3.0, 0.0),
        Vec3::new(1.0, 3.0, 0.0),
        Vec3::new(5.6, 3.0, 0.0),
        Vec3::new(-4.0, -9.0, 0.0),
    ];
    let players = (0..).zip(feet);
    let players = players.map(|(id, feet)| player(PlayerId::from_bits(id), feet));
    world.set_players(players.collect());
    let place = Vec3::new(4.95, 0.0, 0.5);
    let found = world.reach_players(place, 5.0, None);
    let [close, far] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!([close.who, far.who], [0, 1].map(PlayerId::from_bits));
    assert!(close.share > far.share && far.share > 0.0);
    assert!((close.share - 0.45).abs() < 0.05, "{close:?}");
    assert!(close.way.y > 0.5 && far.way.x < 0.0);
    let found = world.reach_entities(place, 5.0, None);
    let near = world.find("near").next().unwrap();
    assert_eq!(found.iter().map(|f| f.who).collect::<Vec<_>>(), [near]);
    assert!(found[0].way.x < 0.0);
}

#[test]
fn an_owner_hears_of_every_hit_and_the_end() {
    let mut world = world(
        "box min -3 4 0 max -2 5 1 texture a entity owner
        entity thing name owner
        box min 2 -1 0 max 3 1 3 texture a entity target
        entity thing name target",
    );
    let [owner, target] = ["owner", "target"].map(|name| world.find(name).next().unwrap());
    let ball = |bounces, after_ticks| Projectile {
        owner: Some(owner),
        bounces,
        after_ticks,
        ..dart(Vec3::X * 60.0)
    };
    let first = world.launch(ball(false, None)).unwrap();
    let second = world.launch(ball(true, Some(9))).unwrap();
    let mut hits = Vec::new();
    for _ in 0..12 {
        world.step();
        hits.extend(world.take_flight_hit(owner).unwrap());
    }
    let near = |place: Vec3| place.distance(Vec3::new(1.95, 0.0, 1.0)) < 0.01;
    let flights: Vec<_> = hits.iter().map(|hit| hit.flight).collect();
    assert_eq!(flights, [first, second]);
    assert!(
        hits.iter()
            .all(|hit| near(hit.place) && hit.entity == Some(target) && hit.player.is_none())
    );
    // The one that bounced ended on its way back, by itself.
    let (id, place) = world.take_flight_end(owner).unwrap().unwrap();
    assert!(id == first && near(place));
    let (id, place) = world.take_flight_end(owner).unwrap().unwrap();
    assert!(id == second && (-3.0..1.9).contains(&place.x), "{place}");
    assert_eq!(world.take_flight_end(owner), Ok(None));
    // Hits do nothing by themselves.
    assert_eq!(world.take_blow(target), Ok(None));
    assert!(world.bursts().is_empty() && world.sounds().is_empty());

    // Players are hit too, without a push. A target that is gone is not named.
    world.set_players(vec![player(OTHER, Vec3::ZERO)]);
    let from = |y, velocity| Projectile {
        position: Vec3::new(-2.0, y, 1.0),
        velocity,
        ..ball(false, None)
    };
    world.launch(from(0.0, Vec3::X * 120.0)).unwrap();
    world.launch(from(-0.9, Vec3::X * 200.0)).unwrap();
    for _ in 0..3 {
        world.step();
    }
    assert_eq!(world.players()[0].push, Vec3::ZERO);
    let saved = world.save();
    world.remove(target).unwrap();
    let hit = world.take_flight_hit(owner).unwrap().unwrap();
    assert_eq!((hit.entity, hit.player), (None, Some(OTHER)));
    let hit = world.take_flight_hit(owner).unwrap().unwrap();
    assert_eq!((hit.entity, hit.player), (None, None));

    // What waits is saved, but the player has left.
    let mut later = self::world(
        "box min -3 4 0 max -2 5 1 texture a entity owner
        entity thing name owner
        box min 2 -1 0 max 3 1 3 texture a entity target
        entity thing name target",
    );
    later.restore(&saved).unwrap();
    let hit = later.take_flight_hit(owner).unwrap().unwrap();
    assert!(hit.player.is_some() && hit.player != Some(OTHER));
    let hit = later.take_flight_hit(owner).unwrap().unwrap();
    assert_eq!(hit.entity, Some(target));

    // Nobody hears it when the owner is gone.
    world.launch(ball(false, None)).unwrap();
    world.remove(owner).unwrap();
    for _ in 0..9 {
        world.step();
    }
    assert!(world.flying().is_empty());
}

#[test]
fn an_owner_hears_of_those_that_leave_or_make_room() {
    let mut world = world("");
    let owner = world.create("thing").unwrap();
    let up = Projectile {
        owner: Some(owner),
        ..dart(Vec3::Z * 200.0)
    };
    for _ in 0..MAX_PROJECTILES + 1 {
        world.launch(up.clone()).unwrap();
    }
    let (_, place) = world.take_flight_end(owner).unwrap().unwrap();
    assert_eq!(place, up.position);
    for _ in 0..310 {
        world.step();
    }
    let mut ended = 0;
    while let Some((_, place)) = world.take_flight_end(owner).unwrap() {
        assert_eq!(place.z, 1000.0);
        ended += 1;
    }
    assert_eq!(ended, MAX_PROJECTILES);
}

#[test]
fn an_entity_hides_neither_itself_nor_what_it_reaches() {
    // A barrel of three shapes beside each other, a wall, and something behind it.
    let mut world = world(
        "box min -1 -1 0 max -0.3 1 1 texture a entity barrel
        box min -0.3 -1 0 max 0.3 1 1 texture a entity barrel
        box min 0.3 -1 0 max 1 1 1 texture a entity barrel
        entity thing name barrel
        box min 2 -1 0 max 2.2 1 1 texture a entity near
        entity thing name near
        box min -2.5 -9 0 max -2 9 9 texture a
        box min -3 -1 0 max -2.8 1 1 texture a entity hidden
        entity thing name hidden",
    );
    let [barrel, near] = ["barrel", "near"].map(|name| world.find(name).next().unwrap());
    world.set_players(vec![
        player(OTHER, Vec3::new(3.5, 0.0, 0.0)),
        player(THROWER, Vec3::new(0.0, 1.5, 0.0)),
        player(PlayerId::from_bits(3), Vec3::new(-4.0, 0.0, 0.0)),
    ]);
    let middle = Vec3::Z * 0.5;
    let found = world.reach_entities(middle, 5.0, Some(barrel));
    let shares: Vec<_> = found.iter().map(|found| (found.who, found.share)).collect();
    assert_eq!(shares, [(barrel, 1.0), (near, 0.6)]);
    // The player behind the low thing is seen above it, but the one behind the wall
    // is not.
    let found = world.reach_players(middle, 5.0, Some(barrel));
    let found: Vec<_> = found.iter().map(|found| found.who).collect();
    assert_eq!(found, [THROWER, OTHER]);
    // Its other shapes are in the way of a place in its middle.
    let found = world.reach_entities(middle, 5.0, None);
    assert_eq!(found.iter().map(|f| f.who).collect::<Vec<_>>(), [barrel]);
    assert!(world.reach_entities(middle, 1.9, Some(barrel)).len() == 1);
}

#[test]
fn whoever_launches_it_is_only_safe_at_first() {
    let mut world = world("");
    let owner = world.create("thing").unwrap();
    let launch = |world: &mut World, velocity| {
        let dart = Projectile {
            by: Some(THROWER),
            owner: Some(owner),
            ..dart(velocity)
        };
        world.launch(dart).unwrap();
    };
    // Out of their own body into someone else.
    world.set_players(vec![
        player(THROWER, Vec3::ZERO),
        player(OTHER, Vec3::X * 3.0),
    ]);
    launch(&mut world, Vec3::X * 30.0);
    for _ in 0..10 {
        world.step();
    }
    let hit = |world: &mut World| world.take_flight_hit(owner).unwrap();
    assert_eq!(hit(&mut world).unwrap().player, Some(OTHER));
    assert_eq!(hit(&mut world), None);
    assert!(world.flying().is_empty());

    // Someone runs into one that hovers.
    world.set_players(vec![]);
    launch(&mut world, Vec3::ZERO);
    for _ in 0..20 {
        world.step();
        assert_eq!(hit(&mut world), None);
    }
    world.set_players(vec![player(THROWER, Vec3::ZERO)]);
    world.step();
    assert_eq!(hit(&mut world).unwrap().player, Some(THROWER));
}

#[test]
fn there_is_a_limit_to_how_many_fly_and_how_far() {
    let mut world = world("");
    let up = Projectile {
        ..dart(Vec3::Z * 200.0)
    };
    let ids: Vec<_> = (0..MAX_PROJECTILES + 3)
        .map(|_| world.launch(up.clone()).unwrap())
        .collect();
    let flying: Vec<_> = world.flying().iter().map(|flying| flying.id()).collect();
    assert_eq!(flying, ids[3..]);
    // Out of the map, which ends 1000 metres up.
    for _ in 0..310 {
        world.step();
    }
    assert!(world.flying().is_empty());
}

#[test]
fn numbers_that_make_no_sense_are_refused() {
    let mut world = world("");
    let with = |change: &dyn Fn(&mut Projectile)| {
        let mut projectile = ball();
        change(&mut projectile);
        projectile
    };
    for bad in [f32::NAN, f32::INFINITY, -1e9, 1e9] {
        for refused in [with(&|p| p.position.x = bad), with(&|p| p.velocity.y = bad)] {
            assert!(world.launch(refused.clone()).is_err(), "{refused:?}");
        }
    }

    // The most of everything, from inside the floor.
    for after in [0, u32::MAX] {
        let most = with(&|p| {
            p.position.z = -0.5;
            p.velocity = Vec3::NEG_Z * Projectile::MAX_SPEED;
            p.after_ticks = Some(after);
        });
        world.launch(most).unwrap();
    }
    for _ in 0..3700 {
        world.step();
    }
    assert!(world.flying().is_empty());
}

#[test]
fn many_looks_among_many_shapes_do_not_stop_the_game() {
    let mut map = String::new();
    for i in 0..1000 {
        let (x, y) = ((i % 32) as f32 * 0.9 - 14.0, (i / 32) as f32 * 0.9 - 14.0);
        let (a, b, c) = (x + 0.6, y + 0.6, x + 0.7);
        map += &format!(
            "entity thing name thing{i}
            box min {x} {y} 0 max {a} {b} 1 texture a entity thing{i}
            box min {a} {y} 0 max {c} {b} 2 texture a\n"
        );
    }
    let mut world = world(&map);
    let place = Vec3::new(-15.0, -15.0, 0.5);
    let start = Instant::now();
    let found = (0..64).map(|_| world.reach_entities(place, 50.0, None));
    let found: Vec<_> = found.collect();
    let time = start.elapsed();
    // Without a limit it took 5 seconds in a release build.
    assert!(time < Duration::from_secs(2), "{time:?}");
    let nearest = world.find("thing0").next().unwrap();
    assert_eq!(found[0][0].who, nearest);
    assert!(found[63].is_empty());
    world.step();
    assert!(!world.reach_entities(place, 50.0, None).is_empty());
}

/// The save knows where a lift is, but new physics have it where the map puts it.
#[test]
fn a_restored_world_has_its_shapes_where_they_were() {
    let map = "box min -1 -1 2 max 1 1 2.2 texture a entity lift
        entity thing name lift
        box min 3 -1 0 max 3.2 1 2 texture a entity door
        entity thing name door
        box min 3 3 0 max 3.2 5 2 texture a entity pane
        entity thing name pane";
    let mut before = world(map);
    let [lift, door, pane] = ["lift", "door", "pane"].map(|n| before.find(n).next().unwrap());
    before.body_mut(lift).unwrap().motion = Motion::still(Vec3::NEG_Z);
    before.body_mut(door).unwrap().is_there = false;
    before.remove(pane).unwrap();

    let mut after = world(map);
    after.restore(&before.save()).unwrap();
    let hit = |from: Vec3, by: Vec3| {
        let hit = after.trace(from, from + by);
        hit.map(|hit| hit.place)
    };
    let top = hit(Vec3::Z * 5.0, Vec3::NEG_Z * 4.5).unwrap().z;
    assert!((top - 1.2).abs() < 0.01, "{top}");
    assert_eq!(hit(Vec3::new(2.0, 0.0, 1.0), Vec3::X * 2.0), None);
    assert_eq!(hit(Vec3::new(2.0, 4.0, 1.0), Vec3::X * 2.0), None);
}
