// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! Limits that whoever writes scripts meets, and what the messages say to do instead.

mod common;

use common::LONG;
use game_scripts::Times;
use std::time::Duration;
use world::{EntityId, World};

const NO_HURRY: Times = Times {
    step: LONG,
    call: LONG,
};

fn world(scripts: &[(&str, &str)]) -> World {
    let (types, errors) = common::types(scripts, NO_HURRY);
    assert!(errors.is_empty(), "{errors:?}");
    World::new(types, Duration::from_millis(10))
}

/// Counts in `rings` how often it was activated, and keeps a secret.
const BELL: &str = "entity_type('bell', 'x')
    state('rings', 0, 'x')
    state('secret', 0, 'x')
    property('volume', 1, 'x')
    function activated(self) set(self, 'rings', get(self, 'rings') + 1) end";

/// Runs this once, and keeps why it failed in `result`.
fn once(code: &str) -> String {
    format!(
        "entity_type('test', 'x')
        links('targets', 'x')
        state('result', '', 'x')
        function started(self)
            local _, why = pcall(function() {code} end)
            set(self, 'result', why or 'ok')
        end"
    )
}

/// A `test` that runs this beside a bell and a door, and what it left in `result`.
fn tried(code: &str) -> (World, EntityId, String) {
    let mut world = world(&[("bell.luau", BELL), ("test.luau", &once(code))]);
    let bell = world.create("bell").unwrap();
    world.set_name(bell, "bell").unwrap();
    let door = world.create("door").unwrap();
    world.set_name(door, "gate").unwrap();
    let test = world.create("test").unwrap();
    world.set(test, "targets", "bell").unwrap();
    world.step();
    let result = world.get(test, "result").unwrap_or_default();
    (world, bell, result)
}

#[test]
fn a_second_type_in_a_file_is_refused_with_the_reason() {
    let two = "entity_type('kettle', 'x')\nfunction used(self) end\nentity_type('switch', 'x')";
    let (types, errors) = common::types(&[("two.luau", two)], NO_HURRY);
    assert_eq!(
        errors,
        [
            "two.luau:3: `entity_type`: a file defines one entity type, because its functions, \
          such as `used`, are those of `kettle`: give `switch` a file of its own"
        ]
    );
    assert!(types.get("kettle").is_none() && types.get("switch").is_none());
}

#[test]
fn a_type_with_many_properties_is_shared_and_saved_whole() {
    let many = "entity_type('many', 'x')
        for i = 1, 64 do property('p' .. i, i, 'x') share('p' .. i) end
        for i = 1, 64 do state('s' .. i, 'text ' .. i, 'x') share('s' .. i) end
        function started(self)
            for i = 1, 64 do set(self, 's' .. i, 'now ' .. i) end
        end";
    let scripts = [("many.luau", many)];
    let mut first = world(&scripts);
    let id = first.create("many").unwrap();
    first.set_name(id, "all").unwrap();
    first.set(id, "p64", 7.0).unwrap();
    first.step();
    assert_eq!(first.shared().len(), 128);

    let mut second = world(&scripts);
    second.restore(&first.save()).unwrap();
    let id = second.find("all").next().unwrap();
    assert_eq!(second.get::<f64>(id, "p1").unwrap(), 1.0);
    assert_eq!(second.get::<f64>(id, "p64").unwrap(), 7.0);
    assert_eq!(second.get::<String>(id, "s1").unwrap(), "now 1");
    assert_eq!(second.get::<String>(id, "s64").unwrap(), "now 64");
    assert_eq!(second.shared(), first.shared());

    let too_many = "entity_type('more', 'x') for i = 1, 129 do state('s' .. i, 0, 'x') end";
    let (_, errors) = common::types(&[("more.luau", too_many)], NO_HURRY);
    assert_eq!(
        errors,
        ["more.luau:1: `state`: a type can have 128 properties"]
    );
}

#[test]
fn the_state_of_another_type_names_what_to_do_instead() {
    let (_, _, of_script) = tried("set(find('bell'), 'secret', 1)");
    assert!(
        of_script.ends_with(
            "only the script of `bell` can change its state `secret`: `tell` a message that \
             it hears with `told`, or make it a `property` there, which any script can `set`"
        ),
        "{of_script}"
    );
    let (_, _, of_engine) = tried("set(find('gate'), 'away', true)");
    assert!(
        of_engine.ends_with(
            "only the engine can change its state `away`, because `door` is a type of its \
             own: `activate` the entity instead"
        ),
        "{of_engine}"
    );
    let (_, _, timer) = tried("set_timer(find('bell'), 1)");
    assert!(
        timer.ends_with(
            "only the script of `bell` can set its timer: `tell` it a message, and let it \
             call `set_timer`"
        ),
        "{timer}"
    );
    // What a map can choose is open to every script.
    let (world, bell, open) = tried("set(find('bell'), 'volume', 3)");
    assert_eq!(open, "ok");
    assert_eq!(world.get::<f64>(bell, "volume").unwrap(), 3.0);
}

#[test]
fn links_start_before_an_entity_breaks_and_not_after() {
    let (mut world, bell, late) = tried(
        "local other = create('test')
        set(other, 'targets', 'bell')
        shatter(other)
        activate_links(other, 'targets')",
    );
    assert!(
        late.ends_with(
            "this entity no longer exists: call `activate_links` before `shatter` or `remove`"
        ),
        "{late}"
    );
    world.step();
    assert_eq!(world.get::<f64>(bell, "rings").unwrap(), 0.0);

    let first = "function started(self) activate_links(self, 'targets') shatter(self) end";
    let script = format!("entity_type('pane', 'x') links('targets', 'x') {first}");
    let mut world = self::world(&[("bell.luau", BELL), ("pane.luau", &script)]);
    let bell = world.create("bell").unwrap();
    world.set_name(bell, "bell").unwrap();
    let pane = world.create("pane").unwrap();
    world.set(pane, "targets", "bell").unwrap();
    (0..2).for_each(|_| world.step());
    assert!(!world.contains(pane));
    assert_eq!(world.get::<f64>(bell, "rings").unwrap(), 1.0);
}
