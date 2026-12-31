// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Saved worlds, with everything that the engine puts into a map.

use crate::{Shape, Target};
use mechanisms::MechanismsModule;
use physics_api::Motion;
use std::time::Duration;
use world::{
    EntityType, EntityTypes, Explosion, Item, PlayerId, Projectile, ScreenPlace, ScreenText, Track,
    Value, Vec3, World,
};

const MAP: &[u8] = b"isotope-map 1
spawn at 0 0 0
box min 0 0 0 max 1 1 1 texture a entity door
entity door name door move \"0 0 2\"
box min 2 0 0 max 3 1 1 texture a entity button
entity button name button use true target \"door relay\" delay 1
box min 4 0 0 max 5 1 1 texture a entity crate
entity breakable name crate
box min 6 0 0 max 7 1 1 texture a entity train
entity train name train first one
entity stop name one next two
entity stop name two move \"2 0 0\" next one
entity relay name relay target crate
entity own name own friend door";

pub const WORLD: Target = Target {
    name: "saved_world",
    readers: &["world::world::saving::World::restore"],
    shape: Shape::Packet,
    seeds: || vec![new_world().save(), used_world().save()],
    max_len: 256 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn new_world() -> World {
    let mut registry = modules::assemble(&[&MechanismsModule]).unwrap();
    let mut types: EntityTypes = registry.take().unwrap();
    let own = EntityType::new("own", "")
        .property("friend", Value::Entity(None), "")
        .property("text", "", "")
        .property("place", Vec3::ZERO, "")
        .logic(|world, id| world.take_arrival(id).map(|_| ()));
    types.register(own).unwrap();
    let mut world = World::new(types, Duration::from_millis(10));
    let map = map_text::parse(MAP).unwrap();
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    world
}

fn used_world() -> World {
    let mut world = new_world();
    let find = |world: &World, name| world.find(name).next().unwrap();
    let button = find(&world, "button");
    world.press(button, PlayerId::from_bits(1)).unwrap();
    for name in ["door", "relay", "train"] {
        world.activate(find(&world, name)).unwrap();
    }
    let track = Track::new("calm").unwrap();
    world.set_music(button, Some(track)).unwrap();
    let text = ScreenText::new("2 : 1").unwrap();
    world.write(ScreenPlace::Top, Some(text), None);
    let body = world.body_mut(button).unwrap();
    body.motion = Motion::new(Vec3::ZERO, Vec3::Z, 0, 1).unwrap();
    let own = world.create("own").unwrap();
    world.set(own, "text", "é").unwrap();
    world.set(own, "friend", find(&world, "crate")).unwrap();
    for _ in 0..30 {
        world.step();
    }
    let grenade = Projectile {
        model: Item::new("grenade").unwrap(),
        position: Vec3::new(3.5, 0.5, 2.0),
        velocity: Vec3::X,
        by: None,
        owner: None,
        falls: true,
        bounces: true,
        after_ticks: None,
        damage: 1.0,
        explosion: Some(Explosion {
            after_ticks: Some(3),
            radius: 4.0,
            damage: 50.0,
            sound: Some("bang".into()),
        }),
    };
    // One that ends, of which its owner has not heard, and one that flies on.
    for after in [1, 9] {
        let ball = Projectile {
            owner: Some(own),
            after_ticks: Some(after),
            explosion: None,
            ..grenade.clone()
        };
        world.launch(ball).unwrap();
    }
    world.launch(grenade).unwrap();
    world.step();
    world
}

fn run(input: &[u8]) -> bool {
    let mut world = new_world();
    let before = world.save();
    if world.restore(input).is_err() {
        assert!(world.save() == before, "something is left of a bad save");
        return false;
    }
    let mut copy = new_world();
    copy.restore(&world.save()).unwrap();
    for _ in 0..5 {
        assert!(copy.save() == world.save(), "the copy differs");
        world.step();
        copy.step();
    }
    true
}
