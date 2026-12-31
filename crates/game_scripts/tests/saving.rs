// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Redhouane Sobaihi

//! A saved world with machines and scripts goes on as if nothing had happened.

mod common;

use game_scripts::Times;
use std::time::Duration;
use world::{EntityId, PlayerId, World};

const STEPS: u32 = 60;

/// Works like a clock: each time its timer runs out it starts the door or not, by
/// chance, and leaves a mark, of which it removes the oldest.
const CLOCK: &str = "entity_type('clock', 'For tests')
    links('target', 'What it starts')
    state('strikes', 0, 'How often it did')
    state('last', nil, 'The newest mark')
    function started(self) set_timer(self, 1) end
    function timer(self)
        set(self, 'strikes', get(self, 'strikes') + 1)
        if random(0, 1) < 0.5 then activate_links(self, 'target') end
        local last = get(self, 'last')
        if last and exists(last) then remove(last) else set(self, 'last', create('relay', 'mark')) end
        set_timer(self, 0.7)
    end";

const MAP: &str = "isotope-map 1
spawn at 0 0 0
box min 0 0 0 max 1 0.2 2 texture a entity door
entity door name door move \"0 0 2\" speed 2 wait 0.5
box min 3 0 0 max 4 0.2 2 texture a entity gate
entity door name gate move \"0 0 2\" speed 2 wait 0.5
box min 6 0 0 max 7 1 1 texture a entity button
entity button name button use true target gate delay 1 wait 2
entity clock name clock target door";

fn new_world() -> World {
    let times = Times {
        step: common::LONG,
        call: common::LONG,
    };
    let (types, errors) = common::types(&[("clock.luau", CLOCK)], times);
    assert!(errors.is_empty(), "{errors:?}");
    let map = map_text::parse(MAP.as_bytes()).unwrap();
    let mut world = World::new(types, Duration::from_secs(1) / STEPS);
    assert_eq!(game_server::create_entities(&mut world, &map).total, 0);
    world
}

fn find(world: &World, name: &str) -> EntityId {
    world.find(name).next().unwrap()
}

fn height(world: &World, name: &str) -> f32 {
    let body = world.body(find(world, name)).unwrap();
    body.motion.at(world.tick()).z
}

fn press(world: &mut World) {
    let button = find(world, "button");
    world.press(button, PlayerId::from_bits(1)).unwrap();
    world.release(button).unwrap();
}

#[test]
fn a_restored_world_goes_on_like_the_one_that_was_saved() {
    let mut world = new_world();
    world.seed_random(3);
    world.activate(find(&world, "door")).unwrap();
    press(&mut world);
    for _ in 0..STEPS / 2 {
        world.step();
    }
    // Half open, while the button waits to open the gate, and the clock to strike.
    assert!((0.5..1.5).contains(&height(&world, "door")));
    assert_eq!(height(&world, "gate"), 0.0);
    let clock = find(&world, "clock");
    assert_eq!(world.get(clock, "strikes"), Ok(0.0));

    // Again and again, and each copy goes on until the end.
    let mut copies: Vec<World> = Vec::new();
    let (mut gate_opened, mut door_closed, mut marks) = (false, false, 0);
    for step in 0..STEPS * 8 {
        if step % (STEPS * 2 + 7) == 0 {
            let mut copy = new_world();
            copy.restore(&world.save()).unwrap();
            copies.push(copy);
        }
        if step == STEPS * 5 {
            press(&mut world);
            copies.iter_mut().for_each(press);
        }
        world.step();
        for copy in &mut copies {
            copy.step();
            assert!(
                copy.save() == world.save(),
                "they differ after {step} steps"
            );
        }
        gate_opened |= height(&world, "gate") == 2.0;
        door_closed |= height(&world, "door") == 0.0;
        marks = marks.max(world.find("mark").count());
    }
    assert_eq!(copies.len(), 4);
    assert!(gate_opened && door_closed);
    assert_eq!(marks, 1);
    assert!(world.get::<f64>(clock, "strikes").unwrap() > 5.0);
}
