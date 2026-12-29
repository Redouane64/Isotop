// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! The entities of a map, from any format: names here can be text that ours does
//! not allow. An input is a line for each: its type, then `property=value`, with
//! commas for spaces.

use crate::{Shape, Target};
use std::time::Duration;
use world::{EntityType, EntityTypes, MAX_ENTITIES, MAX_WARNINGS, MapEntity, Value, Vec3, World};

const SEED: &str = "door name=hall origin=1,2,3 speed=1.5 open=true text=hello target=lift
door name=hall target=hall open=0
relay name=start links=start,start
lift name=lift origin=0,0,-4.5 target=
button";

pub const ENTITIES: Target = Target {
    name: "map_entities",
    readers: &["world::map::World::create_from_map"],
    shape: Shape::Text(&[
        "door",
        "lift",
        "button",
        "name=hall",
        "name=",
        "name=lift",
        "target=lift",
        "target=nobody",
        "target=",
        "origin=1,2",
        "origin=1,2,3,4",
        "origin=NaN,0,0",
        "origin=1e39,0,-0",
        "speed=inf",
        "speed=1e308",
        "speed=1e309",
        "speed=,1",
        "open=yes",
        "open=1",
        "text=é",
        "=",
        "relay",
        "links=hall,lift,nobody",
        "links=start,start",
        "count=1",
    ]),
    seeds: || vec![SEED.into()],
    max_len: 256 << 10,
    max_memory: 64 << 20,
    max_time: Duration::from_secs(10),
    run,
};

fn new_world() -> World {
    let mut types = EntityTypes::default();
    for name in ["button", "door", "lift"] {
        let entity_type = EntityType::new(name, "")
            .property("origin", Vec3::ZERO, "")
            .property("speed", 2.0, "")
            .property("open", false, "")
            .property("text", "", "")
            .property("target", Value::Entity(None), "");
        types.register(entity_type).unwrap();
    }
    let relay = EntityType::new("relay", "")
        .links("links", "")
        .state("count", 0.0, "")
        .activatable()
        .logic(|world, id| match world.take_activation(id)? {
            true => world.activate_linked(id, "links"),
            false => Ok(()),
        });
    types.register(relay).unwrap();
    World::new(types, Duration::from_millis(10))
}

fn run(input: &[u8]) -> bool {
    let Ok(text) = std::str::from_utf8(input) else {
        return false;
    };
    let lines: Vec<(&str, Vec<(&str, String)>)> = text
        .lines()
        .map(|line| {
            let mut words = line.split_whitespace();
            let type_name = words.next().unwrap_or("");
            let properties = words.map(|word| {
                let (key, value) = word.split_once('=').unwrap_or((word, ""));
                (key, value.replace(',', " "))
            });
            (type_name, properties.collect())
        })
        .collect();
    let entities: Vec<MapEntity> = lines
        .iter()
        .map(|(type_name, properties)| MapEntity {
            body: None,
            type_name,
            properties: properties.iter().map(|(k, v)| (*k, v.as_str())).collect(),
        })
        .collect();

    let mut world = new_world();
    let warnings = world.create_from_map(&entities);
    assert!(warnings.first.len() == warnings.total.min(MAX_WARNINGS));
    for warning in &warnings.first {
        assert!(warning.entity < entities.len());
        assert!(warning.to_string().len() < 2000);
    }
    let ids: Vec<_> = world.ids().collect();
    for id in &ids {
        world.activate(*id).unwrap();
    }
    world.step();
    world.step();
    assert!(ids.len() <= entities.len().min(MAX_ENTITIES));
    for id in ids {
        let defaults = world.type_of(id).unwrap().properties().iter();
        let kinds: Vec<_> = defaults.map(|p| p.default.kind()).collect();
        for ((_, value), kind) in world.values(id).unwrap().zip(kinds) {
            assert_eq!(value.kind(), kind);
            match value {
                Value::Number(n) => assert!(n.is_finite()),
                Value::Vector(v) => assert!(v.is_finite()),
                Value::Entity(Some(target)) => assert!(world.contains(*target)),
                _ => {}
            }
        }
    }
    warnings.total == 0
}
